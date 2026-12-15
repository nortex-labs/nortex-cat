//! «Перетащи на котика»: бросил файл или папку — котик предлагает, что с ним
//! сделать. Показывает только то, что сможет; готовое кладёт рядом с исходным.
//!
//! - Всегда (если Telegram подключён): «В Telegram». Папка уходит zip-архивом.
//!   Боты отправляют до 50 МБ — больше уходит частями (`.001`, `.002`…).
//!   Обратно: файл боту с телефона → «Загрузки» (боты скачивают до 20 МБ).
//! - Фото: в другой формат встроенным в Windows WIC (PNG, JPG, BMP, TIFF, GIF,
//!   ICO; WebP и HEIC открываются, если стоят кодеки из Microsoft Store),
//!   «Сжать» (до 2560 px по длинной стороне, JPEG 82%), «Прочитать текст».
//!
//! - Документы: фото → PDF, PDF → картинки.
//! - Аудио и видео (Media Foundation, `media.rs`): MP4, M4A, MP3, WAV, сжать
//!   видео, вытащить звук; большое видео — «Сжать и в Telegram».
//!
//! Работа идёт в своём потоке; итог забирает котик раз в секунду (`take_done`),
//! ход долгой работы — `take_progress`.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Во что перевести фото.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fmt {
    Png,
    Jpg,
    Bmp,
    Tiff,
    Gif,
    Ico,
}

impl Fmt {
    pub const ALL: [Fmt; 6] = [Fmt::Png, Fmt::Jpg, Fmt::Bmp, Fmt::Tiff, Fmt::Gif, Fmt::Ico];

    pub fn ext(self) -> &'static str {
        match self {
            Fmt::Png => "png",
            Fmt::Jpg => "jpg",
            Fmt::Bmp => "bmp",
            Fmt::Tiff => "tiff",
            Fmt::Gif => "gif",
            Fmt::Ico => "ico",
        }
    }

    fn of_ext(e: &str) -> Option<Fmt> {
        Some(match e {
            "png" => Fmt::Png,
            "jpg" | "jpeg" | "jfif" => Fmt::Jpg,
            "bmp" => Fmt::Bmp,
            "tif" | "tiff" => Fmt::Tiff,
            "gif" => Fmt::Gif,
            "ico" => Fmt::Ico,
            _ => return None,
        })
    }
}

/// Что сделать с брошенным.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Telegram,
    Convert(Fmt),
    Shrink,
    ReadText,
    /// Фото → один PDF.
    PhotosPdf,
    /// PDF → картинки.
    PdfImages,
    /// Аудио или видео → другой формат.
    Media(Media),
    /// Сжать видео так, чтобы влезло в 50 МБ, и отправить.
    VideoTelegram,
}

/// Что сделать со звуком или видео.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    Mp4,
    ShrinkVideo,
    M4a,
    Mp3,
    Wav,
}

impl Media {
    fn ext(self) -> &'static str {
        match self {
            Media::Mp4 | Media::ShrinkVideo => "mp4",
            Media::M4a => "m4a",
            Media::Mp3 => "mp3",
            Media::Wav => "wav",
        }
    }
}

// ---------------------------------------------------------------- понятные ошибки

/// Ошибка Windows — словами человека. Непонятную пишем в журнал как есть.
pub fn why(e: &windows::core::Error) -> String {
    let code = e.code().0 as u32;
    human(code).unwrap_or_else(|| {
        crate::mood::note(&format!("перетащи: ошибка Windows {code:#x} {}", e.message()));
        "Windows не справилась с этим файлом".into()
    })
}

/// Ошибка файла (запись, чтение) — словами человека.
pub fn io_why(e: &std::io::Error) -> String {
    if let Some(c) = e.raw_os_error().and_then(|c| human(0x8007_0000 | c as u32)) {
        return c;
    }
    crate::mood::note(&format!("перетащи: ошибка файла {e}"));
    match e.kind() {
        std::io::ErrorKind::NotFound => "Файл пропал — его переместили или удалили?".into(),
        std::io::ErrorKind::PermissionDenied => "Нет доступа к файлу или папке".into(),
        _ => "Не получилось прочитать или записать файл".into(),
    }
}

fn human(code: u32) -> Option<String> {
    Some(
        match code {
            0x8007_0005 => "Нет доступа к файлу или папке",
            0x8007_0020 | 0x8007_0021 => "Файл занят другой программой — закрой её и попробуй ещё раз",
            0x8007_0070 | 0x8007_0027 => "На диске не хватило места",
            0x8007_0002 | 0x8007_0003 => "Файл пропал — его переместили или удалили?",
            0x8007_000E | 0x8007_0216 | 0x8007_0057 | 0x8898_2F80..=0x8898_2F8F => "Картинка слишком большая — нажми «Сжать»",
            0x8898_2F00..=0x8898_2FFF => "Файл повреждён или это не картинка",
            0xC00D_0000..=0xC00D_FFFF => "Файл повреждён или Windows не знает такой формат",
            _ => return None,
        }
        .to_string(),
    )
}

/// Куда класть готовое: рядом с исходным. Нельзя (защищённая папка, диск только
/// для чтения) или исходное во временной папке (бросили прямо из архива или
/// из Outlook) — на Рабочий стол.
pub fn out_dir(src: &Path) -> PathBuf {
    let dir = src.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new(".")).to_path_buf();
    let tmp = std::env::temp_dir();
    // (проверки и тестовый котик работают во временной папке — им можно)
    let in_temp = dir.starts_with(&tmp) && !cfg!(test) && std::env::var_os("CLAUDECAT_DATA_DIR").is_none();
    if !in_temp && writable(&dir) {
        return dir;
    }
    desktop().filter(|d| writable(d)).unwrap_or(dir)
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".nortex-cat-{}.tmp", std::process::id()));
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn desktop() -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, SHGetKnownFolderPath};
    unsafe {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        let ok = SHGetKnownFolderPath(&FOLDERID_Desktop, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null();
        let r = ok.then(|| {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)))
        });
        if !p.is_null() {
            CoTaskMemFree(p as _);
        }
        r
    }
}

/// Итог: что сказать котику и что показать в Проводнике.
#[derive(Clone, Debug, Default)]
pub struct Done {
    pub ok: bool,
    pub text: String,
    pub sub: String,
    /// Готовый файл — выделить в Проводнике.
    pub reveal: Option<PathBuf>,
    /// Прочитанный текст — в буфер обмена.
    pub copy: Option<String>,
}

const PHOTO: [&str; 15] = ["png", "jpg", "jpeg", "jfif", "bmp", "gif", "tif", "tiff", "ico", "webp", "heic", "heif", "avif", "jxr", "wdp"];

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn is_photo(p: &Path) -> bool {
    p.is_file() && PHOTO.contains(&ext(p).as_str())
}

/// Видео, которое Windows обычно открывает сама (WebM — если стоят расширения).
const VIDEO: [&str; 12] = ["mp4", "m4v", "mov", "avi", "wmv", "mkv", "3gp", "ts", "mts", "m2ts", "webm", "asf"];
const AUDIO: [&str; 7] = ["mp3", "wav", "m4a", "aac", "wma", "flac", "amr"];

pub fn is_video(p: &Path) -> bool {
    p.is_file() && VIDEO.contains(&ext(p).as_str())
}

pub fn is_audio(p: &Path) -> bool {
    p.is_file() && AUDIO.contains(&ext(p).as_str())
}

fn is_pdf(p: &Path) -> bool {
    p.is_file() && ext(p) == "pdf"
}

/// Размер файла или папки (со всем внутри; по ссылкам не ходим).
pub fn size_of(p: &Path) -> u64 {
    let Ok(md) = std::fs::symlink_metadata(p) else { return 0 };
    if md.is_file() {
        return md.len();
    }
    if !md.is_dir() {
        return 0;
    }
    std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| size_of(&e.path())).sum()).unwrap_or(0)
}

/// Что показать в меню: действие, подпись, подсказка. `tg` — Telegram подключён.
pub fn actions(paths: &[PathBuf], tg: bool) -> Vec<(Act, String, String)> {
    let mut out = Vec::new();
    if paths.is_empty() {
        return out;
    }
    let photos = paths.iter().all(|p| is_photo(p));
    if photos {
        // форматы: кроме того, в котором уже все фото
        let same = paths.iter().map(|p| Fmt::of_ext(&ext(p))).reduce(|a, b| if a == b { a } else { None }).flatten();
        for f in Fmt::ALL {
            if Some(f) != same {
                let hint = if f == Fmt::Ico { "значок до 256 px".to_string() } else { String::new() };
                out.push((Act::Convert(f), format!("В {}", f.ext().to_uppercase()), hint));
            }
        }
        out.push((Act::Shrink, "Сжать".into(), "до 2560 px, JPG".into()));
        if paths.len() == 1 {
            out.push((Act::ReadText, "Прочитать текст".into(), "в буфер обмена".into()));
        }
        let n = paths.len() as u64;
        out.push((Act::PhotosPdf, "В PDF".into(), if n > 1 { format!("одним файлом, {}", count_ru(n, "страница", "страницы", "страниц")) } else { "страница A4".into() }));
    }
    if paths.iter().all(|p| is_pdf(p)) {
        out.push((Act::PdfImages, "В картинки".into(), "каждая страница — PNG".into()));
    }
    let all_ext = |e: &str| paths.iter().all(|p| ext(p) == e);
    if paths.iter().all(|p| is_video(p)) {
        if !all_ext("mp4") {
            out.push((Act::Media(Media::Mp4), "В MP4".into(), "откроется везде".into()));
        }
        out.push((Act::Media(Media::ShrinkVideo), "Сжать видео".into(), "до 720p, MP4".into()));
        out.push((Act::Media(Media::Mp3), "Звук в MP3".into(), String::new()));
        out.push((Act::Media(Media::M4a), "Звук в M4A".into(), String::new()));
    } else if paths.iter().all(|p| is_audio(p)) {
        for (m, e) in [(Media::Mp3, "mp3"), (Media::M4a, "m4a"), (Media::Wav, "wav")] {
            if !all_ext(e) {
                out.push((Act::Media(m), format!("В {}", e.to_uppercase()), String::new()));
            }
        }
    }
    if tg && paths.len() == 1 && is_video(&paths[0]) && size_of(&paths[0]) > crate::telegram::SEND_LIMIT {
        out.push((Act::VideoTelegram, "Сжать и в Telegram".into(), "уложу в 50 МБ".into()));
    }
    if tg {
        let total: u64 = paths.iter().map(|p| size_of(p)).sum();
        let dirs = paths.iter().any(|p| p.is_dir());
        let mut hint = crate::sensors::fmt_bytes(total);
        if dirs {
            hint += ", папка — zip";
        }
        if total > crate::telegram::SEND_LIMIT {
            hint += ", частями";
        }
        out.push((Act::Telegram, "В Telegram".into(), hint));
    }
    out
}

// ---------------------------------------------------------------- фоновая работа

static DONE: Mutex<Option<Done>> = Mutex::new(None);
static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn busy() -> bool {
    BUSY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Нажали «Отмена»: долгая работа бросает дело при первой возможности.
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Так отвечает работа, которую отменили (недоделанное уже убрано).
pub const STOPPED: &str = "Отменено";

pub fn cancel() {
    if busy() {
        STOP.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

pub fn stopped() -> bool {
    STOP.load(std::sync::atomic::Ordering::Relaxed)
}

/// Отменили — ошибка `STOPPED`.
pub fn check() -> Result<(), String> {
    if stopped() {
        Err(STOPPED.into())
    } else {
        Ok(())
    }
}

/// Ход долгой работы: 0..100, 255 — нет.
static PROG: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);
static PROG_SHOWN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

fn set_progress(p: u8) {
    PROG.store(p.min(100), std::sync::atomic::Ordering::Relaxed);
}

/// Что сейчас делаем («Упаковываю папку»); пусто — «Делаю».
static STAGE: Mutex<String> = Mutex::new(String::new());

fn set_stage(s: &str) {
    if let Ok(mut g) = STAGE.lock() {
        *g = s.into();
    }
}

pub fn stage() -> String {
    STAGE.lock().map(|g| g.clone()).unwrap_or_default()
}

/// Ход работы, если ушёл вперёд на 10% с прошлого показа.
pub fn take_progress() -> Option<u8> {
    use std::sync::atomic::Ordering::Relaxed;
    let p = PROG.load(Relaxed);
    let shown = PROG_SHOWN.load(Relaxed);
    if !busy() || p > 99 || (shown != 255 && p < shown.saturating_add(10)) || (shown == 255 && p < 10) {
        return None;
    }
    PROG_SHOWN.store(p / 10 * 10, Relaxed);
    Some(p)
}

/// Итог — один раз, для котика.
pub fn take_done() -> Option<Done> {
    DONE.lock().ok()?.take()
}

/// Сделать в своём потоке.
pub fn start(act: Act, paths: Vec<PathBuf>) {
    if BUSY.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    PROG.store(255, std::sync::atomic::Ordering::Relaxed);
    PROG_SHOWN.store(255, std::sync::atomic::Ordering::Relaxed);
    STOP.store(false, std::sync::atomic::Ordering::Relaxed);
    set_stage("");
    std::thread::spawn(move || {
        crate::crash::doing(&format!("«{}»", paths.first().map(|p| name_of(p)).unwrap_or_default()));
        let mut d = run(act, &paths);
        crate::crash::doing("");
        if stopped() {
            let sub = if d.reveal.is_some() { "Готовое оставил, недоделанное убрал" } else { "Недоделанное убрал" };
            d = Done { ok: false, text: "Отменил".into(), sub: sub.into(), ..Done::default() };
        }
        // готовое не рядом с исходным (туда нельзя) — сказать, где искать
        if let (Some(r), Some(src)) = (&d.reveal, paths.first()) {
            let near = r.parent().zip(src.parent()).is_some_and(|(a, b)| a == b);
            if !near && desktop().is_some_and(|dt| r.parent() == Some(dt.as_path())) {
                d.sub = format!("на Рабочем столе: {}", name_of(r));
            }
        }
        crate::mood::note(&format!("перетащи: {act:?} {} шт. → {} ({})", paths.len(), d.text, d.sub));
        if let Ok(mut g) = DONE.lock() {
            *g = Some(d);
        }
        BUSY.store(false, std::sync::atomic::Ordering::Relaxed);
    });
}

pub fn run(act: Act, paths: &[PathBuf]) -> Done {
    let fail = |text: &str, sub: String| Done { ok: false, text: text.into(), sub, ..Done::default() };
    match act {
        Act::Telegram => match to_telegram(paths) {
            Ok((n, parts)) => Done {
                ok: true,
                text: "Отправил в Telegram".into(),
                sub: if parts > n as u64 { format!("{} частями", parts) } else { count_ru(n as u64, "файл", "файла", "файлов") },
                ..Done::default()
            },
            Err(e) => fail("Не отправилось", e),
        },
        Act::Convert(f) => {
            let mut last = None;
            let mut errs = Vec::new();
            for p in paths {
                if stopped() {
                    break;
                }
                match convert(p, f, None, 0.92) {
                    Ok(out) => last = Some(out),
                    Err(e) => errs.push(e),
                }
            }
            match (last, errs.first()) {
                (Some(out), None) => Done { ok: true, text: format!("Готово: {}", f.ext().to_uppercase()), sub: name_of(&out), reveal: Some(out), ..Done::default() },
                (Some(out), Some(e)) => Done { ok: true, text: format!("Готово, но не всё: {}", errs.len()), sub: e.clone(), reveal: Some(out), ..Done::default() },
                (None, e) => fail("Не получилось", e.cloned().unwrap_or_default()),
            }
        }
        Act::Shrink => {
            let (mut before, mut after) = (0u64, 0u64);
            let mut last = None;
            let mut err = None;
            for p in paths {
                if stopped() {
                    break;
                }
                match convert(p, Fmt::Jpg, Some(2560), 0.82) {
                    Ok(out) => {
                        before += size_of(p);
                        after += size_of(&out);
                        last = Some(out);
                    }
                    Err(e) => err = Some(e),
                }
            }
            match last {
                // одно фото, а «сжатое» не меньше: выбрасываем, оно и так лёгкое
                Some(out) if after >= before && paths.len() == 1 => {
                    let _ = std::fs::remove_file(&out);
                    Done { ok: true, text: "Меньше не получится".into(), sub: format!("Фото и так лёгкое: {}", crate::sensors::fmt_bytes(before)), ..Done::default() }
                }
                Some(out) => Done {
                    ok: true,
                    text: if after < before {
                        format!("Сжал: {} → {}", crate::sensors::fmt_bytes(before), crate::sensors::fmt_bytes(after))
                    } else {
                        "Готово, но меньше не стало".into()
                    },
                    sub: err.unwrap_or_else(|| name_of(&out)),
                    reveal: Some(out),
                    ..Done::default()
                },
                None => fail("Не получилось", err.unwrap_or_default()),
            }
        }
        Act::ReadText => match read_text(&paths[0]) {
            Ok(t) if t.trim().is_empty() => fail("Текста не нашёл", "На картинке нет букв, которые я знаю".into()),
            Ok(t) => Done { ok: true, text: "Скопировал текст".into(), sub: crate::ocr::preview(&t, 34), copy: Some(t), ..Done::default() },
            Err(e) => fail("Не прочитал", e),
        },
        Act::PhotosPdf => match photos_pdf(paths) {
            Ok(out) => {
                let skipped = SKIPPED.swap(0, std::sync::atomic::Ordering::Relaxed);
                let sub = match skipped {
                    0 => name_of(&out),
                    1 => "1 фото не открылось — пропустил".into(),
                    n => format!("{n} фото не открылись — пропустил"),
                };
                Done { ok: true, text: "Готово: PDF".into(), sub, reveal: Some(out), ..Done::default() }
            }
            Err(e) => fail("Не получилось", e),
        },
        Act::PdfImages => each(paths, |p, k| {
            let dir = crate::pdf::pages_dir(p);
            let n = crate::pdf::render(p, &dir, &|pc| k(pc))?;
            Ok((dir, count_ru(n as u64, "страница", "страницы", "страниц")))
        }),
        Act::Media(m) => each(paths, |p, k| {
            let out = media(p, m, k)?;
            let sub = if m == Media::ShrinkVideo { format!("{} → {}", crate::sensors::fmt_bytes(size_of(p)), crate::sensors::fmt_bytes(size_of(&out))) } else { name_of(&out) };
            Ok((out, sub))
        }),
        Act::VideoTelegram => match video_telegram(&paths[0]) {
            Ok(sub) => Done { ok: true, text: "Отправил в Telegram".into(), sub, ..Done::default() },
            Err(e) => fail("Не отправилось", e),
        },
    }
}

/// Сделать с каждым; ход — общий на все файлы.
fn each(paths: &[PathBuf], f: impl Fn(&Path, &dyn Fn(u8)) -> Result<(PathBuf, String), String>) -> Done {
    let n = paths.len().max(1);
    let (mut last, mut errs) = (None, Vec::new());
    for (i, p) in paths.iter().enumerate() {
        if stopped() {
            break;
        }
        let k = |pc: u8| set_progress(((i * 100 + pc as usize) / n) as u8);
        match f(p, &k) {
            Ok(r) => last = Some(r),
            Err(e) => errs.push(e),
        }
    }
    match (last, errs.first()) {
        (Some((out, sub)), None) => Done { ok: true, text: "Готово".into(), sub, reveal: Some(out), ..Done::default() },
        (Some((out, _)), Some(e)) => Done { ok: true, text: format!("Готово, но не всё: {}", errs.len()), sub: e.clone(), reveal: Some(out), ..Done::default() },
        (None, e) => Done { ok: false, text: "Не получилось".into(), sub: e.cloned().unwrap_or_default(), ..Done::default() },
    }
}

fn stem_of(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "файл".into())
}

/// Сколько фото не вошло в PDF (битые).
static SKIPPED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Фото → один PDF рядом с первым (по порядку имён, как в Проводнике).
fn photos_pdf(paths: &[PathBuf]) -> Result<PathBuf, String> {
    let mut paths = paths.to_vec();
    paths.sort_by(|a, b| natural(&name_of(a), &name_of(b)));
    let f = factory().map_err(|e| why(&e))?;
    let mut pages = Vec::new();
    let mut bad = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        check()?;
        match load(&f, p, Some(3000)).and_then(|(px, w, h)| Ok(crate::pdf::Page { jpg: jpg_bytes(&px, w, h, 0.88)?, w, h })) {
            Ok(page) => pages.push(page),
            Err(e) => bad.push(format!("{}: {e}", name_of(p))),
        }
        set_progress(((i + 1) * 95 / paths.len()) as u8);
    }
    if pages.is_empty() {
        return Err(bad.into_iter().next().unwrap_or_default());
    }
    if !bad.is_empty() {
        SKIPPED.store(bad.len(), std::sync::atomic::Ordering::Relaxed);
    }
    let first = &paths[0];
    let stem = if paths.len() > 1 { format!("{} и ещё {}", stem_of(first), paths.len() - 1) } else { stem_of(first) };
    let out = free_name(&out_dir(first), &stem, "pdf");
    crate::pdf::write_pdf(&pages, &out).map_err(|e| {
        let _ = std::fs::remove_file(&out);
        io_why(&e)
    })?;
    Ok(out)
}

/// Сравнение имён как в Проводнике: «2» раньше «10».
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let r = unsafe { windows_sys::Win32::UI::Shell::StrCmpLogicalW(w(a).as_ptr(), w(b).as_ptr()) };
    r.cmp(&0)
}

/// Битрейт файла, бит/с (весь, со звуком).
fn bitrate(p: &Path, secs: f64) -> u32 {
    (size_of(p) as f64 * 8.0 / secs.max(0.5)).min(u32::MAX as f64) as u32
}

/// Звук или видео → рядом с исходным.
fn media(p: &Path, m: Media, k: &dyn Fn(u8)) -> Result<PathBuf, String> {
    use crate::media::Out;
    let info = crate::media::info(p)?;
    let to = match m {
        Media::Mp4 => {
            // качество как было: битрейт исходного, но в разумных пределах
            let v = bitrate(p, info.secs).saturating_sub(192_000).clamp(1_000_000, 12_000_000);
            Out::Mp4 { short: 2160, vbr: v, abr: 24000 }
        }
        Media::ShrinkVideo => {
            let v = (bitrate(p, info.secs).saturating_sub(128_000) as f64 * 0.6) as u32;
            Out::Mp4 { short: 720, vbr: v.clamp(400_000, 2_500_000), abr: 16000 }
        }
        Media::M4a => Out::M4a,
        Media::Mp3 => Out::Mp3,
        Media::Wav => Out::Wav,
    };
    let stem = if m == Media::ShrinkVideo { format!("{} (сжато)", stem_of(p)) } else { stem_of(p) };
    let out = free_name(&out_dir(p), &stem, m.ext());
    crate::media::convert(p, &out, to, k)?;
    if m == Media::ShrinkVideo && size_of(&out) >= size_of(p) {
        let _ = std::fs::remove_file(&out);
        return Err("Оно и так сжато — меньше не получится".into());
    }
    Ok(out)
}

/// Видео больше 50 МБ: сжать под размер и отправить; копия — во временной папке.
fn video_telegram(p: &Path) -> Result<String, String> {
    if !crate::telegram::ready() {
        return Err("Telegram не подключён".into());
    }
    let info = crate::media::info(p)?;
    if info.video.is_none() {
        return Err("В файле нет видео".into());
    }
    // 45 МБ на всё, звук 128 кбит/с
    let budget = (45u64 << 20) as f64 * 8.0 / info.secs.max(1.0);
    let v = budget - 128_000.0;
    if v < 250_000.0 {
        let mins = (info.secs / 60.0).round() as u64;
        return Err(format!("{mins} мин — слишком длинное: в 50 МБ будет каша. Отправь «В Telegram» частями"));
    }
    let v = (v as u32).min(2_500_000);
    let short = if v >= 1_800_000 { 720 } else if v >= 900_000 { 480 } else { 360 };
    let tmp = std::env::temp_dir().join("NortexCat");
    let _ = std::fs::create_dir_all(&tmp);
    let name = format!("{}.mp4", stem_of(p));
    let out = tmp.join(&name);
    crate::media::convert(p, &out, crate::media::Out::Mp4 { short, vbr: v, abr: 16000 }, &|pc| set_progress((pc as u32 * 90 / 100) as u8))?;
    let r = (|| {
        let len = size_of(&out);
        if len > crate::telegram::SEND_LIMIT - (1 << 20) {
            return Err("Сжатое всё равно больше 50 МБ".to_string());
        }
        let b = std::fs::read(&out).map_err(|e| crate::drop::io_why(&e))?;
        crate::telegram::send_video(&name, &b, "")?;
        Ok(format!("{}p, {}", short, crate::sensors::fmt_bytes(len)))
    })();
    let _ = std::fs::remove_file(&out);
    r
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn count_ru(n: u64, one: &str, few: &str, many: &str) -> String {
    let w = if n % 10 == 1 && n % 100 != 11 {
        one
    } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
        few
    } else {
        many
    };
    format!("{n} {w}")
}

/// Свободное имя рядом: «фото.png», «фото (2).png»…
pub fn free_name(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let dot = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    let first = dir.join(format!("{stem}{dot}"));
    if !first.exists() {
        return first;
    }
    (2..).map(|i| dir.join(format!("{stem} ({i}){dot}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Файл с телефона — в «Загрузки» под свободным именем.
pub fn save_download(name: &str, data: &[u8]) -> Result<PathBuf, String> {
    // проверка: «Загрузки» — внутри фальшивого лотка, настоящие не трогаем
    let test = std::env::var_os("CLAUDECAT_LITTER_ROOT").filter(|v| !v.is_empty()).map(|b| PathBuf::from(b).join("Downloads"));
    let dir = test.or_else(crate::litter::downloads_dir).ok_or("не нашёл папку «Загрузки»")?;
    let _ = std::fs::create_dir_all(&dir);
    // имя из Telegram: без путей и запрещённых в Windows знаков
    let clean: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let clean = clean.trim().trim_matches('.').to_string();
    let clean = if clean.is_empty() { "файл".to_string() } else { clean };
    let p = Path::new(&clean);
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(clean.clone());
    let out = free_name(&dir, &stem, &ext(p));
    std::fs::write(&out, data).map_err(|e| format!("не записать файл: {e}"))?;
    Ok(out)
}

// ---------------------------------------------------------------- Telegram

/// Часть, которую точно примет Telegram (50 МБ с запасом на заголовки).
const PART: u64 = 48 << 20;
/// Больше стольких частей не шлём: это уже не для чата.
const MAX_PARTS: u64 = 40;

/// Отправляет всё; возвращает (сколько вещей, сколько сообщений).
fn to_telegram(paths: &[PathBuf]) -> Result<(usize, u64), String> {
    if !crate::telegram::ready() {
        return Err("Telegram не подключён".into());
    }
    let total: u64 = paths.iter().map(|p| size_of(p)).sum();
    if total.div_ceil(PART) > MAX_PARTS {
        return Err(format!("{} — слишком много для чата: больше {} частей", crate::sensors::fmt_bytes(total), MAX_PARTS));
    }
    let tmp = std::env::temp_dir().join("NortexCat");
    let _ = std::fs::create_dir_all(&tmp);
    let mut sent = 0;
    for p in paths {
        check()?;
        let (file, name, temp) = if p.is_dir() {
            let name = format!("{}.zip", name_of(p));
            let z = tmp.join(&name);
            set_stage("Упаковываю папку");
            if let Err(e) = zip_dir(p, &z, &|pc| set_progress(pc / 2)) {
                let _ = std::fs::remove_file(&z);
                return Err(format!("Не упаковал папку: {}", io_why(&e)));
            }
            (z, name, true)
        } else {
            (p.clone(), name_of(p), false)
        };
        set_stage("Отправляю");
        let r = send_parts(&file, &name);
        if temp {
            let _ = std::fs::remove_file(&file);
        }
        sent += r?;
    }
    Ok((paths.len(), sent))
}

/// Файл целиком или частями по 48 МБ: «имя.001», «имя.002»…
fn send_parts(file: &Path, name: &str) -> Result<u64, String> {
    let len = std::fs::metadata(file).map_err(|e| crate::drop::io_why(&e))?.len();
    let mut f = std::fs::File::open(file).map_err(|e| io_why(&e))?;
    if len <= crate::telegram::SEND_LIMIT - (1 << 20) {
        let mut b = Vec::with_capacity(len as usize);
        f.read_to_end(&mut b).map_err(|e| crate::drop::io_why(&e))?;
        crate::telegram::send_file(name, &b, "")?;
        return Ok(1);
    }
    let n = len.div_ceil(PART);
    for i in 0..n {
        check()?;
        set_progress((50 + i * 50 / n) as u8);
        let mut b = vec![0u8; PART.min(len - i * PART) as usize];
        f.read_exact(&mut b).map_err(|e| crate::drop::io_why(&e))?;
        let caption = if i == 0 { format!("{name} — {n} частей. Собрать: открой .001 в 7-Zip или WinRAR («Объединить файлы»)") } else { String::new() };
        crate::telegram::send_file(&format!("{name}.{:03}", i + 1), &b, &caption)?;
    }
    Ok(n)
}

// ---------------------------------------------------------------- zip

/// Уже сжатое не жмём ещё раз: только время тратить.
const PACKED: [&str; 18] = ["zip", "7z", "rar", "gz", "xz", "bz2", "jpg", "jpeg", "png", "gif", "webp", "heic", "mp4", "mkv", "mov", "avi", "mp3", "m4a"];

/// Папка → zip (UTF-8 имена, без zip64: до 4 ГБ). Ссылки внутри пропускаем.
pub fn zip_dir(dir: &Path, out: &Path, k: &dyn Fn(u8)) -> std::io::Result<()> {
    let mut files = Vec::new();
    collect(dir, dir, &mut files);
    // без zip64 в архиве не больше 65 535 записей: иначе счётчик переполнится и zip будет битым
    if files.len() > u16::MAX as usize {
        return Err(std::io::Error::other(format!(
            "в папке {} файлов, а в такой архив влезает 65 535 — выбери папку поменьше",
            files.len()
        )));
    }
    let total: u64 = files.iter().map(|(p, _)| std::fs::metadata(p).map_or(0, |m| m.len())).sum::<u64>().max(1);
    let mut done = 0u64;
    let mut z = std::fs::File::create(out)?;
    let root = name_of(dir);
    let mut central = Vec::new();
    let mut count = 0u16;
    for (path, rel) in files {
        if stopped() {
            return Err(std::io::Error::new(std::io::ErrorKind::Interrupted, STOPPED));
        }
        let name = format!("{root}/{rel}");
        let off = z.stream_position()? as u32;
        let md = std::fs::metadata(&path)?;
        let (time, date) = dos_time(md.modified().ok());
        let deflate = md.len() <= 64 << 20 && !PACKED.contains(&ext(&path).as_str());
        let mut head = Vec::new();
        le(&mut head, 0x0403_4b50, 4);
        le(&mut head, 20, 2);
        le(&mut head, 0x0800, 2);
        le(&mut head, if deflate { 8 } else { 0 }, 2);
        le(&mut head, time, 2);
        le(&mut head, date, 2);
        head.extend([0u8; 12]); // crc и размеры — допишем
        le(&mut head, name.len() as u64, 2);
        le(&mut head, 0, 2);
        head.extend(name.as_bytes());
        z.write_all(&head)?;
        let mut src = std::fs::File::open(&path)?;
        let mut crc = crc32fast::Hasher::new();
        let (csize, usize_) = if deflate {
            let mut b = Vec::new();
            src.read_to_end(&mut b)?;
            crc.update(&b);
            let c = miniz_oxide::deflate::compress_to_vec(&b, 6);
            z.write_all(&c)?;
            (c.len() as u64, b.len() as u64)
        } else {
            let mut buf = vec![0u8; 1 << 20];
            let mut n = 0u64;
            loop {
                let k = src.read(&mut buf)?;
                if k == 0 {
                    break;
                }
                crc.update(&buf[..k]);
                z.write_all(&buf[..k])?;
                n += k as u64;
            }
            (n, n)
        };
        let crc = crc.finalize();
        done += usize_;
        k((done * 100 / total).min(100) as u8);
        let end = z.stream_position()?;
        z.seek(SeekFrom::Start(off as u64 + 14))?;
        let mut fix = Vec::new();
        le(&mut fix, crc as u64, 4);
        le(&mut fix, csize, 4);
        le(&mut fix, usize_, 4);
        z.write_all(&fix)?;
        z.seek(SeekFrom::Start(end))?;
        le(&mut central, 0x0201_4b50, 4);
        le(&mut central, 20, 2);
        le(&mut central, 20, 2);
        le(&mut central, 0x0800, 2);
        le(&mut central, if deflate { 8 } else { 0 }, 2);
        le(&mut central, time, 2);
        le(&mut central, date, 2);
        le(&mut central, crc as u64, 4);
        le(&mut central, csize, 4);
        le(&mut central, usize_, 4);
        le(&mut central, name.len() as u64, 2);
        central.extend([0u8; 12]); // extra, comment, disk, атрибуты
        le(&mut central, off as u64, 4);
        central.extend(name.as_bytes());
        count += 1;
        if end > u32::MAX as u64 - (64 << 20) {
            return Err(std::io::Error::other("архив больше 4 ГБ"));
        }
    }
    let cd_off = z.stream_position()?;
    z.write_all(&central)?;
    let mut tail = Vec::new();
    le(&mut tail, 0x0605_4b50, 4);
    le(&mut tail, 0, 4);
    le(&mut tail, count as u64, 2);
    le(&mut tail, count as u64, 2);
    le(&mut tail, central.len() as u64, 4);
    le(&mut tail, cd_off, 4);
    le(&mut tail, 0, 2);
    z.write_all(&tail)
}

fn collect(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    use std::os::windows::fs::MetadataExt;
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(md) = std::fs::symlink_metadata(&p) else { continue };
        if md.file_attributes() & 0x400 != 0 {
            continue;
        }
        if md.is_dir() {
            collect(root, &p, out);
        } else {
            let rel = p.strip_prefix(root).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            out.push((p, rel));
        }
    }
}

fn le(b: &mut Vec<u8>, v: u64, n: usize) {
    b.extend(&v.to_le_bytes()[..n]);
}

/// Время файла для zip (MS-DOS, без часового пояса — как пишет Проводник, местное).
fn dos_time(t: Option<std::time::SystemTime>) -> (u64, u64) {
    let secs = t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let local = secs + (crate::alarm::local_now() - now);
    let days = local.div_euclid(86400);
    let s = local.rem_euclid(86400);
    // дни → дата (алгоритм Хиннанта)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    if y < 1980 {
        return (0, 0x21);
    }
    let time = ((s / 3600) << 11) | (((s % 3600) / 60) << 5) | ((s % 60) / 2);
    let date = ((y - 1980) << 9) | (m << 5) | d;
    (time as u64, date as u64)
}

// ---------------------------------------------------------------- фото (WIC)

use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

fn factory() -> windows::core::Result<IWICImagingFactory> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

/// Картинка в пикселях BGRA (первый кадр), уменьшенная до `max` по длинной стороне.
fn load(f: &IWICImagingFactory, path: &Path, max: Option<u32>) -> Result<(Vec<u8>, u32, u32), String> {
    let e = ext(path);
    unsafe {
        let dec = f.CreateDecoderFromFilename(&HSTRING::from(path.to_string_lossy().as_ref()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(|_| match e.as_str() {
            "heic" | "heif" => "Нет кодека HEIC: поставь «Расширения для изображений HEIF» из Microsoft Store".to_string(),
            "avif" => "Нет кодека AVIF: поставь «Расширение AV1 Video» из Microsoft Store".to_string(),
            "webp" => "Нет кодека WebP: поставь «Расширения для изображений Webp» из Microsoft Store".to_string(),
            _ => "Windows не открывает этот файл как картинку".to_string(),
        })?;
        let frame = dec.GetFrame(0).map_err(|e| why(&e))?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).map_err(|e| why(&e))?;
        // огромную картинку целиком в память не берём: 120 Мп — уже ~0,5 ГБ
        if max.is_none() && w as u64 * h as u64 > 120_000_000 {
            return Err(format!("Картинка огромная ({w}×{h}) — нажми «Сжать», уменьшу до 2560 px"));
        }
        let mut src: IWICBitmapSource = frame.cast().map_err(|e| why(&e))?;
        if let Some(m) = max {
            if w.max(h) > m {
                let k = m as f64 / w.max(h) as f64;
                let (nw, nh) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
                let sc = f.CreateBitmapScaler().map_err(|e| why(&e))?;
                sc.Initialize(&src, nw, nh, WICBitmapInterpolationModeFant).map_err(|e| why(&e))?;
                src = sc.cast().map_err(|e| why(&e))?;
                (w, h) = (nw, nh);
            }
        }
        let conv = f.CreateFormatConverter().map_err(|e| why(&e))?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(|e| why(&e))?;
        let mut px = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut px).map_err(|e| why(&e))?;
        Ok((px, w, h))
    }
}

/// Записать пиксели BGRA в файл нужного формата.
fn save(f: &IWICImagingFactory, px: &[u8], w: u32, h: u32, fmt: Fmt, quality: f32, out: &Path) -> Result<(), String> {
    let container = match fmt {
        Fmt::Png | Fmt::Ico => GUID_ContainerFormatPng,
        Fmt::Jpg => GUID_ContainerFormatJpeg,
        Fmt::Bmp => GUID_ContainerFormatBmp,
        Fmt::Tiff => GUID_ContainerFormatTiff,
        Fmt::Gif => GUID_ContainerFormatGif,
    };
    // без прозрачности (JPG, BMP) — на белом фоне, а не на чёрном
    let opaque = matches!(fmt, Fmt::Jpg | Fmt::Bmp);
    let mut px = px.to_vec();
    if opaque {
        for p in px.chunks_exact_mut(4) {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 255 * (255 - a)) / 255) as u8;
            }
            p[3] = 255;
        }
    }
    unsafe {
        let m = |e: windows::core::Error| why(&e);
        let bmp = f.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGRA, w * 4, &px).map_err(m)?;
        let stream = f.CreateStream().map_err(m)?;
        let path = HSTRING::from(out.to_string_lossy().as_ref());
        stream.InitializeFromFilename(PCWSTR(path.as_ptr()), GENERIC_WRITE.0).map_err(m)?;
        let enc = f.CreateEncoder(&container, std::ptr::null()).map_err(m)?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).map_err(m)?;
        let mut frame = None;
        let mut props = None;
        enc.CreateNewFrame(&mut frame, &mut props).map_err(m)?;
        let frame = frame.ok_or("кадр не создан")?;
        if let (Some(bag), Fmt::Jpg) = (&props, fmt) {
            use windows::Win32::System::Com::StructuredStorage::PROPBAG2;
            use windows::Win32::System::Variant::{VARIANT, VT_R4};
            let mut name: Vec<u16> = "ImageQuality".encode_utf16().chain([0]).collect();
            let opt = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            let mut v = VARIANT::default();
            (*v.Anonymous.Anonymous).vt = VT_R4;
            (*v.Anonymous.Anonymous).Anonymous.fltVal = quality;
            let _ = bag.Write(1, &opt, &v);
        }
        frame.Initialize(props.as_ref()).map_err(m)?;
        frame.SetSize(w, h).map_err(m)?;
        let mut want = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut want).map_err(m)?;
        // формат не умеет BGRA (JPG — 24 бита, GIF — 256 цветов): переводим
        let src: IWICBitmapSource = if want == GUID_WICPixelFormat32bppBGRA {
            bmp.cast().map_err(m)?
        } else {
            let conv = f.CreateFormatConverter().map_err(m)?;
            if want == GUID_WICPixelFormat8bppIndexed {
                let pal = f.CreatePalette().map_err(m)?;
                pal.InitializeFromBitmap(&bmp, 256, true).map_err(m)?;
                conv.Initialize(&bmp, &want, WICBitmapDitherTypeErrorDiffusion, &pal, 0.0, WICBitmapPaletteTypeCustom).map_err(m)?;
                frame.SetPalette(&pal).map_err(m)?;
            } else {
                conv.Initialize(&bmp, &want, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(m)?;
            }
            conv.cast().map_err(m)?
        };
        frame.WriteSource(&src, std::ptr::null()).map_err(m)?;
        frame.Commit().map_err(m)?;
        enc.Commit().map_err(m)?;
    }
    Ok(())
}

/// Пиксели BGRA → JPG в памяти (для скриншота в Telegram).
pub fn jpg_bytes(px: &[u8], w: u32, h: u32, quality: f32) -> Result<Vec<u8>, String> {
    encode(px, w, h, Fmt::Jpg, quality)
}

/// Пиксели BGRA → PNG в памяти.
pub fn png_bytes(px: &[u8], w: u32, h: u32) -> Result<Vec<u8>, String> {
    encode(px, w, h, Fmt::Png, 1.0)
}

fn encode(px: &[u8], w: u32, h: u32, fmt: Fmt, quality: f32) -> Result<Vec<u8>, String> {
    let f = factory().map_err(|e| why(&e))?;
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("nortex-cat-{}-{n}.{}", std::process::id(), fmt.ext()));
    let r = save(&f, px, w, h, fmt, quality, &tmp).and_then(|_| std::fs::read(&tmp).map_err(|e| crate::drop::io_why(&e)));
    let _ = std::fs::remove_file(&tmp);
    r
}

/// Фото → `fmt` рядом с исходным. `max` — уменьшить по длинной стороне.
fn convert(path: &Path, fmt: Fmt, max: Option<u32>, quality: f32) -> Result<PathBuf, String> {
    let f = factory().map_err(|e| why(&e))?;
    let max = if fmt == Fmt::Ico { Some(max.unwrap_or(256).min(256)) } else { max };
    let (px, w, h) = load(&f, path, max)?;
    let dir = out_dir(path);
    let dir = dir.as_path();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "фото".into());
    let stem = if max.is_some() && fmt != Fmt::Ico { format!("{stem} (сжато)") } else { stem };
    let out = free_name(dir, &stem, fmt.ext());
    if fmt == Fmt::Ico {
        // ICO-кодировщика в Windows нет: значок — это PNG в обёртке ICO
        let tmp = out.with_extension("ico.png");
        save(&f, &px, w, h, Fmt::Png, quality, &tmp)?;
        let png = std::fs::read(&tmp).map_err(|e| io_why(&e));
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(&out, ico_wrap(&png?, w, h)).map_err(|e| io_why(&e))?;
    } else if let Err(e) = save(&f, &px, w, h, fmt, quality, &out) {
        let _ = std::fs::remove_file(&out);
        return Err(e);
    }
    Ok(out)
}

/// PNG в контейнер ICO (один значок).
fn ico_wrap(png: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut b = Vec::with_capacity(png.len() + 22);
    le(&mut b, 0, 2);
    le(&mut b, 1, 2);
    le(&mut b, 1, 2);
    b.push(if w >= 256 { 0 } else { w as u8 });
    b.push(if h >= 256 { 0 } else { h as u8 });
    b.push(0);
    b.push(0);
    le(&mut b, 1, 2);
    le(&mut b, 32, 2);
    le(&mut b, png.len() as u64, 4);
    le(&mut b, 22, 4);
    b.extend_from_slice(png);
    b
}

/// Текст с фото — встроенным OCR.
fn read_text(path: &Path) -> Result<String, String> {
    let f = factory().map_err(|e| why(&e))?;
    let (px, w, h) = load(&f, path, Some(4000))?;
    let rgb: Vec<u32> = px.chunks_exact(4).map(|p| (p[2] as u32) << 16 | (p[1] as u32) << 8 | p[0] as u32).collect();
    crate::ocr::read(&rgb, w as i32, h as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("claudecat-drop-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn photo_formats_round_trip() {
        let d = tmp("fmt");
        let f = factory().unwrap();
        // 300×200, половина прозрачная
        let (w, h) = (300u32, 200u32);
        let px: Vec<u8> = (0..w * h).flat_map(|i| if i % w < w / 2 { [0u8, 0, 255, 255] } else { [0, 0, 0, 0] }).collect();
        let src = d.join("кот.png");
        save(&f, &px, w, h, Fmt::Png, 0.9, &src).unwrap();
        for fmt in Fmt::ALL {
            let out = convert(&src, fmt, None, 0.9).unwrap_or_else(|e| panic!("{fmt:?}: {e}"));
            assert_eq!(ext(&out), fmt.ext());
            assert!(size_of(&out) > 0);
            if fmt != Fmt::Ico {
                let (back, bw, bh) = load(&f, &out, None).unwrap();
                assert_eq!((bw, bh), (w, h), "{fmt:?}");
                if fmt == Fmt::Jpg {
                    // прозрачное стало белым, а не чёрным
                    let p = ((h / 2 * w + w - 5) * 4) as usize;
                    assert!(back[p] > 230 && back[p + 1] > 230, "{:?}", &back[p..p + 4]);
                }
            }
        }
        assert!(d.join("кот (2).png").exists(), "PNG в PNG — рядом, под новым именем");
        let small = convert(&src, Fmt::Jpg, Some(100), 0.8).unwrap();
        assert_eq!(load(&f, &small, None).unwrap().1, 100);
        assert!(name_of(&small).contains("сжато"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn zip_is_readable() {
        let d = tmp("zip");
        let dir = d.join("Проект");
        std::fs::create_dir_all(dir.join("вложено")).unwrap();
        std::fs::write(dir.join("a.txt"), "мяу ".repeat(1000)).unwrap();
        std::fs::write(dir.join(r"вложено\b.jpg"), vec![9u8; 5000]).unwrap();
        let z = d.join("p.zip");
        zip_dir(&dir, &z, &|_| {}).unwrap();
        // проверяем встроенным в Windows tar (bsdtar умеет zip)
        let o = std::process::Command::new("tar").arg("-tf").arg(&z).output().unwrap();
        let list = String::from_utf8_lossy(&o.stdout).to_string();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert!(list.contains("a.txt") && list.contains("b.jpg"), "{list}");
        let x = d.join("x");
        std::fs::create_dir_all(&x).unwrap();
        let o = std::process::Command::new("tar").arg("-xf").arg(&z).arg("-C").arg(&x).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let found: Vec<_> = walk(&x);
        let a = found.iter().find(|p| p.ends_with("a.txt")).expect("a.txt распакован");
        assert_eq!(std::fs::read_to_string(a).unwrap(), "мяу ".repeat(1000));
        let _ = std::fs::remove_dir_all(&d);
    }

    fn walk(d: &Path) -> Vec<PathBuf> {
        let mut v = Vec::new();
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() {
                v.extend(walk(&e.path()));
            } else {
                v.push(e.path());
            }
        }
        v
    }

    #[test]
    fn menu_by_type() {
        let d = tmp("menu");
        let p = d.join("a.png");
        std::fs::write(&p, b"x").unwrap();
        let t = d.join("a.txt");
        std::fs::write(&t, b"x").unwrap();
        let acts: Vec<Act> = actions(&[p.clone()], false).into_iter().map(|a| a.0).collect();
        assert!(!acts.contains(&Act::Convert(Fmt::Png)) && acts.contains(&Act::Convert(Fmt::Jpg)) && acts.contains(&Act::ReadText));
        assert!(!acts.contains(&Act::Telegram), "без Telegram кнопки нет");
        assert!(actions(&[t.clone()], false).is_empty(), "текстовый файл без Telegram — делать нечего");
        assert_eq!(actions(&[t], true).into_iter().map(|a| a.0).collect::<Vec<_>>(), [Act::Telegram]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn progress_every_ten_percent() {
        use std::sync::atomic::Ordering::Relaxed;
        BUSY.store(true, Relaxed);
        PROG.store(255, Relaxed);
        PROG_SHOWN.store(255, Relaxed);
        let mut seen = Vec::new();
        for p in [3, 8, 12, 15, 19, 23, 47, 48, 99, 100] {
            set_progress(p);
            if let Some(v) = take_progress() {
                seen.push(v);
            }
        }
        BUSY.store(false, Relaxed);
        assert_eq!(seen, [12, 23, 47, 99]);
    }

    #[test]
    fn natural_order() {
        assert_eq!(natural("скан 2.png", "скан 10.png"), std::cmp::Ordering::Less);
    }

    #[test]
    fn safe_download_names() {
        let d = tmp("dl");
        assert_eq!(free_name(&d, "a", "txt"), d.join("a.txt"));
        std::fs::write(d.join("a.txt"), b"1").unwrap();
        assert_eq!(free_name(&d, "a", "txt"), d.join("a (2).txt"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
