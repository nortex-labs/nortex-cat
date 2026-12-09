#![windows_subsystem = "windows"]

use claudecat::win::wide;
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK};

fn report(result: Result<String, String>) {
    let quiet = std::env::args().any(|a| a == "--quiet");
    if quiet || std::env::var_os("CLAUDECAT_TEST").is_some() {
        match &result {
            Ok(m) => println!("{m}"),
            Err(e) => eprintln!("{e}"),
        }
        return;
    }
    let (text, icon) = match result {
        Ok(m) => (m, MB_ICONINFORMATION),
        Err(e) => (e, MB_ICONERROR),
    };
    let (t, c) = (wide(&text), wide("Nortex Cat"));
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | icon) };
}

fn main() {
    // браузер запустил котика посредником для расширения
    let args: Vec<String> = std::env::args().collect();
    if claudecat::browser::is_host_launch(&args) {
        claudecat::browser::run_host();
        return;
    }
    match std::env::args().nth(1).as_deref() {
        Some("hook") => claudecat::hook::run(std::env::args().nth(2).as_deref().and_then(claudecat::agents::Agent::from_code).unwrap_or(claudecat::agents::Agent::Claude)),
        Some("fps-helper") => {
            let mut a = std::env::args().skip(2);
            if let (Some(pid), Some(out)) = (a.next().and_then(|p| p.parse().ok()), a.next()) {
                claudecat::fps::run_helper(pid, std::path::Path::new(&out));
            }
        }
        Some("--demo") => claudecat::app::run(true),
        // перезапуск после падения: дождаться, пока прежний котик закроется
        Some("--after") => {
            if let Some(pid) = std::env::args().nth(2).and_then(|p| p.parse().ok()) {
                claudecat::crash::wait_for(pid);
            }
            claudecat::app::run(false)
        }
        Some("home") => claudecat::app::run_with(false, true),
        Some("install") => report(claudecat::install::install()),
        Some("uninstall") => report(claudecat::install::uninstall()),
        // какое окно котик считает окном этого Claude Code
        Some("where") => {
            let h = claudecat::win::host_window();
            report(if h.is_null() {
                Err("Окно не найдено".into())
            } else {
                Ok(format!("{:?} «{}»", h, claudecat::win::window_title(h)))
            })
        }
        // скачанный exe: сначала предложить установку
        _ if claudecat::install::offer() => report(claudecat::install::install()),
        _ => {
            claudecat::install::remove_old_copies();
            claudecat::app::run(false)
        }
    }
}
