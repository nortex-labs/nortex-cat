//! Состояние всех открытых сессий Claude Code и выбор того, что показать.

use crate::art::Anim;
use crate::event::Ev;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::time::{Duration, Instant, SystemTime};

/// Через сколько секунд долгий инструмент считается «ожиданием».
const WAIT_AFTER: Duration = Duration::from_secs(6);
/// Сколько котик сидит бодрым после окончания работы, потом засыпает.
const AWAKE_AFTER_DONE: Duration = Duration::from_secs(60);
const HAPPY_FOR: Duration = Duration::from_millis(3000);
const WAKE_FOR: Duration = Duration::from_millis(1700);
const MEOW_FOR: Duration = Duration::from_millis(1500);

#[derive(Clone, PartialEq, Debug)]
enum Phase {
    Idle,
    Working,
    Need(String),
}

#[derive(Clone, Debug)]
struct PlanItem {
    id: String,
    status: String,
    text: String,
}

struct Session {
    project: String,
    transcript: String,
    phase: Phase,
    tool: Option<(String, String, Instant)>,
    turn_start: Instant,
    last: Instant,
    last_sys: SystemTime,
    last_check: Instant,
    done_at: Option<Instant>,
    failed: bool,
    turn_secs: u64,
    plan: Vec<PlanItem>,
    /// Докуда журнал сессии уже прочитан.
    tok_off: Option<u64>,
    /// Начало текущего хода по журналу (время запроса, как у таймера в консоли).
    turn_ts: Option<SystemTime>,
    /// Длительность законченного хода из журнала (`turn_duration`), мс.
    turn_ms: Option<u64>,
    /// Выходные токены по сообщениям: одно сообщение пишется в журнал несколькими строками.
    tok_msgs: HashMap<String, u64>,
    /// Окно терминала, где идёт сессия.
    hwnd: isize,
    /// Процесс Claude Code.
    pid: u32,
    /// Папка проекта целиком.
    dir: String,
    /// Кто работает: Claude Code, Codex, Gemini.
    /// Кто работает: «Claude», «Codex», «ChatGPT»…
    who: &'static str,
    /// Claude Code в терминале (у него журнал, токены, окно).
    claude: bool,
    /// Номер вопроса, которого Claude ждёт сейчас (кнопки в Telegram проверяют его).
    need_no: u64,
    /// Сколько задач ему отправили (UserPromptSubmit).
    prompts: u64,
}

/// Сквозная нумерация вопросов Claude: старая кнопка не ответит на новый вопрос.
static NEED_NO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Что сейчас с Claude в этом процессе — чтобы старые кнопки в Telegram не нажали лишнего.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Live {
    /// Ждёт ответа: номер вопроса.
    pub need: Option<u64>,
    pub working: bool,
    pub prompts: u64,
}

impl Session {
    fn new(now: Instant) -> Session {
        Session {
            project: String::new(),
            dir: String::new(),
            transcript: String::new(),
            phase: Phase::Idle,
            tool: None,
            turn_start: now,
            last: now,
            last_sys: SystemTime::now(),
            last_check: now,
            done_at: None,
            failed: false,
            turn_secs: 0,
            plan: Vec::new(),
            tok_off: None,
            turn_ts: None,
            turn_ms: None,
            tok_msgs: HashMap::new(),
            hwnd: 0,
            pid: 0,
            who: "Claude",
            claude: true,
            need_no: 0,
            prompts: 0,
        }
    }

    fn tokens(&self) -> u64 {
        self.tok_msgs.values().sum()
    }

    /// Дочитывает журнал сессии. Время и токены хода берём оттуда, а не из
    /// событий: так они совпадают с консолью Claude Code и не сбрасываются,
    /// если котик что-то принял за конец работы.
    /// - запись запроса (`turnOrigin`) — начало хода: время из её `timestamp`;
    /// - ответы модели — выходные токены (одно сообщение пишется несколькими строками);
    /// - `turn_duration` — конец хода и его точная длительность.
    fn read_tokens(&mut self) {
        let Ok(mut f) = std::fs::File::open(&self.transcript) else { return };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let mut off = match self.tok_off {
            Some(o) if o <= len => o,
            // первый раз (или журнал пересоздан): читаем хвост, где точно есть начало хода
            _ => len.saturating_sub(32 << 20),
        };
        let skip_partial = self.tok_off.is_none_or(|o| o > len) && off > 0;
        if off >= len {
            self.tok_off = Some(len);
            return;
        }
        if f.seek(SeekFrom::Start(off)).is_err() {
            return;
        }
        let mut buf = Vec::new();
        if f.take(48 << 20).read_to_end(&mut buf).is_err() {
            return;
        }
        let Some(end) = buf.iter().rposition(|&b| b == b'\n') else { return };
        let mut lines = buf[..end].split(|&b| b == b'\n');
        if skip_partial {
            lines.next(); // начали с середины строки
        }
        let has = |line: &[u8], key: &[u8]| line.windows(key.len()).any(|w| w == key);
        for line in lines {
            let prompt = has(line, b"\"turnOrigin\"");
            let usage = has(line, b"\"output_tokens\"");
            let done = has(line, b"\"turn_duration\"");
            if !(prompt || usage || done) {
                continue;
            }
            let Ok(v) = serde_json::from_slice::<serde_json::Value>(line) else { continue };
            match v["type"].as_str() {
                Some("user") if v.get("turnOrigin").is_some() => {
                    self.turn_ts = v["timestamp"].as_str().and_then(parse_ts);
                    self.turn_ms = None;
                    self.tok_msgs.clear();
                }
                Some("assistant") if v["isSidechain"] != true => {
                    let m = &v["message"];
                    if let (Some(id), Some(out)) = (m["id"].as_str(), m["usage"]["output_tokens"].as_u64()) {
                        let e = self.tok_msgs.entry(id.to_string()).or_insert(0);
                        *e = (*e).max(out);
                    }
                }
                Some("system") if v["subtype"] == "turn_duration" => {
                    self.turn_ms = v["durationMs"].as_u64();
                }
                _ => {}
            }
        }
        off += end as u64 + 1;
        self.tok_off = Some(off);
    }

    /// Сколько секунд идёт (или шёл) ход — как в консоли.
    fn turn_elapsed(&self, now: Instant) -> u64 {
        if let Some(ms) = self.turn_ms {
            return ms / 1000;
        }
        if let Some(ts) = self.turn_ts {
            let end = match self.done_at {
                // закончил, а turn_duration ещё не дописан — время на момент Stop
                Some(d) => self.last_sys.checked_sub(now.saturating_duration_since(d)).unwrap_or(self.last_sys),
                None => SystemTime::now(),
            };
            if let Ok(d) = end.duration_since(ts) {
                return d.as_secs();
            }
        }
        match self.done_at {
            Some(_) => self.turn_secs,
            None => now.duration_since(self.turn_start).as_secs(),
        }
    }

    /// Подпись под статусом: «4 мин 5 с · 3.4k ток.» (токены — сколько Claude
    /// написал за этот ход, как «↓» в терминале). Имя проекта — только когда
    /// сессий несколько: иначе строка не влезает и хвост обрезается.
    fn stats(&self, secs: u64, with_project: bool) -> String {
        let mut out = String::new();
        if with_project {
            out.push_str(&self.label());
            out.push_str(" · ");
        } else if !self.claude {
            out.push_str(self.who);
            out.push_str(" · ");
        }
        out.push_str(&fmt_secs(secs));
        let n = self.tokens();
        if n > 0 {
            out.push_str(&format!(" · {} ток.", fmt_tokens(n)));
        }
        out
    }
}

/// 950 → «950», 3420 → «3.4k», 1250000 → «1.3M».
pub fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1e6)
    } else if n >= 1000 {
        format!("{:.1}k", n as f64 / 1e3)
    } else {
        n.to_string()
    }
}

impl Session {
    fn rank(&self, now: Instant) -> u8 {
        match self.phase {
            Phase::Need(_) => 3,
            Phase::Working => 2,
            Phase::Idle if now.duration_since(self.last) < AWAKE_AFTER_DONE => 1,
            Phase::Idle => 0,
        }
    }

    fn project(&self) -> &str {
        if self.project.is_empty() {
            self.who
        } else {
            &self.project
        }
    }

    /// Подпись проекта: у Codex и Gemini — с именем нейросети.
    fn label(&self) -> String {
        if self.claude {
            self.project().to_string()
        } else if self.project.is_empty() {
            self.who.to_string()
        } else {
            format!("{} · {}", self.who, self.project)
        }
    }
}

impl State {
    /// Процесс Claude Code, что последним работал в проекте (для ответа из ветки Telegram).
    /// Этому Claude написали из Telegram — ответ пришлём, сколько бы он ни работал.
    pub fn expect_reply(&mut self, pid: u32) {
        if pid != 0 {
            self.expect.insert(pid);
        }
    }

    pub fn live(&self, pid: u32) -> Option<Live> {
        let s = self.sessions.values().filter(|s| pid != 0 && s.pid == pid).max_by_key(|s| s.last)?;
        Some(Live { need: matches!(s.phase, Phase::Need(_)).then_some(s.need_no), working: s.phase == Phase::Working, prompts: s.prompts })
    }

    /// Claude, что взялся за задачу в папке `dir` не раньше `since` (новая задача из Telegram).
    pub fn pid_in_dir(&self, dir: &str, since: Instant) -> Option<u32> {
        let norm = |d: &str| d.trim_end_matches(['\\', '/']).to_lowercase();
        self.sessions
            .values()
            .filter(|s| s.claude && s.pid != 0 && norm(&s.dir) == norm(dir) && s.turn_start >= since)
            .max_by_key(|s| s.last)
            .map(|s| s.pid)
    }

    /// Остановили из Telegram (Esc): Claude Code об этом не сообщает — считаем, что он свободен.
    pub fn stopped(&mut self, pid: u32) {
        for s in self.sessions.values_mut().filter(|s| pid != 0 && s.pid == pid && s.phase != Phase::Idle) {
            s.phase = Phase::Idle;
            s.tool = None;
        }
        self.expect.remove(&pid);
    }

    pub fn pid_of(&self, project: &str) -> Option<u32> {
        self.sessions.values().filter(|s| s.claude && s.pid != 0 && s.project == project).max_by_key(|s| s.last).map(|s| s.pid)
    }
}

#[derive(Debug)]
pub enum Notice {
    Done { project: String, secs: u64, failed: bool, from: From },
    Need { project: String, text: String, from: From },
}

/// Откуда уведомление: журнал сессии и процесс Claude (для Telegram).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct From {
    pub transcript: String,
    pub pid: u32,
    /// Что Claude спрашивает (для «ждёт тебя»); у Codex и Gemini в «закончил» —
    /// их последний ответ.
    pub ask: String,
    /// Кто: «Claude», «Codex», «Gemini».
    pub who: String,
    /// Папка проекта целиком (пусто — старый хук).
    pub dir: String,
    /// Номер вопроса (у «ждёт тебя»).
    pub need: u64,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Display {
    pub anim: Anim,
    pub line1: String,
    pub line2: String,
    pub accent: bool,
    pub progress: Option<(u32, u32)>,
    /// Первая строка — заготовленная фраза (не имя файла и не текст Claude):
    /// её надо показать целиком, даже если котику придётся подвинуться.
    pub fit: bool,
}

pub struct State {
    sessions: HashMap<String, Session>,
    wake_until: Option<Instant>,
    happy_until: Option<Instant>,
    meow_until: Option<Instant>,
    pub notify_min_secs: u64,
    /// Claude, которым написали из Telegram: про конец хода сообщить, даже если он короткий.
    expect: std::collections::HashSet<u32>,
}

pub fn fmt_secs(s: u64) -> String {
    match s {
        0..=59 => format!("{s} с"),
        60..=3599 if s % 60 == 0 => format!("{} мин", s / 60),
        60..=3599 => format!("{} мин {} с", s / 60, s % 60),
        _ => format!("{} ч {} мин", s / 3600, s / 60 % 60),
    }
}

/// Анимация и подпись для инструмента.
pub fn classify(tool: &str, d: &str) -> (Anim, String) {
    let with = |prefix: &str, fallback: &str| {
        if d.is_empty() {
            fallback.to_string()
        } else {
            format!("{prefix}{d}")
        }
    };
    match tool {
        "Read" => (Anim::Read, with("Читает ", "Читает файл")),
        "Edit" | "MultiEdit" | "NotebookEdit" => (Anim::Type, with("Правит ", "Правит код")),
        "Write" => (Anim::Type, with("Пишет ", "Пишет файл")),
        "Bash" | "PowerShell" => (Anim::Run, with("Терминал: ", "Команда в терминале")),
        "Grep" => (Anim::Search, if d.is_empty() { "Ищет в коде".into() } else { format!("Ищет «{d}»") }),
        "Glob" => (Anim::Search, "Ищет файлы".into()),
        "ToolSearch" => (Anim::Search, "Подбирает инструменты".into()),
        "WebSearch" => (Anim::Search, with("Гуглит: ", "Ищет в интернете")),
        "WebFetch" => (Anim::Read, with("Читает сайт ", "Читает сайт")),
        "Agent" | "Task" => (Anim::Run, with("Помощник: ", "Работает помощник")),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" | "TaskStop" | "EnterPlanMode" => {
            (Anim::Plan, "Составляет план".into())
        }
        "Skill" => (Anim::Read, with("Навык: ", "Использует навык")),
        "LSP" => (Anim::Read, "Изучает код".into()),
        "Monitor" => (Anim::Wait, with("Следит: ", "Следит за процессом")),
        "ScheduleWakeup" => (Anim::Wait, "Ждёт таймер".into()),
        "Artifact" => (Anim::Type, "Делает страницу".into()),
        "AskUserQuestion" => (Anim::Alert, "Задал тебе вопрос".into()),
        "__compact" => (Anim::Think, "Сжимает память…".into()),
        t if t.starts_with("mcp__") => (Anim::Run, with("Инструмент: ", "Внешний инструмент")),
        t => (Anim::Run, t.to_string()),
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new()
    }
}

impl State {
    pub fn new() -> State {
        State {
            sessions: HashMap::new(),
            wake_until: None,
            happy_until: None,
            meow_until: None,
            notify_min_secs: 10,
            expect: Default::default(),
        }
    }

    fn asleep(&self, now: Instant) -> bool {
        self.sessions.values().all(|s| s.rank(now) == 0)
    }

    /// Окна сессий по важности: сначала те, что ждут тебя, потом только что
    /// закончившие, потом остальные; внутри — самые свежие первыми.
    pub fn windows(&self, now: Instant) -> Vec<isize> {
        let mut v: Vec<(u8, Instant, isize)> = self
            .sessions
            .values()
            .filter(|s| s.hwnd != 0)
            .map(|s| {
                let pri = match s.phase {
                    Phase::Need(_) => 0,
                    _ if s.done_at.is_some_and(|d| now.duration_since(d) < AWAKE_AFTER_DONE) => 1,
                    _ => 2,
                };
                (pri, s.last, s.hwnd)
            })
            .collect();
        v.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
        let mut out: Vec<isize> = Vec::new();
        for (_, _, h) in v {
            if !out.contains(&h) {
                out.push(h);
            }
        }
        out
    }

    pub fn meow(&mut self, now: Instant) {
        self.meow_until = Some(now + MEOW_FOR);
    }

    pub fn apply(&mut self, ev: &Ev, now: Instant) -> Option<Notice> {
        if ev.s.is_empty() {
            return None;
        }
        if ev.e == "SessionEnd" {
            self.sessions.remove(&ev.s);
            return None;
        }
        let was_asleep = self.asleep(now);
        let min_secs = self.notify_min_secs;
        let s = self.sessions.entry(ev.s.clone()).or_insert_with(|| Session::new(now));
        if !ev.c.is_empty() {
            s.project = ev.c.clone();
        }
        if !ev.cd.is_empty() {
            s.dir = ev.cd.clone();
        }
        if !ev.tp.is_empty() {
            s.transcript = ev.tp.clone();
        }
        if ev.w != 0 {
            s.hwnd = ev.w;
        }
        if ev.cp != 0 {
            s.pid = ev.cp;
        }
        s.who = crate::agents::display_name(&ev.ag);
        s.claude = ev.ag.is_empty();
        s.last = now;
        s.last_sys = SystemTime::now();
        let mut notice = None;
        let mut need = |s: &mut Session, text: &str| {
            if s.phase != Phase::Need(text.to_string()) {
                s.phase = Phase::Need(text.to_string());
                s.need_no = NEED_NO.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                let ask = if ev.ask.is_empty() { ev.m.clone() } else { ev.ask.clone() };
                let from = From { transcript: s.transcript.clone(), pid: s.pid, ask, who: s.who.into(), dir: s.dir.clone(), need: s.need_no };
                notice = Some(Notice::Need { project: s.project().to_string(), text: text.to_string(), from });
            }
        };
        // Новый ход (таймер и токены с нуля) — только когда пользователь отправил
        // запрос или прошлый ход честно закончился. Если котик сам решил, что
        // работа прервана, а Claude продолжает, — это тот же ход, время идёт дальше.
        let start_turn = |s: &mut Session, prompt: bool| {
            if s.phase == Phase::Idle && (prompt || s.done_at.is_some()) {
                s.turn_start = now;
                s.done_at = None;
                s.failed = false;
                // прошлый ход в журнале закончен — значит, это точно новый:
                // до первой записи в журнале считаем от этого момента
                if s.turn_ms.is_some() {
                    s.turn_ms = None;
                    s.turn_ts = Some(SystemTime::now());
                    s.tok_msgs.clear();
                }
                if !s.plan.is_empty() && s.plan.iter().all(|p| p.status == "completed") {
                    s.plan.clear();
                }
            }
        };
        let mut wake = false;
        match ev.e.as_str() {
            "SessionStart" => {
                wake = true;
            }
            "UserPromptSubmit" => {
                start_turn(s, true);
                s.prompts += 1;
                s.phase = Phase::Working;
                s.tool = None;
                wake = true;
            }
            "PreToolUse" => {
                start_turn(s, false);
                match ev.t.as_str() {
                    "AskUserQuestion" => need(s, "Задал тебе вопрос"),
                    "ExitPlanMode" => need(s, "Ждёт одобрения плана"),
                    _ => s.phase = Phase::Working,
                }
                s.tool = Some((ev.t.clone(), ev.d.clone(), now));
            }
            "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => {
                if s.phase != Phase::Idle {
                    s.phase = Phase::Working;
                }
                s.tool = None;
            }
            "PermissionRequest" => need(s, "Нужно разрешение"),
            "Notification" => {
                let nt = ev.nt.as_str();
                let m = ev.m.to_lowercase();
                if nt == "idle_prompt" {
                    // Claude просто давно ждёт новой задачи — это не тревога.
                } else if nt.contains("permission") || m.contains("permission") || m.contains("разреш") {
                    need(s, "Нужно разрешение");
                } else if nt.contains("elicitation") {
                    need(s, "Ждёт твоего ответа");
                }
            }
            "PreCompact" => {
                if s.phase != Phase::Idle {
                    s.tool = Some(("__compact".into(), String::new(), now));
                }
            }
            "Stop" | "StopFailure" => {
                if s.phase != Phase::Idle {
                    s.phase = Phase::Idle;
                    s.tool = None;
                    s.done_at = Some(now);
                    s.failed = ev.e == "StopFailure";
                    s.read_tokens();
                    s.turn_secs = now.duration_since(s.turn_start).as_secs();
                    s.turn_secs = s.turn_elapsed(now);
                    // радуется после успеха, грустит после ошибки
                    self.happy_until = Some(now + HAPPY_FOR);
                    let asked = self.expect.remove(&s.pid);
                    if s.turn_secs >= min_secs || s.failed || asked {
                        notice = Some(Notice::Done {
                            project: s.project().to_string(),
                            secs: s.turn_secs,
                            failed: s.failed,
                            from: From { transcript: s.transcript.clone(), pid: s.pid, ask: ev.lm.clone(), who: s.who.into(), dir: s.dir.clone(), need: 0 },
                        });
                    }
                }
            }
            _ => {}
        }
        // План: TodoWrite присылает весь список, TaskCreate/TaskUpdate — изменения.
        let s = self.sessions.get_mut(&ev.s).expect("session exists");
        if let Some(plan) = &ev.plan {
            s.plan = plan
                .iter()
                .enumerate()
                .map(|(i, (st, text))| PlanItem { id: i.to_string(), status: st.clone(), text: text.clone() })
                .collect();
        }
        if let Some((id, text)) = &ev.tc {
            if !s.plan.is_empty() && s.plan.iter().all(|p| p.status == "completed") {
                s.plan.clear();
            }
            s.plan.push(PlanItem { id: id.clone(), status: "pending".into(), text: text.clone() });
        }
        if let Some((id, st, text)) = &ev.tu {
            if st == "deleted" {
                s.plan.retain(|p| &p.id != id);
            } else if let Some(p) = s.plan.iter_mut().find(|p| &p.id == id) {
                if !st.is_empty() {
                    p.status = st.clone();
                }
                if !text.is_empty() {
                    p.text = text.clone();
                }
            }
        }
        if wake && was_asleep {
            self.wake_until = Some(now + WAKE_FOR);
        }
        notice
    }

    /// Убирает зависшие сессии (Claude закрыли без SessionEnd и т.п.).
    fn prune(&mut self, now: Instant) {
        self.sessions.retain(|_, s| now.duration_since(s.last) < Duration::from_secs(8 * 3600));
        for s in self.sessions.values_mut() {
            let quiet = now.duration_since(s.last);
            let stuck = match (&s.phase, &s.tool) {
                (Phase::Working, None) => quiet > Duration::from_secs(30 * 60),
                (Phase::Working, Some(_)) => quiet > Duration::from_secs(3 * 3600),
                (Phase::Need(_), _) => quiet > Duration::from_secs(3 * 3600),
                _ => false,
            };
            if stuck {
                s.phase = Phase::Idle;
                s.tool = None;
            }
        }
    }

    /// Если пользователь прервал Claude клавишей Esc, хук Stop не приходит,
    /// но в журнале сессии появляется пометка. Проверяем её раз в пару секунд.
    pub fn check_interrupts(&mut self, now: Instant) -> bool {
        let mut changed = false;
        for s in self.sessions.values_mut() {
            if s.phase == Phase::Idle || s.transcript.is_empty() {
                continue;
            }
            if now.duration_since(s.last) < Duration::from_secs(2)
                || now.duration_since(s.last_check) < Duration::from_secs(2)
            {
                continue;
            }
            s.last_check = now;
            if transcript_interrupted(&s.transcript, s.last_sys) {
                s.phase = Phase::Idle;
                s.tool = None;
                s.done_at = None;
                s.last = now;
                changed = true;
            }
        }
        changed
    }

    /// Раз в секунду подсчитывает токены у работающих сессий.
    pub fn update_tokens(&mut self, now: Instant) {
        for s in self.sessions.values_mut() {
            let recent = s.done_at.is_some_and(|d| now.duration_since(d) < Duration::from_secs(5));
            if !s.transcript.is_empty() && (s.phase != Phase::Idle || recent || s.tok_off.is_none()) {
                s.read_tokens();
            }
        }
    }

    pub fn display(&mut self, now: Instant) -> Display {
        self.prune(now);
        let active = self.sessions.values().filter(|s| s.rank(now) >= 2).count();
        let many = self.sessions.len() > 1;
        let focus = self
            .sessions
            .values()
            .max_by_key(|s| (s.rank(now), s.last));
        let mut d = Display {
            anim: Anim::Sleep,
            line1: String::new(),
            line2: String::new(),
            accent: false,
            progress: None,
            fit: false,
        };
        if let Some(s) = focus.filter(|s| s.rank(now) > 0) {
            match &s.phase {
                Phase::Need(text) => {
                    d.anim = Anim::Alert;
                    d.line1 = text.clone();
                    d.line2 = s.label();
                    d.accent = true;
                }
                Phase::Working => {
                    let (anim, label) = match &s.tool {
                        Some((t, det, since)) => {
                            let (anim, label) = classify(t, det);
                            // подпись без подробностей (имени файла, команды) — заготовленная
                            d.fit = det.is_empty() || !label.contains(det.as_str());
                            let long = now.duration_since(*since) > WAIT_AFTER;
                            if long && !matches!(anim, Anim::Plan | Anim::Wait | Anim::Think) {
                                d.fit = det.is_empty();
                                let what = if det.is_empty() { label } else { det.clone() };
                                (Anim::Wait, format!("Ждёт: {what}"))
                            } else {
                                (anim, label)
                            }
                        }
                        None => {
                            d.fit = true;
                            (Anim::Think, "Думает…".to_string())
                        }
                    };
                    d.anim = anim;
                    d.line1 = label;
                    let total = s.plan.len() as u32;
                    let done = s.plan.iter().filter(|p| p.status == "completed").count() as u32;
                    if total > 0 && done < total {
                        let cur = s
                            .plan
                            .iter()
                            .find(|p| p.status == "in_progress")
                            .or_else(|| s.plan.iter().find(|p| p.status == "pending"))
                            .map(|p| p.text.as_str())
                            .unwrap_or("");
                        d.line2 = format!("{done}/{total} · {cur}");
                        d.progress = Some((done, total));
                    } else {
                        d.line2 = s.stats(s.turn_elapsed(now), many);
                    }
                }
                Phase::Idle => {
                    if s.done_at.is_some() {
                        let happy = self.happy_until.is_some_and(|u| now < u);
                        d.anim = match (happy, s.failed) {
                            (true, false) => Anim::Happy,
                            (true, true) => Anim::Sad,
                            _ => Anim::Idle,
                        };
                        d.line1 = if s.failed { "Остановился с ошибкой".into() } else { "Готово ✓".into() };
                        d.fit = true;
                        d.accent = s.failed;
                        d.line2 = s.stats(s.turn_elapsed(now), many);
                    } else {
                        d.anim = Anim::Idle;
                        d.line1 = "Жду задачу".into();
                        d.fit = true;
                        d.line2 = s.label();
                    }
                }
            }
            if active > 1 && !d.line2.is_empty() {
                d.line2 = format!("{} · ещё {}", d.line2, active - 1);
            }
        }
        if self.wake_until.is_some_and(|u| now < u) && d.anim != Anim::Alert {
            d.anim = Anim::Wake;
        }
        if self.meow_until.is_some_and(|u| now < u) {
            d.anim = Anim::Meow;
            if d.line1.is_empty() {
                d.line1 = "Мяу!".into();
                d.fit = true;
            }
        }
        d
    }
}

/// «2026-11-21T22:17:38.762Z» → время (UTC). Без внешних библиотек.
fn parse_ts(t: &str) -> Option<SystemTime> {
    let b = t.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[10] != b'T' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| t.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (h, mi, sec) = (n(11..13)?, n(14..16)?, n(17..19)?);
    let mut ms = 0i64;
    if b.get(19) == Some(&b'.') {
        let frac: String = t[20..].chars().take_while(|c| c.is_ascii_digit()).take(3).collect();
        ms = format!("{frac:0<3}").parse().ok()?;
    }
    // дни от 1970-01-01 (алгоритм Хиннанта)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let total_ms = ((days * 86_400 + h * 3600 + mi * 60 + sec) * 1000 + ms).max(0) as u64;
    Some(SystemTime::UNIX_EPOCH + Duration::from_millis(total_ms))
}

fn transcript_interrupted(path: &str, since: SystemTime) -> bool {
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let Ok(meta) = f.metadata() else { return false };
    match meta.modified() {
        Ok(m) if m > since => {}
        _ => return false,
    }
    let len = meta.len();
    let start = len.saturating_sub(256 * 1024);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        return false;
    }
    let text = String::from_utf8_lossy(&buf);
    last_turn_interrupted(&text)
}

/// Прервал ли пользователь последний ход. Смотрим на последнюю запись
/// разговора (user/assistant): после пометки о прерывании Claude Code
/// дописывает служебные строки (last-prompt, ai-title, mode…), их пропускаем.
/// Пометка — это отдельное сообщение пользователя с текстом
/// «[Request interrupted by user…]», а не эта фраза где-то внутри
/// результата инструмента (например, в прочитанном файле).
fn last_turn_interrupted(text: &str) -> bool {
    for line in text.lines().rev() {
        let line = line.trim();
        if !line.starts_with('{') || !(line.contains("\"type\":\"user\"") || line.contains("\"type\":\"assistant\"")) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        match v["type"].as_str() {
            Some("assistant") => return false,
            Some("user") => {}
            _ => continue,
        }
        let c = &v["message"]["content"];
        let is_marker = |s: &str| s.starts_with("[Request interrupted by user");
        return match c {
            serde_json::Value::String(s) => is_marker(s),
            serde_json::Value::Array(blocks) => blocks
                .iter()
                .any(|b| b["type"] == "text" && b["text"].as_str().is_some_and(is_marker)),
            _ => false,
        };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(e: &str, t: &str, d: &str) -> Ev {
        Ev { e: e.into(), s: "S1".into(), c: "Game".into(), t: t.into(), d: d.into(), ..Default::default() }
    }

    #[test]
    fn waiting_session_window_comes_first() {
        let mut st = State::new();
        let t0 = Instant::now();
        let mk = |e: &str, s: &str, w: isize| Ev { e: e.into(), s: s.into(), w, ..Default::default() };
        st.apply(&mk("UserPromptSubmit", "A", 11), t0);
        st.apply(&mk("UserPromptSubmit", "B", 22), t0 + Duration::from_secs(1));
        assert_eq!(st.windows(t0 + Duration::from_secs(2)), vec![22, 11]);
        st.apply(&mk("PermissionRequest", "A", 0), t0 + Duration::from_secs(3));
        assert_eq!(st.windows(t0 + Duration::from_secs(4)), vec![11, 22]);
    }

    #[test]
    fn full_turn() {
        let mut st = State::new();
        let t0 = Instant::now();
        assert_eq!(st.display(t0).anim, Anim::Sleep);
        st.apply(&ev("SessionStart", "", ""), t0);
        assert_eq!(st.display(t0).anim, Anim::Wake);
        let t1 = t0 + Duration::from_secs(3);
        assert_eq!(st.display(t1).line1, "Жду задачу");
        st.apply(&ev("UserPromptSubmit", "", ""), t1);
        assert_eq!(st.display(t1).anim, Anim::Think);
        st.apply(&ev("PreToolUse", "Edit", "main.rs"), t1);
        let d = st.display(t1);
        assert_eq!((d.anim, d.line1.as_str()), (Anim::Type, "Правит main.rs"));
        st.apply(&ev("PostToolUse", "Edit", "main.rs"), t1);
        st.apply(&ev("PreToolUse", "Bash", "cargo build"), t1);
        let d = st.display(t1 + Duration::from_secs(10));
        assert_eq!((d.anim, d.line1.as_str()), (Anim::Wait, "Ждёт: cargo build"));
        let t2 = t1 + Duration::from_secs(20);
        let n = st.apply(&ev("Stop", "", ""), t2);
        assert!(matches!(n, Some(Notice::Done { secs: 20, .. })));
        assert_eq!(st.display(t2).anim, Anim::Happy);
        assert_eq!(st.display(t2 + Duration::from_secs(5)).line1, "Готово ✓");
        assert_eq!(st.display(t2 + Duration::from_secs(120)).anim, Anim::Sleep);
    }

    #[test]
    fn permission_and_plan() {
        let mut st = State::new();
        let t = Instant::now();
        st.apply(&ev("UserPromptSubmit", "", ""), t);
        let mut p = ev("PostToolUse", "TodoWrite", "");
        p.plan = Some(vec![
            ("completed".into(), "A".into()),
            ("completed".into(), "B".into()),
            ("in_progress".into(), "Пишу тесты".into()),
            ("pending".into(), "D".into()),
            ("pending".into(), "E".into()),
        ]);
        st.apply(&p, t);
        let d = st.display(t + Duration::from_secs(2));
        assert_eq!(d.progress, Some((2, 5)));
        assert_eq!(d.line2, "2/5 · Пишу тесты");
        let n = st.apply(&ev("PermissionRequest", "", ""), t);
        assert!(matches!(n, Some(Notice::Need { .. })));
        assert!(st.apply(&ev("Notification", "", ""), t).is_none());
        assert_eq!(st.display(t).anim, Anim::Alert);
        st.apply(&ev("PostToolUse", "Bash", ""), t);
        assert_eq!(st.display(t + Duration::from_secs(2)).anim, Anim::Think);
    }

    #[test]
    fn short_turn_does_not_notify() {
        let mut st = State::new();
        let t = Instant::now();
        st.apply(&ev("UserPromptSubmit", "", ""), t);
        assert!(st.apply(&ev("Stop", "", ""), t + Duration::from_secs(3)).is_none());
    }

    #[test]
    fn short_turn_asked_from_telegram_notifies_once() {
        let mut st = State::new();
        let t = Instant::now();
        let e = |name: &str| Ev { cp: 77, ..ev(name, "", "") };
        st.expect_reply(77);
        st.apply(&e("UserPromptSubmit"), t);
        assert!(matches!(st.apply(&e("Stop"), t + Duration::from_secs(3)), Some(Notice::Done { .. })));
        // следующий короткий ход — снова молча
        st.apply(&e("UserPromptSubmit"), t + Duration::from_secs(4));
        assert!(st.apply(&e("Stop"), t + Duration::from_secs(6)).is_none());
    }

    #[test]
    fn stop_from_telegram_finds_new_claude_by_folder() {
        let mut st = State::new();
        let t = Instant::now();
        // старый Claude в той же папке работал до запуска — его не трогаем
        let old = Ev { cp: 11, cd: r"C:\Proj".into(), s: "OLD".into(), ..ev("UserPromptSubmit", "", "") };
        st.apply(&old, t);
        let launched = t + Duration::from_secs(5);
        assert_eq!(st.pid_in_dir(r"c:\proj\", launched), None);
        let new = Ev { cp: 22, cd: r"C:\Proj".into(), s: "NEW".into(), ..ev("UserPromptSubmit", "", "") };
        st.apply(&new, launched + Duration::from_secs(2));
        assert_eq!(st.pid_in_dir(r"c:\proj\", launched), Some(22));
        assert!(st.live(22).unwrap().working);
        // остановили — свободен, и запоздалый Stop не шлёт «закончил»
        st.expect_reply(22);
        st.stopped(22);
        assert!(!st.live(22).unwrap().working);
        assert!(st.live(11).unwrap().working);
        assert!(st.apply(&Ev { cp: 22, cd: r"C:\Proj".into(), s: "NEW".into(), ..ev("Stop", "", "") }, launched + Duration::from_secs(9)).is_none());
    }

    #[test]
    fn interrupt_marker_found_behind_service_lines() {
        let esc = [
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Работаю"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#,
            r#"{"type":"system","subtype":"informational"}"#,
            r#"{"type":"last-prompt","prompt":"x"}"#,
            r#"{"type":"ai-title","title":"x"}"#,
            r#"{"type":"mode","mode":"default"}"#,
            r#"{"type":"permission-mode","mode":"default"}"#,
        ]
        .join("\n");
        assert!(last_turn_interrupted(&esc));
        let tool = r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}}"#;
        assert!(last_turn_interrupted(tool));
        // фраза внутри прочитанного файла — это не прерывание
        let read = [
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"l.contains(\"[Request interrupted by user\")"}]}}"#,
            r#"{"type":"file-history-snapshot"}"#,
        ]
        .join("\n");
        assert!(!last_turn_interrupted(&read));
        // после прерывания пользователь написал новый запрос
        let again = format!("{tool}\n{}", r#"{"type":"user","message":{"content":"сделай ещё"}}"#);
        assert!(!last_turn_interrupted(&again));
    }

    #[test]
    fn resuming_after_false_stop_keeps_timer() {
        let mut st = State::new();
        let t0 = Instant::now();
        st.apply(&ev("UserPromptSubmit", "", ""), t0);
        // котик посчитал ход прерванным, но Claude продолжает работу
        st.sessions.get_mut("S1").unwrap().phase = Phase::Idle;
        let t1 = t0 + Duration::from_secs(95);
        st.apply(&ev("PreToolUse", "Read", "a.rs"), t1);
        assert!(st.display(t1).line2.contains("1 мин 35 с"), "{}", st.display(t1).line2);
        // а новый запрос — новый отсчёт
        st.apply(&ev("Stop", "", ""), t1);
        st.apply(&ev("UserPromptSubmit", "", ""), t1);
        assert!(st.display(t1).line2.starts_with("0 с"), "{}", st.display(t1).line2);
    }

    #[test]
    fn counts_output_tokens_of_current_turn() {
        use std::io::Write;
        let path = std::env::temp_dir().join(format!("claudecat-test-{}.jsonl", std::process::id()));
        let line = |id: &str, out: u64| {
            format!(r#"{{"type":"assistant","message":{{"id":"{id}","usage":{{"output_tokens":{out}}}}}}}"#) + "\n"
        };
        let prompt = |ts: &str| format!(r#"{{"type":"user","turnOrigin":"human","timestamp":"{ts}","message":{{"content":"x"}}}}"#) + "\n";
        // прошлый ход и начало текущего уже в журнале, когда котик его открывает
        std::fs::write(&path, prompt("2020-01-01T00:00:00.000Z") + &line("old", 999) + &prompt("2020-01-01T00:01:00.000Z")).unwrap();
        let mut st = State::new();
        let t = Instant::now();
        let mut e = ev("UserPromptSubmit", "", "");
        e.tp = path.to_string_lossy().into_owned();
        st.apply(&e, t);
        // одно сообщение пишется несколькими строками — считаем один раз
        let mut f = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all((line("m1", 1200) + &line("m1", 1200) + &line("m2", 2300)).as_bytes()).unwrap();
        f.write_all(br#"{"type":"assistant","message":{"id":"m3","usage":{"output_tokens":5"#).unwrap();
        st.update_tokens(t);
        assert!(st.display(t).line2.ends_with("· 3.5k ток."), "{}", st.display(t).line2);
        // котик ошибочно решил, что ход закончился, — токены и время не сбрасываются
        st.sessions.get_mut("S1").unwrap().phase = Phase::Idle;
        st.apply(&e, t);
        st.update_tokens(t);
        assert!(st.display(t).line2.ends_with("· 3.5k ток."), "{}", st.display(t).line2);
        // конец хода: точная длительность из журнала
        f.write_all(b"0}}}\n{\"type\":\"system\",\"subtype\":\"turn_duration\",\"durationMs\":185198}\n").unwrap();
        st.apply(&ev("Stop", "", ""), t);
        st.update_tokens(t);
        let l2 = st.display(t).line2;
        assert!(l2.starts_with("3 мин 5 с"), "{l2}");
        let _ = std::fs::remove_file(&path);
        assert_eq!(parse_ts("1970-01-02T00:00:01.5Z"), Some(SystemTime::UNIX_EPOCH + Duration::from_millis(86_401_500)));
        assert_eq!(fmt_tokens(950), "950");
        assert_eq!(fmt_secs(30), "30 с");
        assert_eq!(fmt_secs(120), "2 мин");
        assert_eq!(fmt_secs(245), "4 мин 5 с");
        assert_eq!(fmt_secs(3900), "1 ч 5 мин");
        assert_eq!(fmt_tokens(1_260_000), "1.3M");
    }

    #[test]
    fn codex_session_is_named() {
        // настоящий путь: JSON хука Codex → перевод → сжатие → котик
        let raw = |e: &str, extra: serde_json::Value| {
            let mut v = serde_json::json!({"hook_event_name": e, "session_id": "cx", "cwd": "D:/Work/Site"});
            for (k, x) in extra.as_object().unwrap() {
                v[k] = x.clone();
            }
            let n = crate::agents::normalize(crate::agents::Agent::Codex, &v).unwrap();
            let mut c = crate::event::compact(&n);
            c["ag"] = serde_json::json!("codex");
            Ev::from_json(&c)
        };
        let mut st = State::new();
        let t0 = Instant::now();
        st.apply(&raw("UserPromptSubmit", serde_json::json!({"prompt": "fix"})), t0);
        st.apply(&raw("PreToolUse", serde_json::json!({"tool_name": "apply_patch", "tool_input": {"command": "*** Update File: index.html
"}})), t0);
        let d = st.display(t0);
        assert_eq!(d.line1, "Правит index.html");
        assert!(d.line2.starts_with("Codex · "), "{}", d.line2);
        let n = st.apply(&raw("Stop", serde_json::json!({"last_assistant_message": "Поправил вёрстку"})), t0 + Duration::from_secs(30));
        match n {
            Some(Notice::Done { project, from, .. }) => {
                assert_eq!((project.as_str(), from.who.as_str(), from.ask.as_str()), ("Site", "Codex", "Поправил вёрстку"));
            }
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn browser_chat_is_named() {
        // сообщение расширения → событие посредника → котик
        let ev = |generating: bool| {
            let m = serde_json::json!({"kind": "state", "site": "chatgpt", "generating": generating, "title": "Рецепт борща", "tab": 7, "browser": "firefox"});
            Ev::from_json(&crate::browser::to_event(&m).unwrap())
        };
        let mut st = State::new();
        let t0 = Instant::now();
        st.apply(&ev(true), t0);
        assert!(st.display(t0).line2.starts_with("ChatGPT · "), "{}", st.display(t0).line2);
        match st.apply(&ev(false), t0 + Duration::from_secs(40)) {
            Some(Notice::Done { project, from, .. }) => assert_eq!((project.as_str(), from.who.as_str()), ("Рецепт борща", "ChatGPT")),
            other => panic!("{other:?}"),
        }
        let closed = serde_json::json!({"kind": "closed", "tab": 7, "browser": "firefox"});
        st.apply(&Ev::from_json(&crate::browser::to_event(&closed).unwrap()), t0 + Duration::from_secs(41));
        assert!(st.sessions.is_empty());
    }
}
