//! «Лоток»: мусор, который Windows и программы забыли за собой.
//!
//! Убирает только то, что точно не нужно: временные файлы, отчёты о сбоях,
//! распакованные установщики, кэш закрытых браузеров — и всё это старше суток
//! (вдруг установка идёт прямо сейчас). Кэш шейдеров не трогает. Корзина —
//! по кнопке целиком, по расписанию — только то, что лежит там 30+ дней.
//! Старое в «Загрузках» показывает; по расписанию, если разрешили, кладёт
//! его в Корзину (не удаляет).
//!
//! Безопасность: по ссылкам и junction не ходим и их не удаляем — иначе
//! «временная» ссылка на папку с документами снесла бы документы. Занятые
//! файлы пропускаем. Корневые папки (сам Temp) не удаляем никогда.
//!
//! Считает в отдельном потоке: через 2 минуты после запуска, потом раз в
//! 6 часов, сразу — когда открыли страницу и после уборки.
//!
//! Для проверки без настоящего мусора: `CLAUDECAT_LITTER_ROOT=<папка>` —
//! все места ищутся внутри неё (Temp, Local, C, Downloads), а Корзина
//! не трогается вовсе.

use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

const DAY: Duration = Duration::from_secs(24 * 3600);
/// Старое в «Загрузках» — нетронутое дольше трёх месяцев.
const OLD_DOWNLOAD: Duration = Duration::from_secs(90 * 24 * 3600);
const FILE_ATTRIBUTE_READONLY: u32 = 0x1;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Temp,
    Reports,
    Installers,
    Caches,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Temp, Kind::Reports, Kind::Installers, Kind::Caches];

    pub fn title(self) -> &'static str {
        match self {
            Kind::Temp => "Временные файлы",
            Kind::Reports => "Отчёты о сбоях",
            Kind::Installers => "Остатки установщиков",
            Kind::Caches => "Кэш браузеров",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Kind::Temp => "папки Temp, всё старше суток",
            Kind::Reports => "отчёты Windows об ошибках и дампы упавших программ",
            Kind::Installers => "распакованные драйверы NVIDIA и AMD, временные папки установщиков",
            Kind::Caches => "картинки и скрипты сайтов, только у закрытых браузеров; входы на сайты остаются",
        }
    }
}

/// Корзина: убирать по расписанию то, что лежит там дольше месяца.
const BIN_OLD: Duration = Duration::from_secs(30 * 24 * 3600);

/// Сколько мусора одного вида.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pile {
    pub bytes: u64,
    pub files: u32,
}

/// Старый файл или папка в «Загрузках».
#[derive(Clone, Debug)]
pub struct OldFile {
    pub path: String,
    pub name: String,
    pub bytes: u64,
    pub days: u32,
    pub dir: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    /// По видам, в порядке `Kind::ALL`.
    pub piles: [Pile; 4],
    /// Корзина: байты и сколько вещей. None — не узнать (или тестовый режим).
    pub bin: Option<(u64, u64)>,
    /// В Корзине дольше 30 дней (уберётся по расписанию).
    pub bin_old: Pile,
    pub downloads: Vec<OldFile>,
    pub downloads_dir: String,
}

impl Report {
    pub fn pile(&self, k: Kind) -> Pile {
        self.piles[Kind::ALL.iter().position(|&x| x == k).unwrap_or(0)]
    }

    /// Сколько можно убрать кнопкой «Убрать» (без Корзины и «Загрузок»).
    pub fn junk(&self) -> u64 {
        self.piles.iter().map(|p| p.bytes).sum()
    }
}

/// Итог уборки.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cleaned {
    pub bytes: u64,
    pub files: u32,
    /// Не удалось (заняты программами или нет прав).
    pub stuck_bytes: u64,
    pub stuck: u32,
    /// Это была Корзина.
    pub bin: bool,
    /// Уборка по расписанию: `bytes` — мусор и старое из Корзины вместе.
    pub auto: bool,
    /// Из них — из Корзины (старше 30 дней).
    pub bin_old: u64,
    /// Старое из «Загрузок» переложено в Корзину: сколько и сколько весит
    /// (место это не освобождает, поэтому не в `bytes`).
    pub moved: u32,
    pub moved_bytes: u64,
}

// ---------------------------------------------------------------- где искать

struct Roots {
    temp: Vec<PathBuf>,
    reports: Vec<PathBuf>,
    installers: Vec<PathBuf>,
    caches: Vec<PathBuf>,
    downloads: Option<PathBuf>,
    /// Папки Корзины этого пользователя на всех дисках (`X:\$Recycle.Bin\<SID>`).
    bins: Vec<PathBuf>,
    /// Тестовый режим: настоящую Корзину не трогаем; «в Корзину» — сюда.
    test: Option<PathBuf>,
}

fn env_path(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn roots() -> Roots {
    if let Some(base) = env_path("CLAUDECAT_LITTER_ROOT") {
        let mut r = roots_in(&base.join("Temp"), &base.join("Local"), &base.join("LocalLow"), &base.join("C"), Some(base.join("Downloads")), true);
        r.bins = vec![base.join("Bin")];
        r.test = Some(base.join("Trashed"));
        return r;
    }
    let local = env_path("LOCALAPPDATA").unwrap_or_default();
    let temp = std::env::temp_dir();
    let low = env_path("USERPROFILE").map(|u| u.join(r"AppData\LocalLow")).unwrap_or_default();
    let sys = env_path("SystemDrive").map(|d| PathBuf::from(format!("{}\\", d.display()))).unwrap_or_else(|| PathBuf::from(r"C:\"));
    let mut r = roots_in(&temp, &local, &low, &sys, downloads_dir(), false);
    r.bins = bin_dirs();
    r
}

/// Браузеры: процесс и где их кэш (от `%LOCALAPPDATA%`). У Chromium-браузеров
/// кэш в каждом профиле (`Default`, `Profile 1`…), у Firefox — в `cache2`.
const BROWSERS: [(&str, &str); 7] = [
    ("chrome.exe", r"Google\Chrome\User Data"),
    ("msedge.exe", r"Microsoft\Edge\User Data"),
    ("brave.exe", r"BraveSoftware\Brave-Browser\User Data"),
    ("browser.exe", r"Yandex\YandexBrowser\User Data"),
    ("vivaldi.exe", r"Vivaldi\User Data"),
    ("opera.exe", r"Opera Software"),
    ("firefox.exe", r"Mozilla\Firefox\Profiles"),
];

/// Папки кэша закрытых браузеров. Открытый браузер держит кэш и сам за ним
/// следит — его пропускаем. Куки и пароли лежат не в кэше: входы не слетят.
fn caches_in(local: &Path, running: &HashSet<String>) -> Vec<PathBuf> {
    let mut out = vec![local.join(r"Microsoft\Windows\INetCache")];
    for (exe, dir) in BROWSERS {
        if running.contains(exe) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(local.join(dir)) else { continue };
        for e in rd.flatten() {
            let prof = e.path();
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let subs: &[&str] = if exe == "firefox.exe" { &["cache2"] } else { &["Cache", "Code Cache", "GPUCache"] };
            for s in subs {
                let p = prof.join(s);
                if p.is_dir() {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Имена запущенных программ (маленькими буквами).
fn running_exes() -> HashSet<String> {
    crate::win::process_names().into_iter().map(|n| n.to_lowercase()).collect()
}

fn roots_in(temp: &Path, local: &Path, low: &Path, sys: &Path, downloads: Option<PathBuf>, test: bool) -> Roots {
    let mut t = vec![temp.to_path_buf()];
    // %TEMP% обычно и есть Local\Temp, но бывает перенесён
    let lt = local.join("Temp");
    if !same(&lt, temp) {
        t.push(lt);
    }
    t.push(low.join("Temp"));
    // страховка: TEMP, направленный на профиль или корень диска, не убираем
    t.retain(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("temp") || n.eq_ignore_ascii_case("tmp")));
    let wer = local.join(r"Microsoft\Windows\WER");
    // пустая переменная окружения дала бы путь от текущей папки — такие пропускаем
    let abs = |v: Vec<PathBuf>| v.into_iter().filter(|p| p.is_absolute()).collect::<Vec<_>>();
    Roots {
        temp: abs(t),
        reports: abs(vec![wer.join("ReportArchive"), wer.join("ReportQueue"), wer.join("Temp"), local.join("CrashDumps")]),
        installers: abs(vec![sys.join("NVIDIA"), sys.join("AMD"), local.join("SquirrelTemp")]),
        caches: if local.is_absolute() { caches_in(local, &running_exes()) } else { Vec::new() },
        downloads,
        bins: Vec::new(),
        test: test.then(PathBuf::new),
    }
}

fn same(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    n(a) == n(b)
}

/// Папка «Загрузки» — где она на самом деле (её часто переносят на другой диск).
pub(crate) fn downloads_dir() -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath};
    unsafe {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_Downloads, 0, std::ptr::null_mut(), &mut p) == 0 && !p.is_null() {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            CoTaskMemFree(p as _);
            return Some(PathBuf::from(s));
        }
        if !p.is_null() {
            CoTaskMemFree(p as _);
        }
    }
    env_path("USERPROFILE").map(|u| u.join("Downloads"))
}

// ---------------------------------------------------------------- обход

/// Возраст: от последнего изменения или создания, что позже. Копия старого
/// файла, сделанная вчера, — новая.
fn age(md: &std::fs::Metadata, now: SystemTime) -> Duration {
    let t = [md.modified().ok(), md.created().ok()].into_iter().flatten().max();
    t.and_then(|t| now.duration_since(t).ok()).unwrap_or(Duration::ZERO)
}

/// Обходит мусор в папке.
/// `f(путь, размер, папка)` — для каждого файла старше `min_age` и для старой папки,
/// в которой всё убрано. По ссылкам и junction не ходит. Возвращает, пусто ли стало.
fn walk(dir: &Path, min_age: Duration, now: SystemTime, skip: &HashSet<PathBuf>, f: &mut dyn FnMut(&Path, u64, bool) -> bool) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    let mut empty = true;
    for e in rd.flatten() {
        let path = e.path();
        // symlink_metadata: про саму ссылку, а не про то, куда она ведёт
        let Ok(md) = std::fs::symlink_metadata(&path) else {
            empty = false;
            continue;
        };
        if md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || skip.contains(&path) {
            empty = false;
            continue;
        }
        if md.is_dir() {
            let gone = walk(&path, min_age, now, skip, f) && age(&md, now) >= min_age && f(&path, 0, true);
            empty &= gone;
        } else if age(&md, now) >= min_age {
            empty &= f(&path, md.len(), false);
        } else {
            empty = false;
        }
    }
    empty
}

fn place(r: &Roots, k: Kind) -> &[PathBuf] {
    match k {
        Kind::Temp => &r.temp,
        Kind::Reports => &r.reports,
        Kind::Installers => &r.installers,
        Kind::Caches => &r.caches,
    }
}

fn count(r: &Roots, skip: &HashSet<PathBuf>, now: SystemTime) -> [Pile; 4] {
    let mut out = [Pile::default(); 4];
    let mut seen: HashSet<String> = HashSet::new();
    for (i, k) in Kind::ALL.into_iter().enumerate() {
        for root in place(r, k) {
            // одна и та же папка дважды (Temp = Local\Temp) не считается дважды
            if !seen.insert(root.to_string_lossy().to_lowercase()) {
                continue;
            }
            walk(root, DAY, now, skip, &mut |_, size, dir| {
                if !dir {
                    out[i].bytes += size;
                    out[i].files += 1;
                }
                false
            });
        }
    }
    out
}

/// Убирает мусор. Что не удалилось, кладёт в `stuck` — больше не считаем.
fn clean(r: &Roots, stuck: &mut HashSet<PathBuf>, now: SystemTime) -> Cleaned {
    let mut res = Cleaned::default();
    let mut seen: HashSet<String> = HashSet::new();
    for k in Kind::ALL {
        for root in place(r, k) {
            if !seen.insert(root.to_string_lossy().to_lowercase()) {
                continue;
            }
            let skip = stuck.clone();
            walk(root, DAY, now, &skip, &mut |p, size, dir| {
                if dir {
                    // пустая папка: удаляется, только если пуста (не рекурсивно)
                    return std::fs::remove_dir(p).is_ok();
                }
                let Ok(md) = std::fs::symlink_metadata(p) else { return true };
                if md.file_attributes() & FILE_ATTRIBUTE_READONLY != 0 {
                    let mut perm = md.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    perm.set_readonly(false);
                    let _ = std::fs::set_permissions(p, perm);
                }
                if std::fs::remove_file(p).is_ok() {
                    res.bytes += size;
                    res.files += 1;
                    true
                } else {
                    res.stuck_bytes += size;
                    res.stuck += 1;
                    stuck.insert(p.to_path_buf());
                    false
                }
            });
        }
    }
    res
}

/// Старое в «Загрузках»: файлы и папки верхнего уровня, нетронутые 3+ месяца.
fn old_downloads(dir: &Path, now: SystemTime) -> Vec<OldFile> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let path = e.path();
        let Ok(md) = std::fs::symlink_metadata(&path) else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        // для файлов учитываем и последнее открытие (если Windows его записывает):
        // инструкцию, которую читают каждую неделю, не убираем
        let opened = if md.is_dir() { None } else { md.accessed().ok().and_then(|t| now.duration_since(t).ok()) };
        let a = opened.map_or(age(&md, now), |o| o.min(age(&md, now)));
        if a < OLD_DOWNLOAD {
            continue;
        }
        let (bytes, dir) = if md.is_dir() {
            let mut sum = 0;
            let mut newest = a;
            dir_size(&path, now, &mut sum, &mut newest);
            // внутри папки что-то трогали недавно — значит, папка живая
            if newest < OLD_DOWNLOAD {
                continue;
            }
            (sum, true)
        } else {
            (md.len(), false)
        };
        out.push(OldFile { path: path.to_string_lossy().into_owned(), name, bytes, days: (a.as_secs() / 86400) as u32, dir });
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.bytes));
    out
}

fn dir_size(dir: &Path, now: SystemTime, sum: &mut u64, newest: &mut Duration) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let Ok(md) = std::fs::symlink_metadata(e.path()) else { continue };
        if md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            continue;
        }
        *newest = (*newest).min(age(&md, now));
        if md.is_dir() {
            dir_size(&e.path(), now, sum, newest);
        } else {
            *sum += md.len();
        }
    }
}

/// Пора ли жаловаться «Лоток переполнен!»: сколько мусора и сколько секунд
/// прошло с прошлой жалобы. От 1 ГБ — раз в неделю, от 5 ГБ — раз в день.
pub fn nag_due(junk: u64, since: u64) -> bool {
    const GB: u64 = 1 << 30;
    (junk >= GB && since >= 7 * 86400) || (junk >= 5 * GB && since >= 86400)
}

// ---------------------------------------------------------------- Корзина

fn bin_size() -> Option<(u64, u64)> {
    use windows_sys::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, i64Size: 0, i64NumItems: 0 };
    let ok = unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) } == 0;
    ok.then_some((info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64))
}

fn empty_bin() -> bool {
    use windows_sys::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
    // подтверждение уже было на странице («Точно?»)
    let hr = unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) };
    // пустая корзина отвечает ошибкой — это тоже успех
    hr >= 0 || bin_size().is_some_and(|(_, n)| n == 0)
}

/// SID того, кто запустил котика (`S-1-5-21-…`): папка его Корзины.
fn my_sid() -> Option<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut tok = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
            return None;
        }
        let mut buf = vec![0u64; 64];
        let mut len = 0u32;
        let ok = GetTokenInformation(tok, TokenUser, buf.as_mut_ptr() as _, (buf.len() * 8) as u32, &mut len) != 0;
        CloseHandle(tok);
        if !ok {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s: windows_sys::core::PWSTR = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut s) == 0 || s.is_null() {
            return None;
        }
        let n = (0..).take_while(|&i| *s.add(i) != 0).count();
        let out = String::from_utf16_lossy(std::slice::from_raw_parts(s, n));
        LocalFree(s as _);
        Some(out)
    }
}

/// Папки Корзины этого пользователя на всех несъёмных дисках.
fn bin_dirs() -> Vec<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    let Some(sid) = my_sid() else { return Vec::new() };
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|root| {
            let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
            unsafe { GetDriveTypeW(w.as_ptr()) == DRIVE_FIXED }
        })
        .map(|root| PathBuf::from(root).join("$Recycle.Bin").join(&sid))
        .filter(|p| p.is_dir())
        .collect()
}

/// Вещь в Корзине: `$I…` — когда удалили и сколько весит, `$R…` — сама вещь.
struct Binned {
    info: PathBuf,
    data: PathBuf,
    bytes: u64,
}

/// Что лежит в Корзине дольше `min`. Время удаления — из файла `$I`
/// (FILETIME по смещению 16, размер — по смещению 8).
fn old_bin(dirs: &[PathBuf], now: SystemTime, min: Duration) -> Vec<Binned> {
    let mut out = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(rest) = name.strip_prefix("$I") else { continue };
            let Ok(b) = std::fs::read(e.path()) else { continue };
            if b.len() < 24 {
                continue;
            }
            let num = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
            let ft = num(16);
            const UNIX_FT: u64 = 116_444_736_000_000_000;
            if ft < UNIX_FT {
                continue;
            }
            let at = SystemTime::UNIX_EPOCH + Duration::from_secs((ft - UNIX_FT) / 10_000_000);
            if now.duration_since(at).unwrap_or(Duration::ZERO) < min {
                continue;
            }
            out.push(Binned { info: e.path(), data: d.join(format!("$R{rest}")), bytes: num(8) });
        }
    }
    out
}

/// Убирает старое из Корзины: сначала вещь, потом её `$I`.
/// Ссылку удаляем как ссылку, не заходя внутрь.
fn clean_old_bin(items: &[Binned]) -> (u64, u32) {
    let (mut bytes, mut n) = (0, 0);
    for it in items {
        let gone = match std::fs::symlink_metadata(&it.data) {
            Err(_) => true, // вещи уже нет — уберём и запись о ней
            Ok(md) if md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                std::fs::remove_dir(&it.data).or_else(|_| std::fs::remove_file(&it.data)).is_ok()
            }
            Ok(md) if md.is_dir() => std::fs::remove_dir_all(&it.data).is_ok(),
            Ok(_) => std::fs::remove_file(&it.data).is_ok(),
        };
        if gone && std::fs::remove_file(&it.info).is_ok() {
            bytes += it.bytes;
            n += 1;
        }
    }
    (bytes, n)
}

/// В Корзину без вопросов. Если вещь в Корзину не влезет (или диск без
/// Корзины), Windows сама спросит, удалить ли насовсем.
fn to_trash(path: &str) -> bool {
    use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW};
    let from: Vec<u16> = path.encode_utf16().chain([0, 0]).collect();
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOF_NOERRORUI | FOF_SILENT) as u16;
    unsafe { SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0 }
}

/// Есть ли у диска с этой папкой Корзина. У флешек и сетевых дисков её нет:
/// Windows спросила бы «Удалить навсегда?» посреди уборки по расписанию.
fn has_bin(dir: &Path) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let s = dir.to_string_lossy();
    if s.starts_with(r"\\") {
        return false; // сетевая папка
    }
    let root: Vec<u16> = s.chars().take(3).collect::<String>().encode_utf16().chain([0]).collect();
    // 3 — DRIVE_FIXED
    unsafe { GetDriveTypeW(root.as_ptr()) == 3 }
}

/// Уборка по расписанию: мусор, Корзина старше 30 дней, по желанию —
/// старое из «Загрузок» в Корзину.
fn auto_clean(r: &Roots, stuck: &mut HashSet<PathBuf>, now: SystemTime, downloads: bool) -> Cleaned {
    let mut res = clean(r, stuck, now);
    res.auto = true;
    let (b, n) = clean_old_bin(&old_bin(&r.bins, now, BIN_OLD));
    res.bin_old = b;
    res.bytes += b;
    res.files += n;
    if downloads && (r.test.is_some() || r.downloads.as_deref().is_some_and(has_bin)) {
        for o in r.downloads.as_deref().map(|d| old_downloads(d, now)).unwrap_or_default() {
            let ok = match &r.test {
                // тест: «Корзина» — своя папка
                Some(t) => std::fs::create_dir_all(t).is_ok() && std::fs::rename(&o.path, t.join(&o.name)).is_ok(),
                None => to_trash(&o.path),
            };
            if ok {
                res.moved += 1;
                res.moved_bytes += o.bytes;
            }
        }
    }
    res
}

// ---------------------------------------------------------------- фоновый поток

#[derive(Clone, Copy, PartialEq)]
enum Job {
    Count,
    Clean,
    Bin,
    /// По расписанию; `true` — и старое из «Загрузок» в Корзину.
    Auto(bool),
}

#[derive(Default)]
struct Shared {
    report: Mutex<Option<Report>>,
    /// Что попросили сделать (страница, кнопки).
    job: Mutex<Option<Job>>,
    busy: AtomicBool,
    /// Итог последней уборки: для страницы и (один раз) для котика.
    done: Mutex<Option<Cleaned>>,
    news: Mutex<Option<Cleaned>>,
}

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

fn shared() -> &'static Arc<Shared> {
    SHARED.get_or_init(|| {
        let s = Arc::new(Shared::default());
        let w = s.clone();
        std::thread::spawn(move || worker(w));
        s
    })
}

pub fn start() {
    shared();
}

pub fn latest() -> Option<Report> {
    shared().report.lock().ok()?.clone()
}

/// Идёт подсчёт или уборка.
pub fn busy() -> bool {
    shared().busy.load(Ordering::Relaxed)
}

/// Итог последней уборки (для страницы).
pub fn last_cleaned() -> Option<Cleaned> {
    *shared().done.lock().ok()?
}

/// Итог уборки — один раз, для котика (счётчик и реакция).
pub fn take_news() -> Option<Cleaned> {
    shared().news.lock().ok()?.take()
}

fn ask(j: Job) {
    if let Ok(mut g) = shared().job.lock() {
        // уборка важнее пересчёта
        if g.is_none() || *g == Some(Job::Count) {
            *g = Some(j);
        }
    }
}

/// Пересчитать сейчас (открыли страницу).
pub fn recount() {
    ask(Job::Count);
}

/// Кнопка «Убрать».
pub fn clean_now() {
    ask(Job::Clean);
}

/// Кнопка «Очистить корзину» (после «Точно?»).
pub fn empty_bin_now() {
    ask(Job::Bin);
}

/// Уборка по расписанию (решает котик, когда пора).
pub fn auto_now(downloads: bool) {
    ask(Job::Auto(downloads));
}

fn worker(s: Arc<Shared>) {
    let mut stuck: HashSet<PathBuf> = HashSet::new();
    let mut next = Instant::now() + Duration::from_secs(120);
    loop {
        let job = s.job.lock().ok().and_then(|mut g| g.take());
        let job = match job {
            Some(j) => j,
            None if Instant::now() >= next => Job::Count,
            None => {
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
        };
        s.busy.store(true, Ordering::Relaxed);
        let r = roots();
        let now = SystemTime::now();
        let done = match job {
            Job::Clean => Some(clean(&r, &mut stuck, now)),
            Job::Auto(dl) => Some(auto_clean(&r, &mut stuck, now, dl)),
            Job::Bin if r.test.is_none() => {
                let before = bin_size().unwrap_or((0, 0));
                let ok = empty_bin();
                let after = bin_size().unwrap_or((0, 0));
                let gone = before.0.saturating_sub(after.0);
                Some(Cleaned { bytes: gone, files: before.1.saturating_sub(after.1) as u32, stuck_bytes: if ok { 0 } else { after.0 }, stuck: 0, bin: true, ..Default::default() })
            }
            _ => None,
        };
        if let Some(d) = done {
            let what = if d.bin { "корзина" } else if d.auto { "по расписанию" } else { "мусор" };
            crate::mood::note(&format!("лоток: убрано {} в {} файлах (из Корзины {}), в Корзину {} шт., не удалось {} ({what})", d.bytes, d.files, d.bin_old, d.moved, d.stuck_bytes));
            if let Ok(mut g) = s.done.lock() {
                *g = Some(d);
            }
            if let Ok(mut g) = s.news.lock() {
                *g = Some(d);
            }
        }
        let rep = Report {
            piles: count(&r, &stuck, now),
            bin: if r.test.is_some() { None } else { bin_size() },
            bin_old: old_bin(&r.bins, now, BIN_OLD).iter().fold(Pile::default(), |p, b| Pile { bytes: p.bytes + b.bytes, files: p.files + 1 }),
            downloads: r.downloads.as_deref().map(|d| old_downloads(d, now)).unwrap_or_default(),
            downloads_dir: r.downloads.as_ref().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
        };
        if let Ok(mut g) = s.report.lock() {
            *g = Some(rep);
        }
        s.busy.store(false, Ordering::Relaxed);
        next = Instant::now() + Duration::from_secs(6 * 3600);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::{self, File, FileTimes};
    use std::os::windows::fs::FileTimesExt;

    fn aged(p: &Path, days: u64) {
        let t = SystemTime::now() - Duration::from_secs(days * 86400);
        let f = File::options().write(true).open(p).unwrap();
        f.set_times(FileTimes::new().set_modified(t).set_accessed(t).set_created(t)).unwrap();
    }

    fn aged_dir(p: &Path, days: u64) {
        use std::os::windows::fs::OpenOptionsExt;
        let t = SystemTime::now() - Duration::from_secs(days * 86400);
        // папку открыть можно только с FILE_FLAG_BACKUP_SEMANTICS
        let f = fs::OpenOptions::new().write(true).custom_flags(0x0200_0000).open(p).unwrap();
        f.set_times(FileTimes::new().set_modified(t).set_accessed(t).set_created(t)).unwrap();
    }

    fn put(p: &Path, bytes: usize, days: u64) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![7u8; bytes]).unwrap();
        aged(p, days);
    }

    #[test]
    fn cleans_only_old_and_never_follows_links() {
        let base = std::env::temp_dir().join(format!("claudecat-litter-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let temp = base.join("Temp");
        let local = base.join("Local");
        put(&temp.join("old.tmp"), 1000, 3);
        put(&temp.join("new.tmp"), 500, 0);
        put(&temp.join(r"setup\a\b.dll"), 2000, 5);
        aged_dir(&temp.join(r"setup\a"), 5);
        aged_dir(&temp.join("setup"), 5);
        put(&local.join("CrashDumps").join("app.dmp"), 4000, 2);
        put(&base.join(r"C\NVIDIA\DisplayDriver\x.exe"), 3000, 10);
        put(&base.join(r"C\NVIDIA\DisplayDriver\fresh.exe"), 3000, 0);
        // «важное» снаружи и junction на него из Temp — котик туда не ходит
        put(&base.join(r"Docs\diploma.docx"), 9000, 400);
        let link = temp.join("docs_link");
        let st = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(base.join("Docs"))
            .output()
            .unwrap();
        assert!(st.status.success(), "mklink /J не сработал");
        put(&base.join(r"Downloads\old.zip"), 7000, 200);
        put(&base.join(r"Downloads\new.zip"), 7000, 1);

        let r = roots_in(&temp, &local, &base.join("LocalLow"), &base.join("C"), Some(base.join("Downloads")), true);
        let now = SystemTime::now();
        let piles = count(&r, &HashSet::new(), now);
        assert_eq!(piles[0], Pile { bytes: 3000, files: 2 }, "Temp: старый файл и старая папка, без новых и ссылки");
        assert_eq!(piles[1], Pile { bytes: 4000, files: 1 });
        assert_eq!(piles[2], Pile { bytes: 3000, files: 1 });
        let old = old_downloads(&base.join("Downloads"), now);
        assert_eq!(old.len(), 1);
        assert_eq!((old[0].name.as_str(), old[0].bytes), ("old.zip", 7000));

        // занятый файл: открыт без права на удаление
        use std::os::windows::fs::OpenOptionsExt;
        put(&temp.join("busy.log"), 100, 4);
        let busy = fs::OpenOptions::new().read(true).share_mode(1 /* только чтение */).open(temp.join("busy.log")).unwrap();
        let mut stuck = HashSet::new();
        let res = clean(&r, &mut stuck, now);
        assert_eq!((res.bytes, res.files, res.stuck), (10000, 4, 1), "{res:?}");
        drop(busy);
        assert!(temp.join("new.tmp").exists() && base.join(r"C\NVIDIA\DisplayDriver\fresh.exe").exists());
        assert!(!temp.join("setup").exists(), "пустые старые папки убраны");
        assert!(temp.exists(), "сам Temp не трогаем");
        assert!(base.join(r"Docs\diploma.docx").exists(), "по junction не ходим");
        assert!(link.exists(), "и саму ссылку не удаляем");
        assert!(base.join(r"Downloads\old.zip").exists(), "«Загрузки» не трогаем");
        // старый, но открытый на днях — не «давно не открывал»
        put(&base.join(r"Opened\manual.pdf"), 7000, 200);
        let f = File::options().write(true).open(base.join(r"Opened\manual.pdf")).unwrap();
        f.set_times(FileTimes::new().set_accessed(SystemTime::now() - Duration::from_secs(3 * 86400))).unwrap();
        drop(f);
        assert!(old_downloads(&base.join("Opened"), now).is_empty(), "открывали 3 дня назад");
        let again = count(&r, &stuck, now);
        assert_eq!(again[0].bytes, 0, "занятый файл больше не считается");
        let _ = fs::remove_dir(&link);
        let _ = fs::remove_dir_all(&base);
    }

    /// `$I`-файл Корзины: версия 2, размер, время удаления, путь.
    fn binned(dir: &Path, id: &str, bytes: usize, days: u64, as_dir: bool) {
        let ft = (SystemTime::now() - Duration::from_secs(days * 86400)).duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs() * 10_000_000 + 116_444_736_000_000_000;
        let mut i = Vec::new();
        i.extend(2u64.to_le_bytes());
        i.extend((bytes as u64).to_le_bytes());
        i.extend(ft.to_le_bytes());
        i.extend(4u32.to_le_bytes());
        i.extend("C:\\x".encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()));
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(format!("$I{id}")), i).unwrap();
        if as_dir {
            put(&dir.join(format!("$R{id}")).join("inner.txt"), bytes, 0);
        } else {
            fs::write(dir.join(format!("$R{id}")), vec![1u8; bytes]).unwrap();
        }
    }

    #[test]
    fn auto_cleans_old_bin_and_moves_downloads() {
        let base = std::env::temp_dir().join(format!("claudecat-auto-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let bin = base.join("Bin");
        binned(&bin, "OLD.txt", 300, 40, false);
        binned(&bin, "OLDDIR", 500, 31, true);
        binned(&bin, "NEW.txt", 700, 3, false);
        put(&base.join(r"Temp\old.tmp"), 1000, 3);
        put(&base.join(r"Downloads\old.zip"), 7000, 200);
        put(&base.join(r"Downloads\new.zip"), 7000, 1);
        // кэш браузера: старое уходит, свежее остаётся
        put(&base.join(r"Local\Vivaldi\User Data\Default\Cache\Cache_Data\f_0001"), 900, 5);
        put(&base.join(r"Local\Vivaldi\User Data\Default\Cache\Cache_Data\f_0002"), 900, 0);
        put(&base.join(r"Local\Vivaldi\User Data\Default\Network\Cookies"), 50, 30);

        let mut r = roots_in(&base.join("Temp"), &base.join("Local"), &base.join("LocalLow"), &base.join("C"), Some(base.join("Downloads")), true);
        r.bins = vec![bin.clone()];
        r.test = Some(base.join("Trashed"));
        let now = SystemTime::now();
        assert_eq!(old_bin(&r.bins, now, BIN_OLD).len(), 2);
        let res = auto_clean(&r, &mut HashSet::new(), now, true);
        assert_eq!((res.bytes, res.bin_old, res.moved, res.moved_bytes), (1000 + 900 + 800, 800, 1, 7000), "{res:?}");
        assert!(bin.join("$INEW.txt").exists() && bin.join("$RNEW.txt").exists(), "свежее в Корзине осталось");
        assert!(!bin.join("$ROLDDIR").exists() && !bin.join("$IOLD.txt").exists());
        assert!(base.join(r"Trashed\old.zip").exists() && base.join(r"Downloads\new.zip").exists());
        assert!(base.join(r"Local\Vivaldi\User Data\Default\Network\Cookies").exists(), "куки не трогаем");
        assert!(base.join(r"Local\Vivaldi\User Data\Default\Cache\Cache_Data\f_0002").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn odd_temp_is_left_alone() {
        let r = roots_in(Path::new(r"C:\Users\Кот"), Path::new(""), Path::new(r"C:\Users\Кот\AppData\LocalLow"), Path::new(r"C:\"), None, true);
        let temp: Vec<_> = r.temp.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        assert_eq!(temp, [r"C:\Users\Кот\AppData\LocalLow\Temp"], "TEMP на профиль и пустой LOCALAPPDATA — мимо");
        assert!(r.reports.is_empty() && r.installers.iter().all(|p| p.is_absolute()));
    }

    #[test]
    fn nagging() {
        let gb = 1u64 << 30;
        assert!(!nag_due(gb / 2, u64::MAX), "мало мусора — молчим");
        assert!(!nag_due(2 * gb, 6 * 86400) && nag_due(2 * gb, 7 * 86400), "1+ ГБ — раз в неделю");
        assert!(!nag_due(6 * gb, 3600) && nag_due(6 * gb, 86400), "5+ ГБ — раз в день");
    }

    /// Сколько мусора на этом компьютере (ничего не удаляет):
    /// cargo test live_litter -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_litter() {
        let t = Instant::now();
        let r = roots();
        let now = SystemTime::now();
        let piles = count(&r, &HashSet::new(), now);
        for (k, p) in Kind::ALL.iter().zip(piles) {
            println!("{:24} {:>10} в {} файлах", k.title(), crate::sensors::fmt_bytes(p.bytes), p.files);
        }
        println!("корзина {:?}", bin_size().map(|(b, n)| (crate::sensors::fmt_bytes(b), n)));
        let old = old_bin(&r.bins, now, BIN_OLD);
        println!("в Корзине 30+ дней: {} шт., {} ({:?})", old.len(), crate::sensors::fmt_bytes(old.iter().map(|b| b.bytes).sum()), r.bins);
        let old = r.downloads.as_deref().map(|d| old_downloads(d, now)).unwrap_or_default();
        println!("старое в «Загрузках»: {} шт., {}", old.len(), crate::sensors::fmt_bytes(old.iter().map(|o| o.bytes).sum()));
        println!("за {:?}", t.elapsed());
    }
}
