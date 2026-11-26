//! Режимы: «Работа», «Игры», «Стрим». Одна кнопка — запустить набор
//! программ, сделать основными нужные динамики и микрофон и (по желанию)
//! закрыть лишнее.
//!
//! Закрываем вежливо: окнам программы приходит WM_CLOSE — как будто
//! нажали крестик. Несохранённое программа спросит сама; процесс котик
//! не убивает никогда.

use crate::win::wide;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Программа в режиме: путь к exe или ярлыку и как её называть.
#[derive(Clone, Debug, PartialEq)]
pub struct Prog {
    pub path: String,
    pub name: String,
}

/// Звуковое устройство: id из Windows и имя (чтобы показать, даже если его отключили).
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mode {
    pub name: String,
    pub run: Vec<Prog>,
    pub close: Vec<Prog>,
    pub out: Option<Device>,
    pub mic: Option<Device>,
}

impl Mode {
    pub fn new(name: &str) -> Mode {
        Mode { name: name.into(), run: Vec::new(), close: Vec::new(), out: None, mic: None }
    }

    /// Заготовки для первого запуска.
    pub fn presets() -> Vec<Mode> {
        vec![Mode::new("Работа"), Mode::new("Игры"), Mode::new("Стрим")]
    }

    /// Что делает режим — одной строкой: «2 программы · Наушники · закроет 1».
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.run.is_empty() {
            parts.push(count(self.run.len(), "программа", "программы", "программ"));
        }
        if let Some(d) = &self.out {
            parts.push(d.name.clone());
        }
        if let Some(d) = &self.mic {
            parts.push(format!("микрофон {}", d.name));
        }
        if !self.close.is_empty() {
            parts.push(format!("закроет {}", self.close.len()));
        }
        if parts.is_empty() {
            "Пока пусто — нажми «Изменить»".into()
        } else {
            parts.join(" · ")
        }
    }

    pub fn to_value(&self) -> serde_json::Value {
        let progs = |v: &[Prog]| v.iter().map(|p| serde_json::json!({"path": p.path, "name": p.name})).collect::<Vec<_>>();
        let dev = |d: &Option<Device>| d.as_ref().map(|d| serde_json::json!({"id": d.id, "name": d.name}));
        serde_json::json!({
            "name": self.name, "run": progs(&self.run), "close": progs(&self.close),
            "out": dev(&self.out), "mic": dev(&self.mic),
        })
    }

    pub fn from_value(v: &serde_json::Value) -> Option<Mode> {
        let progs = |x: &serde_json::Value| -> Vec<Prog> {
            x.as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| Some(Prog { path: p["path"].as_str()?.to_string(), name: p["name"].as_str().unwrap_or("").to_string() }))
                .collect()
        };
        let dev = |x: &serde_json::Value| -> Option<Device> {
            Some(Device { id: x["id"].as_str()?.to_string(), name: x["name"].as_str().unwrap_or("").to_string() })
        };
        Some(Mode {
            name: v["name"].as_str()?.to_string(),
            run: progs(&v["run"]),
            close: progs(&v["close"]),
            out: dev(&v["out"]),
            mic: dev(&v["mic"]),
        })
    }
}

/// «1 программа», «3 программы», «5 программ».
pub fn count(n: usize, one: &str, few: &str, many: &str) -> String {
    let w = match (n % 10, n % 100) {
        (1, x) if x != 11 => one,
        (2..=4, x) if !(12..=14).contains(&x) => few,
        _ => many,
    };
    format!("{n} {w}")
}

fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase()
}

/// Как назвать программу: «Описание файла» из exe или имя файла.
pub fn prog_name(path: &str) -> String {
    let lower = path.to_lowercase();
    if lower.ends_with(".exe") {
        if let Some(d) = crate::audio::file_description(path).filter(|d| !d.trim().is_empty()) {
            return d.trim().to_string();
        }
    }
    let f = path.rsplit(['\\', '/']).next().unwrap_or(path);
    f.rsplit_once('.').map_or(f, |(s, _)| s).to_string()
}

/// Окна верхнего уровня, которые видны на панели задач: (окно, pid).
fn app_windows() -> Vec<(HWND, u32)> {
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> windows_sys::core::BOOL {
        let out = &mut *(lp as *mut Vec<(HWND, u32)>);
        if IsWindowVisible(h) == 0 || !GetWindow(h, GW_OWNER).is_null() {
            return 1;
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW != 0 || GetWindowTextLengthW(h) == 0 {
            return 1;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        out.push((h, pid));
        1
    }
    let mut out: Vec<(HWND, u32)> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut out as *mut _ as LPARAM) };
    out
}

/// Что сейчас открыто с окнами — для «Добавить из запущенных».
/// Без папки Windows (Проводник, Параметры) и без самого котика.
pub fn running_apps() -> Vec<Prog> {
    let me = std::process::id();
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let mut out: Vec<Prog> = Vec::new();
    let mut pids: Vec<u32> = app_windows().into_iter().map(|w| w.1).filter(|p| *p != me).collect();
    pids.sort_unstable();
    pids.dedup();
    for pid in pids {
        let Some(path) = crate::audio::process_path(pid) else { continue };
        let lower = path.to_lowercase();
        if lower.starts_with(&win) || lower.ends_with("\\claudecat.exe") || out.iter().any(|p| p.path.eq_ignore_ascii_case(&path)) {
            continue;
        }
        out.push(Prog { name: prog_name(&path), path });
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// Процессы этой программы — по имени exe, не по папке: системный notepad.exe
/// запускает Блокнот из другой папки, лаунчеры — из папки обновлений.
fn pids_of(p: &Prog) -> Vec<u32> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let want = file_name(&p.path);
    let exact = want.ends_with(".exe");
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            let name = String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase();
            if exact && name == want {
                out.push(e.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// Запустить (exe, ярлык, документ — как двойной клик в Проводнике).
fn launch(path: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let dir = std::path::Path::new(path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let (verb, file, wdir) = (wide("open"), wide(path), wide(&dir));
    let r = unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), null(), if dir.is_empty() { null() } else { wdir.as_ptr() }, SW_SHOWNORMAL) };
    r as isize > 32
}

/// Вежливо закрыть: WM_CLOSE всем окнам программы. Возвращает, у скольких было окно.
fn close(p: &Prog) -> usize {
    let pids = pids_of(p);
    if pids.is_empty() {
        return 0;
    }
    let ask = |pids: &[u32]| -> usize {
        let mut hit: Vec<u32> = Vec::new();
        for (h, pid) in app_windows() {
            if pids.contains(&pid) {
                unsafe { PostMessageW(h as _, WM_CLOSE, 0, 0) };
                if !hit.contains(&pid) {
                    hit.push(pid);
                }
            }
        }
        hit.len()
    };
    let n = ask(&pids);
    // программы с несколькими окнами в одном процессе (Блокнот) закрывают по одному:
    // через полторы секунды просим оставшиеся окна ещё раз — так же вежливо
    if n > 0 {
        std::thread::spawn(move || {
            for _ in 0..3 {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                if ask(&pids) == 0 {
                    break;
                }
            }
        });
    }
    n
}

/// Включить режим. Возвращает, что получилось, — для пузыря котика.
pub fn run(m: &Mode) -> String {
    let mut notes = Vec::new();
    // сначала закрыть лишнее, потом звук, потом запуск
    let closed: usize = m.close.iter().filter(|p| !p.path.to_lowercase().ends_with("\\explorer.exe")).map(close).filter(|n| *n > 0).count();
    if closed > 0 {
        notes.push(format!("закрыл {closed}"));
    }
    if m.out.is_some() || m.mic.is_some() {
        match crate::audio::Ears::new(16) {
            Some(mut ears) => {
                for (capture, dev) in [(false, &m.out), (true, &m.mic)] {
                    let Some(d) = dev else { continue };
                    let list = if capture { &ears.view.ins } else { &ears.view.outs };
                    match list.iter().position(|x| x.id == d.id) {
                        Some(i) if !list[i].default => {
                            ears.set_default(capture, i);
                            notes.push(d.name.clone());
                        }
                        Some(_) => {}
                        None => notes.push(format!("{} не подключено", d.name)),
                    }
                }
            }
            None => notes.push("звук не переключился".into()),
        }
    }
    let mut started = 0;
    let mut already = 0;
    let mut failed = Vec::new();
    for p in &m.run {
        if !pids_of(p).is_empty() {
            already += 1;
        } else if launch(&p.path) {
            started += 1;
        } else {
            failed.push(p.name.clone());
        }
    }
    if started > 0 {
        notes.push(format!("запустил {started}"));
    }
    if already > 0 {
        notes.push(format!("{already} уже открыто"));
    }
    if !failed.is_empty() {
        notes.push(format!("не запустилось: {}", failed.join(", ")));
    }
    if notes.is_empty() {
        "Всё уже как надо".into()
    } else {
        notes.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_and_json() {
        let mut m = Mode::new("Игры");
        assert_eq!(m.summary(), "Пока пусто — нажми «Изменить»");
        m.run.push(Prog { path: r"C:\Games\Steam\steam.exe".into(), name: "Steam".into() });
        m.run.push(Prog { path: r"C:\x\discord.lnk".into(), name: "Discord".into() });
        m.out = Some(Device { id: "{0.0.0}.{abc}".into(), name: "Наушники".into() });
        m.close.push(Prog { path: r"C:\x\chrome.exe".into(), name: "Chrome".into() });
        assert_eq!(m.summary(), "2 программы · Наушники · закроет 1");
        assert_eq!(Mode::from_value(&m.to_value()), Some(m));
        assert_eq!(count(1, "программа", "программы", "программ"), "1 программа");
        assert_eq!(count(11, "программа", "программы", "программ"), "11 программ");
        assert_eq!(count(22, "программа", "программы", "программ"), "22 программы");
        assert_eq!(file_name(r"C:\A\B\Steam.EXE"), "steam.exe");
    }

    #[test]
    fn running_apps_exclude_windows_and_cat() {
        for p in running_apps() {
            assert!(!p.path.to_lowercase().contains(r"\windows\"), "{p:?}");
            assert!(!p.name.is_empty());
        }
    }
}
