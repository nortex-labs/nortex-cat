//! Погода в Telegram: утром — сводка на день («+3°, дождь с 15:00, возьми
//! зонт»), днём — «дождь примерно через 40 мин» по прогнозу Open-Meteo с шагом
//! 15 минут (без ключа). Город — тот, что выбран на странице «Котик».
//!
//! Проверка без интернета: `CLAUDECAT_WX_API=http://127.0.0.1:порт` — туда
//! вместо api.open-meteo.com.

use crate::config::City;
use crate::weather::{describe, fmt_temp};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, Instant};

fn base() -> String {
    std::env::var("CLAUDECAT_WX_API").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "https://api.open-meteo.com".into())
}

fn is_rain(c: u8) -> bool {
    matches!(c, 51..=67 | 80..=82 | 95..=99)
}

fn is_snow(c: u8) -> bool {
    matches!(c, 71..=77 | 85 | 86)
}

fn wet(c: u8) -> bool {
    is_rain(c) || is_snow(c)
}

/// «2026-12-09T14:15» → местные секунды от 1970 (как `alarm::local_now`).
pub fn local_secs(t: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| t.get(r)?.parse::<i64>().ok();
    let (y, mo, d, h, mi) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?);
    Some(crate::alarm::days_from_civil(y, mo, d) * 86400 + h * 3600 + mi * 60)
}

// ---------------------------------------------------------------- сводка на день

#[derive(Clone, Debug, PartialEq)]
pub struct Hour {
    pub hour: u32,
    pub temp: f32,
    pub prob: u8,
    pub code: u8,
    pub wind: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Day {
    pub now_temp: f32,
    pub now_code: u8,
    /// Часы от текущего до 23.
    pub hours: Vec<Hour>,
}

fn day_url(c: &City) -> String {
    format!(
        "{}/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,weather_code\
         &hourly=temperature_2m,precipitation_probability,weather_code,wind_speed_10m&forecast_days=1&timezone=auto",
        base(),
        c.lat,
        c.lon
    )
}

pub fn parse_day(text: &str, now_hour: u32) -> Option<Day> {
    let v: Value = serde_json::from_str(text).ok()?;
    let h = &v["hourly"];
    let times = h["time"].as_array()?;
    let f = |k: &str, i: usize| h[k].get(i).and_then(|x| x.as_f64());
    let mut hours = Vec::new();
    for (i, t) in times.iter().enumerate() {
        let hour: u32 = t.as_str().and_then(|s| s.get(11..13)).and_then(|s| s.parse().ok()).unwrap_or(0);
        if hour < now_hour {
            continue;
        }
        hours.push(Hour {
            hour,
            temp: f("temperature_2m", i).unwrap_or(0.0) as f32,
            prob: f("precipitation_probability", i).unwrap_or(0.0) as u8,
            code: f("weather_code", i).unwrap_or(0.0) as u8,
            wind: f("wind_speed_10m", i).unwrap_or(0.0) as f32,
        });
    }
    Some(Day { now_temp: v["current"]["temperature_2m"].as_f64()? as f32, now_code: v["current"]["weather_code"].as_u64().unwrap_or(0) as u8, hours })
}

/// Текст сводки. `morning` — «Доброе утро!» в начале.
pub fn day_text(city: &str, d: &Day, morning: bool) -> String {
    let icon = |c: u8| match c {
        95..=99 => "⛈",
        c if is_snow(c) => "🌨",
        c if is_rain(c) => "🌧",
        0 | 1 => "☀️",
        2 => "⛅",
        45 | 48 => "🌫",
        _ => "☁️",
    };
    let mut l = vec![if morning { format!("{} Доброе утро! Погода на сегодня · {city}", icon(d.now_code)) } else { format!("{} Погода на сегодня · {city}", icon(d.now_code)) }];
    // температура: сейчас, днём (12–17), вечером (21)
    let day = d.hours.iter().filter(|h| (12..=17).contains(&h.hour)).map(|h| h.temp).reduce(f32::max).filter(|m| (m - d.now_temp).abs() >= 2.0);
    let eve = d.hours.iter().find(|h| h.hour == 21).map(|h| h.temp);
    let later = match (day, eve) {
        (Some(m), Some(e)) => format!(" Днём до {}, вечером {}.", fmt_temp(m), fmt_temp(e)),
        (Some(m), None) => format!(" Днём до {}.", fmt_temp(m)),
        (None, Some(e)) => format!(" Вечером {}.", fmt_temp(e)),
        (None, None) => String::new(),
    };
    l.push(format!("Сейчас {}, {}.{later}", fmt_temp(d.now_temp), describe(d.now_code)));
    finish(l, d)
}

fn finish(mut l: Vec<String>, d: &Day) -> String {
    // осадки: часы, где они вероятны (от 50%) и прогноз мокрый
    let wet_hours: Vec<&Hour> = d.hours.iter().filter(|h| h.prob >= 50 && wet(h.code)).collect();
    if let (Some(first), Some(last)) = (wet_hours.first(), wet_hours.last()) {
        let storm = wet_hours.iter().any(|h| h.code >= 95);
        let snow = wet_hours.iter().filter(|h| is_snow(h.code)).count() * 2 > wet_hours.len();
        let prob = wet_hours.iter().map(|h| h.prob).max().unwrap_or(0);
        let what = if storm {
            "⛈ Гроза"
        } else if snow {
            "🌨 Снег"
        } else {
            "☔ Дождь"
        };
        let now_h = d.hours.first().map_or(0, |h| h.hour);
        let from = if first.hour <= now_h { "уже идёт".to_string() } else { format!("с {}:00", first.hour) };
        let to = if last.hour >= 23 { "до ночи".to_string() } else { format!("до {}:00", last.hour + 1) };
        let mut s = format!("{what} {from} {to} ({prob}%)");
        if !snow {
            s.push_str(" — возьми зонт");
        }
        s.push('.');
        l.push(s);
    } else {
        l.push("Без осадков.".into());
    }
    let wind = d.hours.iter().map(|h| h.wind).fold(0.0f32, f32::max);
    if wind >= 40.0 {
        l.push(format!("💨 Сильный ветер, до {} км/ч.", wind.round() as i32));
    }
    let min = d.hours.iter().map(|h| h.temp).fold(d.now_temp, f32::min);
    let max = d.hours.iter().map(|h| h.temp).fold(d.now_temp, f32::max);
    if min <= -10.0 {
        l.push(format!("🥶 Мороз до {} — одевайся теплее.", fmt_temp(min)));
    } else if max >= 30.0 {
        l.push(format!("🥵 Жара до {} — возьми воды.", fmt_temp(max)));
    }
    l.join("\n")
}

/// Сводка сейчас (ждёт ответа сайта; звать не из главного потока).
pub fn today(c: &City, morning: bool) -> Result<String, String> {
    let now = crate::alarm::local_now();
    let hour = (now.rem_euclid(86400) / 3600) as u32;
    let text = crate::weather::http_get(&day_url(c)).ok_or("нет связи с open-meteo.com")?;
    let d = parse_day(&text, hour).ok_or("open-meteo.com ответил непонятно")?;
    Ok(day_text(&c.name, &d, morning))
}

// ---------------------------------------------------------------- скоро дождь

/// Что начнётся и через сколько минут.
#[derive(Clone, Debug, PartialEq)]
pub struct Soon {
    pub mins: i64,
    /// «Дождь», «Ливень», «Снег», «Гроза».
    pub what: &'static str,
    pub icon: &'static str,
    /// Сколько минут подряд (до конца окна прогноза — `long`).
    pub lasts: i64,
    pub long: bool,
}

fn soon_url(c: &City) -> String {
    format!(
        "{}/v1/forecast?latitude={:.3}&longitude={:.3}&current=precipitation,weather_code\
         &minutely_15=precipitation,weather_code&forecast_minutely_15=9&timezone=auto",
        base(),
        c.lat,
        c.lon
    )
}

/// Сухо ли сейчас и что будет в ближайшие ~2 часа. Ok(None) — сухо и дальше;
/// Err — сейчас уже мокро (или ответ непонятный).
pub fn parse_soon(text: &str, now: i64) -> Result<Option<Soon>, ()> {
    let v: Value = serde_json::from_str(text).map_err(|_| ())?;
    let cur = &v["current"];
    let cur_code = cur["weather_code"].as_u64().unwrap_or(0) as u8;
    if cur["precipitation"].as_f64().unwrap_or(0.0) >= 0.1 || wet(cur_code) {
        return Err(());
    }
    let m = &v["minutely_15"];
    let times = m["time"].as_array().ok_or(())?;
    let mut slots = Vec::new();
    for (i, t) in times.iter().enumerate() {
        let Some(at) = t.as_str().and_then(local_secs) else { continue };
        // прошедшие четверти часа не считаем
        if at + 15 * 60 <= now {
            continue;
        }
        let mm = m["precipitation"].get(i).and_then(|x| x.as_f64()).unwrap_or(0.0);
        let code = m["weather_code"].get(i).and_then(|x| x.as_u64()).unwrap_or(0) as u8;
        slots.push((at, mm, code));
    }
    let is_wet = |&(_, mm, code): &(i64, f64, u8)| mm >= 0.2 || (mm > 0.0 && wet(code));
    let Some(first) = slots.iter().position(is_wet) else { return Ok(None) };
    // сейчас уже капает (текущая четверть) — не «скоро»
    if first == 0 && slots[0].0 <= now {
        return Err(());
    }
    let run: Vec<&(i64, f64, u8)> = slots[first..].iter().take_while(|s| is_wet(s)).collect();
    let long = first + run.len() == slots.len();
    let max = run.iter().map(|s| s.1).fold(0.0, f64::max);
    let (what, icon) = if run.iter().any(|s| s.2 >= 95) {
        ("Гроза", "⛈")
    } else if run.iter().filter(|s| is_snow(s.2)).count() * 2 > run.len() {
        ("Снег", "🌨")
    } else if max >= 1.5 {
        ("Ливень", "🌧")
    } else {
        ("Дождь", "🌦")
    };
    let mins = ((slots[first].0 - now).max(0) + 4) / 300 * 5;
    Ok(Some(Soon { mins: mins.max(5), what, icon, lasts: run.len() as i64 * 15, long }))
}

pub fn soon_text(city: &str, s: &Soon) -> String {
    let lasts = if s.long {
        "надолго".to_string()
    } else if s.lasts <= 30 {
        "ненадолго".to_string()
    } else if s.lasts <= 75 {
        "около часа".to_string()
    } else {
        format!("около {} ч", ((s.lasts + 15) / 60))
    };
    let tail = if s.what == "Снег" { "" } else { " Зонт не забудь, если выходишь." };
    format!("{} {} примерно через {} мин · {city}\nПохоже, {lasts}.{tail}", s.icon, s.what, s.mins)
}

// ---------------------------------------------------------------- расписание

/// Утренняя сводка ушла в этот день (местные дни от 1970) — главный поток сохранит.
static SENT_DAY: AtomicI64 = AtomicI64::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);

/// Утро ушло — в какой день (0 — ещё нет новостей).
pub fn take_sent_day() -> i64 {
    SENT_DAY.swap(0, Ordering::Relaxed)
}

/// Что помнит главный поток между проверками.
#[derive(Default)]
pub struct Watch {
    next_soon: Option<Instant>,
    next_morning: Option<Instant>,
    /// Про этот дождь уже сказали; сброс — после часа сухих проверок.
    told: bool,
    dry: u32,
}

/// До скольки ещё шлём пропущенную утреннюю сводку (компьютер включили позже).
const MORNING_UNTIL: i64 = 12 * 3600;

/// Пора ли сводке: с заданного времени до полудня (компьютер включили позже —
/// пришлём, пока утро). Время после полудня — окно три часа.
fn in_window(sec: i64, at: i64) -> bool {
    sec >= at && sec < if at < MORNING_UNTIL { MORNING_UNTIL } else { (at + 3 * 3600).min(86400) }
}

pub struct Prefs<'a> {
    pub city: Option<&'a City>,
    pub morning: bool,
    /// Минуты от полуночи.
    pub at: u32,
    /// В какой день утро уже отправлено.
    pub sent_day: i64,
    pub soon: bool,
    /// Можно писать про дождь (Telegram готов и, если просили, тебя нет).
    pub soon_ok: bool,
}

impl Watch {
    /// Раз в несколько секунд из главного потока.
    pub fn tick(&mut self, p: Prefs) {
        let Some(city) = p.city else { return };
        if !crate::telegram::ready() || BUSY.load(Ordering::Relaxed) {
            return;
        }
        let now = crate::alarm::local_now();
        let (day, sec) = (now.div_euclid(86400), now.rem_euclid(86400));
        let at = p.at as i64 * 60;
        let t = Instant::now();
        if p.morning && p.sent_day != day && in_window(sec, at) && self.next_morning.is_none_or(|n| t >= n) {
            self.next_morning = Some(t + Duration::from_secs(5 * 60));
            let c = city.clone();
            BUSY.store(true, Ordering::Relaxed);
            std::thread::spawn(move || {
                match today(&c, true) {
                    Ok(text) => {
                        crate::telegram::send(&text, crate::telegram::Kb::None);
                        SENT_DAY.store(day, Ordering::Relaxed);
                        crate::mood::note("погода: утренняя сводка ушла");
                    }
                    Err(e) => crate::mood::note(&format!("погода: утро не вышло — {e}")),
                }
                BUSY.store(false, Ordering::Relaxed);
            });
            return;
        }
        // про дождь — с 7 до 23, раз в 15 минут
        // с фальшивым сайтом (проверка) — в любой час
        let day_time = (7 * 3600..23 * 3600).contains(&sec) || std::env::var("CLAUDECAT_WX_API").is_ok();
        if !p.soon || !day_time || self.next_soon.is_some_and(|n| t < n) {
            return;
        }
        self.next_soon = Some(t + Duration::from_secs(15 * 60));
        let c = city.clone();
        let (told, ok) = (self.told, p.soon_ok);
        BUSY.store(true, Ordering::Relaxed);
        // итог проверки — в общий флажок, главный поток заберёт на следующем шаге
        std::thread::spawn(move || {
            let r = crate::weather::http_get(&soon_url(&c)).map(|text| parse_soon(&text, crate::alarm::local_now()));
            let state = match r {
                None => 0,          // нет связи — ничего не меняем
                Some(Err(())) => 2, // уже мокро
                Some(Ok(None)) => 1, // сухо
                Some(Ok(Some(s))) => {
                    if !told && s.mins <= 90 && ok {
                        crate::telegram::send(&soon_text(&c.name, &s), crate::telegram::Kb::None);
                        crate::mood::note(&format!("погода: {} через {} мин", s.what, s.mins));
                        3
                    } else {
                        2
                    }
                }
            };
            SOON_STATE.store(state, Ordering::Relaxed);
            BUSY.store(false, Ordering::Relaxed);
        });
    }

    /// Забрать итог последней проверки дождя.
    pub fn collect(&mut self) {
        match SOON_STATE.swap(0, Ordering::Relaxed) {
            1 => {
                self.dry += 1;
                if self.dry >= 4 {
                    self.told = false;
                }
            }
            2 => self.dry = 0,
            3 => {
                self.told = true;
                self.dry = 0;
            }
            _ => {}
        }
    }
}

static SOON_STATE: std::sync::atomic::AtomicI64 = AtomicI64::new(0);

/// «погода в 7:30» → минуты от полуночи.
pub fn parse_at(text: &str) -> Option<u32> {
    let t = text.trim().to_lowercase();
    let rest = t.strip_prefix("погода в ").or_else(|| t.strip_prefix("погода утром в ")).or_else(|| t.strip_prefix("/weather "))?;
    let rest = rest.trim().trim_end_matches('.');
    let (h, m) = match rest.split_once([':', '.']) {
        Some((h, m)) => (h.trim().parse::<u32>().ok()?, m.trim().parse::<u32>().ok()?),
        None => (rest.parse::<u32>().ok()?, 0),
    };
    (h < 24 && m < 60).then_some(h * 60 + m)
}

pub fn fmt_at(at: u32) -> String {
    format!("{}:{:02}", at / 60, at % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day_json() -> String {
        let hours: Vec<String> = (0..24).map(|h| format!("\"2026-12-09T{h:02}:00\"")).collect();
        let temp: Vec<String> = (0..24).map(|h| format!("{}", if h < 12 { 2 + h / 3 } else if h < 18 { 7 } else { 1 })).collect();
        let prob: Vec<String> = (0..24).map(|h| if (15..18).contains(&h) { "80" } else { "10" }.to_string()).collect();
        let code: Vec<String> = (0..24).map(|h| if (15..18).contains(&h) { "61" } else { "3" }.to_string()).collect();
        let wind: Vec<String> = (0..24).map(|_| "12".to_string()).collect();
        format!(
            r#"{{"current":{{"temperature_2m":3.2,"weather_code":3}},"hourly":{{"time":[{}],"temperature_2m":[{}],"precipitation_probability":[{}],"weather_code":[{}],"wind_speed_10m":[{}]}}}}"#,
            hours.join(","),
            temp.join(","),
            prob.join(","),
            code.join(","),
            wind.join(",")
        )
    }

    #[test]
    fn morning_summary() {
        let d = parse_day(&day_json(), 8).unwrap();
        assert_eq!(d.hours.first().unwrap().hour, 8);
        let t = day_text("Киев", &d, true);
        assert!(t.starts_with("☁️ Доброе утро! Погода на сегодня · Киев"), "{t}");
        assert!(t.contains("Сейчас +3°, пасмурно. Днём до +7°, вечером +1°."), "{t}");
        assert!(t.contains("☔ Дождь с 15:00 до 18:00 (80%) — возьми зонт."), "{t}");
        // вечером, когда дождь уже прошёл
        let d = parse_day(&day_json(), 19).unwrap();
        let t = day_text("Киев", &d, false);
        assert!(t.contains("Без осадков.") && t.contains("Вечером +1°."), "{t}");
    }

    fn soon_json(cur_mm: f64, mm: &[f64], codes: &[u8]) -> String {
        let times: Vec<String> = (0..mm.len()).map(|i| format!("\"2026-12-09T{:02}:{:02}\"", 14 + (i * 15) / 60, (i * 15) % 60)).collect();
        format!(
            r#"{{"current":{{"precipitation":{cur_mm},"weather_code":3}},"minutely_15":{{"time":[{}],"precipitation":{:?},"weather_code":{:?}}}}}"#,
            times.join(","),
            mm,
            codes
        )
    }

    #[test]
    fn rain_soon() {
        let now = local_secs("2026-12-09T14:05").unwrap();
        // сухо, дождь с 14:45 на час
        let j = soon_json(0.0, &[0.0, 0.0, 0.0, 0.4, 0.6, 0.5, 0.3, 0.0, 0.0], &[3, 3, 3, 61, 61, 61, 61, 3, 3]);
        let s = parse_soon(&j, now).unwrap().unwrap();
        assert_eq!((s.mins, s.what, s.lasts, s.long), (40, "Дождь", 60, false));
        assert_eq!(soon_text("Киев", &s), "🌦 Дождь примерно через 40 мин · Киев\nПохоже, около часа. Зонт не забудь, если выходишь.");
        // уже идёт
        assert!(parse_soon(&soon_json(0.5, &[0.5; 9], &[61; 9]), now).is_err());
        // сухо дальше
        assert_eq!(parse_soon(&soon_json(0.0, &[0.0; 9], &[2; 9]), now), Ok(None));
        // снег до конца окна
        let j = soon_json(0.0, &[0.0, 0.0, 0.3, 0.3, 0.3, 0.3, 0.3, 0.3, 0.3], &[3, 3, 73, 73, 73, 73, 73, 73, 73]);
        let s = parse_soon(&j, now).unwrap().unwrap();
        assert_eq!((s.mins, s.what, s.long), (25, "Снег", true));
    }

    #[test]
    fn morning_time_phrase() {
        assert_eq!(parse_at("Погода в 7:30"), Some(450));
        assert_eq!(parse_at("погода в 9"), Some(540));
        assert_eq!(parse_at("погода в 25"), None);
        assert_eq!(parse_at("через 20 мин чай"), None);
        assert_eq!(fmt_at(450), "7:30");
        // утро — до полудня; день и вечер — три часа
        assert!(in_window(9 * 3600, 8 * 3600) && !in_window(12 * 3600, 8 * 3600));
        assert!(in_window(13 * 3600 + 60, 13 * 3600) && !in_window(16 * 3600, 13 * 3600) && !in_window(12 * 3600, 13 * 3600));
        assert!(in_window(23 * 3600 + 59 * 60, 23 * 3600 + 30 * 60));
    }
}
