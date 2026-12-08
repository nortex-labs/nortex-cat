//! Telegram для Будильника: котик пишет в твой чат со своим ботом и
//! повторяет, пока не нажмёшь «Сделал». Боту можно писать фразы —
//! «через 20 мин чай» — они попадают в Будильник.
//!
//! Бот — твой собственный (токен от @BotFather). Котик сам ходит к
//! api.telegram.org: один поток долго ждёт новых сообщений (getUpdates),
//! второй отправляет. Пишет только в чат, где ему сказали /start, и
//! слушает только этот чат. Токен в config.json зашифрован средствами
//! Windows (DPAPI): прочитать его может только твоя учётная запись.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

/// Сколько раз котик пишет про один звонок и как часто.
pub const REPEATS: u32 = 6;
pub const REPEAT_EVERY: Duration = Duration::from_secs(5 * 60);

/// Куда ходить. Для проверок без настоящего Telegram — `CLAUDECAT_TG_API=http://127.0.0.1:порт`.
fn base() -> String {
    std::env::var("CLAUDECAT_TG_API").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "https://api.telegram.org".into())
}

// ---------------------------------------------------------------- состояние

struct Conn {
    /// Меняется при каждой смене токена: старые ответы выбрасываются.
    gen: u64,
    token: String,
    chat: i64,
}

static CONN: Mutex<Conn> = Mutex::new(Conn { gen: 0, token: String::new(), chat: 0 });
static WAKE: Condvar = Condvar::new();
static STATUS: Mutex<Status> = Mutex::new(Status { bot: String::new(), checking: false, bad: None, net: None });
static TX: OnceLock<Mutex<Sender<Cmd>>> = OnceLock::new();
static MAIN: AtomicUsize = AtomicUsize::new(0);
static MSG: AtomicU32 = AtomicU32::new(0);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Что показать на странице.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Имя бота (@…), когда токен проверен.
    pub bot: String,
    /// Токен ещё проверяется.
    pub checking: bool,
    /// Токен не подошёл — почему.
    pub bad: Option<String>,
    /// Связи нет — почему (пропадает при первом удачном ответе).
    pub net: Option<String>,
}

pub fn status() -> Status {
    lock(&STATUS).clone()
}

fn set_status(f: impl FnOnce(&mut Status)) {
    f(&mut lock(&STATUS));
}

/// Что пришло из Telegram — разбирает главный поток.
#[derive(Debug, PartialEq)]
pub enum Incoming {
    /// /start — запомнить этот чат.
    Start { chat: i64, name: String },
    /// Текст: фраза для Будильника или команда. `reply` — на какое сообщение
    /// котика ответили (0 — просто текст).
    Text { chat: i64, text: String, reply: i64 },
    /// Голосовое, стикер…
    Other { chat: i64 },
    /// Файл, фото, видео или музыка с телефона: `file_id`, имя, размер.
    File { chat: i64, id: String, name: String, size: u64 },
    /// Нажали кнопку под сообщением.
    Button { chat: i64, query: String, data: String, msg: i64 },
}

/// Кнопки под сообщением.
pub enum Kb {
    None,
    /// «Сделал» и «Отложить» для звонка с этим id.
    Ring(u64),
    /// Пробная кнопка «Проверить».
    Test,
    /// «✍️ Ответить» под сообщением от Claude.
    Claude,
    /// Telegram сам открывает ответ на это сообщение.
    Force(&'static str),
    /// Свои кнопки: ряды (надпись, данные).
    Rows(Vec<Vec<(String, String)>>),
    /// Кнопка «🐾 Пульт» под полем ввода — всегда под рукой.
    Pult,
}

enum Cmd {
    Send { text: String, kb: Kb, ring: Option<u64>, tag: Option<String> },
    Close { ring: u64, note: String },
    Answer { query: String, text: String },
    Edit { msg: i64, text: String, kb: Kb },
    Strip { msg: i64 },
}

// ---------------------------------------------------------------- снаружи

/// Запуск при старте котика: куда слать входящие и с каким токеном.
pub fn start(hwnd: usize, msg: u32, token: &str, chat: i64) {
    MAIN.store(hwnd, Ordering::Relaxed);
    MSG.store(msg, Ordering::Relaxed);
    if !token.is_empty() {
        connect(token, chat);
    }
}

/// Новый токен (или пустой — отключиться).
pub fn connect(token: &str, chat: i64) {
    {
        let mut c = lock(&CONN);
        c.gen += 1;
        c.token = token.to_string();
        c.chat = chat;
    }
    *lock(&STATUS) = Status { checking: !token.is_empty(), ..Status::default() };
    WAKE.notify_all();
    if !token.is_empty() {
        ensure_threads();
    }
}

/// Запомнили чат после /start.
pub fn set_chat(chat: i64) {
    lock(&CONN).chat = chat;
}

/// Можно писать: токен проверен и чат известен.
pub fn ready() -> bool {
    let c = lock(&CONN);
    let s = lock(&STATUS);
    !c.token.is_empty() && c.chat != 0 && !s.bot.is_empty() && s.bad.is_none()
}

fn push(cmd: Cmd) {
    if let Some(tx) = TX.get() {
        let _ = lock(tx).send(cmd);
    }
}

/// Написать в чат.
pub fn send(text: &str, kb: Kb) {
    push(Cmd::Send { text: text.into(), kb, ring: None, tag: None });
}

/// Написать с меткой: ответят на это сообщение — `tag_of` вернёт метку.
pub fn send_tagged(text: &str, kb: Kb, tag: &str) {
    push(Cmd::Send { text: text.into(), kb, ring: None, tag: Some(tag.into()) });
}

/// Метки отправленных сообщений (последние 200): номер сообщения → метка.
static TAGS: Mutex<std::collections::VecDeque<(i64, String)>> = Mutex::new(std::collections::VecDeque::new());

/// Метка сообщения котика, на которое ответили.
pub fn tag_of(msg: i64) -> Option<String> {
    lock(&TAGS).iter().rev().find(|(m, _)| *m == msg).map(|(_, t)| t.clone())
}

fn remember_tag(msg: i64, tag: String) {
    let mut t = lock(&TAGS);
    if t.len() >= 200 {
        t.pop_front();
    }
    t.push_back((msg, tag));
}

/// Написать про звонок с кнопками. Прошлое сообщение про него удаляется —
/// в чате остаётся одно, свежее, и телефон звенит заново.
pub fn ring(id: u64, text: &str) {
    push(Cmd::Send { text: text.into(), kb: Kb::Ring(id), ring: Some(id), tag: None });
}

/// Звонок закончился: убрать кнопки и дописать, чем кончилось.
pub fn close(id: u64, note: &str) {
    push(Cmd::Close { ring: id, note: note.into() });
}

/// Ответ на нажатие кнопки (всплывает на телефоне на пару секунд).
pub fn answer(query: &str, text: &str) {
    push(Cmd::Answer { query: query.into(), text: text.into() });
}

/// Убрать кнопки, текст оставить.
pub fn strip(msg: i64) {
    push(Cmd::Strip { msg });
}

/// Заменить текст сообщения и убрать кнопки.
pub fn edit(msg: i64, text: &str) {
    push(Cmd::Edit { msg, text: text.into(), kb: Kb::None });
}

/// Заменить текст сообщения и кнопки под ним.
pub fn edit_kb(msg: i64, text: &str, kb: Kb) {
    push(Cmd::Edit { msg, text: text.into(), kb });
}

// ---------------------------------------------------------------- потоки

fn ensure_threads() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let (tx, rx) = channel::<Cmd>();
        let _ = TX.set(Mutex::new(tx));
        std::thread::spawn(move || {
            let mut rings: HashMap<u64, (i64, String)> = HashMap::new();
            for cmd in rx {
                sender(cmd, &mut rings);
            }
        });
        std::thread::spawn(poller);
    });
}

#[derive(Debug)]
enum ApiErr {
    Net(String),
    Api(u64, String),
}

impl ApiErr {
    fn text(&self) -> String {
        match self {
            ApiErr::Net(s) => s.clone(),
            ApiErr::Api(code, d) => format!("Telegram ответил {code}: {d}"),
        }
    }
}

fn api(token: &str, method: &str, body: &Value, wait_ms: i32) -> Result<Value, ApiErr> {
    let url = format!("{}/bot{}/{}", base(), token, method);
    let data = body.to_string();
    let (st, bytes) = crate::net::request(&url, Some(("application/json", data.as_bytes())), wait_ms).map_err(ApiErr::Net)?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| ApiErr::Net(format!("сервер ответил {st}")))?;
    if v["ok"].as_bool() == Some(true) {
        Ok(v["result"].clone())
    } else {
        Err(ApiErr::Api(v["error_code"].as_u64().unwrap_or(st as u64), v["description"].as_str().unwrap_or("").to_string()))
    }
}

/// Подождать `secs` секунд или пока не сменят токен. Возвращает false, если сменили.
fn nap(secs: u64, gen: u64) -> bool {
    let c = lock(&CONN);
    let (c, _) = WAKE.wait_timeout_while(c, Duration::from_secs(secs), |c| c.gen == gen).unwrap_or_else(|e| e.into_inner());
    c.gen == gen
}

/// Ждёт новых сообщений. Пока токена нет — спит.
fn poller() {
    let mut checked = 0u64;
    let mut offset = 0i64;
    let mut bot_id = 0i64;
    let mut backoff = 5u64;
    loop {
        let (gen, token) = {
            let mut c = lock(&CONN);
            while c.token.is_empty() {
                c = WAKE.wait(c).unwrap_or_else(|e| e.into_inner());
            }
            (c.gen, c.token.clone())
        };
        if checked != gen {
            match api(&token, "getMe", &json!({}), 15_000) {
                Ok(me) => {
                    let bot = me["username"].as_str().unwrap_or("").to_string();
                    crate::mood::note(&format!("telegram: бот @{bot}"));
                    set_status(|s| {
                        s.bot = bot;
                        s.checking = false;
                        s.net = None;
                    });
                    checked = gen;
                    bot_id = me["id"].as_i64().unwrap_or(0);
                    offset = load_offset(bot_id);
                    backoff = 5;
                    // список команд в меню «/» у поля ввода
                    let cmds = json!({"commands": [
                        {"command": "menu", "description": "Пульт: скриншот, звук, выключить…"},
                        {"command": "weather", "description": "Погода на сегодня"},
                        {"command": "list", "description": "Что стоит в Будильнике"},
                        {"command": "claude", "description": "Задача для Claude: /claude проект задача"},
                        {"command": "help", "description": "Что умеет котик"}
                    ]});
                    let _ = api(&token, "setMyCommands", &cmds, 15_000);
                }
                Err(ApiErr::Api(401 | 404, _)) => {
                    set_status(|s| {
                        s.checking = false;
                        s.bad = Some("Telegram не знает такой токен — скопируй его в @BotFather ещё раз".into());
                    });
                    // ждём другой токен
                    while nap(3600, gen) {}
                    continue;
                }
                Err(e) => {
                    set_status(|s| s.net = Some(e.text()));
                    nap(backoff, gen);
                    backoff = (backoff * 2).min(60);
                    continue;
                }
            }
        }
        let body = json!({"offset": offset, "timeout": 50, "allowed_updates": ["message", "callback_query"]});
        match api(&token, "getUpdates", &body, 65_000) {
            Ok(list) => {
                backoff = 5;
                set_status(|s| s.net = None);
                let now = unix_now();
                let before = offset;
                for u in list.as_array().into_iter().flatten() {
                    let id = u["update_id"].as_i64().unwrap_or(0);
                    // уже выполненное (Telegram прислал повторно) — пропускаем
                    if id < offset {
                        continue;
                    }
                    offset = id + 1;
                    if lock(&CONN).gen != gen {
                        break;
                    }
                    if let Some(inc) = parse_update(u, now) {
                        post(inc);
                    }
                }
                // запоминаем сразу: перезапустили котика — старое не выполнится второй раз
                if offset != before {
                    save_offset(bot_id, offset);
                }
            }
            Err(ApiErr::Api(401 | 404, _)) => checked = 0,
            Err(ApiErr::Api(409, _)) => {
                set_status(|s| s.net = Some("этого бота уже слушает другая программа (или второй котик)".into()));
                nap(15, gen);
            }
            Err(e) => {
                set_status(|s| s.net = Some(e.text()));
                nap(backoff, gen);
                backoff = (backoff * 2).min(60);
            }
        }
    }
}

/// Номер следующего непрочитанного сообщения — в файле рядом с config.json.
fn offset_path() -> std::path::PathBuf {
    crate::config::data_dir().join("telegram.json")
}

fn load_offset(bot: i64) -> i64 {
    let v: Value = std::fs::read(offset_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    if v["bot"].as_i64() == Some(bot) {
        v["offset"].as_i64().unwrap_or(0)
    } else {
        0
    }
}

fn save_offset(bot: i64, offset: i64) {
    let _ = std::fs::write(offset_path(), json!({"bot": bot, "offset": offset}).to_string());
}

fn post(inc: Incoming) {
    let hwnd = MAIN.load(Ordering::Relaxed);
    let msg = MSG.load(Ordering::Relaxed);
    if hwnd == 0 {
        return;
    }
    let p = Box::into_raw(Box::new(inc));
    let ok = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd as _, msg, 0, p as isize) };
    if ok == 0 {
        drop(unsafe { Box::from_raw(p) });
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Одно обновление → что пришло. Только личные чаты; сообщения старше
/// 10 минут (котик был выключен) не выполняем.
pub fn parse_update(u: &Value, now: i64) -> Option<Incoming> {
    if let Some(cq) = u.get("callback_query") {
        let m = &cq["message"];
        return Some(Incoming::Button {
            chat: m["chat"]["id"].as_i64()?,
            query: cq["id"].as_str()?.to_string(),
            data: cq["data"].as_str().unwrap_or("").to_string(),
            msg: m["message_id"].as_i64().unwrap_or(0),
        });
    }
    let m = u.get("message")?;
    if m["chat"]["type"].as_str() != Some("private") {
        return None;
    }
    let chat = m["chat"]["id"].as_i64()?;
    if now - m["date"].as_i64().unwrap_or(now) > 600 {
        return None;
    }
    if let Some(f) = incoming_file(m, chat) {
        return Some(f);
    }
    let Some(text) = m["text"].as_str() else { return Some(Incoming::Other { chat }) };
    let cmd = text.split_whitespace().next().unwrap_or("");
    if cmd == "/start" || cmd.starts_with("/start@") {
        let name = m["from"]["first_name"].as_str().unwrap_or("").to_string();
        return Some(Incoming::Start { chat, name });
    }
    let reply = m["reply_to_message"]["message_id"].as_i64().unwrap_or(0);
    Some(Incoming::Text { chat, text: text.trim().to_string(), reply })
}

/// Файл в сообщении: документ, фото (самое большое), видео, музыка, голосовое не считаем.
fn incoming_file(m: &Value, chat: i64) -> Option<Incoming> {
    let date = m["date"].as_i64().unwrap_or(0);
    let (f, name) = if m["document"].is_object() {
        (&m["document"], m["document"]["file_name"].as_str().map(String::from))
    } else if let Some(p) = m["photo"].as_array().and_then(|a| a.last()) {
        (p, Some(format!("фото {date}.jpg")))
    } else if m["video"].is_object() {
        (&m["video"], m["video"]["file_name"].as_str().map(String::from).or(Some(format!("видео {date}.mp4"))))
    } else if m["audio"].is_object() {
        (&m["audio"], m["audio"]["file_name"].as_str().map(String::from).or(Some(format!("музыка {date}.mp3"))))
    } else {
        return None;
    };
    let name = name.unwrap_or_else(|| format!("файл {date}"));
    Some(Incoming::File { chat, id: f["file_id"].as_str()?.to_string(), name, size: f["file_size"].as_u64().unwrap_or(0) })
}

/// Telegram отдаёт боту файлы до 20 МБ.
pub const GET_LIMIT: u64 = 20 << 20;
/// И принимает от бота до 50 МБ.
pub const SEND_LIMIT: u64 = 50 << 20;

/// Отправить файл в чат (ждёт, пока уйдёт; звать не из главного потока).
pub fn send_file(name: &str, data: &[u8], caption: &str) -> Result<(), String> {
    send_media("sendDocument", "document", name, data, caption)
}

/// Отправить видео (в чате играет сразу; до 50 МБ).
pub fn send_video(name: &str, data: &[u8], caption: &str) -> Result<(), String> {
    send_media("sendVideo", "video", name, data, caption)
}

/// Отправить картинку как фото (Telegram сам сожмёт до 2560 px; до 10 МБ).
pub fn send_photo(name: &str, data: &[u8], caption: &str) -> Result<(), String> {
    send_media("sendPhoto", "photo", name, data, caption)
}

fn send_media(method: &str, kind: &str, name: &str, data: &[u8], caption: &str) -> Result<(), String> {
    let (token, chat) = {
        let c = lock(&CONN);
        (c.token.clone(), c.chat)
    };
    if token.is_empty() || chat == 0 {
        return Err("Telegram не подключён".into());
    }
    let boundary = format!("----NortexCat{:x}", unix_now() as u64 ^ data.len() as u64);
    let mut body = Vec::with_capacity(data.len() + 1024);
    let field = |b: &mut Vec<u8>, k: &str, v: &str| {
        b.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
    };
    field(&mut body, "chat_id", &chat.to_string());
    if !caption.is_empty() {
        field(&mut body, "caption", caption);
    }
    // имя файла: кавычки и переводы строк ломают заголовок
    let safe: String = name.chars().map(|c| if c == '"' || c.is_control() { '_' } else { c }).collect();
    body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{kind}\"; filename=\"{safe}\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes());
    body.extend_from_slice(data);
    body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
    let url = format!("{}/bot{}/{method}", base(), token);
    // на отправку — не меньше минуты, плюс по секунде на каждые 100 КБ (медленный интернет)
    let send_ms = (60_000 + data.len() / 100).min(i32::MAX as usize) as i32;
    let ctype = format!("multipart/form-data; boundary={boundary}");
    let (st, bytes) = crate::net::request_t(&url, Some((&ctype, &body)), send_ms, 120_000)?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| format!("Telegram ответил {st}"))?;
    if v["ok"].as_bool() == Some(true) {
        Ok(())
    } else {
        Err(v["description"].as_str().unwrap_or("Telegram не принял файл").to_string())
    }
}

/// Скачать файл, который прислали боту (до 20 МБ).
pub fn get_file(id: &str) -> Result<Vec<u8>, String> {
    let token = lock(&CONN).token.clone();
    if token.is_empty() {
        return Err("Telegram не подключён".into());
    }
    let info = api(&token, "getFile", &json!({"file_id": id}), 15_000).map_err(|e| e.text())?;
    let path = info["file_path"].as_str().ok_or("Telegram не отдал файл: больше 20 МБ?")?;
    let (st, bytes) = crate::net::request_t(&format!("{}/file/bot{}/{}", base(), token, path), None, 15_000, 120_000)?;
    if st != 200 {
        return Err(format!("Telegram ответил {st}"));
    }
    Ok(bytes)
}

fn keyboard(kb: &Kb) -> Option<Value> {
    let b = |t: &str, d: String| json!({"text": t, "callback_data": d});
    match kb {
        Kb::None => None,
        Kb::Ring(id) => Some(json!({"inline_keyboard": [[b("✅ Сделал", format!("d:{id}")), b("💤 Отложить на 10 мин", format!("s:{id}"))]]})),
        Kb::Test => Some(json!({"inline_keyboard": [[b("Нажми меня", "t".into())]]})),
        Kb::Claude => Some(json!({"inline_keyboard": [[b("✍️ Ответить", "r".into())]]})),
        Kb::Force(hint) => Some(json!({"force_reply": true, "input_field_placeholder": hint})),
        Kb::Rows(rows) => Some(json!({"inline_keyboard": rows.iter().map(|r| r.iter().map(|(t, d)| b(t, d.clone())).collect::<Vec<_>>()).collect::<Vec<_>>()})),
        Kb::Pult => Some(json!({"keyboard": [[{"text": crate::remote::PULT}]], "resize_keyboard": true, "is_persistent": true})),
    }
}

fn sender(cmd: Cmd, rings: &mut HashMap<u64, (i64, String)>) {
    let (token, chat) = {
        let c = lock(&CONN);
        (c.token.clone(), c.chat)
    };
    if token.is_empty() {
        rings.clear();
        return;
    }
    let report = |r: Result<Value, ApiErr>| -> Option<Value> {
        match r {
            Ok(v) => {
                set_status(|s| s.net = None);
                Some(v)
            }
            Err(e) => {
                crate::mood::note(&format!("telegram: {}", e.text()));
                if let ApiErr::Net(t) = &e {
                    set_status(|s| s.net = Some(t.clone()));
                }
                None
            }
        }
    };
    match cmd {
        Cmd::Answer { query, text } => {
            report(api(&token, "answerCallbackQuery", &json!({"callback_query_id": query, "text": text}), 15_000));
        }
        _ if chat == 0 => {}
        Cmd::Send { text, kb, ring, tag } => {
            if let Some((m, _)) = ring.and_then(|r| rings.remove(&r)) {
                let _ = api(&token, "deleteMessage", &json!({"chat_id": chat, "message_id": m}), 15_000);
            }
            let mut body = json!({"chat_id": chat, "text": text});
            if let Some(k) = keyboard(&kb) {
                body["reply_markup"] = k;
            }
            if let Some(v) = report(api(&token, "sendMessage", &body, 15_000)) {
                if let (Some(r), Some(m)) = (ring, v["message_id"].as_i64()) {
                    rings.insert(r, (m, text));
                } else if let (Some(t), Some(m)) = (tag, v["message_id"].as_i64()) {
                    remember_tag(m, t);
                }
            }
        }
        Cmd::Close { ring, note } => {
            if let Some((m, text)) = rings.remove(&ring) {
                let body = json!({"chat_id": chat, "message_id": m, "text": format!("{text}\n\n{note}")});
                report(api(&token, "editMessageText", &body, 15_000));
            }
        }
        Cmd::Edit { msg, text, kb } => {
            let mut body = json!({"chat_id": chat, "message_id": msg, "text": text});
            if let Some(k) = keyboard(&kb) {
                body["reply_markup"] = k;
            }
            report(api(&token, "editMessageText", &body, 15_000));
        }
        Cmd::Strip { msg } => {
            report(api(&token, "editMessageReplyMarkup", &json!({"chat_id": chat, "message_id": msg}), 15_000));
        }
    }
}

// ---------------------------------------------------------------- токен

/// Ищет токен бота в скопированном тексте (можно скопировать всё сообщение
/// @BotFather целиком): «123456789:AAE…».
pub fn find_token(s: &str) -> Option<String> {
    s.split(|c: char| c.is_whitespace() || "\"'`«»<>()[]{},;".contains(c)).map(|w| w.trim_matches('.')).find_map(|w| {
        let (id, key) = w.split_once(':')?;
        let ok = (5..=15).contains(&id.len())
            && id.bytes().all(|b| b.is_ascii_digit())
            && (30..=60).contains(&key.len())
            && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        ok.then(|| w.to_string())
    })
}

/// Текст из буфера обмена.
pub fn clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut out = None;
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h as _) as *const u16;
            if !p.is_null() {
                let mut n = 0;
                while n < 4096 && *p.add(n) != 0 {
                    n += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                GlobalUnlock(h as _);
            }
        }
        CloseClipboard();
        out
    }
}

/// Зашифровать для config.json (расшифровать сможет только эта учётная запись Windows).
pub fn protect(s: &str) -> String {
    use windows_sys::Win32::Security::Cryptography::*;
    if s.is_empty() {
        return String::new();
    }
    let mut input = s.as_bytes().to_vec();
    let inb = CRYPT_INTEGER_BLOB { cbData: input.len() as u32, pbData: input.as_mut_ptr() };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    unsafe {
        if CryptProtectData(&inb, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) == 0 {
            return String::new();
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize);
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        windows_sys::Win32::Foundation::LocalFree(out.pbData as _);
        format!("dpapi:{hex}")
    }
}

/// Обратно из config.json. Не расшифровалось (другой компьютер или пользователь) — пусто.
pub fn unprotect(s: &str) -> String {
    use windows_sys::Win32::Security::Cryptography::*;
    let Some(hex) = s.strip_prefix("dpapi:") else { return String::new() };
    let Some(mut input) = (0..hex.len() / 2).map(|i| u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()).collect::<Option<Vec<u8>>>() else {
        return String::new();
    };
    let inb = CRYPT_INTEGER_BLOB { cbData: input.len() as u32, pbData: input.as_mut_ptr() };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    unsafe {
        if CryptUnprotectData(&inb, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out) == 0 {
            return String::new();
        }
        let r = String::from_utf8_lossy(std::slice::from_raw_parts(out.pbData, out.cbData as usize)).into_owned();
        windows_sys::Win32::Foundation::LocalFree(out.pbData as _);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "1234567890:AAEhBP0av28AbCdEfGhIjKlMnOpQrStUvWx";

    #[test]
    fn finds_token_in_botfather_text() {
        let msg = format!("Done! Congratulations on your new bot.\nUse this token to access the HTTP API:\n{TOKEN}\nKeep your token secure");
        assert_eq!(find_token(&msg).as_deref(), Some(TOKEN));
        assert_eq!(find_token(&format!("«{TOKEN}».")).as_deref(), Some(TOKEN));
        assert_eq!(find_token("в 18:00 созвон"), None);
        assert_eq!(find_token("12:30"), None);
    }

    #[test]
    fn dpapi_round_trip() {
        let p = protect(TOKEN);
        assert!(p.starts_with("dpapi:") && !p.contains(TOKEN));
        assert_eq!(unprotect(&p), TOKEN);
        assert_eq!(unprotect("dpapi:zz"), "");
        assert_eq!(unprotect(""), "");
    }

    #[test]
    fn parses_updates() {
        let now = 1_800_000_000;
        let msg = |text: Value, kind: &str, date: i64| json!({"update_id": 1, "message": {"message_id": 5, "date": date, "chat": {"id": 42, "type": kind}, "from": {"first_name": "Аня"}, "text": text}});
        assert_eq!(parse_update(&msg(json!("/start"), "private", now), now), Some(Incoming::Start { chat: 42, name: "Аня".into() }));
        assert_eq!(parse_update(&msg(json!(" через 20 мин чай "), "private", now), now), Some(Incoming::Text { chat: 42, text: "через 20 мин чай".into(), reply: 0 }));
        let mut r = msg(json!("сделай тесты"), "private", now);
        r["message"]["reply_to_message"] = json!({"message_id": 77});
        assert_eq!(parse_update(&r, now), Some(Incoming::Text { chat: 42, text: "сделай тесты".into(), reply: 77 }));
        assert_eq!(parse_update(&msg(json!("чай"), "group", now), now), None);
        assert_eq!(parse_update(&msg(json!("чай"), "private", now - 3600), now), None);
        assert_eq!(parse_update(&msg(Value::Null, "private", now), now), Some(Incoming::Other { chat: 42 }));
        let cb = json!({"update_id": 2, "callback_query": {"id": "q1", "data": "d:7", "message": {"message_id": 9, "chat": {"id": 42}}}});
        assert_eq!(parse_update(&cb, now), Some(Incoming::Button { chat: 42, query: "q1".into(), data: "d:7".into(), msg: 9 }));
    }
}
