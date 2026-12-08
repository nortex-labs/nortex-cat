//! Превращает JSON, который Claude Code передаёт хуку, в маленькое событие
//! для виджета: только то, что нужно для картинки и подписи.

use serde_json::{json, Value};

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

fn trunc(t: &str, n: usize) -> String {
    let t = t.trim();
    let first_line = t.lines().next().unwrap_or("");
    if first_line.chars().count() <= n {
        first_line.to_string()
    } else {
        let mut out: String = first_line.chars().take(n.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn base_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path)
}

fn host(url: &str) -> &str {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let h = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    h.strip_prefix("www.").unwrap_or(h)
}

fn first_words(cmd: &str, n: usize) -> String {
    cmd.split_whitespace().take(n).collect::<Vec<_>>().join(" ")
}

fn pretty_mcp(tool: &str) -> String {
    // mcp__<server>__<tool>
    let server = tool.trim_start_matches("mcp__").split("__").next().unwrap_or("");
    let server = server.strip_prefix("claude_ai_").unwrap_or(server);
    server.replace(['_', '-'], " ")
}

/// Короткая деталь к действию: имя файла, описание команды, сайт и т.п.
pub fn detail(tool: &str, input: &Value) -> String {
    let d = match tool {
        "Read" | "Edit" | "Write" | "MultiEdit" => base_name(s(input, "file_path")).to_string(),
        "NotebookEdit" => base_name(s(input, "notebook_path")).to_string(),
        "Bash" | "PowerShell" | "Monitor" => {
            let desc = s(input, "description");
            if desc.is_empty() {
                first_words(s(input, "command"), 3)
            } else {
                desc.to_string()
            }
        }
        "Grep" | "Glob" => s(input, "pattern").to_string(),
        "WebFetch" => host(s(input, "url")).to_string(),
        "WebSearch" => s(input, "query").to_string(),
        "Agent" | "Task" => s(input, "description").to_string(),
        "Skill" => s(input, "skill").to_string(),
        t if t.starts_with("mcp__") => pretty_mcp(t),
        _ => String::new(),
    };
    trunc(&d, 60)
}

fn task_id(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// Номер задачи из ответа TaskCreate: объект {task:{id}} или текст «Task #3 …».
fn created_task_id(resp: &Value) -> String {
    for p in [&resp["task"]["id"], &resp["id"], &resp["taskId"]] {
        let id = task_id(p);
        if !id.is_empty() {
            return id;
        }
    }
    let text = match resp {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    if let Some(pos) = text.find('#') {
        let digits: String = text[pos + 1..].chars().take_while(|c| c.is_ascii_digit()).collect();
        return digits;
    }
    String::new()
}

/// Что именно Claude спрашивает — для Telegram: команда целиком, файл,
/// вопрос с вариантами, план.
pub fn ask_text(tool: &str, input: &Value) -> String {
    let t = match tool {
        "Bash" | "PowerShell" => {
            let cmd = s(input, "command");
            let desc = s(input, "description");
            if desc.is_empty() { format!("{tool}: {cmd}") } else { format!("{tool}: {desc}\n{cmd}") }
        }
        "Edit" | "Write" | "MultiEdit" | "Read" => format!("{tool}: {}", s(input, "file_path")),
        "WebFetch" => format!("WebFetch: {}", s(input, "url")),
        "AskUserQuestion" => {
            let mut out = Vec::new();
            for q in input["questions"].as_array().into_iter().flatten() {
                out.push(s(q, "question").to_string());
                for (i, o) in q["options"].as_array().into_iter().flatten().enumerate() {
                    out.push(format!("{}. {}", i + 1, s(o, "label")));
                }
            }
            out.join("\n")
        }
        "ExitPlanMode" => s(input, "plan").to_string(),
        _ => {
            let d = detail(tool, input);
            if d.is_empty() { tool.to_string() } else { format!("{tool}: {d}") }
        }
    };
    let t = t.trim();
    if t.chars().count() > 1500 {
        t.chars().take(1500).collect::<String>() + "…"
    } else {
        t.to_string()
    }
}

/// Последний ответ Claude из журнала сессии (текст без инструментов).
/// Читаем только хвост файла: журнал бывает большим.
pub fn last_reply(transcript: &str) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(transcript) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let from = len.saturating_sub(1 << 20);
    if f.seek(SeekFrom::Start(from)).is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    let text = String::from_utf8_lossy(&buf);
    for line in text.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["type"] != "assistant" || v["isSidechain"] == true {
            continue;
        }
        let parts: Vec<&str> = v["message"]["content"]
            .as_array()
            .map(|a| a.iter().filter(|c| c["type"] == "text").filter_map(|c| c["text"].as_str()).collect())
            .unwrap_or_default();
        let t = parts.join("\n\n");
        if !t.trim().is_empty() {
            return t.trim().to_string();
        }
    }
    String::new()
}

/// Текст целиком, но не длиннее `n` символов.
fn clip(t: &str, n: usize) -> String {
    let t = t.trim();
    if t.chars().count() > n {
        t.chars().take(n).collect::<String>() + "…"
    } else {
        t.to_string()
    }
}

/// Сжимает событие хука до того, что нужно виджету.
pub fn compact(v: &Value) -> Value {
    let e = s(v, "hook_event_name");
    let tool = s(v, "tool_name");
    let input = &v["tool_input"];
    let cwd = s(v, "cwd");
    let mut out = json!({
        "e": e,
        "s": s(v, "session_id"),
        "c": if cwd.is_empty() { String::new() } else { base_name(cwd).to_string() },
        "tp": s(v, "transcript_path"),
    });
    // папка целиком — чтобы из Telegram запустить Claude в том же проекте
    if !cwd.is_empty() {
        out["cd"] = json!(cwd);
    }
    if !tool.is_empty() {
        out["t"] = json!(tool);
        out["d"] = json!(detail(tool, input));
    }
    if e == "PermissionRequest" || (e == "PreToolUse" && matches!(tool, "AskUserQuestion" | "ExitPlanMode")) {
        out["ask"] = json!(ask_text(tool, input));
    }
    // Codex и Gemini: последний ответ и вопрос приходят прямо в событии
    if let Some(m) = v["last_message"].as_str().filter(|m| !m.trim().is_empty()) {
        out["lm"] = json!(clip(m, 3000));
    }
    if let Some(a) = v["ask_text"].as_str().filter(|a| !a.trim().is_empty()) {
        out["ask"] = json!(clip(a, 1500));
    }
    if e == "Notification" {
        out["nt"] = json!(s(v, "notification_type"));
        out["m"] = json!(trunc(s(v, "message"), 80));
    }
    let post = e == "PostToolUse";
    if tool == "TodoWrite" {
        if let Some(todos) = input["todos"].as_array() {
            let plan: Vec<Value> = todos
                .iter()
                .map(|t| {
                    let st = s(t, "status");
                    let text = if st == "in_progress" && !s(t, "activeForm").is_empty() {
                        s(t, "activeForm")
                    } else {
                        s(t, "content")
                    };
                    json!([st, trunc(text, 60)])
                })
                .collect();
            out["plan"] = json!(plan);
        }
    }
    if post && tool == "TaskCreate" {
        let id = created_task_id(&v["tool_response"]);
        let text = if s(input, "activeForm").is_empty() { s(input, "subject") } else { s(input, "activeForm") };
        if !id.is_empty() {
            out["tc"] = json!([id, trunc(text, 60)]);
        }
    }
    if post && tool == "TaskUpdate" {
        let id = task_id(&input["taskId"]);
        let text = if s(input, "activeForm").is_empty() { s(input, "subject") } else { s(input, "activeForm") };
        if !id.is_empty() {
            out["tu"] = json!([id, s(input, "status"), trunc(text, 60)]);
        }
    }
    out
}

/// Событие на стороне виджета.
#[derive(Default, Debug, Clone)]
pub struct Ev {
    pub e: String,
    pub s: String,
    pub c: String,
    pub tp: String,
    pub t: String,
    pub d: String,
    pub nt: String,
    pub m: String,
    pub plan: Option<Vec<(String, String)>>,
    pub tc: Option<(String, String)>,
    pub tu: Option<(String, String, String)>,
    /// Окно терминала сессии (0 — неизвестно).
    pub w: isize,
    /// Процесс Claude Code (0 — неизвестно).
    pub cp: u32,
    /// Что Claude спрашивает (разрешение, вопрос, план).
    pub ask: String,
    /// Кто: «codex», «gemini» (пусто — Claude Code).
    pub ag: String,
    /// Последний ответ (Codex и Gemini присылают его в событии конца хода).
    pub lm: String,
    /// Папка проекта целиком.
    pub cd: String,
}

impl Ev {
    pub fn from_json(v: &Value) -> Ev {
        let st = |k: &str| s(v, k).to_string();
        let arr = |x: &Value, i: usize| x[i].as_str().unwrap_or("").to_string();
        Ev {
            e: st("e"),
            s: st("s"),
            c: st("c"),
            tp: st("tp"),
            t: st("t"),
            d: st("d"),
            nt: st("nt"),
            m: st("m"),
            plan: v["plan"]
                .as_array()
                .map(|a| a.iter().map(|p| (arr(p, 0), arr(p, 1))).collect()),
            tc: v["tc"].as_array().map(|_| (arr(&v["tc"], 0), arr(&v["tc"], 1))),
            tu: v["tu"]
                .as_array()
                .map(|_| (arr(&v["tu"], 0), arr(&v["tu"], 1), arr(&v["tu"], 2))),
            w: v["w"].as_i64().unwrap_or(0) as isize,
            cp: v["cp"].as_u64().unwrap_or(0) as u32,
            ask: st("ask"),
            ag: st("ag"),
            lm: st("lm"),
            cd: st("cd"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compacts_tool_use() {
        let v = json!({
            "hook_event_name": "PreToolUse",
            "session_id": "abc",
            "cwd": "D:\\Projects\\Game",
            "tool_name": "Edit",
            "tool_input": {"file_path": "D:\\Projects\\Game\\src\\main.rs", "old_string": "x"}
        });
        let c = compact(&v);
        assert_eq!(c["c"], "Game");
        assert_eq!(c["d"], "main.rs");
        let ev = Ev::from_json(&c);
        assert_eq!(ev.t, "Edit");
    }

    #[test]
    fn todo_plan_and_tasks() {
        let v = json!({
            "hook_event_name": "PostToolUse", "session_id": "a", "tool_name": "TodoWrite",
            "tool_input": {"todos": [
                {"content": "A", "status": "completed", "activeForm": "Doing A"},
                {"content": "B", "status": "in_progress", "activeForm": "Doing B"}
            ]}
        });
        let ev = Ev::from_json(&compact(&v));
        let plan = ev.plan.unwrap();
        assert_eq!(plan[1], ("in_progress".to_string(), "Doing B".to_string()));

        let v = json!({
            "hook_event_name": "PostToolUse", "session_id": "a", "tool_name": "TaskCreate",
            "tool_input": {"subject": "Write tests", "description": "x"},
            "tool_response": {"task": {"id": "4", "subject": "Write tests"}}
        });
        assert_eq!(Ev::from_json(&compact(&v)).tc.unwrap().0, "4");
        let v = json!({
            "hook_event_name": "PostToolUse", "session_id": "a", "tool_name": "TaskCreate",
            "tool_input": {"subject": "S"}, "tool_response": "Task #12 created successfully"
        });
        assert_eq!(Ev::from_json(&compact(&v)).tc.unwrap().0, "12");
    }

    #[test]
    fn bash_and_web_details() {
        assert_eq!(detail("Bash", &json!({"command": "cargo build --release --target x"})), "cargo build --release");
        assert_eq!(detail("WebFetch", &json!({"url": "https://www.example.com/a/b"})), "example.com");
        assert_eq!(detail("mcp__claude_ai_Claude_Docs__read", &json!({})), "Claude Docs");
    }

    #[test]
    fn asks_in_full() {
        let q = json!({"questions": [{"question": "Какую базу взять?", "options": [{"label": "SQLite"}, {"label": "Postgres"}]}]});
        assert_eq!(ask_text("AskUserQuestion", &q), "Какую базу взять?\n1. SQLite\n2. Postgres");
        assert_eq!(ask_text("Bash", &json!({"command": "npm test -- --watch=false", "description": "Тесты"})), "Bash: Тесты\nnpm test -- --watch=false");
        let ev = compact(&json!({"hook_event_name": "PermissionRequest", "session_id": "a", "tool_name": "Bash", "tool_input": {"command": "rm -rf build"}}));
        assert_eq!(ev["ask"], "Bash: rm -rf build");
    }

    #[test]
    fn reads_last_reply() {
        let dir = std::env::temp_dir().join(format!("claudecat_tr_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.jsonl");
        let lines = [
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Старое"}]}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Готово."}, {"type": "text", "text": "Проверь."}]}}),
            json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "name": "Read"}]}}),
            json!({"type": "assistant", "isSidechain": true, "message": {"content": [{"type": "text", "text": "субагент"}]}}),
        ];
        std::fs::write(&p, lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n")).unwrap();
        assert_eq!(last_reply(p.to_str().unwrap()), "Готово.\n\nПроверь.");
        assert_eq!(last_reply("нет такого файла"), "");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
