//! Режим хука: Claude Code запускает `claudecat.exe hook` на каждое событие и
//! передаёт JSON в stdin. Мы ужимаем его и отправляем окну котика через
//! WM_COPYDATA. Хук ничего не печатает и всегда быстро завершается, поэтому
//! никак не влияет на работу Claude.

use crate::event;
use crate::win::{spawn, wide};
use std::io::Read;
use std::ptr::null;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const WIDGET_CLASS: &str = "ClaudeCatWidget";
pub const COPYDATA_MAGIC: usize = 0xC1A7_CA7;

pub fn find_widget() -> HWND {
    let cls = wide(WIDGET_CLASS);
    unsafe { FindWindowW(cls.as_ptr(), null()) }
}

pub fn send(hwnd: HWND, data: &str) {
    let cds = COPYDATASTRUCT {
        dwData: COPYDATA_MAGIC,
        cbData: data.len() as u32,
        lpData: data.as_ptr() as *mut _,
    };
    let mut res: usize = 0;
    unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            0,
            &cds as *const COPYDATASTRUCT as isize,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            1000,
            &mut res,
        );
    }
}

/// Отладочный журнал хука: включается переменной CLAUDECAT_DEBUG=1.
fn log(msg: &str) {
    if std::env::var_os("CLAUDECAT_DEBUG").is_none() {
        return;
    }
    let dir = crate::config::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("hook.log")) {
        use std::io::Write;
        let _ = writeln!(f, "{msg}");
    }
}

pub fn run(agent: crate::agents::Agent) {
    use crate::agents::Agent;
    // Gemini CLI ждёт на выходе JSON (пустой объект — «ничего не делать»)
    if agent == Agent::Gemini {
        use std::io::Write;
        let mut out = std::io::stdout();
        // родитель мог уже закрыть канал — не падать
        let _ = out.write_all(b"{}\n").and_then(|_| out.flush());
    }
    // Служебные запуски Claude самим котиком (CLAUDECAT_SKIP) не показываем.
    if std::env::var_os("CLAUDECAT_SKIP").is_some() {
        return;
    }
    let mut buf = Vec::new();
    let r = std::io::stdin().read_to_end(&mut buf);
    log(&format!("read {:?} bytes={}", r.as_ref().map_err(|e| e.to_string()), buf.len()));
    let v = match serde_json::from_slice::<serde_json::Value>(&buf) {
        Ok(v) => v,
        Err(e) => {
            log(&format!("bad json: {e}: {:?}", String::from_utf8_lossy(&buf[..buf.len().min(200)])));
            return;
        }
    };
    let Some(v) = crate::agents::normalize(agent, &v) else { return };
    let mut ev = event::compact(&v);
    if agent != Agent::Claude {
        ev["ag"] = serde_json::json!(agent.code());
        // журнал у них в своём формате — котик читает только журнал Claude
        ev["tp"] = serde_json::json!("");
    }
    // Окно, где идёт эта сессия: по клику котик переключит туда. Для частых
    // событий инструментов не ищем — окно не меняется, а хук должен быть быстрым.
    if !matches!(ev["e"].as_str(), Some("PreToolUse" | "PostToolUse" | "PostToolUseFailure")) {
        let w = crate::win::host_window();
        if !w.is_null() {
            ev["w"] = serde_json::json!(w as isize as i64);
        }
        // процесс Claude: ответ из Telegram котик напечатает в его терминал
        let cp = if agent == Agent::Claude { crate::win::claude_pid() } else { 0 };
        if cp != 0 {
            ev["cp"] = serde_json::json!(cp);
        }
    }
    let mut hwnd = find_widget();
    if hwnd.is_null() {
        // Котик не запущен: будим его только когда открывается Claude Code.
        if ev["e"] != "SessionStart" {
            return;
        }
        let cmd = format!("\"{}\"", crate::win::exe_path());
        let ok = spawn(&cmd, None, DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        log(&format!("spawn {cmd} -> {ok}"));
        if !ok {
            return;
        }
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            hwnd = find_widget();
            if !hwnd.is_null() {
                break;
            }
        }
        if hwnd.is_null() {
            log("widget window did not appear");
            return;
        }
    }
    log(&format!("send {}", ev));
    send(hwnd, &ev.to_string());
}
