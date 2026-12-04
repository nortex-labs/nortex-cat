//! «Что занимает место» — дополнение к Лотку: самые большие папки на всех
//! дисках (можно заходить внутрь), большие файлы и одинаковые большие файлы.
//!
//! Обход без админа: куда Windows не пускает, пропускаем. По ссылкам,
//! junction и облачным заглушкам (OneDrive) не ходим — иначе посчитали бы
//! дважды или скачали бы файлы из облака.
//!
//! Удаление — только кнопкой и только в Корзину (если файл в Корзину не
//! влезет, Windows сама спросит). Кнопка есть только у файлов в твоих
//! папках: программы, игры, системное котик лишь показывает.
//!
//! Проверка: `CLAUDECAT_SPACE_ROOT=<папка>` — обходится только она.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// Папки меньше этого в дерево не попадают.
const MIN_DIR: u64 = 50 << 20;
/// Большие файлы — от этого.
const BIG_FILE: u64 = 200 << 20;
/// Одинаковые ищем среди файлов от этого размера.
const DUP_MIN: u64 = 20 << 20;
/// Сколько всего читать для сравнения одинаковых.
const DUP_READ_LIMIT: u64 = 30 << 30;

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const FILE_ATTRIBUTE_OFFLINE: u32 = 0x1000;
const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x40000;
const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x400000;

#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub path: String,
    pub size: u64,
    /// Дети, отсортированные по размеру (только от `MIN_DIR`).
    pub kids: Vec<usize>,
    pub parent: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct File {
    pub path: String,
    pub name: String,
    pub size: u64,
    /// Можно ли котику убрать его в Корзину (твои файлы, не программы и не системное).
    pub mine: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Узел 0 — «Этот компьютер», его дети — диски.
    pub nodes: Vec<Node>,
    pub big: Vec<File>,
    /// Группы одинаковых файлов (в группе 2+).
    pub dups: Vec<Vec<File>>,
    /// Сколько папок не пустила Windows.
    pub denied: u64,
    pub files: u64,
    pub secs: u64,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub scanning: bool,
    /// Что сейчас: «Смотрю C:…», «Сравниваю одинаковые…».
    pub stage: String,
    pub seen: u64,
    pub report: Option<Report>,
    /// Что убрано в Корзину в этот раз: (путь, удалось ли, текст).
    pub notes: Vec<(String, bool, String)>,
}

static STATE: Mutex<View> = Mutex::new(View { scanning: false, stage: String::new(), seen: 0, report: None, notes: Vec::new() });
static SEEN: AtomicU64 = AtomicU64::new(0);

fn lock() -> std::sync::MutexGuard<'static, View> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn view() -> View {
    let mut v = lock().clone();
    v.seen = SEEN.load(Ordering::Relaxed);
    v
}

/// Забыть результат (страницу закрыли надолго) — дерево не держим в памяти зря.
pub fn forget() {
    let mut s = lock();
    if !s.scanning {
        s.report = None;
        s.notes.clear();
    }
}

fn stage(t: &str) {
    lock().stage = t.to_string();
}

/// Посмотреть, что занимает место (в фоне).
pub fn scan() {
    {
        let mut s = lock();
        if s.scanning {
            return;
        }
        s.scanning = true;
        s.notes.clear();
    }
    SEEN.store(0, Ordering::Relaxed);
    let _ = std::thread::Builder::new().stack_size(8 << 20).spawn(|| {
        let r = collect();
        crate::mood::note(&format!("место: {} файлов за {} с, папок без доступа {}", r.files, r.secs, r.denied));
        let mut s = lock();
        s.report = Some(r);
        s.scanning = false;
        s.stage.clear();
    });
}

fn roots() -> Vec<PathBuf> {
    if let Ok(t) = std::env::var("CLAUDECAT_SPACE_ROOT") {
        if !t.trim().is_empty() {
            return vec![PathBuf::from(t)];
        }
    }
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| PathBuf::from(format!("{}:\\", (b'A' + i) as char)))
        .filter(|p| {
            let w: Vec<u16> = p.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
            unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(w.as_ptr()) == 3 } // DRIVE_FIXED
        })
        .collect()
}

struct Walk {
    nodes: Vec<Node>,
    big: Vec<File>,
    /// Самые большие из твоих (среди всех больших их может не оказаться — там игры).
    big_mine: Vec<File>,
    cands: Vec<File>,
    denied: u64,
    files: u64,
    profile: String,
}

fn collect() -> Report {
    let t0 = Instant::now();
    let profile = std::env::var("USERPROFILE").unwrap_or_default().to_lowercase();
    let mut w = Walk { nodes: vec![Node { name: "Этот компьютер".into(), path: String::new(), size: 0, kids: Vec::new(), parent: None }], big: Vec::new(), big_mine: Vec::new(), cands: Vec::new(), denied: 0, files: 0, profile };
    let mut drives = Vec::new();
    for r in roots() {
        let label = r.to_string_lossy().trim_end_matches('\\').to_string();
        stage(&format!("Смотрю {label}"));
        let (size, kids) = walk(&r, &mut w);
        let i = w.nodes.len();
        w.nodes.push(Node { name: label, path: r.to_string_lossy().into_owned(), size, kids, parent: Some(0) });
        drives.push(i);
    }
    w.nodes[0].size = drives.iter().map(|&i| w.nodes[i].size).sum();
    w.nodes[0].kids = drives;
    // родители и порядок детей
    for i in 0..w.nodes.len() {
        let mut kids = std::mem::take(&mut w.nodes[i].kids);
        kids.sort_by_key(|&k| std::cmp::Reverse(w.nodes[k].size));
        for &k in &kids {
            w.nodes[k].parent = Some(i);
        }
        w.nodes[i].kids = kids;
    }
    // самые большие вообще и самые большие твои — вместе
    w.big.sort_by_key(|f| std::cmp::Reverse(f.size));
    w.big.truncate(6);
    w.big_mine.sort_by_key(|f| std::cmp::Reverse(f.size));
    w.big_mine.truncate(8);
    w.big.append(&mut w.big_mine);
    w.big.sort_by_key(|f| std::cmp::Reverse(f.size));
    stage("Сравниваю одинаковые файлы");
    let dups = duplicates(std::mem::take(&mut w.cands));
    Report { nodes: w.nodes, big: w.big, dups, denied: w.denied, files: w.files, secs: t0.elapsed().as_secs() }
}

/// Обойти папку: её размер и большие подпапки (номера узлов).
fn walk(dir: &Path, w: &mut Walk) -> (u64, Vec<usize>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        w.denied += 1;
        return (0, Vec::new());
    };
    let mut size = 0u64;
    let mut kids = Vec::new();
    for e in rd.flatten() {
        let Ok(md) = e.metadata() else { continue };
        let attr = md.file_attributes();
        // ссылки, junction, облачные заглушки — не наши байты
        if attr & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0 {
            continue;
        }
        let path = e.path();
        if md.is_dir() {
            let (s, k) = walk(&path, w);
            size += s;
            if s >= MIN_DIR {
                let i = w.nodes.len();
                w.nodes.push(Node { name: e.file_name().to_string_lossy().into_owned(), path: path.to_string_lossy().into_owned(), size: s, kids: k, parent: None });
                kids.push(i);
            }
        } else {
            let s = md.len();
            size += s;
            w.files += 1;
            if w.files % 4096 == 0 {
                SEEN.store(w.files, Ordering::Relaxed);
            }
            let system = attr & FILE_ATTRIBUTE_SYSTEM != 0 && attr & FILE_ATTRIBUTE_HIDDEN != 0;
            if s >= DUP_MIN && !system {
                let p = path.to_string_lossy().into_owned();
                let f = File { mine: is_mine(&p, &w.profile), name: e.file_name().to_string_lossy().into_owned(), path: p, size: s };
                if s >= BIG_FILE {
                    let list = if f.mine { &mut w.big_mine } else { &mut w.big };
                    list.push(f.clone());
                    if list.len() > 200 {
                        list.sort_by_key(|f| std::cmp::Reverse(f.size));
                        list.truncate(50);
                    }
                }
                // одинаковые ищем только среди твоих файлов: у игр и программ
                // одинаковые куски — это нормально, их трогать нельзя
                if f.mine {
                    w.cands.push(f);
                }
            }
        }
    }
    (size, kids)
}

/// Файл в твоих папках, а не программа, игра или системное.
pub fn is_mine(path: &str, profile: &str) -> bool {
    is_mine_in(path, profile, std::env::var("CLAUDECAT_SPACE_ROOT").ok().filter(|t| !t.is_empty()).as_deref())
}

fn is_mine_in(path: &str, profile: &str, test_root: Option<&str>) -> bool {
    let p = path.to_lowercase();
    // проверка: всё внутри тестовой папки — «твоё»
    if let Some(t) = test_root {
        return p.starts_with(&t.to_lowercase());
    }
    const NOT: &[&str] = &[
        r"\windows\", r"\program files", r"\programdata\", r"\appdata\", r"\$recycle.bin\", r"\system volume information\", r"\steamapps\", r"\steamlibrary\", r"\epic games\", r"\riot games\", r"\xboxgames\",
        r"\library\", r"\.venv\", r"\venv\", r"\site-packages\", r"\my games\", r"\.nuget\", r"\.m2\", r"\.docker\", r"\virtualbox vms\", r"\.ollama\", r"\.lmstudio\", r"\.vs\", r"\obj\", r"\build\",
        r"\.git\", r"\node_modules\", r"\.cargo\", r"\.rustup\", r"\target\", r"\.gradle\", r"\.android\", r"\anaconda", r"\miniconda", r"\.vscode\", r"\.cache\", r"\windowsapps\",
    ];
    if NOT.iter().any(|n| p.contains(n)) {
        return false;
    }
    // в профиле — да; на других дисках — да, кроме корня системного
    if !profile.is_empty() && p.starts_with(&format!("{profile}\\")) {
        return true;
    }
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_lowercase();
    !p.starts_with(&sys)
}

// ---------------------------------------------------------------- одинаковые

fn hash_part(path: &str, full: bool, size: u64) -> Option<u64> {
    use std::hash::Hasher;
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut buf = vec![0u8; 1 << 20];
    if full {
        loop {
            let n = f.read(&mut buf).ok()?;
            if n == 0 {
                break;
            }
            h.write(&buf[..n]);
        }
    } else {
        // начало, середина и конец — по мегабайту
        for at in [0, size / 2, size.saturating_sub(1 << 20)] {
            f.seek(SeekFrom::Start(at)).ok()?;
            let n = f.read(&mut buf).ok()?;
            h.write(&buf[..n]);
        }
    }
    Some(h.finish())
}

fn group_by<K: Ord + Copy>(files: Vec<File>, key: impl Fn(&File) -> Option<K>) -> Vec<Vec<File>> {
    let mut keyed: Vec<(K, File)> = files.into_iter().filter_map(|f| key(&f).map(|k| (k, f))).collect();
    keyed.sort_by_key(|(k, _)| *k);
    let mut out: Vec<Vec<File>> = Vec::new();
    let mut last: Option<K> = None;
    for (k, f) in keyed {
        if last == Some(k) {
            out.last_mut().expect("есть").push(f);
        } else {
            out.push(vec![f]);
            last = Some(k);
        }
    }
    out.into_iter().filter(|g| g.len() >= 2).collect()
}

fn duplicates(cands: Vec<File>) -> Vec<Vec<File>> {
    let mut out = Vec::new();
    let mut read = 0u64;
    for same_size in group_by(cands, |f| Some(f.size)) {
        for same_part in group_by(same_size, |f| hash_part(&f.path, false, f.size)) {
            let size = same_part[0].size;
            if read + size * same_part.len() as u64 > DUP_READ_LIMIT {
                continue;
            }
            read += size * same_part.len() as u64;
            out.extend(group_by(same_part, |f| hash_part(&f.path, true, f.size)));
        }
    }
    // сначала то, где больше лишнего места
    out.sort_by_key(|g| std::cmp::Reverse(g[0].size * (g.len() as u64 - 1)));
    out.truncate(20);
    out
}

// ---------------------------------------------------------------- в Корзину

/// Убрать файл в Корзину. Не влезает в Корзину — Windows спросит сама.
pub fn trash(path: &str, hwnd: windows_sys::Win32::Foundation::HWND) {
    let profile = std::env::var("USERPROFILE").unwrap_or_default().to_lowercase();
    if !is_mine(path, &profile) {
        note(path, false, "Это не твой файл — котик его не трогает.");
        return;
    }
    let r = recycle(path, hwnd);
    let gone = !Path::new(path).exists();
    match (r, gone) {
        (_, true) => {
            note(path, true, "В Корзине. Передумал — верни оттуда.");
            crate::mood::note(&format!("место: в Корзину {path}"));
            drop_from_report(path);
        }
        (Err(e), false) => note(path, false, &format!("Не получилось: {e}")),
        (Ok(()), false) => note(path, false, "Не убрано — ты отменил или файл занят программой."),
    }
}

fn note(path: &str, ok: bool, text: &str) {
    let mut s = lock();
    s.notes.retain(|n| n.0 != path);
    s.notes.push((path.to_string(), ok, text.to_string()));
}

fn drop_from_report(path: &str) {
    let mut s = lock();
    let Some(r) = s.report.as_mut() else { return };
    let size = r.big.iter().chain(r.dups.iter().flatten()).find(|f| f.path == path).map_or(0, |f| f.size);
    r.big.retain(|f| f.path != path);
    for g in r.dups.iter_mut() {
        g.retain(|f| f.path != path);
    }
    r.dups.retain(|g| g.len() >= 2);
    // папки, где он лежал, стали меньше
    let lp = path.to_lowercase();
    for n in r.nodes.iter_mut() {
        let np = n.path.to_lowercase();
        if n.parent.is_none() || (!np.is_empty() && lp.starts_with(np.trim_end_matches('\\')) && lp.as_bytes().get(np.trim_end_matches('\\').len()) == Some(&b'\\')) {
            n.size = n.size.saturating_sub(size);
        }
    }
}

fn recycle(path: &str, hwnd: windows_sys::Win32::Foundation::HWND) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FO_DELETE, SHFILEOPSTRUCTW};
    // двойной ноль в конце — так требует SHFileOperation
    let from: Vec<u16> = path.encode_utf16().chain([0, 0]).collect();
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.hwnd = hwnd;
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = FOF_ALLOWUNDO as u16;
    let r = unsafe { SHFileOperationW(&mut op) };
    if r == 0 {
        Ok(())
    } else {
        Err(format!("код {r:#x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mine_or_not() {
        let prof = r"c:\users\кот";
        assert!(is_mine_in(r"C:\Users\Кот\Videos\фильм.mkv", prof, None));
        assert!(is_mine_in(r"D:\Фото\отпуск.zip", prof, None));
        assert!(!is_mine_in(r"C:\Users\Кот\AppData\Local\x.bin", prof, None));
        assert!(!is_mine_in(r"D:\SteamLibrary\steamapps\common\game.pak", prof, None));
        assert!(!is_mine_in(r"C:\Windows\x.dll", prof, None));
        assert!(!is_mine_in(r"C:\pagefile.sys", prof, None));
        assert!(!is_mine_in(r"D:\Program Files\x.exe", prof, None));
    }

    /// На настоящих дисках: только числа и время, без путей (ничего не меняет).
    #[test]
    #[ignore]
    fn live_counts() {
        let r = collect();
        let dup_extra: u64 = r.dups.iter().map(|g| g[0].size * (g.len() as u64 - 1)).sum();
        println!(
            "файлов {} за {} с, нет доступа {}, узлов {}, больших {} (твоих {}), групп одинаковых {}, лишнего {} МБ",
            r.files, r.secs, r.denied, r.nodes.len(), r.big.len(), r.big.iter().filter(|f| f.mine).count(), r.dups.len(), dup_extra >> 20
        );
    }

    /// Только во временной папке: дерево, большие файлы, одинаковые, Корзина не трогается.
    #[test]
    fn finds_dirs_big_and_duplicates() {
        let base = std::env::temp_dir().join("claudecat_space_test");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Видео/старое")).unwrap();
        std::fs::create_dir_all(base.join("Мелочь")).unwrap();
        let mut a = vec![7u8; (60 << 20) as usize];
        std::fs::write(base.join("Видео/старое/a.bin"), &a).unwrap();
        std::fs::write(base.join("Видео/копия a.bin"), &a).unwrap();
        a[123] = 1; // тот же размер, другое содержимое
        std::fs::write(base.join("Видео/b.bin"), &a).unwrap();
        std::fs::write(base.join("Мелочь/c.txt"), b"hi").unwrap();
        std::env::set_var("CLAUDECAT_SPACE_ROOT", &base);
        let r = collect();
        std::env::remove_var("CLAUDECAT_SPACE_ROOT");
        let root = &r.nodes[r.nodes[0].kids[0]];
        assert_eq!(root.size, 3 * (60 << 20) + 2);
        let video = &r.nodes[root.kids[0]];
        assert_eq!(video.name, "Видео");
        assert_eq!(root.kids.len(), 1, "мелочь в дерево не попадает");
        assert_eq!(r.dups.len(), 1, "{:?}", r.dups);
        assert_eq!(r.dups[0].len(), 2);
        assert!(r.dups[0].iter().all(|f| !f.name.starts_with('b')));
        let _ = std::fs::remove_dir_all(&base);
    }
}
