//! «Кошачья неделя»: котик тихо копит статистику по дням и рассказывает
//! интересное — вечером один факт, в воскресенье газету за неделю.
//!
//! Только счётчики: сколько нажатий, кликов, метров мышью, времени в каких
//! программах. Сами клавиши и тексты не сохраняются. Всё в одном файле
//! `week.json` в папке котика, хранится 10 недель.
//!
//! Проверка: `CLAUDECAT_WEEK_FAKE=1` — две придуманные недели вместо настоящих.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const KEEP_DAYS: usize = 70;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    /// ГГГГММДД.
    pub date: u32,
    /// Секунды за компьютером (ввод не реже раза в минуту).
    pub active: u64,
    /// Самый долгий заход без перерыва в 5 минут, секунды.
    pub longest: u64,
    pub keys: u64,
    pub clicks: u64,
    pub mouse_mm: u64,
    /// Нажатия по часам.
    pub keys_h: [u64; 24],
    /// Последняя минута активности вечером (после 5:00) и ночью (0:00–5:00), минуты от полуночи.
    pub last_min: Option<u32>,
    pub night_min: Option<u32>,
    /// Время в активном окне по программам, секунды.
    pub apps: BTreeMap<String, u64>,
    /// Процессорное время по программам: % × секунды.
    pub cpu_apps: BTreeMap<String, f64>,
    pub cpu_max: f32,
    pub gpu_max: f32,
    pub gpu_temp_max: f32,
    /// Когда видеокарта была горячее всего, минуты от полуночи.
    pub gpu_temp_at: u32,
    /// Секунды, когда видеокарта была горячее 88 °C.
    pub gpu_hot: u64,
    /// Секунды за компьютером, когда память была занята на 90% и больше, и всего замеров.
    pub ram_hi: u64,
    pub ram_n: u64,
    pub down: u64,
    pub up: u64,
    /// Игры: программа → секунды с кадрами (по Котоглазу).
    pub games: BTreeMap<String, u64>,
    pub fps_sum: f64,
    pub fps_secs: u64,
    /// Работа котика: убрано мусора (байты), найдено блох, исправлено слов.
    pub cleaned: u64,
    pub fleas: u64,
    pub fixes: u64,
}

#[derive(Debug)]
struct Week {
    loaded: bool,
    days: Vec<Day>,
    /// Настройки: факт вечером; день (0 — воскресенье) и час газеты.
    facts: bool,
    news_day: u8,
    news_hour: u8,
    /// Когда последний раз говорили факт и приносили газету (ГГГГММДД).
    fact_sent: u32,
    news_sent: u32,
    dirty: bool,
    saved: u64,
    /// Текущий заход: с какой секунды Unix и когда был последний ввод.
    stretch: Option<(u64, u64)>,
    /// Программа в активном окне: (pid, имя).
    fg: Option<(u32, String)>,
    fleas_at: u64,
    flea_paths: Vec<String>,
    mm_per_px: f64,
}

static STATE: Mutex<Week> = Mutex::new(Week {
    loaded: false,
    days: Vec::new(),
    facts: true,
    news_day: 0,
    news_hour: 18,
    fact_sent: 0,
    news_sent: 0,
    dirty: false,
    saved: 0,
    stretch: None,
    fg: None,
    fleas_at: 0,
    flea_paths: Vec::new(),
    mm_per_px: 0.0,
});

fn lock() -> std::sync::MutexGuard<'static, Week> {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if !g.loaded {
        g.loaded = true;
        load(&mut g);
    }
    g
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn fake() -> bool {
    std::env::var("CLAUDECAT_WEEK_FAKE").is_ok_and(|v| v == "1")
}

/// Местные дата (ГГГГММДД), час и минута.
fn local_now() -> (u32, u8, u32) {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    (t.wYear as u32 * 10000 + t.wMonth as u32 * 100 + t.wDay as u32, t.wHour as u8, t.wHour as u32 * 60 + t.wMinute as u32)
}

impl Week {
    fn today(&mut self, date: u32) -> &mut Day {
        if self.days.last().is_none_or(|d| d.date != date) {
            self.days.push(Day { date, ..Default::default() });
            if self.days.len() > KEEP_DAYS {
                let cut = self.days.len() - KEEP_DAYS;
                self.days.drain(..cut);
            }
            self.flea_paths.clear();
        }
        self.dirty = true;
        self.days.last_mut().expect("только что добавили")
    }
}

// ---------------------------------------------------------------- сбор

/// Раз в секунду, пока игрушка включена. `idle` — секунды без ввода.
pub fn tick(idle: u64) {
    let (keys, clicks, px) = crate::switcher::take_counts();
    let (date, hour, minute) = local_now();
    let now = unix_now();
    let mut w = lock();
    if w.mm_per_px == 0.0 {
        w.mm_per_px = mm_per_px();
    }
    let mm = (px as f64 * w.mm_per_px) as u64;
    let active = idle < 60;
    // заход: перерыв от 5 минут его заканчивает
    let longest = if active {
        let (start, _) = match w.stretch {
            Some((s, last)) if now.saturating_sub(last) < 300 => (s, last),
            _ => (now, now),
        };
        w.stretch = Some((start, now));
        now - start
    } else {
        if w.stretch.is_some_and(|(_, last)| now.saturating_sub(last) >= 300) {
            w.stretch = None;
        }
        0
    };
    let app = if active { fg_app(&mut w) } else { None };
    let d = w.today(date);
    d.keys += keys;
    d.clicks += clicks;
    d.mouse_mm += mm;
    d.keys_h[hour as usize % 24] += keys;
    if active {
        d.active += 1;
        d.longest = d.longest.max(longest);
        if hour < 5 {
            d.night_min = Some(minute);
        } else {
            d.last_min = Some(minute);
        }
        if let Some(a) = app {
            *d.apps.entry(a).or_insert(0) += 1;
        }
    }
    if now.saturating_sub(w.saved) >= 60 && w.dirty {
        w.saved = now;
        save(&mut w);
    }
}

/// Свежие показания датчиков (раз в 5 секунд).
pub fn on_snapshot(s: &crate::sensors::Snapshot, active: bool) {
    let (date, _, minute) = local_now();
    let mut w = lock();
    let game = match s.fps {
        crate::fps::Fps::Rate(f) if f > 1.0 => w.fg.as_ref().map(|(_, n)| (n.clone(), f)),
        _ => None,
    };
    let d = w.today(date);
    d.cpu_max = d.cpu_max.max(s.cpu);
    for g in &s.gpus {
        d.gpu_max = d.gpu_max.max(g.load);
        if let Some(t) = g.temp {
            if t > d.gpu_temp_max {
                d.gpu_temp_max = t;
                d.gpu_temp_at = minute;
            }
            if t >= 88.0 {
                d.gpu_hot += 5;
            }
        }
    }
    if active {
        d.ram_n += 5;
        if s.ram_pct() >= 90.0 {
            d.ram_hi += 5;
        }
    }
    d.down += (s.net_down.max(0.0) * 5.0) as u64;
    d.up += (s.net_up.max(0.0) * 5.0) as u64;
    if let Some((name, f)) = game {
        *d.games.entry(name).or_insert(0) += 5;
        d.fps_sum += f as f64 * 5.0;
        d.fps_secs += 5;
    }
}

/// Отчёт Блох (раз в минуту): кто сколько ел процессора, новые блохи.
pub fn on_fleas(r: &crate::fleas::Report) {
    let (date, _, _) = local_now();
    let now = unix_now();
    let mut w = lock();
    if now.saturating_sub(w.fleas_at) < 60 {
        return;
    }
    w.fleas_at = now;
    w.today(date);
    let mut new = 0;
    for p in r.progs.iter().filter(|p| p.suspicious) {
        let k = p.path.to_lowercase();
        if !w.flea_paths.contains(&k) {
            w.flea_paths.push(k);
            new += 1;
        }
    }
    let d = w.today(date);
    d.fleas += new;
    for p in r.progs.iter().filter(|p| p.cpu >= 0.5) {
        *d.cpu_apps.entry(p.name.clone()).or_insert(0.0) += p.cpu as f64 * 60.0;
    }
}

pub fn bump_cleaned(bytes: u64) {
    let (date, _, _) = local_now();
    lock().today(date).cleaned += bytes;
}

pub fn bump_fix() {
    let (date, _, _) = local_now();
    lock().today(date).fixes += 1;
}

/// Сохранить сейчас (перед выходом).
pub fn flush() {
    let mut w = lock();
    if w.dirty {
        save(&mut w);
    }
}

/// Сколько миллиметров в пикселе главного экрана.
fn mm_per_px() -> f64 {
    use windows_sys::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, HORZRES, HORZSIZE};
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let (mm, px) = (GetDeviceCaps(dc, HORZSIZE as _), GetDeviceCaps(dc, HORZRES as _));
        ReleaseDC(std::ptr::null_mut(), dc);
        if mm > 100 && px > 0 {
            mm as f64 / px as f64
        } else {
            0.25 // ~100 точек на дюйм
        }
    }
}

/// Оболочка Windows: Пуск, поиск, рабочий стол — не программа.
const SHELL: &[&str] = &["explorer", "lockapp", "shellexperiencehost", "startmenuexperiencehost", "searchhost", "searchapp", "textinputhost", "applicationframehost", "claudecat"];

/// Программа в активном окне: «Firefox», «Visual Studio Code».
fn fg_app(w: &mut Week) -> Option<String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let hwnd = unsafe { GetForegroundWindow() };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 {
        return None;
    }
    if let Some((p, n)) = &w.fg {
        if *p == pid {
            return Some(n.clone()).filter(|n| !n.is_empty());
        }
    }
    let mut path = crate::audio::process_path(pid)?;
    let stem = |p: &str| std::path::Path::new(p).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // программы из Магазина живут в окне ApplicationFrameHost — настоящая внутри
    if stem(&path).eq_ignore_ascii_case("ApplicationFrameHost") {
        if let Some(inner) = uwp_child(hwnd, pid).and_then(crate::audio::process_path) {
            path = inner;
        } else {
            return None; // не запоминаем: в той же рамке бывают разные программы
        }
        let s = stem(&path);
        if SHELL.contains(&s.to_lowercase().as_str()) {
            return None;
        }
        return Some(crate::audio::file_description(&path).filter(|d| d.chars().count() <= 40).unwrap_or(s));
    }
    let s = stem(&path);
    if SHELL.contains(&s.to_lowercase().as_str()) {
        w.fg = Some((pid, String::new()));
        return None;
    }
    let name = crate::audio::file_description(&path).filter(|d| d.chars().count() <= 40).unwrap_or(s);
    w.fg = Some((pid, name.clone()));
    Some(name).filter(|n| !n.is_empty())
}

/// Процесс программы из Магазина внутри рамки ApplicationFrameHost.
fn uwp_child(hwnd: windows_sys::Win32::Foundation::HWND, host: u32) -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetWindowThreadProcessId};
    unsafe extern "system" fn each(h: windows_sys::Win32::Foundation::HWND, lp: isize) -> i32 {
        let st = &mut *(lp as *mut (u32, u32));
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, &mut pid);
        if pid != 0 && pid != st.0 {
            st.1 = pid;
            return 0;
        }
        1
    }
    let mut st = (host, 0u32);
    unsafe { EnumChildWindows(hwnd, Some(each), &mut st as *mut _ as isize) };
    (st.1 != 0).then_some(st.1)
}

// ---------------------------------------------------------------- настройки

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub facts: bool,
    pub news_day: u8,
    pub news_hour: u8,
}

pub fn settings() -> Settings {
    let w = lock();
    Settings { facts: w.facts, news_day: w.news_day, news_hour: w.news_hour }
}

pub fn set(f: impl FnOnce(&mut Settings)) {
    let mut w = lock();
    let mut s = Settings { facts: w.facts, news_day: w.news_day, news_hour: w.news_hour };
    f(&mut s);
    (w.facts, w.news_day, w.news_hour) = (s.facts, s.news_day % 7, s.news_hour.min(23));
    save(&mut w);
}

/// Пора ли сказать факт дня (вечером, раз в день). Отмечает, что сказан.
pub fn take_fact() -> Option<String> {
    let (date, hour, _) = local_now();
    let mut w = lock();
    // проверка: в любое время
    let hour = if fake() { 23 } else { hour };
    if !w.facts || hour < 20 || w.fact_sent == date {
        return None;
    }
    let f = evening_fact(w.days.last().filter(|d| d.date == date)?, date)?;
    w.fact_sent = date;
    save(&mut w);
    Some(f)
}

/// Пора ли нести газету (выбранный день и час, раз в неделю). Отмечает, что принесена.
pub fn take_news(weekday: u8) -> bool {
    let (date, hour, _) = local_now();
    let mut w = lock();
    let (weekday, hour) = if fake() { (w.news_day, 23) } else { (weekday, hour) };
    if weekday != w.news_day || hour < w.news_hour || w.news_sent == date || w.days.iter().rev().take(7).all(|d| d.active < 600) {
        return false;
    }
    w.news_sent = date;
    save(&mut w);
    true
}

// ---------------------------------------------------------------- файл

fn path() -> std::path::PathBuf {
    crate::config::data_dir().join("week.json")
}

fn load(w: &mut Week) {
    if fake() {
        w.days = fake_days();
        return;
    }
    let Some(v) = std::fs::read(path()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
    w.facts = v["facts"].as_bool().unwrap_or(true);
    w.news_day = v["news_day"].as_u64().unwrap_or(0).min(6) as u8;
    w.news_hour = v["news_hour"].as_u64().unwrap_or(18).min(23) as u8;
    w.fact_sent = v["fact_sent"].as_u64().unwrap_or(0) as u32;
    w.news_sent = v["news_sent"].as_u64().unwrap_or(0) as u32;
    w.days = v["days"].as_array().map(|a| a.iter().filter_map(day_from).collect()).unwrap_or_default();
}

fn save(w: &mut Week) {
    w.dirty = false;
    if fake() {
        return;
    }
    let v = json!({
        "facts": w.facts, "news_day": w.news_day, "news_hour": w.news_hour,
        "fact_sent": w.fact_sent, "news_sent": w.news_sent,
        "days": w.days.iter().map(day_to).collect::<Vec<_>>(),
    });
    let _ = std::fs::create_dir_all(crate::config::data_dir());
    let tmp = path().with_extension("tmp");
    if std::fs::write(&tmp, serde_json::to_vec(&v).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, path());
    }
}

fn map_u(m: &BTreeMap<String, u64>) -> Value {
    Value::Object(m.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<Map<_, _>>())
}

fn map_f(m: &BTreeMap<String, f64>) -> Value {
    Value::Object(m.iter().map(|(k, v)| (k.clone(), json!(v.round()))).collect::<Map<_, _>>())
}

fn day_to(d: &Day) -> Value {
    json!({
        "date": d.date, "active": d.active, "longest": d.longest, "keys": d.keys, "clicks": d.clicks, "mouse_mm": d.mouse_mm,
        "keys_h": d.keys_h.to_vec(), "last_min": d.last_min, "night_min": d.night_min,
        "apps": map_u(&d.apps), "cpu_apps": map_f(&d.cpu_apps),
        "cpu_max": d.cpu_max, "gpu_max": d.gpu_max, "gpu_temp_max": d.gpu_temp_max, "gpu_temp_at": d.gpu_temp_at, "gpu_hot": d.gpu_hot,
        "ram_hi": d.ram_hi, "ram_n": d.ram_n, "down": d.down, "up": d.up,
        "games": map_u(&d.games), "fps_sum": d.fps_sum.round(), "fps_secs": d.fps_secs,
        "cleaned": d.cleaned, "fleas": d.fleas, "fixes": d.fixes,
    })
}

fn day_from(v: &Value) -> Option<Day> {
    let u = |k: &str| v[k].as_u64().unwrap_or(0);
    let f = |k: &str| v[k].as_f64().unwrap_or(0.0);
    let mut keys_h = [0u64; 24];
    for (i, x) in v["keys_h"].as_array().into_iter().flatten().take(24).enumerate() {
        keys_h[i] = x.as_u64().unwrap_or(0);
    }
    let mu = |k: &str| v[k].as_object().map(|o| o.iter().map(|(a, b)| (a.clone(), b.as_u64().unwrap_or(0))).collect()).unwrap_or_default();
    Some(Day {
        date: v["date"].as_u64()? as u32,
        active: u("active"),
        longest: u("longest"),
        keys: u("keys"),
        clicks: u("clicks"),
        mouse_mm: u("mouse_mm"),
        keys_h,
        last_min: v["last_min"].as_u64().map(|x| x as u32),
        night_min: v["night_min"].as_u64().map(|x| x as u32),
        apps: mu("apps"),
        cpu_apps: v["cpu_apps"].as_object().map(|o| o.iter().map(|(a, b)| (a.clone(), b.as_f64().unwrap_or(0.0))).collect()).unwrap_or_default(),
        cpu_max: f("cpu_max") as f32,
        gpu_max: f("gpu_max") as f32,
        gpu_temp_max: f("gpu_temp_max") as f32,
        gpu_temp_at: u("gpu_temp_at") as u32,
        gpu_hot: u("gpu_hot"),
        ram_hi: u("ram_hi"),
        ram_n: u("ram_n"),
        down: u("down"),
        up: u("up"),
        games: mu("games"),
        fps_sum: f("fps_sum"),
        fps_secs: u("fps_secs"),
        cleaned: u("cleaned"),
        fleas: u("fleas"),
        fixes: u("fixes"),
    })
}

// ---------------------------------------------------------------- даты

/// ГГГГММДД → дни от 1970-01-01.
pub fn day_num(date: u32) -> i64 {
    let (y, m, d) = ((date / 10000) as i64, ((date / 100) % 100) as i64, (date % 100) as i64);
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// Дни от 1970-01-01 → ГГГГММДД.
pub fn from_day_num(n: i64) -> u32 {
    let z = n + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    (y * 10000 + m * 100 + d) as u32
}

/// 0 — понедельник … 6 — воскресенье.
fn weekday_mon(date: u32) -> usize {
    // 1970-01-01 — четверг
    (day_num(date) + 3).rem_euclid(7) as usize
}

const DAYS_IN: [&str; 7] = ["в понедельник", "во вторник", "в среду", "в четверг", "в пятницу", "в субботу", "в воскресенье"];
const DAYS_ON: [&str; 7] = ["на понедельник", "на вторник", "на среду", "на четверг", "на пятницу", "на субботу", "на воскресенье"];
pub const DAY_NAMES: [&str; 7] = ["воскресенье", "понедельник", "вторник", "среда", "четверг", "пятница", "суббота"];
const MONTHS: [&str; 12] = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];

fn day_month(date: u32) -> String {
    format!("{} {}", date % 100, MONTHS[(((date / 100) % 100) as usize).clamp(1, 12) - 1])
}

// ---------------------------------------------------------------- слова и числа

fn count(n: u64, one: &str, few: &str, many: &str) -> String {
    let w = match (n % 10, n % 100) {
        (1, x) if x != 11 => one,
        (2..=4, x) if !(12..=14).contains(&x) => few,
        _ => many,
    };
    format!("{} {w}", big(n))
}

/// 48210 → «48 210».
fn big(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    out
}

/// «3 ч 10 мин», «45 мин».
pub fn dur(secs: u64) -> String {
    let (h, m) = (secs / 3600, (secs % 3600) / 60);
    match (h, m) {
        (0, m) => format!("{m} мин"),
        (h, 0) => format!("{h} ч"),
        (h, m) => format!("{h} ч {m} мин"),
    }
}

/// «350 м», «1,2 км».
fn dist(mm: u64) -> String {
    let m = mm / 1000;
    if m < 1000 {
        format!("{m} м")
    } else {
        format!("{:.1} км", m as f64 / 1000.0).replace('.', ",")
    }
}

fn hm(min: u32) -> String {
    format!("{}:{:02}", min / 60, min % 60)
}

/// «+12%» / «−8%» к прошлому.
fn diff(now: u64, before: u64) -> Option<String> {
    if before < 1 || now == 0 {
        return None;
    }
    let p = (now as f64 / before as f64 - 1.0) * 100.0;
    if p.abs() < 5.0 {
        return Some("столько же".into());
    }
    Some(if p > 0.0 { format!("на {:.0}% больше", p) } else { format!("на {:.0}% меньше", -p) })
}

// ---------------------------------------------------------------- факт дня

/// Один факт о сегодняшнем дне. Каждый день начинаем с другого.
fn evening_fact(d: &Day, date: u32) -> Option<String> {
    let facts: Vec<Option<String>> = vec![
        (d.mouse_mm >= 50_000).then(|| {
            let fields = d.mouse_mm / 105_000;
            if fields >= 2 {
                format!("Сегодня ты намотал мышкой {} — это {}", dist(d.mouse_mm), count(fields, "футбольное поле", "футбольных поля", "футбольных полей"))
            } else {
                format!("Сегодня ты намотал мышкой {}", dist(d.mouse_mm))
            }
        }),
        (d.keys >= 1000).then(|| format!("Сегодня ты нажал клавиши {} — это примерно {}", count(d.keys, "раз", "раза", "раз"), count(d.keys / 6, "слово", "слова", "слов"))),
        (d.active >= 1800).then(|| format!("Сегодня ты провёл за компьютером {}", dur(d.active))),
        d.apps.iter().max_by_key(|(_, s)| **s).filter(|(_, s)| **s >= 1200).map(|(a, s)| format!("Больше всего сегодня — {a}: {}", dur(*s))),
        (d.longest >= 2 * 3600).then(|| format!("Самый долгий заход без перерыва сегодня — {}", dur(d.longest))),
        (d.clicks >= 500).then(|| format!("Сегодня ты кликнул мышкой {}", count(d.clicks, "раз", "раза", "раз"))),
        (d.fps_secs >= 900).then(|| format!("Сегодня ты играл {}, в среднем {:.0} кадров в секунду", dur(d.fps_secs), d.fps_sum / d.fps_secs as f64)),
        (d.gpu_temp_max >= 60.0).then(|| format!("Самая горячая минута — {}: видеокарта {:.0}°C", hm(d.gpu_temp_at), d.gpu_temp_max)),
        (d.down >= 500 << 20).then(|| format!("Сегодня скачано {}", crate::sensors::fmt_bytes(d.down))),
    ];
    let n = facts.len();
    let start = day_num(date).rem_euclid(n as i64) as usize;
    (0..n).filter_map(|i| facts[(start + i) % n].clone()).next()
}

// ---------------------------------------------------------------- газета

#[derive(Clone, Debug, Default)]
pub struct Report {
    /// «30 ноября — 6 декабря».
    pub title: String,
    pub useful: Vec<String>,
    pub fun: Vec<String>,
    pub compare: Vec<String>,
    /// Сколько дней с данными.
    pub days: usize,
    /// Время за компьютером по дням, пн–вс, секунды.
    pub daily: [u64; 7],
    /// Большие числа: подпись, значение, изменение к прошлой неделе в % (в среднем за день).
    pub big: Vec<(&'static str, String, Option<i32>)>,
    /// Программы, где больше всего времени: имя, секунды.
    pub top: Vec<(String, u64)>,
}

/// Неделя (понедельник–воскресенье): 0 — эта, 1 — прошлая…
pub fn report(back: u32) -> Report {
    let (today, _, _) = local_now();
    let days = lock().days.clone();
    let today = if fake() { days.last().map_or(today, |d| d.date) } else { today };
    build(&days, today, back)
}

fn week_of(days: &[Day], today: u32, back: u32) -> (u32, u32, Vec<Day>) {
    let mon = day_num(today) - weekday_mon(today) as i64 - 7 * back as i64;
    let (a, b) = (from_day_num(mon), from_day_num(mon + 6));
    (a, b, days.iter().filter(|d| d.date >= a && d.date <= b).cloned().collect())
}

fn sum(w: &[Day], f: impl Fn(&Day) -> u64) -> u64 {
    w.iter().map(f).sum()
}

fn build(all: &[Day], today: u32, back: u32) -> Report {
    let (a, b, w) = week_of(all, today, back);
    let (_, _, prev) = week_of(all, today, back + 1);
    let mut r = Report { title: format!("{} — {}", day_month(a), day_month(b)), days: w.iter().filter(|d| d.active >= 300).count(), ..Default::default() };
    if r.days == 0 {
        return r;
    }
    let active = sum(&w, |d| d.active);

    // полезное
    r.useful.push(format!("За компьютером — {}, в среднем {} в день", dur(active), dur(active / r.days as u64)));
    let mut apps: BTreeMap<String, u64> = BTreeMap::new();
    for d in &w {
        for (k, v) in &d.apps {
            *apps.entry(k.clone()).or_insert(0) += v;
        }
    }
    let mut top: Vec<(String, u64)> = apps.into_iter().filter(|(_, s)| *s >= 600).collect();
    top.sort_by_key(|(_, s)| std::cmp::Reverse(*s));
    r.top = top.iter().take(4).cloned().collect();
    for d in &w {
        r.daily[weekday_mon(d.date)] += d.active;
    }
    if !top.is_empty() {
        r.useful.push(format!("Больше всего времени: {}", top.iter().take(4).map(|(a, s)| format!("{a} — {}", dur(*s))).collect::<Vec<_>>().join(", ")));
    }
    let mut cpu: BTreeMap<String, f64> = BTreeMap::new();
    for d in &w {
        for (k, v) in &d.cpu_apps {
            *cpu.entry(k.clone()).or_insert(0.0) += v;
        }
    }
    let total: f64 = cpu.values().sum();
    if let Some((name, v)) = cpu.iter().max_by(|x, y| x.1.total_cmp(y.1)).filter(|_| total > 0.0) {
        let share = v / total * 100.0;
        if share >= 15.0 {
            r.useful.push(format!("Процессор больше всех ел {name}: {:.0}% всей работы процессора", share));
        }
    }
    let fps_secs = sum(&w, |d| d.fps_secs);
    if fps_secs >= 1800 {
        let fps = w.iter().map(|d| d.fps_sum).sum::<f64>() / fps_secs as f64;
        let mut games: BTreeMap<String, u64> = BTreeMap::new();
        for d in &w {
            for (k, v) in &d.games {
                *games.entry(k.clone()).or_insert(0) += v;
            }
        }
        let fav = games.iter().max_by_key(|(_, s)| **s).map(|(g, _)| format!(", больше всего — {g}")).unwrap_or_default();
        r.useful.push(format!("Игры — {}, в среднем {:.0} кадров в секунду{fav}", dur(fps_secs), fps));
    }
    if let Some(h) = w.iter().filter(|d| d.gpu_temp_max > 0.0).max_by(|x, y| x.gpu_temp_max.total_cmp(&y.gpu_temp_max)) {
        r.useful.push(format!("Видеокарта грелась до {:.0}°C — {} в {}", h.gpu_temp_max, DAYS_IN[weekday_mon(h.date)], hm(h.gpu_temp_at)));
    }
    let tight = w.iter().filter(|d| d.ram_n >= 3600 && d.ram_hi * 2 >= d.ram_n).count();
    if tight > 0 {
        r.useful.push(format!("Памяти не хватало {}: больше половины времени занято 90% и выше", count(tight as u64, "день", "дня", "дней")));
    }
    let (down, up) = (sum(&w, |d| d.down), sum(&w, |d| d.up));
    if down > 100 << 20 {
        r.useful.push(format!("Скачано {}, отдано {}", crate::sensors::fmt_bytes(down), crate::sensors::fmt_bytes(up)));
    }

    // забавное
    let mm = sum(&w, |d| d.mouse_mm);
    if mm >= 100_000 {
        let fields = mm / 105_000;
        r.fun.push(if fields >= 1 { format!("Мышкой — {} ({})", dist(mm), count(fields, "футбольное поле", "футбольных поля", "футбольных полей")) } else { format!("Мышкой — {}", dist(mm)) });
    }
    let (keys, clicks) = (sum(&w, |d| d.keys), sum(&w, |d| d.clicks));
    if keys > 0 || clicks > 0 {
        r.fun.push(format!("Клавиш нажато — {}, кликов — {}", big(keys), big(clicks)));
    }
    if let Some((d, h, k)) = w.iter().flat_map(|d| d.keys_h.iter().enumerate().map(move |(h, k)| (d.date, h, *k))).max_by_key(|x| x.2).filter(|x| x.2 >= 300) {
        r.fun.push(format!("Больше всего печатаешь {} в {}:00 — {} за час", DAYS_IN[weekday_mon(d)], h, count(k, "нажатие", "нажатия", "нажатий")));
    }
    if let Some(d) = w.iter().max_by_key(|d| d.longest).filter(|d| d.longest >= 3600) {
        r.fun.push(format!("Самый долгий заход без перерыва — {} ({})", dur(d.longest), DAY_NAMES[(weekday_mon(d.date) + 1) % 7]));
    }
    // ночь на субботу: активность после полуночи относится к следующему дню
    if let Some(d) = w.iter().filter(|d| d.night_min.is_some()).max_by_key(|d| d.night_min) {
        r.fun.push(format!("Самая поздняя посиделка — {} в ночь {}", hm(d.night_min.unwrap_or(0)), DAYS_ON[weekday_mon(d.date)]));
    } else if let Some(d) = w.iter().filter(|d| d.last_min.is_some_and(|m| m >= 22 * 60)).max_by_key(|d| d.last_min) {
        r.fun.push(format!("Позже всего засиделся {} — до {}", DAYS_IN[weekday_mon(d.date)], hm(d.last_min.unwrap_or(0))));
    }
    let (cleaned, fleas, fixes) = (sum(&w, |d| d.cleaned), sum(&w, |d| d.fleas), sum(&w, |d| d.fixes));
    let mut cat = Vec::new();
    if cleaned > 0 {
        cat.push(format!("убрал {} мусора", crate::sensors::fmt_bytes(cleaned)));
    }
    if fleas > 0 {
        cat.push(format!("нашёл {}", count(fleas, "блоху", "блохи", "блох")));
    }
    if fixes > 0 {
        cat.push(format!("исправил раскладку {}", count(fixes, "раз", "раза", "раз")));
    }
    if !cat.is_empty() {
        r.fun.push(format!("Котик за неделю: {}", cat.join(", ")));
    }

    // сравнение с прошлой неделей
    // в среднем за день: неделя может быть ещё не закончена
    let pd = prev.iter().filter(|d| d.active >= 300).count() as u64;
    let pct = |now: u64, before: u64| -> Option<i32> {
        (pd > 0 && before > 0 && now > 0).then(|| ((now as f64 / r.days as f64) / (before as f64 / pd as f64) * 100.0 - 100.0).round() as i32)
    };
    let hours = active as f64 / 3600.0;
    r.big.push(("за компьютером", if hours < 10.0 { format!("{:.1} ч", hours).replace('.', ",") } else { format!("{:.0} ч", hours) }, pct(active, sum(&prev, |d| d.active))));
    r.big.push(("клавиш нажато", if keys >= 10_000 { format!("{} тыс", keys / 1000) } else { big(keys) }, pct(keys, sum(&prev, |d| d.keys))));
    r.big.push(("мышкой", dist(mm), pct(mm, sum(&prev, |d| d.mouse_mm))));
    if fps_secs >= 600 {
        let h = fps_secs as f64 / 3600.0;
        r.big.push(("в играх", format!("{:.1} ч", h).replace('.', ","), pct(fps_secs, sum(&prev, |d| d.fps_secs))));
    } else {
        r.big.push(("кликов", big(clicks), pct(clicks, sum(&prev, |d| d.clicks))));
    }
    if pd > 0 {
        let n = r.days as u64;
        if let Some(x) = diff(active / n, sum(&prev, |d| d.active) / pd) {
            r.compare.push(format!("За компьютером — {x}"));
        }
        if let Some(x) = diff(keys / n, sum(&prev, |d| d.keys) / pd) {
            r.compare.push(format!("Нажатий — {x}"));
        }
        if let Some(x) = diff(mm / n, sum(&prev, |d| d.mouse_mm) / pd) {
            r.compare.push(format!("Мышкой — {x}"));
        }
        if let Some(x) = diff(fps_secs / n, sum(&prev, |d| d.fps_secs) / pd).filter(|_| fps_secs > 0) {
            r.compare.push(format!("Игр — {x}"));
        }
    }
    r
}

/// История за последние `n` дней (для «Здоровья ПК»).
pub fn last_days(n: usize) -> Vec<Day> {
    let w = lock();
    let k = w.days.len().saturating_sub(n);
    w.days[k..].to_vec()
}

// ---------------------------------------------------------------- проверка

fn fake_days() -> Vec<Day> {
    let (today, _, _) = local_now();
    let t = day_num(today);
    (0..14)
        .rev()
        .map(|back| {
            let date = from_day_num(t - back);
            let k = (back as u64 * 37) % 11 + 5;
            let mut d = Day {
                date,
                active: 3600 * k / 2,
                longest: 1800 * (k % 5 + 1),
                keys: 4000 * k,
                clicks: 900 * k,
                mouse_mm: 180_000 * k,
                last_min: Some(21 * 60 + (k as u32 * 7) % 60),
                night_min: (back % 6 == 2).then_some(60 + k as u32 * 5),
                cpu_max: 70.0 + k as f32,
                gpu_max: 90.0,
                gpu_temp_max: 70.0 + k as f32 * 2.0,
                gpu_temp_at: 21 * 60 + 14,
                ram_n: 3600 * k / 2,
                ram_hi: if back < 7 && back % 2 == 0 { 3600 * k / 3 } else { 0 },
                down: (k << 30) / 3,
                up: (k << 30) / 30,
                fps_secs: if back % 3 == 0 { 3600 } else { 0 },
                fps_sum: if back % 3 == 0 { 3600.0 * 95.0 } else { 0.0 },
                cleaned: if back == 3 { 3 << 30 } else { 0 },
                fleas: (back == 5) as u64,
                fixes: k,
                ..Default::default()
            };
            d.keys_h[23] = 2000 + k * 100;
            d.keys_h[14] = 1500;
            d.apps.insert("Firefox".into(), 3600 * k / 4);
            d.apps.insert("Visual Studio Code".into(), 3600 * k / 6);
            d.apps.insert("Telegram".into(), 900 * k / 2);
            d.cpu_apps.insert("Firefox".into(), 40_000.0);
            d.cpu_apps.insert("Steam".into(), 12_000.0);
            if d.fps_secs > 0 {
                d.games.insert("Cyberpunk 2077".into(), 3600);
            }
            d
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for n in [0i64, 59, 365, 19_000, 20_791] {
            assert_eq!(day_num(from_day_num(n)), n);
        }
        assert_eq!(from_day_num(day_num(20261204) + 1), 20261205);
        assert_eq!(from_day_num(day_num(20261231) + 1), 20270101);
        // 4 декабря 2026 — пятница
        assert_eq!(weekday_mon(20261204), 4);
        assert_eq!(big(48210), "48\u{a0}210");
        assert_eq!(dist(1_234_000), "1,2 км");
        assert_eq!(dur(3 * 3600 + 600), "3 ч 10 мин");
    }

    #[test]
    fn day_json_round_trip() {
        let d = fake_days().pop().unwrap();
        assert_eq!(day_from(&day_to(&d)), Some(d));
    }

    #[test]
    fn report_from_fake_weeks() {
        let days = fake_days();
        let today = days.last().unwrap().date;
        let r = build(&days, today, 0);
        assert!(r.days > 0 && !r.useful.is_empty() && !r.fun.is_empty(), "{r:?}");
        let last = build(&days, today, 1);
        assert_eq!(last.days, 7, "{last:?}");
        assert!(!last.compare.is_empty() || build(&days, today, 2).days == 0);
        for line in r.useful.iter().chain(&r.fun).chain(&r.compare) {
            println!("{line}");
        }
        let f = evening_fact(days.last().unwrap(), today).unwrap();
        println!("факт: {f}");
    }
}
