//! «Лоток»: мусор, который Windows и программы забыли за собой.
//!
//! Убирает только то, что точно не нужно: временные файлы, отчёты о сбоях,
//! распакованные установщики — и всё это старше суток (вдруг установка идёт
//! прямо сейчас). Кэш шейдеров, кэш браузеров и «Загрузки» не трогает:
//! старое в «Загрузках» только показывает. Корзина — только по кнопке.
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
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Temp, Kind::Reports, Kind::Installers];

    pub fn title(self) -> &'static str {
        match self {
            Kind::Temp => "Временные файлы",
            Kind::Reports => "Отчёты о сбоях",
            Kind::Installers => "Остатки установщиков",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Kind::Temp => "папки Temp, всё старше суток",
            Kind::Reports => "отчёты Windows об ошибках и дампы упавших программ",
            Kind::Installers => "распакованные драйверы NVIDIA и AMD, временные папки установщиков",
        }
    }
}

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
    pub piles: [Pile; 3],
    /// Корзина: байты и сколько вещей. None — не узнать (или тестовый режим).
    pub bin: Option<(u64, u64)>,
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
}

// ---------------------------------------------------------------- где искать

struct Roots {
    temp: Vec<PathBuf>,
    reports: Vec<PathBuf>,
    installers: Vec<PathBuf>,
    downloads: Option<PathBuf>,
    /// Тестовый режим: Корзину не трогаем.
    test: bool,
}

fn env_path(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn roots() -> Roots {
    if let Some(base) = env_path("CLAUDECAT_LITTER_ROOT") {
        return roots_in(&base.join("Temp"), &base.join("Local"), &base.join("LocalLow"), &base.join("C"), Some(base.join("Downloads")), true);
    }
    let local = env_path("LOCALAPPDATA").unwrap_or_default();
    let temp = std::env::temp_dir();
    let low = env_path("USERPROFILE").map(|u| u.join(r"AppData\LocalLow")).unwrap_or_default();
    let sys = env_path("SystemDrive").map(|d| PathBuf::from(format!("{}\\", d.display()))).unwrap_or_else(|| PathBuf::from(r"C:\"));
    roots_in(&temp, &local, &low, &sys, downloads_dir(), false)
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
        downloads,
        test,
    }
}

fn same(a: &Path, b: &Path) -> bool {
    let n = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    n(a) == n(b)
}

/// Папка «Загрузки» — где она на самом деле (её часто переносят на другой диск).
fn downloads_dir() -> Option<PathBuf> {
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
    }
}

fn count(r: &Roots, skip: &HashSet<PathBuf>, now: SystemTime) -> [Pile; 3] {
    let mut out = [Pile::default(); 3];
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
        let a = age(&md, now);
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

// ---------------------------------------------------------------- фоновый поток

#[derive(Clone, Copy, PartialEq)]
enum Job {
    Count,
    Clean,
    Bin,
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
            Job::Bin if !r.test => {
                let before = bin_size().unwrap_or((0, 0));
                let ok = empty_bin();
                let after = bin_size().unwrap_or((0, 0));
                let gone = before.0.saturating_sub(after.0);
                Some(Cleaned { bytes: gone, files: before.1.saturating_sub(after.1) as u32, stuck_bytes: if ok { 0 } else { after.0 }, stuck: 0, bin: true })
            }
            _ => None,
        };
        if let Some(d) = done {
            crate::mood::note(&format!("лоток: убрано {} в {} файлах, не удалось {} ({})", d.bytes, d.files, d.stuck_bytes, if d.bin { "корзина" } else { "мусор" }));
            if let Ok(mut g) = s.done.lock() {
                *g = Some(d);
            }
            if let Ok(mut g) = s.news.lock() {
                *g = Some(d);
            }
        }
        let rep = Report {
            piles: count(&r, &stuck, now),
            bin: if r.test { None } else { bin_size() },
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
        f.set_times(FileTimes::new().set_modified(t).set_created(t)).unwrap();
    }

    fn aged_dir(p: &Path, days: u64) {
        use std::os::windows::fs::OpenOptionsExt;
        let t = SystemTime::now() - Duration::from_secs(days * 86400);
        // папку открыть можно только с FILE_FLAG_BACKUP_SEMANTICS
        let f = fs::OpenOptions::new().write(true).custom_flags(0x0200_0000).open(p).unwrap();
        f.set_times(FileTimes::new().set_modified(t).set_created(t)).unwrap();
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
        let again = count(&r, &stuck, now);
        assert_eq!(again[0].bytes, 0, "занятый файл больше не считается");
        let _ = fs::remove_dir(&link);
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
        let old = r.downloads.as_deref().map(|d| old_downloads(d, now)).unwrap_or_default();
        println!("старое в «Загрузках»: {} шт., {}", old.len(), crate::sensors::fmt_bytes(old.iter().map(|o| o.bytes).sum()));
        println!("за {:?}", t.elapsed());
    }
}
