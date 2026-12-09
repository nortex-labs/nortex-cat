//! Установка: копирует программу в %LOCALAPPDATA%\ClaudeCat, прописывает хуки
//! в ~/.claude/settings.json (с резервной копией) и включает автозапуск.
//!
//! Для проверки без реальных настроек: CLAUDECAT_SETTINGS (путь к копии
//! settings.json), CLAUDECAT_INSTALL_DIR и CLAUDECAT_TEST=1 (не трогать
//! реестр и не запускать котика).

use crate::hook::find_widget;
use crate::win::{set_autostart_for, spawn};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

pub const EVENTS: [&str; 12] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "PermissionDenied",
    "Notification",
    "PreCompact",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

const MARK: &str = "claudecat.exe";

fn test_mode() -> bool {
    std::env::var_os("CLAUDECAT_TEST").is_some()
}

pub fn settings_path() -> PathBuf {
    if let Ok(p) = std::env::var("CLAUDECAT_SETTINGS") {
        return PathBuf::from(p);
    }
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".claude").join("settings.json")
}

pub fn install_dir() -> PathBuf {
    if let Ok(p) = std::env::var("CLAUDECAT_INSTALL_DIR") {
        return PathBuf::from(p);
    }
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("ClaudeCat")
}

pub fn hook_command(exe: &Path) -> String {
    format!("\"{}\" hook", exe.to_string_lossy().replace('\\', "/"))
}

fn is_ours(h: &Value) -> bool {
    h["command"].as_str().is_some_and(|c| c.to_lowercase().contains(MARK))
}

/// Убирает наши записи из хуков, не трогая чужие.
pub fn remove_hooks(settings: &mut Value) {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else { return };
    for groups in hooks.values_mut() {
        if let Some(arr) = groups.as_array_mut() {
            for g in arr.iter_mut() {
                if let Some(list) = g.get_mut("hooks").and_then(Value::as_array_mut) {
                    list.retain(|h| !is_ours(h));
                }
            }
            arr.retain(|g| g["hooks"].as_array().is_none_or(|l| !l.is_empty()));
        }
    }
    hooks.retain(|_, v| v.as_array().is_none_or(|a| !a.is_empty()));
    if hooks.is_empty() {
        settings.as_object_mut().map(|o| o.remove("hooks"));
    }
}

/// Добавляет наши хуки (повторный вызов ничего не дублирует).
pub fn merge_hooks(settings: &mut Value, cmd: &str) {
    if !settings.is_object() {
        *settings = Value::Object(Map::new());
    }
    remove_hooks(settings);
    let obj = settings.as_object_mut().expect("object");
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    if !hooks.is_object() {
        *hooks = json!({});
    }
    let hooks = hooks.as_object_mut().expect("object");
    for ev in EVENTS {
        let arr = hooks.entry(ev).or_insert_with(|| json!([]));
        if !arr.is_array() {
            *arr = json!([]);
        }
        arr.as_array_mut()
            .expect("array")
            .push(json!({"hooks": [{"type": "command", "command": cmd, "timeout": 5}]}));
    }
}

fn read_settings(path: &Path) -> Result<Value, String> {
    match std::fs::read(path) {
        Ok(b) if b.iter().all(|c| c.is_ascii_whitespace()) => Ok(json!({})),
        Ok(b) => serde_json::from_slice(&b)
            .map_err(|e| format!("Не получилось прочитать {}: {e}. Файл не изменён.", path.display())),
        Err(_) => Ok(json!({})),
    }
}

fn write_settings(path: &Path, v: &Value) -> Result<(), String> {
    if path.exists() {
        let backup = path.with_extension("json.bak-claudecat");
        std::fs::copy(path, &backup).map_err(|e| format!("Не получилось сделать резервную копию: {e}"))?;
    } else if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    std::fs::write(path, text + "\n").map_err(|e| format!("Не получилось записать настройки: {e}"))
}

/// Закрывает запущенного котика и ждёт, пока он выйдет.
fn close_widget() {
    let h = find_widget();
    if h.is_null() {
        return;
    }
    unsafe { PostMessageW(h, WM_CLOSE, 0, 0) };
    for _ in 0..40 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if find_widget().is_null() {
            break;
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(150));
}

/// Убирает старые копии котика, которые установка отодвинула в сторону
/// (пока их держал браузер). Занятые остаются до следующего раза.
pub fn remove_old_copies() {
    let Ok(rd) = std::fs::read_dir(install_dir()) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        // claudecat.new.exe — скачанное самообновлением, уже поставлено
        if (name.starts_with("claudecat.old-") && name.ends_with(".exe")) || name == "claudecat.new.exe" {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

pub fn install() -> Result<String, String> {
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Не получилось создать {}: {e}", dir.display()))?;
    let target = dir.join("claudecat.exe");
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    if !test_mode() {
        close_widget();
    }
    let same = std::fs::canonicalize(&me).ok() == std::fs::canonicalize(&target).ok();
    if !same {
        // окно уже закрылось, а процесс ещё может пару секунд держать файл
        let mut tries = 0;
        while let Err(e) = std::fs::copy(&me, &target) {
            tries += 1;
            // файл держит котик-посредник браузера (расширение Nortex Cat):
            // запущенный exe нельзя перезаписать, но можно переименовать
            if tries == 10 {
                let old = dir.join(format!("claudecat.old-{}.exe", std::process::id()));
                let _ = std::fs::rename(&target, old);
            }
            if tries >= 50 {
                return Err(format!("Не получилось скопировать программу: {e}"));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }

    // Claude Code нет (ни настроек, ни программы) — его настройки не создаём
    let path = settings_path();
    let claude = path.exists() || path.parent().is_some_and(|d| d.is_dir()) || crate::win::find_claude().is_some();
    if claude {
        let mut settings = read_settings(&path)?;
        merge_hooks(&mut settings, &hook_command(&target));
        write_settings(&path, &settings)?;
    }

    if !test_mode() {
        set_autostart_for(Some(&target.to_string_lossy()));
        spawn(&format!("\"{}\"", target.display()), None, DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    let about_claude = if claude {
        format!("Хуки добавлены в {} (копия: settings.json.bak-claudecat).\nНовые сессии Claude Code будут его будить.", path.display())
    } else {
        "Claude Code не найден — котик работает без него. Поставишь Claude Code — запусти установку котика ещё раз.".to_string()
    };
    Ok(format!("Котик установлен в {} и будет запускаться вместе с Windows.\n{about_claude}", target.display()))
}

/// Запущен не из папки установки (например, из «Загрузок») — предложить установить.
pub fn offer() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONQUESTION, MB_YESNO};
    if test_mode() || std::env::var_os("CLAUDECAT_DATA_DIR").is_some() {
        return false;
    }
    let target = install_dir().join("claudecat.exe");
    let me = std::env::current_exe().ok().and_then(|p| std::fs::canonicalize(p).ok());
    if me.is_some() && me == std::fs::canonicalize(&target).ok() {
        return false;
    }
    let text = format!(
        "Установить Nortex Cat?\n\nКотик скопируется в {}, будет запускаться вместе с Windows и подключится к Claude Code, если он есть. Права администратора не нужны.\n\n«Нет» — просто запустить котика отсюда.",
        install_dir().display()
    );
    let (t, c) = (crate::win::wide(&text), crate::win::wide("Nortex Cat"));
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES }
}

pub fn uninstall() -> Result<String, String> {
    let path = settings_path();
    let mut settings = read_settings(&path)?;
    remove_hooks(&mut settings);
    if path.exists() {
        write_settings(&path, &settings)?;
    }
    if !test_mode() {
        set_autostart_for(None);
        close_widget();
    }
    Ok(format!(
        "Хуки котика убраны из {}, автозапуск выключен.\nПапку {} можно удалить вручную.",
        path.display(),
        install_dir().display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_is_idempotent_and_keeps_foreign_hooks() {
        let mut v = json!({
            "model": "opus",
            "hooks": {"Stop": [{"hooks": [{"type": "command", "command": "other.exe"}]}]}
        });
        merge_hooks(&mut v, "\"C:/x/claudecat.exe\" hook");
        merge_hooks(&mut v, "\"C:/y/claudecat.exe\" hook");
        let stop = v["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "other.exe");
        assert_eq!(stop[1]["hooks"][0]["command"], "\"C:/y/claudecat.exe\" hook");
        assert_eq!(v["hooks"]["PreToolUse"].as_array().unwrap().len(), 1);
        // порядок ключей сохраняется
        assert_eq!(v.as_object().unwrap().keys().next().unwrap(), "model");

        remove_hooks(&mut v);
        assert_eq!(v["hooks"].as_object().unwrap().len(), 1);
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "other.exe");
    }

    #[test]
    fn remove_drops_empty_hooks_object() {
        let mut v = json!({"theme": "dark"});
        merge_hooks(&mut v, "\"C:/x/claudecat.exe\" hook");
        remove_hooks(&mut v);
        assert_eq!(v, json!({"theme": "dark"}));
    }
}
