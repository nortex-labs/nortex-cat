//! Котик споткнулся (паника в любом потоке). Сборка с `panic = "abort"`, так что
//! процесс всё равно закроется — но не молча: причина уходит в mood.log, котик
//! запускается заново и говорит, на чём споткнулся («Не справился с «фото.jpg»»).
//! Если падает сразу после запуска — заново не запускаем, чтобы не крутиться.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static STARTED: OnceLock<Instant> = OnceLock::new();
/// Чем котик занят прямо сейчас (для слов после падения): «фото.jpg».
static DOING: Mutex<String> = Mutex::new(String::new());

/// Меньше этого после запуска — не перезапускаем (иначе упадёт снова и снова).
const MIN_UPTIME: Duration = Duration::from_secs(60);

fn note_path() -> std::path::PathBuf {
    crate::config::data_dir().join("crash.txt")
}

/// Поставить при запуске котика (не для `hook` и других коротких команд).
pub fn install() {
    STARTED.get_or_init(Instant::now);
    std::panic::set_hook(Box::new(|info| {
        let what = DOING.try_lock().map(|g| g.clone()).unwrap_or_default();
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        crate::mood::note(&format!("споткнулся: {msg} ({place}){}", if what.is_empty() { String::new() } else { format!(", делал: {what}") }));
        let _ = std::fs::write(note_path(), &what);
        let up = STARTED.get().map_or(Duration::ZERO, |t| t.elapsed());
        if up >= MIN_UPTIME {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).args(["--after", &std::process::id().to_string()]).spawn();
            }
        }
    }));
}

/// Запомнить, чем занят (пусто — ничем особенным).
pub fn doing(what: &str) {
    if let Ok(mut g) = DOING.lock() {
        *g = what.to_string();
    }
}

/// После перезапуска: было ли падение и на чём. `Some("")` — упал, но не знаем на чём.
pub fn take_last() -> Option<String> {
    let p = note_path();
    let what = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(&p);
    Some(what)
}

/// `--after <pid>`: подождать, пока упавший котик закроется (до 15 с).
pub fn wait_for(pid: u32) {
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, 15_000);
            windows_sys::Win32::Foundation::CloseHandle(h);
        }
    }
}
