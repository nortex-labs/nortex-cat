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
//! Работа идёт в своём потоке; итог забирает котик раз в секунду (`take_done`).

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

/// Итог — один раз, для котика.
pub fn take_done() -> Option<Done> {
    DONE.lock().ok()?.take()
}

/// Сделать в своём потоке.
pub fn start(act: Act, paths: Vec<PathBuf>) {
    if BUSY.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        let d = run(act, &paths);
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
                Some(out) => Done {
                    ok: true,
                    text: format!("Сжал: {} → {}", crate::sensors::fmt_bytes(before), crate::sensors::fmt_bytes(after)),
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
    }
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
        let (file, name, temp) = if p.is_dir() {
            let name = format!("{}.zip", name_of(p));
            let z = tmp.join(&name);
            zip_dir(p, &z).map_err(|e| format!("не собрал архив: {e}"))?;
            (z, name, true)
        } else {
            (p.clone(), name_of(p), false)
        };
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
    let len = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
    let mut f = std::fs::File::open(file).map_err(|e| format!("файл занят или пропал: {e}"))?;
    if len <= crate::telegram::SEND_LIMIT - (1 << 20) {
        let mut b = Vec::with_capacity(len as usize);
        f.read_to_end(&mut b).map_err(|e| e.to_string())?;
        crate::telegram::send_file(name, &b, "")?;
        return Ok(1);
    }
    let n = len.div_ceil(PART);
    for i in 0..n {
        let mut b = vec![0u8; PART.min(len - i * PART) as usize];
        f.read_exact(&mut b).map_err(|e| e.to_string())?;
        let caption = if i == 0 { format!("{name} — {n} частей. Собрать: открой .001 в 7-Zip или WinRAR («Объединить файлы»)") } else { String::new() };
        crate::telegram::send_file(&format!("{name}.{:03}", i + 1), &b, &caption)?;
    }
    Ok(n)
}

// ---------------------------------------------------------------- zip

/// Уже сжатое не жмём ещё раз: только время тратить.
const PACKED: [&str; 18] = ["zip", "7z", "rar", "gz", "xz", "bz2", "jpg", "jpeg", "png", "gif", "webp", "heic", "mp4", "mkv", "mov", "avi", "mp3", "m4a"];

/// Папка → zip (UTF-8 имена, без zip64: до 4 ГБ). Ссылки внутри пропускаем.
pub fn zip_dir(dir: &Path, out: &Path) -> std::io::Result<()> {
    let mut files = Vec::new();
    collect(dir, dir, &mut files);
    let mut z = std::fs::File::create(out)?;
    let root = name_of(dir);
    let mut central = Vec::new();
    let mut count = 0u16;
    for (path, rel) in files {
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
        let frame = dec.GetFrame(0).map_err(|e| e.message())?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).map_err(|e| e.message())?;
        let mut src: IWICBitmapSource = frame.cast().map_err(|e| e.message())?;
        if let Some(m) = max {
            if w.max(h) > m {
                let k = m as f64 / w.max(h) as f64;
                let (nw, nh) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
                let sc = f.CreateBitmapScaler().map_err(|e| e.message())?;
                sc.Initialize(&src, nw, nh, WICBitmapInterpolationModeFant).map_err(|e| e.message())?;
                src = sc.cast().map_err(|e| e.message())?;
                (w, h) = (nw, nh);
            }
        }
        let conv = f.CreateFormatConverter().map_err(|e| e.message())?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(|e| e.message())?;
        let mut px = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut px).map_err(|e| e.message())?;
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
        let m = |e: windows::core::Error| e.message();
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
    let f = factory().map_err(|e| e.message())?;
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("nortex-cat-{}-{n}.{}", std::process::id(), fmt.ext()));
    let r = save(&f, px, w, h, fmt, quality, &tmp).and_then(|_| std::fs::read(&tmp).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&tmp);
    r
}

/// Фото → `fmt` рядом с исходным. `max` — уменьшить по длинной стороне.
fn convert(path: &Path, fmt: Fmt, max: Option<u32>, quality: f32) -> Result<PathBuf, String> {
    let f = factory().map_err(|e| e.message())?;
    let max = if fmt == Fmt::Ico { Some(max.unwrap_or(256).min(256)) } else { max };
    let (px, w, h) = load(&f, path, max)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "фото".into());
    let stem = if max.is_some() && fmt != Fmt::Ico { format!("{stem} (сжато)") } else { stem };
    let out = free_name(dir, &stem, fmt.ext());
    if fmt == Fmt::Ico {
        // ICO-кодировщика в Windows нет: значок — это PNG в обёртке ICO
        let tmp = out.with_extension("ico.png");
        save(&f, &px, w, h, Fmt::Png, quality, &tmp)?;
        let png = std::fs::read(&tmp).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&tmp);
        std::fs::write(&out, ico_wrap(&png?, w, h)).map_err(|e| e.to_string())?;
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
    let f = factory().map_err(|e| e.message())?;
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
        zip_dir(&dir, &z).unwrap();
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
    fn safe_download_names() {
        let d = tmp("dl");
        assert_eq!(free_name(&d, "a", "txt"), d.join("a.txt"));
        std::fs::write(d.join("a.txt"), b"1").unwrap();
        assert_eq!(free_name(&d, "a", "txt"), d.join("a (2).txt"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
