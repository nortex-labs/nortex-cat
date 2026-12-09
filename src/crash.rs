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
        let _ = std::fs::write(note_path(), format!("{what}\n{msg} ({place})"));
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

/// Падение: на чём споткнулся (пусто — не знаем) и что сказала программа.
#[derive(Clone, Debug, Default)]
pub struct Last {
    pub what: String,
    pub why: String,
}

/// После перезапуска: было ли падение.
pub fn take_last() -> Option<Last> {
    let p = note_path();
    let text = std::fs::read_to_string(&p).ok()?;
    let _ = std::fs::remove_file(&p);
    let (what, why) = text.split_once('\n').unwrap_or((&text, ""));
    Some(Last { what: what.to_string(), why: why.to_string() })
}

/// Куда приходят отчёты: задачи в репозитории котика на GitHub.
const ISSUES: &str = "https://github.com/nortex-labs/nortex-cat/issues/new";
/// Ссылку длиннее браузеры и GitHub режут.
const URL_MAX: usize = 7500;

/// Убрать из текста имя пользователя и компьютера (они бывают в путях).
pub fn redact(s: &str) -> String {
    let mut out = s.to_string();
    let mut names: Vec<String> = ["USERPROFILE", "USERNAME", "COMPUTERNAME"].iter().filter_map(|v| std::env::var(v).ok()).filter(|v| v.len() >= 2).collect();
    // сначала длинное: путь профиля целиком, потом голое имя
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in names {
        let lower = out.to_lowercase();
        let needle = n.to_lowercase();
        let mut res = String::new();
        let mut i = 0;
        while let Some(pos) = lower[i..].find(&needle) {
            let at = i + pos;
            // to_lowercase может поменять длину — тогда не рискуем
            if !out.is_char_boundary(at) || !out.is_char_boundary(at + needle.len()) {
                break;
            }
            res.push_str(&out[i..at]);
            res.push_str(if n.contains('\\') { "%USERPROFILE%" } else { "<имя>" });
            i = at + needle.len();
        }
        res.push_str(&out[i..]);
        out = res;
    }
    out
}

fn windows_version() -> String {
    use windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE;
    let k = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let build = crate::tips::reg_str(HKEY_LOCAL_MACHINE, k, "CurrentBuild").unwrap_or_default();
    let ubr = crate::tips::reg_dword(HKEY_LOCAL_MACHINE, k, "UBR").map(|u| format!(".{u}")).unwrap_or_default();
    let disp = crate::tips::reg_str(HKEY_LOCAL_MACHINE, k, "DisplayVersion").unwrap_or_default();
    format!("Windows {disp} (сборка {build}{ubr})")
}

/// Последние строки журнала котика (без личного).
fn log_tail(lines: usize) -> Vec<String> {
    let dir = crate::config::data_dir();
    let mut all: Vec<String> = Vec::new();
    for f in ["mood.log.old", "mood.log"] {
        if let Ok(t) = std::fs::read_to_string(dir.join(f)) {
            all.extend(t.lines().map(redact));
        }
    }
    let skip = all.len().saturating_sub(lines);
    all.split_off(skip)
}

/// Текст отчёта: что случилось, версия, Windows, журнал.
pub fn report_text(last: &Last, log: &[String]) -> String {
    let mut t = String::new();
    t += "Котик упал и перезапустился.\n\n";
    t += "Что делал перед этим (допиши, если помнишь):\n\n\n";
    t += &format!("**Ошибка:** `{}`\n", redact(&last.why).replace('`', "'"));
    if !last.what.is_empty() {
        t += &format!("**Был занят:** {}\n", redact(&last.what));
    }
    t += &format!("**Версия:** {}\n**Система:** {}\n\n", env!("CARGO_PKG_VERSION"), windows_version());
    t += "Журнал (имя пользователя убрано; проверь, нет ли тут лишнего, перед отправкой):\n```\n";
    for l in log {
        t += l;
        t += "\n";
    }
    t += "```\n";
    t
}

/// Ссылка на новую задачу с готовым отчётом. Журнал укорачивается, пока ссылка не влезет.
pub fn report_url(last: &Last) -> String {
    let title = format!("Котик упал: {}", redact(&last.why).chars().take(80).collect::<String>());
    let mut log = log_tail(60);
    loop {
        let body = report_text(last, &log);
        let url = format!("{ISSUES}?title={}&body={}", crate::weather::urlencode(&title), crate::weather::urlencode(&body));
        if url.len() <= URL_MAX || log.is_empty() {
            return url;
        }
        let cut = (log.len() / 4).max(1);
        log.drain(..cut);
    }
}

/// Открыть отчёт в браузере. Человек видит текст и сам нажимает «Submit».
pub fn send_report(last: &Last) {
    crate::mood::note("падение: открыл отчёт об ошибке");
    crate::win::open_uri(&report_url(last));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_fits_and_hides_user() {
        std::env::set_var("USERNAME", "Тестовый");
        let last = Last { what: "«C:\\Users\\Тестовый\\фото.jpg»".into(), why: "boom (src/drop.rs:10)".into() };
        let log: Vec<String> = (0..500).map(|i| redact(&format!("строка {i} C:\\Users\\Тестовый\\x"))).collect();
        let text = report_text(&last, &log[..3]);
        assert!(!text.contains("Тестовый"), "{text}");
        assert!(text.contains("boom"));
        let _ = log;
        let url = report_url(&last);
        assert!(url.len() <= URL_MAX);
        assert!(url.starts_with(ISSUES));
    }
}
