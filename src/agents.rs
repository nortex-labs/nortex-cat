//! Нейросети, за которыми следит котик: Claude Code, Codex, Gemini CLI.
//!
//! У всех троих есть хуки: на каждое событие запускается
//! `claudecat.exe hook <кто>` и получает JSON в stdin. События Codex и Gemini
//! переводятся на язык Claude Code (`normalize`), дальше котик работает с ними
//! одинаково.
//!
//! Для проверки без настоящих настроек: CLAUDECAT_AGENTS_HOME — папка вместо
//! домашней (там создаются .codex и .gemini).

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Как котик называет того, кто работает, по метке события («codex», «chatgpt»…;
/// пусто — Claude Code).
pub fn display_name(code: &str) -> &'static str {
    match code {
        "codex" => "Codex",
        "gemini" | "gemini_web" => "Gemini",
        "chatgpt" => "ChatGPT",
        _ => "Claude",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Agent {
    Claude,
    Codex,
    Gemini,
}

pub const ALL: [Agent; 3] = [Agent::Claude, Agent::Codex, Agent::Gemini];

/// События Codex, на которые подписывается котик (названия как у Claude Code).
const CODEX_EVENTS: [&str; 7] = ["SessionStart", "UserPromptSubmit", "PreToolUse", "PostToolUse", "PermissionRequest", "Stop", "SessionEnd"];
/// События Gemini CLI.
const GEMINI_EVENTS: [&str; 7] = ["SessionStart", "BeforeAgent", "BeforeTool", "AfterTool", "AfterAgent", "Notification", "SessionEnd"];

impl Agent {
    pub fn code(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Gemini => "gemini",
        }
    }

    /// Как котик называет её в облачках: «Codex закончил».
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude",
            Agent::Codex => "Codex",
            Agent::Gemini => "Gemini",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Gemini => "Gemini CLI",
        }
    }

    pub fn from_code(s: &str) -> Option<Agent> {
        ALL.into_iter().find(|a| a.code() == s)
    }


    fn dir(self) -> PathBuf {
        let home = std::env::var("CLAUDECAT_AGENTS_HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
        let home = PathBuf::from(home);
        match self {
            Agent::Claude => home.join(".claude"),
            Agent::Codex => std::env::var("CODEX_HOME").ok().filter(|_| std::env::var_os("CLAUDECAT_AGENTS_HOME").is_none()).map_or_else(|| home.join(".codex"), PathBuf::from),
            Agent::Gemini => home.join(".gemini"),
        }
    }

    /// Файл, куда пишутся хуки.
    pub fn hooks_file(self) -> PathBuf {
        match self {
            Agent::Claude if std::env::var_os("CLAUDECAT_AGENTS_HOME").is_none() => crate::install::settings_path(),
            Agent::Claude => self.dir().join("settings.json"),
            Agent::Codex => self.dir().join("hooks.json"),
            Agent::Gemini => self.dir().join("settings.json"),
        }
    }

    /// Стоит ли она на этом компьютере (есть её папка настроек).
    pub fn installed(self) -> bool {
        self.dir().is_dir()
    }

    /// Хуки котика уже прописаны.
    pub fn connected(self) -> bool {
        let Ok(b) = std::fs::read(self.hooks_file()) else { return false };
        let Ok(v) = serde_json::from_slice::<Value>(&b) else { return false };
        let ours = |h: &Value| h["command"].as_str().is_some_and(|c| c.to_lowercase().contains("claudecat"));
        v["hooks"].as_object().is_some_and(|o| {
            o.values().flat_map(|g| g.as_array().cloned().unwrap_or_default()).any(|g| g["hooks"].as_array().is_some_and(|l| l.iter().any(ours)))
        })
    }

    /// Что сделать после подключения, если что-то нужно сделать самому.
    pub fn after_connect(self) -> &'static str {
        match self {
            Agent::Claude => "Новые сессии Claude Code будут видны котику.",
            Agent::Codex => "В Codex один раз набери /hooks и разреши хуки котика — без этого Codex их не запускает.",
            Agent::Gemini => "Перезапусти Gemini CLI — новые сессии будут видны котику.",
        }
    }

    /// Команда хука для этой нейросети.
    pub fn hook_command(self, exe: &Path) -> String {
        match self {
            Agent::Claude => crate::install::hook_command(exe),
            Agent::Codex => format!("\"{}\" hook codex", exe.to_string_lossy()),
            // как Gemini запускает команду на Windows, не сказано: короткий путь
            // без пробелов и кавычек работает и в cmd, и в PowerShell
            Agent::Gemini => format!("{} hook gemini", short_path(exe)),
        }
    }

    /// Прописать хуки котика (повторно — ничего не дублирует). Чужие хуки не трогаются,
    /// прежний файл сохраняется рядом с припиской `.bak-claudecat`.
    pub fn connect(self, exe: &Path) -> Result<(), String> {
        let path = self.hooks_file();
        let mut v = read_json(&path)?;
        let cmd = self.hook_command(exe);
        match self {
            Agent::Claude => crate::install::merge_hooks(&mut v, &cmd),
            Agent::Codex => merge(&mut v, &CODEX_EVENTS, json!({"type": "command", "command": cmd, "timeout": 5})),
            Agent::Gemini => merge(&mut v, &GEMINI_EVENTS, json!({"type": "command", "command": cmd, "name": "claudecat", "timeout": 5000})),
        }
        write_json(&path, &v)
    }

    /// Убрать хуки котика.
    pub fn disconnect(self) -> Result<(), String> {
        let path = self.hooks_file();
        if !path.exists() {
            return Ok(());
        }
        let mut v = read_json(&path)?;
        crate::install::remove_hooks(&mut v);
        write_json(&path, &v)
    }
}

fn merge(v: &mut Value, events: &[&str], hook: Value) {
    if !v.is_object() {
        *v = json!({});
    }
    crate::install::remove_hooks(v);
    let obj = v.as_object_mut().expect("object");
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    if !hooks.is_object() {
        *hooks = json!({});
    }
    let hooks = hooks.as_object_mut().expect("object");
    for ev in events {
        let arr = hooks.entry(*ev).or_insert_with(|| json!([]));
        if !arr.is_array() {
            *arr = json!([]);
        }
        arr.as_array_mut().expect("array").push(json!({"hooks": [hook.clone()]}));
    }
}

fn read_json(path: &Path) -> Result<Value, String> {
    match std::fs::read(path) {
        Ok(b) if b.iter().all(|c| c.is_ascii_whitespace()) => Ok(json!({})),
        Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("Не получилось прочитать {}: {e}. Файл не изменён.", path.display())),
        Err(_) => Ok(json!({})),
    }
}

fn write_json(path: &Path, v: &Value) -> Result<(), String> {
    if path.exists() {
        let name = format!("{}.bak-claudecat", path.file_name().map_or("hooks".into(), |n| n.to_string_lossy().into_owned()));
        std::fs::copy(path, path.with_file_name(name)).map_err(|e| format!("Не получилось сделать резервную копию: {e}"))?;
    } else if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
    std::fs::write(path, text + "\n").map_err(|e| format!("Не получилось записать {}: {e}", path.display()))
}

/// Путь без пробелов: папка — коротким именем (8.3), имя файла как есть,
/// чтобы котик узнавал свои хуки по «claudecat.exe».
fn short_path(p: &Path) -> String {
    let full = p.to_string_lossy().into_owned();
    if !full.contains(' ') {
        return full;
    }
    let (Some(dir), Some(file)) = (p.parent(), p.file_name()) else { return format!("\"{full}\"") };
    let w = crate::win::wide(&dir.to_string_lossy());
    let mut buf = vec![0u16; 1024];
    let n = unsafe { windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return format!("\"{full}\"");
    }
    format!("{}\\{}", String::from_utf16_lossy(&buf[..n]), file.to_string_lossy())
}

// ---------------------------------------------------------------- перевод событий

/// Событие Codex или Gemini → событие в духе Claude Code. None — котику не нужно.
pub fn normalize(agent: Agent, v: &Value) -> Option<Value> {
    let mut v = v.clone();
    match agent {
        Agent::Claude => return Some(v),
        Agent::Codex => {
            let tool = v["tool_name"].as_str().unwrap_or("").to_string();
            if tool == "apply_patch" {
                // «*** Update File: src/main.rs» — правит файл, «Add File» — пишет новый
                let patch = v["tool_input"]["command"].as_str().unwrap_or("").to_string();
                let (name, file) = patch_target(&patch);
                v["tool_name"] = json!(name);
                v["tool_input"] = json!({"file_path": file});
            }
            if v["hook_event_name"] == "Stop" {
                v["last_message"] = v["last_assistant_message"].clone();
            }
        }
        Agent::Gemini => {
            let e = match v["hook_event_name"].as_str().unwrap_or("") {
                "SessionStart" => "SessionStart",
                "SessionEnd" => "SessionEnd",
                "BeforeAgent" => "UserPromptSubmit",
                "BeforeTool" => "PreToolUse",
                "AfterTool" => "PostToolUse",
                "AfterAgent" => "Stop",
                "Notification" => "PermissionRequest",
                _ => return None,
            };
            if e == "Stop" {
                v["last_message"] = v["prompt_response"].clone();
            }
            if e == "PermissionRequest" {
                v["ask_text"] = v["message"].clone();
            }
            v["hook_event_name"] = json!(e);
            let tool = v["tool_name"].as_str().unwrap_or("").to_string();
            if !tool.is_empty() {
                let input = v["tool_input"].clone();
                let path = input["file_path"].as_str().or(input["absolute_path"].as_str()).or(input["path"].as_str()).unwrap_or("").to_string();
                let (name, inp) = match tool.as_str() {
                    "read_file" | "read_many_files" => ("Read", json!({"file_path": path})),
                    "write_file" => ("Write", json!({"file_path": path})),
                    "replace" | "edit" => ("Edit", json!({"file_path": path})),
                    "run_shell_command" => ("Bash", json!({"command": input["command"], "description": input["description"]})),
                    "glob" | "list_directory" => ("Glob", json!({"pattern": input["pattern"]})),
                    "search_file_content" | "grep" => ("Grep", json!({"pattern": input["pattern"]})),
                    "google_web_search" => ("WebSearch", json!({"query": input["query"]})),
                    "web_fetch" => ("WebFetch", json!({"url": first_url(input["prompt"].as_str().unwrap_or(""))})),
                    "write_todos" => {
                        let todos: Vec<Value> = input["todos"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|t| json!({"content": t["description"], "status": t["status"]}))
                            .collect();
                        ("TodoWrite", json!({"todos": todos}))
                    }
                    t if t.starts_with("mcp_") => {
                        v["tool_name"] = json!(format!("mcp__{}", t.trim_start_matches("mcp_")));
                        return Some(v);
                    }
                    _ => return Some(v),
                };
                v["tool_name"] = json!(name);
                v["tool_input"] = inp;
            }
        }
    }
    Some(v)
}

fn patch_target(patch: &str) -> (&'static str, String) {
    for line in patch.lines() {
        if let Some(f) = line.strip_prefix("*** Add File: ") {
            return ("Write", f.trim().to_string());
        }
        if let Some(f) = line.strip_prefix("*** Update File: ").or(line.strip_prefix("*** Delete File: ")) {
            return ("Edit", f.trim().to_string());
        }
    }
    ("Edit", String::new())
}

fn first_url(s: &str) -> String {
    s.split_whitespace().find(|w| w.starts_with("http://") || w.starts_with("https://")).unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_patch_and_stop() {
        let v = json!({"hook_event_name": "PreToolUse", "session_id": "s", "tool_name": "apply_patch",
            "tool_input": {"command": "*** Begin Patch\n*** Update File: src/main.rs\n@@\n-a\n+b\n*** End Patch"}});
        let n = normalize(Agent::Codex, &v).unwrap();
        assert_eq!((n["tool_name"].as_str(), n["tool_input"]["file_path"].as_str()), (Some("Edit"), Some("src/main.rs")));
        let s = normalize(Agent::Codex, &json!({"hook_event_name": "Stop", "session_id": "s", "last_assistant_message": "Готово"})).unwrap();
        assert_eq!(s["last_message"], "Готово");
    }

    #[test]
    fn gemini_events_and_tools() {
        let n = |e: &str, extra: Value| {
            let mut v = json!({"hook_event_name": e, "session_id": "g"});
            for (k, x) in extra.as_object().unwrap() {
                v[k] = x.clone();
            }
            normalize(Agent::Gemini, &v)
        };
        assert_eq!(n("BeforeAgent", json!({"prompt": "hi"})).unwrap()["hook_event_name"], "UserPromptSubmit");
        assert!(n("BeforeModel", json!({})).is_none());
        let t = n("BeforeTool", json!({"tool_name": "run_shell_command", "tool_input": {"command": "npm test", "description": "Тесты"}})).unwrap();
        assert_eq!((t["hook_event_name"].as_str(), t["tool_name"].as_str()), (Some("PreToolUse"), Some("Bash")));
        let r = n("BeforeTool", json!({"tool_name": "replace", "tool_input": {"file_path": "C:/p/app.ts"}})).unwrap();
        assert_eq!(crate::event::detail(r["tool_name"].as_str().unwrap(), &r["tool_input"]), "app.ts");
        let d = n("AfterAgent", json!({"prompt_response": "Сделал"})).unwrap();
        assert_eq!((d["hook_event_name"].as_str(), d["last_message"].as_str()), (Some("Stop"), Some("Сделал")));
        let p = n("Notification", json!({"notification_type": "ToolPermission", "message": "Run rm?"})).unwrap();
        assert_eq!((p["hook_event_name"].as_str(), p["ask_text"].as_str()), (Some("PermissionRequest"), Some("Run rm?")));
        let todo = n("BeforeTool", json!({"tool_name": "write_todos", "tool_input": {"todos": [{"description": "A", "status": "in_progress"}]}})).unwrap();
        assert_eq!(todo["tool_input"]["todos"][0]["content"], "A");
    }

    #[test]
    fn connect_and_disconnect_in_test_home() {
        let dir = std::env::temp_dir().join(format!("claudecat_agents_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".codex")).unwrap();
        std::env::set_var("CLAUDECAT_AGENTS_HOME", &dir);
        let exe = Path::new("C:/Users/Test User/AppData/Local/ClaudeCat/claudecat.exe");
        // чужой хук остаётся
        std::fs::write(dir.join(".codex/hooks.json"), r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"other.exe"}]}]}}"#).unwrap();
        assert!(Agent::Codex.installed() && !Agent::Codex.connected() && !Agent::Gemini.installed());
        Agent::Codex.connect(exe).unwrap();
        Agent::Codex.connect(exe).unwrap();
        assert!(Agent::Codex.connected());
        let v: Value = serde_json::from_slice(&std::fs::read(dir.join(".codex/hooks.json")).unwrap()).unwrap();
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 2);
        assert_eq!(v["hooks"]["PreToolUse"][0]["hooks"][0]["command"], "\"C:/Users/Test User/AppData/Local/ClaudeCat/claudecat.exe\" hook codex");
        Agent::Codex.disconnect().unwrap();
        assert!(!Agent::Codex.connected());
        let v: Value = serde_json::from_slice(&std::fs::read(dir.join(".codex/hooks.json")).unwrap()).unwrap();
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "other.exe");
        Agent::Gemini.connect(exe).unwrap();
        let g: Value = serde_json::from_slice(&std::fs::read(dir.join(".gemini/settings.json")).unwrap()).unwrap();
        assert_eq!(g["hooks"]["AfterAgent"][0]["hooks"][0]["timeout"], 5000);
        std::env::remove_var("CLAUDECAT_AGENTS_HOME");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
