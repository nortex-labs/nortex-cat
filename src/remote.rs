//! Пульт в Telegram: меню кнопками в чате с ботом — скриншот, звук, музыка,
//! буфер обмена туда и обратно, ссылка на компьютере, состояние и «Почему
//! тормозит?», фраза котику на экран, блокировка, сон, перезагрузка и
//! выключение (сразу или через N минут, с отменой).
//!
//! Всё приходит из `app::tg_incoming` в главном потоке; долгое — в своих потоках.
//! Проверка без последствий: `CLAUDECAT_REMOTE_FAKE=1` — сон, выключение,
//! блокировка, громкость и кнопки музыки только пишутся в журнал.

use crate::telegram::{self as tg, Kb};
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Кнопка под полем ввода.
pub const PULT: &str = "🐾 Пульт";

static MAIN: AtomicUsize = AtomicUsize::new(0);
static BUBBLE_MSG: AtomicU32 = AtomicU32::new(0);

/// Куда слать облачка из фоновых потоков (`Box<(String, String)>` в lParam).
pub fn init(hwnd: usize, bubble_msg: u32) {
    MAIN.store(hwnd, Ordering::Relaxed);
    BUBBLE_MSG.store(bubble_msg, Ordering::Relaxed);
}

fn bubble(title: &str, sub: &str) {
    let (h, m) = (MAIN.load(Ordering::Relaxed), BUBBLE_MSG.load(Ordering::Relaxed));
    if h == 0 {
        return;
    }
    let b = Box::into_raw(Box::new((title.to_string(), sub.to_string())));
    if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h as _, m, 0, b as isize) } == 0 {
        drop(unsafe { Box::from_raw(b) });
    }
}

fn fake() -> bool {
    std::env::var("CLAUDECAT_REMOTE_FAKE").is_ok_and(|v| v == "1")
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn rows(r: &[&[(&str, &str)]]) -> Kb {
    Kb::Rows(r.iter().map(|row| row.iter().map(|(t, d)| (t.to_string(), format!("p:{d}"))).collect()).collect())
}

// ---------------------------------------------------------------- меню

/// Это просьба показать пульт?
pub fn is_menu(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    let cmd = t.split('@').next().unwrap_or("");
    t == PULT.to_lowercase() || matches!(cmd, "/menu" | "/pult" | "/пульт" | "меню" | "пульт")
}

pub fn menu() {
    let kb = rows(&[
        &[("📸 Скриншот", "shot"), ("🖥 Состояние", "st"), ("🌤 Погода", "wx")],
        &[("🐢 Почему тормозит?", "slow")],
        &[("🔉 Тише", "vd"), ("🔇 Звук вкл/выкл", "vm"), ("🔊 Громче", "vu")],
        &[("⏮", "prev"), ("⏯ Пауза", "play"), ("⏭", "next")],
        &[("📋 Буфер → сюда", "cg"), ("📥 Текст → в буфер", "cs")],
        &[("🔗 Открыть ссылку", "url"), ("💬 Сказать котиком", "say")],
        &[("🔒 Заблокировать", "lock"), ("💤 Сон", "pw:sleep")],
        &[("🔁 Перезагрузить", "pw:rb"), ("⏻ Выключить", "pw:off")],
    ]);
    tg::send("🐾 Пульт компьютера", kb);
}

/// Обычный текст: ссылку можно открыть на компьютере. Ответ — обработано ли.
pub fn on_text(text: &str) -> bool {
    if is_menu(text) {
        menu();
        return true;
    }
    if let Some(url) = only_url(text) {
        let kb = rows(&[&[("🌐 Открыть на компьютере", "uo"), ("📋 В буфер", "uc")]]);
        tg::send_tagged(&format!("🔗 {url}"), kb, &format!("p:url|{url}"));
        return true;
    }
    false
}

/// Сообщение — одна ссылка http(s)? Другие схемы (file:, ms-settings: …) не открываем.
pub fn only_url(text: &str) -> Option<String> {
    let t = text.trim();
    if t.split_whitespace().count() != 1 {
        return None;
    }
    let low = t.to_lowercase();
    let ok = (low.starts_with("https://") || low.starts_with("http://")) && t.len() > 10 && t.len() < 2000 && !t.chars().any(|c| c.is_control() || c == '"');
    ok.then(|| t.to_string())
}

fn open_url(url: &str) -> String {
    match only_url(url) {
        Some(u) => {
            crate::mood::note("пульт: открыл ссылку");
            if !fake() {
                crate::win::open_uri(&u);
            }
            bubble("Открыл ссылку с телефона", &short(&u, 60));
            "🌐 Открыл на компьютере".into()
        }
        None => "🤔 Это не ссылка. Пришли адрес, который начинается с https://".into(),
    }
}

fn short(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n - 1).collect::<String>() + "…"
    }
}

/// Ответили на сообщение пульта (метка «p:…»).
pub fn on_reply(tag: &str, text: &str) {
    match tag {
        "p:say" => {
            say(text);
            tg::send("💬 Котик сказал на экране", Kb::None);
        }
        "p:clip" => {
            crate::switcher::clipboard_set(text);
            crate::mood::note("пульт: текст в буфер");
            bubble("Текст с телефона в буфере", "Вставь: Ctrl+V");
            tg::send("📥 В буфере компьютера. Вставь там: Ctrl+V", Kb::None);
        }
        "p:url" => tg::send(&open_url(text), Kb::None),
        _ => tg::send(&open_url(text.trim()), Kb::None),
    }
}

/// Фраза котику: облачко над ним (длинное — в две строки).
fn say(text: &str) {
    let t: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (title, sub) = split_say(&t);
    crate::mood::note("пульт: фраза на экран");
    crate::app::say_bubble(&title, &sub);
}

/// Делит фразу на заголовок облачка и подпись по границе слова.
pub fn split_say(t: &str) -> (String, String) {
    const HEAD: usize = 42;
    if t.chars().count() <= HEAD {
        return (t.to_string(), "— с телефона".into());
    }
    let mut head = String::new();
    let mut rest = Vec::new();
    for w in t.split(' ') {
        if rest.is_empty() && head.chars().count() + w.chars().count() < HEAD {
            if !head.is_empty() {
                head.push(' ');
            }
            head.push_str(w);
        } else {
            rest.push(w);
        }
    }
    if head.is_empty() {
        return (short(t, HEAD), short(&t.chars().skip(HEAD - 1).collect::<String>(), 70));
    }
    (head, short(&rest.join(" "), 70))
}

// ---------------------------------------------------------------- кнопки

/// Нажали кнопку пульта (`data` без «p:»).
pub fn on_button(query: &str, data: &str, msg: i64) {
    let say_ok = |t: &str| tg::answer(query, t);
    match data {
        "shot" => {
            say_ok("Снимаю…");
            std::thread::spawn(screenshot);
        }
        "st" => {
            say_ok("Смотрю…");
            std::thread::spawn(status);
        }
        "wx" => {
            say_ok("");
            crate::app::tg_weather_now();
        }
        "slow" => {
            say_ok("Смотрю 3 секунды…");
            std::thread::spawn(why_slow);
        }
        "vd" | "vu" | "vm" => {
            let q = query.to_string();
            let d = data.to_string();
            std::thread::spawn(move || tg::answer(&q, &volume(&d)));
        }
        "play" | "next" | "prev" => {
            let vk = match data {
                "play" => 0xB3,
                "next" => 0xB0,
                _ => 0xB1,
            };
            say_ok(if media_key(vk) { "Нажал" } else { "Компьютер заблокирован — кнопки музыки не доходят" });
        }
        "cg" => {
            say_ok("");
            std::thread::spawn(clipboard_to_phone);
        }
        "cs" => {
            say_ok("");
            tg::send_tagged("📥 Пришли ответом на это сообщение текст — положу в буфер обмена компьютера.", Kb::Force("Текст для буфера"), "p:clip");
        }
        "url" => {
            say_ok("");
            tg::send_tagged("🔗 Пришли ответом ссылку — открою её в браузере на компьютере.\n(Можно и просто прислать ссылку в чат.)", Kb::Force("https://…"), "p:url");
        }
        "say" => {
            say_ok("");
            tg::send_tagged("💬 Что сказать? Пришли ответом — котик покажет это облачком на экране.", Kb::Force("Ужин готов!"), "p:say");
        }
        "uo" | "uc" => match tg::tag_of(msg).and_then(|t| t.strip_prefix("p:url|").map(String::from)) {
            Some(url) if data == "uo" => {
                say_ok("Открываю");
                tg::edit(msg, &format!("{}\n\n{url}", open_url(&url)));
            }
            Some(url) => {
                crate::switcher::clipboard_set(&url);
                say_ok("В буфере");
                tg::edit(msg, &format!("📋 В буфере компьютера\n\n{url}"));
            }
            None => say_ok("Не помню эту ссылку — пришли ещё раз"),
        },
        "lock" => {
            crate::mood::note("пульт: блокировка");
            let ok = fake() || unsafe { windows_sys::Win32::System::Shutdown::LockWorkStation() } != 0;
            say_ok(if ok { "Заблокировал" } else { "Windows не дала заблокировать" });
        }
        "no" => {
            say_ok("");
            tg::edit(msg, "Ладно, не трогаю");
        }
        "cancel" => {
            say_ok("");
            cancel_power("в Telegram");
        }
        "b" => {
            let ok = fake() || crate::slow::set_balanced();
            say_ok(if ok { "Включил обычный режим" } else { "Windows не дала поменять схему питания" });
            tg::edit(msg, if ok { "✅ Включил обычный режим питания" } else { "Не получилось переключить схему питания" });
        }
        d if d.starts_with("pw:") => {
            say_ok("");
            if let Some(p) = Power::from_code(&d[3..]) {
                ask_power(p);
            }
        }
        d if d.starts_with("go:") => {
            // go:<что>:<минуты>
            let mut it = d[3..].split(':');
            let p = it.next().and_then(Power::from_code);
            let mins: u64 = it.next().and_then(|m| m.parse().ok()).unwrap_or(0);
            match p {
                Some(p) => {
                    say_ok("");
                    schedule_power(p, mins, msg);
                }
                None => say_ok(""),
            }
        }
        d if d.starts_with('k') => {
            let found = lock(&FOUND).get(d[1..].parse::<usize>().unwrap_or(usize::MAX)).cloned();
            match found.map(|f| f.fix) {
                Some(crate::slow::Fix::Close { name, pids }) => {
                    say_ok("Закрываю…");
                    std::thread::spawn(move || {
                        crate::mood::note(&format!("пульт: закрываю {name}"));
                        let text = match crate::slow::close(&pids) {
                            crate::slow::Closed::Yes => format!("✅ Закрыл {name}"),
                            crate::slow::Closed::Asking => format!("{name} что-то спрашивает на экране (наверное, сохранить ли) — ответить можно только за компьютером"),
                            crate::slow::Closed::No => format!("Не смог закрыть {name}: она запущена от администратора"),
                        };
                        tg::edit(msg, &text);
                    });
                }
                _ => say_ok("Устарело — нажми «Почему тормозит?» ещё раз"),
            }
        }
        _ => say_ok(""),
    }
}

// ---------------------------------------------------------------- питание

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    Off,
    Restart,
    Sleep,
}

impl Power {
    fn from_code(s: &str) -> Option<Power> {
        match s {
            "off" => Some(Power::Off),
            "rb" => Some(Power::Restart),
            "sleep" => Some(Power::Sleep),
            _ => None,
        }
    }
    fn code(self) -> &'static str {
        match self {
            Power::Off => "off",
            Power::Restart => "rb",
            Power::Sleep => "sleep",
        }
    }
    /// «выключу», «перезагружу», «усыплю».
    fn will(self) -> &'static str {
        match self {
            Power::Off => "выключу",
            Power::Restart => "перезагружу",
            Power::Sleep => "усыплю",
        }
    }
    fn icon(self) -> &'static str {
        match self {
            Power::Off => "⏻",
            Power::Restart => "🔁",
            Power::Sleep => "💤",
        }
    }
    /// Для меню котика: «Отменить выключение».
    pub fn noun(self) -> &'static str {
        match self {
            Power::Off => "выключение",
            Power::Restart => "перезагрузку",
            Power::Sleep => "сон",
        }
    }
}

struct Pending {
    power: Power,
    /// Во сколько (местное время, для текста).
    clock: String,
    /// Сообщение в Telegram с кнопкой «Отменить».
    msg: i64,
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
/// Растёт при каждой новой команде и отмене: старый таймер видит, что он не нужен.
static GEN: AtomicU64 = AtomicU64::new(0);

/// Что запланировано: (что, во сколько) — для меню котика.
pub fn pending() -> Option<(Power, String)> {
    lock(&PENDING).as_ref().map(|p| (p.power, p.clock.clone()))
}

/// «Точно?» и когда.
fn ask_power(p: Power) {
    let text = match p {
        Power::Off => "⏻ Точно выключить компьютер?\n\nНесохранённое Windows не закроет: если программа спросит «Сохранить?», выключение будет ждать ответа.",
        Power::Restart => "🔁 Точно перезагрузить компьютер?\n\nНесохранённое Windows не закроет: если программа спросит «Сохранить?», перезагрузка будет ждать ответа.",
        Power::Sleep => "💤 Усыпить компьютер?\n\nПока он спит, котик не ответит. Разбудить можно только у компьютера.",
    };
    let c = p.code();
    let kb = Kb::Rows(vec![
        vec![("Да, сейчас".into(), format!("p:go:{c}:0"))],
        vec![("Через 5 мин".into(), format!("p:go:{c}:5")), ("15 мин".into(), format!("p:go:{c}:15")), ("30 мин".into(), format!("p:go:{c}:30"))],
        vec![("1 час".into(), format!("p:go:{c}:60")), ("2 часа".into(), format!("p:go:{c}:120"))],
        vec![("Не надо".into(), "p:no".into())],
    ]);
    tg::send(text, kb);
}

fn schedule_power(p: Power, mins: u64, msg: i64) {
    let gen = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    // прошлое запланированное заменяем
    if let Some(old) = lock(&PENDING).take() {
        if old.msg != msg {
            tg::edit(old.msg, &format!("{} Отменено: поставлено новое", old.power.icon()));
        }
    }
    if mins == 0 {
        tg::edit(msg, &format!("{} {}", p.icon(), now_text(p)));
        std::thread::spawn(move || {
            // пусть сообщение успеет уйти
            std::thread::sleep(Duration::from_secs(3));
            if GEN.load(Ordering::SeqCst) == gen {
                do_power(p);
            }
        });
        return;
    }
    let at = crate::alarm::local_now() + mins as i64 * 60;
    let clock = crate::alarm::hm(at);
    let kb = rows(&[&[("Отменить", "cancel")]]);
    tg::edit_kb(msg, &format!("{} {} компьютер в {clock} (через {})", p.icon(), cap(p.will()), mins_text(mins)), kb);
    *lock(&PENDING) = Some(Pending { power: p, clock: clock.clone(), msg });
    crate::mood::note(&format!("пульт: {} в {clock}", p.noun()));
    bubble(&format!("В {clock} {} компьютер", p.will()), "Так попросили из Telegram · отменить — в меню котика");
    let deadline = Instant::now() + Duration::from_secs(mins * 60);
    std::thread::spawn(move || {
        let mut warned = false;
        loop {
            if GEN.load(Ordering::SeqCst) != gen {
                return;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            if !warned && left <= Duration::from_secs(60) {
                warned = true;
                bubble(&format!("Через минуту {} компьютер", p.will()), "Отменить — правый клик по котику");
            }
            std::thread::sleep(left.min(Duration::from_secs(1)));
        }
        if let Some(pd) = lock(&PENDING).take() {
            tg::edit(pd.msg, &format!("{} {}", p.icon(), now_text(p)));
        }
        std::thread::sleep(Duration::from_secs(3));
        if GEN.load(Ordering::SeqCst) == gen {
            do_power(p);
        }
    });
}

/// Отменить запланированное (из Telegram или из меню котика).
pub fn cancel_power(from: &str) {
    GEN.fetch_add(1, Ordering::SeqCst);
    let Some(p) = lock(&PENDING).take() else { return };
    crate::mood::note(&format!("пульт: отменили {} ({from})", p.power.noun()));
    tg::edit(p.msg, &format!("{} Отменено {from}", p.power.icon()));
    if from != "в Telegram" {
        tg::send(&format!("{} Отменили {} {from}", p.power.icon(), p.power.noun()), Kb::None);
    }
    bubble(&format!("Отменил {}", p.power.noun()), "");
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn now_text(p: Power) -> &'static str {
    match p {
        Power::Off => "Выключаю компьютер…",
        Power::Restart => "Перезагружаю компьютер…",
        Power::Sleep => "Усыпляю компьютер… Пока он спит, котик не ответит",
    }
}

fn mins_text(m: u64) -> String {
    match m {
        60 => "1 час".into(),
        120 => "2 часа".into(),
        _ => format!("{m} мин"),
    }
}

/// Включить право выключать компьютер (у обычного пользователя оно есть, но выключено).
fn shutdown_privilege() {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LUID};
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut tok: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut tok) == 0 {
            return;
        }
        let name = crate::win::wide("SeShutdownPrivilege");
        let mut luid = LUID { LowPart: 0, HighPart: 0 };
        if LookupPrivilegeValueW(std::ptr::null(), name.as_ptr(), &mut luid) != 0 {
            let tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
            AdjustTokenPrivileges(tok, 0, &tp, 0, std::ptr::null_mut(), std::ptr::null_mut());
        }
        CloseHandle(tok);
    }
}

fn do_power(p: Power) {
    crate::mood::note(&format!("пульт: {} сейчас", p.noun()));
    if fake() {
        return;
    }
    shutdown_privilege();
    use windows_sys::Win32::System::Shutdown::*;
    // без EWX_FORCE: программа с несохранённым спросит, Windows подождёт
    let reason = SHTDN_REASON_MAJOR_OTHER | SHTDN_REASON_FLAG_PLANNED;
    let ok = unsafe {
        match p {
            Power::Off => ExitWindowsEx(EWX_POWEROFF | EWX_SHUTDOWN, reason) != 0,
            Power::Restart => ExitWindowsEx(EWX_REBOOT, reason) != 0,
            Power::Sleep => windows_sys::Win32::System::Power::SetSuspendState(false, false, false),
        }
    };
    if !ok {
        let e = std::io::Error::last_os_error();
        crate::mood::note(&format!("пульт: не вышло ({e})"));
        tg::send(&format!("Windows не дала: {e}"), Kb::None);
    } else if p != Power::Sleep {
        // программа с несохранённым держит выключение — в телефоне должно быть видно, что оно не случилось
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(90));
            crate::mood::note("пульт: компьютер всё ещё включён");
            tg::send(
                &format!(
                    "{} Компьютер ещё включён: какая-то программа, наверное, спрашивает «Сохранить?». Ответить на неё можно только за компьютером",
                    p.icon()
                ),
                Kb::None,
            );
        });
    }
}

// ---------------------------------------------------------------- звук и музыка

fn press(vk: u16) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: KEYEVENTF_EXTENDEDKEY | if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } },
    };
    let inputs = [key(false), key(true)];
    unsafe { SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) == 2 }
}

fn media_key(vk: u16) -> bool {
    crate::mood::note(&format!("пульт: клавиша музыки {vk:#x}"));
    if fake() {
        return true;
    }
    !locked() && press(vk)
}

static FAKE_VOL: Mutex<(f32, bool)> = Mutex::new((0.5, false));

/// Тише / громче на 10% / без звука. Ответ — что стало.
fn volume(what: &str) -> String {
    crate::mood::note(&format!("пульт: громкость {what}"));
    let (vol, muted) = if fake() {
        let mut v = lock(&FAKE_VOL);
        match what {
            "vu" => *v = (step(v.0, 0.1), false),
            "vd" => *v = (step(v.0, -0.1), v.1),
            _ => v.1 = !v.1,
        }
        *v
    } else {
        use crate::audio::{Ears, Vol};
        let Some(mut e) = Ears::new(16) else { return "Звук недоступен".into() };
        let Some((cur, muted)) = e.view.out_vol else { return "Нет устройства вывода звука".into() };
        match what {
            "vu" => e.set_volume(Vol::Out, step(cur, 0.1)),
            "vd" => {
                e.set_volume(Vol::Out, step(cur, -0.1));
                // ползунок включает звук, а «тише» не должна — выключаем обратно
                if muted {
                    e.toggle_mute(Vol::Out);
                }
            }
            _ => e.toggle_mute(Vol::Out),
        }
        e.refresh();
        e.view.out_vol.unwrap_or((cur, muted))
    };
    if muted {
        format!("🔇 Без звука (громкость {}%)", (vol * 100.0).round())
    } else {
        format!("🔊 Громкость {}%", (vol * 100.0).round())
    }
}

/// Шаг громкости с округлением до 5%.
pub fn step(v: f32, d: f32) -> f32 {
    (((v + d) * 20.0).round() / 20.0).clamp(0.0, 1.0)
}

/// Экран заблокирован (или открыт экран входа).
fn locked() -> bool {
    crate::win::process_names().iter().any(|n| n.eq_ignore_ascii_case("LogonUI.exe"))
}

// ---------------------------------------------------------------- скриншот

/// Все экраны в BGRA (сверху вниз). None — не вышло.
fn grab() -> Option<(Vec<u8>, u32, u32)> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let x0 = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y0 = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(std::ptr::null_mut());
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(screen, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let mut out = None;
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bmp as _);
            BitBlt(dc, 0, 0, w, h, screen, x0, y0, SRCCOPY | CAPTUREBLT);
            GdiFlush();
            let mut px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            for p in px.chunks_exact_mut(4) {
                p[3] = 255;
            }
            out = Some((px, w as u32, h as u32));
            SelectObject(dc, old);
            DeleteObject(bmp as _);
        }
        DeleteDC(dc);
        ReleaseDC(std::ptr::null_mut(), screen);
        out
    }
}

/// Почти всё чёрное — экран заблокирован или спит.
pub fn blank(px: &[u8]) -> bool {
    let n = px.len() / 4;
    if n == 0 {
        return true;
    }
    let lit = px.chunks_exact(4).step_by(97).filter(|p| p[0] > 24 || p[1] > 24 || p[2] > 24).count();
    lit * 200 < n / 97 + 1
}

fn screenshot() {
    crate::mood::note("пульт: скриншот");
    if locked() {
        tg::send("🔒 Компьютер заблокирован — на экране только экран входа, снимать нечего.", Kb::None);
        return;
    }
    let Some((px, w, h)) = grab() else {
        tg::send("Не получилось снять экран.", Kb::None);
        return;
    };
    if blank(&px) {
        tg::send("Экран чёрный: компьютер заблокирован или монитор спит.", Kb::None);
        return;
    }
    let stamp = crate::alarm::hm(crate::alarm::local_now()).replace(':', "-");
    let name = format!("экран {stamp}.jpg");
    let r = crate::drop::jpg_bytes(&px, w, h, 0.85).and_then(|jpg| {
        // фото Telegram ужимает до 2560 px и не берёт больше 10 МБ — тогда файлом, в полном размере
        if w.max(h) <= 2560 && w + h <= 10_000 && jpg.len() < 9 << 20 {
            tg::send_photo(&name, &jpg, "")
        } else {
            tg::send_file(&name, &jpg, &format!("Экран {w}×{h} — файлом, чтобы не сжался"))
        }
    });
    if let Err(e) = r {
        tg::send(&format!("Не получилось отправить снимок: {e}"), Kb::None);
    }
}

// ---------------------------------------------------------------- буфер обмена

/// Что лежит в буфере обмена.
enum Clip {
    Text(String),
    Image(Vec<u8>, u32, u32),
    Files(Vec<std::path::PathBuf>),
    Empty,
}

fn read_clip() -> Clip {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) != 0 {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return Clip::Empty;
            }
            let h = GetClipboardData(CF_HDROP);
            let mut files = Vec::new();
            if !h.is_null() {
                use windows_sys::Win32::UI::Shell::DragQueryFileW;
                let n = DragQueryFileW(h as _, u32::MAX, std::ptr::null_mut(), 0);
                for i in 0..n.min(20) {
                    let len = DragQueryFileW(h as _, i, std::ptr::null_mut(), 0);
                    let mut buf = vec![0u16; len as usize + 1];
                    DragQueryFileW(h as _, i, buf.as_mut_ptr(), buf.len() as u32);
                    files.push(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])));
                }
            }
            CloseClipboard();
            return if files.is_empty() { Clip::Empty } else { Clip::Files(files) };
        }
        if IsClipboardFormatAvailable(CF_UNICODETEXT) == 0 && IsClipboardFormatAvailable(CF_DIB) != 0 {
            if OpenClipboard(std::ptr::null_mut()) == 0 {
                return Clip::Empty;
            }
            let h = GetClipboardData(CF_DIB);
            let mut out = Clip::Empty;
            if !h.is_null() {
                let p = GlobalLock(h as _) as *const u8;
                if !p.is_null() {
                    let data = std::slice::from_raw_parts(p, GlobalSize(h as _));
                    if let Some((px, w, h)) = dib_to_bgra(data) {
                        out = Clip::Image(px, w, h);
                    }
                    GlobalUnlock(h as _);
                }
            }
            CloseClipboard();
            return out;
        }
    }
    match tg::clipboard_text() {
        Some(t) if !t.trim().is_empty() => Clip::Text(t),
        _ => Clip::Empty,
    }
}

/// Картинка из буфера (CF_DIB, 24 или 32 бита) → BGRA сверху вниз.
pub fn dib_to_bgra(d: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let rd = |o: usize, n: usize| -> Option<i64> {
        let b = d.get(o..o + n)?;
        Some(b.iter().rev().fold(0i64, |a, &x| a << 8 | x as i64))
    };
    let hs = rd(0, 4)? as usize;
    let w = rd(4, 4)? as i32;
    let hh = rd(8, 4)? as u32 as i32;
    let bpp = rd(14, 2)?;
    let comp = rd(16, 4)?;
    if w <= 0 || hh == 0 || !(bpp == 24 || bpp == 32) || !(comp == 0 || comp == 3) || w > 20000 || hh.abs() > 20000 {
        return None;
    }
    let h = hh.unsigned_abs();
    let w = w as u32;
    // BI_BITFIELDS со старым заголовком — три маски после него
    let start = hs + if comp == 3 && hs == 40 { 12 } else { 0 };
    let stride = ((w * bpp as u32 + 31) / 32 * 4) as usize;
    let mut out = vec![0u8; (w * h * 4) as usize];
    let has_alpha = bpp == 32 && (0..h as usize).any(|y| {
        let row = d.get(start + y * stride..start + y * stride + w as usize * 4).unwrap_or(&[]);
        row.chunks_exact(4).any(|p| p[3] != 0)
    });
    for y in 0..h as usize {
        let sy = if hh > 0 { h as usize - 1 - y } else { y };
        let row = d.get(start + sy * stride..start + sy * stride + stride)?;
        for x in 0..w as usize {
            let o = (y * w as usize + x) * 4;
            let (b, g, r, a) = if bpp == 32 { (row[x * 4], row[x * 4 + 1], row[x * 4 + 2], if has_alpha { row[x * 4 + 3] } else { 255 }) } else { (row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 255) };
            out[o..o + 4].copy_from_slice(&[b, g, r, a]);
        }
    }
    Some((out, w, h))
}

fn clipboard_to_phone() {
    crate::mood::note("пульт: буфер на телефон");
    match read_clip() {
        Clip::Text(t) => {
            let t = if t.chars().count() > 4000 { t.chars().take(4000).collect::<String>() + "…" } else { t };
            tg::send(&t, Kb::None);
        }
        Clip::Image(px, w, h) => {
            let r = crate::drop::png_bytes(&px, w, h).and_then(|png| tg::send_file("из буфера.png", &png, "Картинка из буфера обмена"));
            if let Err(e) = r {
                tg::send(&format!("Не получилось отправить картинку: {e}"), Kb::None);
            }
        }
        Clip::Files(files) => {
            let mut sent = 0;
            let mut skipped = Vec::new();
            for f in files.iter().take(10) {
                let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let size = std::fs::metadata(f).map(|m| if m.is_dir() { u64::MAX } else { m.len() }).unwrap_or(u64::MAX);
                if size > tg::SEND_LIMIT {
                    skipped.push(name);
                    continue;
                }
                match std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| tg::send_file(&name, &b, "")) {
                    Ok(()) => sent += 1,
                    Err(_) => skipped.push(name),
                }
            }
            if !skipped.is_empty() || files.len() > 10 {
                let mut t = format!("Отправил файлов: {sent}.");
                if !skipped.is_empty() {
                    t.push_str(&format!("\nНе отправил (папки, больше 50 МБ или заняты): {}", skipped.join(", ")));
                }
                if files.len() > 10 {
                    t.push_str("\nЗа раз — не больше 10 файлов.");
                }
                tg::send(&t, Kb::None);
            }
        }
        Clip::Empty => tg::send("📋 Буфер обмена пуст.", Kb::None),
    }
}

// ---------------------------------------------------------------- состояние

fn status() {
    use crate::sensors::{fmt_bytes, fmt_uptime};
    let mut s = crate::sensors::Sensors::new();
    s.sample();
    std::thread::sleep(Duration::from_millis(1000));
    let snap = s.sample().clone();
    let gb = |b: u64| format!("{:.1}", b as f64 / (1u64 << 30) as f64).replace('.', ",");
    let mut l = vec!["🖥 Компьютер".to_string()];
    l.push(format!("Процессор {:.0}%{}", snap.cpu, snap.temp.map(|t| format!(", {t:.0}°")).unwrap_or_default()));
    l.push(format!("Память {} из {} ГБ", gb(snap.ram_used), gb(snap.ram_total)));
    for g in snap.gpus.iter().filter(|g| g.load >= 1.0 || g.temp.is_some()) {
        l.push(format!("Видеокарта {:.0}%{}", g.load, g.temp.map(|t| format!(", {t:.0}°")).unwrap_or_default()));
    }
    for d in snap.disks.iter().filter(|d| !d.removable) {
        l.push(format!("Диск {} — свободно {}", d.root.trim_end_matches('\\'), fmt_bytes(d.free)));
    }
    if let Some(b) = &snap.battery {
        let how = if b.charging {
            ", заряжается"
        } else if b.on_ac {
            ", от сети"
        } else {
            ""
        };
        l.push(format!("Батарея {}%{how}", b.percent));
    }
    l.push(format!("Работает без перезагрузки {}", fmt_uptime(snap.uptime)));
    let idle = crate::mood::idle_secs();
    l.push(if locked() {
        "🔒 Заблокирован".into()
    } else if idle < 60 {
        "👤 Кто-то за компьютером".into()
    } else {
        format!("💤 За компьютером никого {}", fmt_uptime(idle))
    });
    if let Some((p, clock)) = pending() {
        l.push(format!("{} В {clock} {} компьютер", p.icon(), p.will()));
    }
    tg::send(&l.join("\n"), rows(&[&[("🐢 Почему тормозит?", "slow"), ("🔄 Обновить", "st")]]));
}

/// Последние находки «Почему тормозит?» — для кнопок «Закрыть».
static FOUND: Mutex<Vec<crate::slow::Finding>> = Mutex::new(Vec::new());

fn why_slow() {
    use crate::slow::Fix;
    let found = crate::slow::find();
    *lock(&FOUND) = found.clone();
    let mut text = vec!["🐢 Почему тормозит".to_string()];
    let mut kb = Vec::new();
    for (i, f) in found.iter().enumerate() {
        text.push(String::new());
        text.push(format!("• {}", f.title));
        if !f.sub.is_empty() {
            text.push(f.sub.clone());
        }
        match &f.fix {
            Fix::Close { name, .. } => kb.push(vec![(format!("Закрыть {name}"), format!("p:k{i}"))]),
            Fix::Balanced => kb.push(vec![("Включить обычный режим".to_string(), "p:b".to_string())]),
            Fix::None => {}
        }
    }
    let kb = if kb.is_empty() { Kb::None } else { Kb::Rows(kb) };
    tg::send(&text.join("\n"), kb);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_words_and_links() {
        assert!(is_menu("/menu"));
        assert!(is_menu("/menu@my_cat_bot"));
        assert!(is_menu(" Пульт "));
        assert!(is_menu(PULT));
        assert!(!is_menu("через 20 мин чай"));
        assert_eq!(only_url(" https://example.com/a?b=1 ").as_deref(), Some("https://example.com/a?b=1"));
        assert_eq!(only_url("смотри https://example.com"), None);
        assert_eq!(only_url("file:///C:/Windows"), None);
        assert_eq!(only_url("ms-settings:display"), None);
    }

    #[test]
    fn say_splits_on_words() {
        assert_eq!(split_say("Ужин готов!"), ("Ужин готов!".into(), "— с телефона".into()));
        let (t, s) = split_say("Иди ужинать, всё уже на столе и остывает, а ещё купи хлеба по дороге домой");
        assert!(t.chars().count() <= 42 && !t.ends_with(' '));
        assert!(s.starts_with("а ещё") || s.starts_with("остывает") || !s.is_empty());
        assert_eq!(format!("{t} {s}"), "Иди ужинать, всё уже на столе и остывает, а ещё купи хлеба по дороге домой");
    }

    #[test]
    fn volume_steps() {
        assert_eq!(step(0.47, 0.1), 0.55);
        assert_eq!(step(0.95, 0.1), 1.0);
        assert_eq!(step(0.03, -0.1), 0.0);
    }

    #[test]
    fn dib_bottom_up_24() {
        // 2×2, 24 бита, снизу вверх: нижний ряд красный, верхний синий
        let mut d = vec![0u8; 40];
        d[0] = 40;
        d[4] = 2;
        d[8] = 2;
        d[12] = 1;
        d[14] = 24;
        let stride = 8;
        let mut px = vec![0u8; stride * 2];
        px[..6].copy_from_slice(&[0, 0, 255, 0, 0, 255]); // нижний — красный (BGR)
        px[8..14].copy_from_slice(&[255, 0, 0, 255, 0, 0]); // верхний — синий
        d.extend(px);
        let (out, w, h) = dib_to_bgra(&d).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(&out[..4], &[255, 0, 0, 255], "сверху синий");
        assert_eq!(&out[8..12], &[0, 0, 255, 255], "снизу красный");
    }

    #[test]
    fn black_screen_is_blank() {
        assert!(blank(&vec![0u8; 4 * 10_000]));
        let mut px = vec![0u8; 4 * 10_000];
        for p in px.chunks_exact_mut(4) {
            p.copy_from_slice(&[200, 200, 200, 255]);
        }
        assert!(!blank(&px));
    }
}
