//! Погода с open-meteo.com: без ключа и регистрации. Город ищется там же
//! (geocoding-api.open-meteo.com). Запросы идут в отдельном потоке, чтобы
//! медленный интернет не подвешивал котика. Котик спрашивает погоду раз в
//! полчаса и только если ты сам выбрал город.

use crate::config::City;
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub struct Weather {
    /// °C
    pub temp: f32,
    /// Код погоды WMO.
    pub code: u8,
    pub is_day: bool,
    /// Самый «мокрый» код погоды в ближайшие 3 часа и вероятность осадков.
    pub soon_code: u8,
    pub soon_prob: u8,
    /// Ветер, км/ч.
    pub wind: f32,
}

/// Небо по слову (для проверки тестовым котиком).
pub fn sky_from_code(s: &str) -> Option<crate::scene::Sky> {
    use crate::scene::Sky::*;
    Some(match s {
        "sun" => Sun,
        "moon" => Moon,
        "clouds" => Clouds,
        "rain" => Rain,
        "downpour" => Downpour,
        "storm" => Storm,
        "snow" => Snow,
        "fog" => Fog,
        _ => return None,
    })
}

impl Weather {
    /// «+3°, пасмурно»
    pub fn line(&self) -> String {
        format!("{}, {}", fmt_temp(self.temp), describe(self.code))
    }

    pub fn storm(&self) -> bool {
        self.code >= 95 || self.soon_code >= 95
    }

    pub fn snow(&self) -> bool {
        is_snow(self.code)
    }

    /// Дождь сейчас или скоро (вероятность от 60%).
    pub fn rain(&self) -> bool {
        is_rain(self.code) || (is_rain(self.soon_code) && self.soon_prob >= 60)
    }

    /// Мир над котиком: что сейчас на улице.
    pub fn world(&self) -> crate::scene::World {
        use crate::scene::Sky;
        let sky = match self.code {
            95..=99 => Sky::Storm,
            65 | 67 | 81 | 82 => Sky::Downpour,
            c if is_rain(c) => Sky::Rain,
            c if is_snow(c) => Sky::Snow,
            45 | 48 => Sky::Fog,
            2 | 3 => Sky::Clouds,
            _ if self.is_day => Sky::Sun,
            _ => Sky::Moon,
        };
        crate::scene::World { sky: Some(sky), wind: self.wind >= WINDY, ..Default::default() }
    }

    /// Ясно или малооблачно, тепло, но не жарко, и светло.
    pub fn nice(&self) -> bool {
        self.code <= 2 && (15.0..=27.0).contains(&self.temp) && self.is_day
    }
}

/// С какого ветра (км/ч) над котиком видно ветер.
pub const WINDY: f32 = 25.0;

fn is_rain(code: u8) -> bool {
    matches!(code, 51..=67 | 80..=82)
}

fn is_snow(code: u8) -> bool {
    matches!(code, 71..=77 | 85 | 86)
}

pub fn fmt_temp(t: f32) -> String {
    let r = t.round() as i32;
    if r > 0 {
        format!("+{r}°")
    } else if r < 0 {
        format!("−{}°", -r)
    } else {
        "0°".into()
    }
}

/// Код погоды WMO → слова.
pub fn describe(code: u8) -> &'static str {
    match code {
        0 => "ясно",
        1 => "малооблачно",
        2 => "облачно",
        3 => "пасмурно",
        45 | 48 => "туман",
        51..=57 => "морось",
        61..=67 => "дождь",
        71..=77 => "снег",
        80..=82 => "ливень",
        85 | 86 => "снегопад",
        95..=99 => "гроза",
        _ => "непонятно",
    }
}

// ---------------------------------------------------------------- интернет

/// GET по https через WinInet (есть в любой Windows). Ответ — текст или None.
pub fn http_get(url: &str) -> Option<String> {
    use windows_sys::Win32::Networking::WinInet::*;
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    unsafe {
        let agent = wide("NortexCat");
        let net = InternetOpenW(agent.as_ptr(), INTERNET_OPEN_TYPE_PRECONFIG, std::ptr::null(), std::ptr::null(), 0);
        if net.is_null() {
            return None;
        }
        let ms: u32 = 10_000;
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT, INTERNET_OPTION_SEND_TIMEOUT] {
            InternetSetOptionW(net, opt, &ms as *const u32 as _, 4);
        }
        let u = wide(url);
        let flags = INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_COOKIES | INTERNET_FLAG_NO_UI;
        let req = InternetOpenUrlW(net, u.as_ptr(), std::ptr::null(), 0, flags, 0);
        let mut body = Vec::new();
        if !req.is_null() {
            let mut buf = [0u8; 8192];
            loop {
                let mut n = 0u32;
                if InternetReadFile(req, buf.as_mut_ptr() as _, buf.len() as u32, &mut n) == 0 || n == 0 {
                    break;
                }
                body.extend_from_slice(&buf[..n as usize]);
                if body.len() > 1 << 20 {
                    break;
                }
            }
            InternetCloseHandle(req);
        }
        InternetCloseHandle(net);
        (!body.is_empty()).then(|| String::from_utf8_lossy(&body).into_owned())
    }
}

pub fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Поиск города по названию: до 5 вариантов.
pub fn search(name: &str) -> Result<Vec<City>, String> {
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=5&language=ru&format=json",
        urlencode(name.trim())
    );
    let text = http_get(&url).ok_or("Нет связи с open-meteo.com")?;
    Ok(parse_cities(&text))
}

pub fn parse_cities(text: &str) -> Vec<City> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    v["results"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| {
                    let name = r["name"].as_str()?.to_string();
                    let mut parts = vec![name.clone()];
                    for k in ["admin1", "country"] {
                        if let Some(x) = r[k].as_str().filter(|x| !x.is_empty() && !parts.iter().any(|p| p == x)) {
                            parts.push(x.to_string());
                        }
                    }
                    Some(City { name, full: parts.join(", "), lat: r["latitude"].as_f64()?, lon: r["longitude"].as_f64()? })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Погода сейчас и на ближайшие 3 часа.
pub fn fetch(c: &City) -> Option<Weather> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}\
         &current=temperature_2m,weather_code,is_day,wind_speed_10m&hourly=precipitation_probability,weather_code\
         &forecast_hours=3&timezone=auto",
        c.lat, c.lon
    );
    parse_weather(&http_get(&url)?)
}

pub fn parse_weather(text: &str) -> Option<Weather> {
    let v: Value = serde_json::from_str(text).ok()?;
    let cur = &v["current"];
    let codes: Vec<u8> = v["hourly"]["weather_code"].as_array().map(|a| a.iter().filter_map(|c| c.as_u64()).map(|c| c as u8).collect()).unwrap_or_default();
    let probs = v["hourly"]["precipitation_probability"].as_array();
    // «мокрее» всего: гроза > снег > дождь > остальное
    let wet = |c: u8| if c >= 95 { 4 } else if is_snow(c) { 3 } else if is_rain(c) { 2 } else { 0 };
    let soon_code = codes.iter().copied().max_by_key(|&c| wet(c)).unwrap_or(0);
    Some(Weather {
        temp: cur["temperature_2m"].as_f64()? as f32,
        code: cur["weather_code"].as_u64()? as u8,
        is_day: cur["is_day"].as_u64().unwrap_or(1) == 1,
        soon_code,
        soon_prob: probs.map_or(0, |a| a.iter().filter_map(|p| p.as_u64()).max().unwrap_or(0) as u8),
        wind: cur["wind_speed_10m"].as_f64().unwrap_or(0.0) as f32,
    })
}

// ---------------------------------------------------------------- раз в полчаса

const EVERY: Duration = Duration::from_secs(30 * 60);
const RETRY: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
struct Shared {
    busy: bool,
    weather: Option<(City, Weather)>,
}

/// Фоновое обновление погоды.
#[derive(Default)]
pub struct Service {
    shared: Arc<Mutex<Shared>>,
    asked: Option<(City, Instant)>,
}

impl Service {
    /// Раз в несколько секунд: пора ли спросить погоду. Сменился город — спрашиваем сразу.
    pub fn tick(&mut self, city: Option<&City>, online: bool) {
        let Some(city) = city else {
            self.asked = None;
            if let Ok(mut s) = self.shared.lock() {
                s.weather = None;
            }
            return;
        };
        let have = self.latest().is_some();
        let due = match &self.asked {
            Some((c, t)) if c == city => t.elapsed() >= if have { EVERY } else { RETRY },
            _ => true,
        };
        if !due || !online {
            return;
        }
        let Ok(mut s) = self.shared.lock() else { return };
        if s.busy {
            return;
        }
        s.busy = true;
        drop(s);
        self.asked = Some((city.clone(), Instant::now()));
        let (shared, city) = (self.shared.clone(), city.clone());
        std::thread::spawn(move || {
            let w = fetch(&city);
            if let Ok(mut s) = shared.lock() {
                s.busy = false;
                if let Some(w) = w {
                    s.weather = Some((city, w));
                }
            }
        });
    }

    /// Последняя погода для выбранного города.
    pub fn latest(&self) -> Option<Weather> {
        let s = self.shared.lock().ok()?;
        let (c, w) = s.weather.as_ref()?;
        self.asked.as_ref().filter(|(a, _)| a == c).map(|_| w.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_open_meteo() {
        let w = parse_weather(
            r#"{"current":{"temperature_2m":-2.6,"weather_code":3,"is_day":0},
               "hourly":{"precipitation_probability":[10,65,80],"weather_code":[3,61,71]}}"#,
        )
        .unwrap();
        assert_eq!(w.line(), "−3°, пасмурно");
        assert_eq!((w.soon_code, w.soon_prob), (71, 80));
        assert!(!w.rain() && !w.storm() && !w.nice());
        let cities = parse_cities(
            r#"{"results":[{"name":"Киев","latitude":50.45,"longitude":30.52,"country":"Украина","admin1":"Киев"},
                           {"name":"Kyiv","latitude":1.0}]}"#,
        );
        assert_eq!(cities.len(), 1);
        assert_eq!(cities[0].full, "Киев, Украина");
        assert_eq!(urlencode("Киев 1"), "%D0%9A%D0%B8%D0%B5%D0%B2%201");
    }

    #[test]
    fn world_over_the_cat() {
        use crate::scene::Sky;
        let w = |code: u8, is_day: bool, wind: f32| Weather { temp: 5.0, code, is_day, soon_code: code, soon_prob: 0, wind }.world();
        assert_eq!(w(0, true, 5.0).sky, Some(Sky::Sun));
        assert_eq!(w(1, false, 5.0).sky, Some(Sky::Moon));
        assert_eq!(w(3, true, 5.0).sky, Some(Sky::Clouds));
        assert_eq!(w(61, true, 5.0).sky, Some(Sky::Rain));
        assert_eq!(w(82, true, 5.0).sky, Some(Sky::Downpour));
        assert_eq!(w(95, true, 5.0).sky, Some(Sky::Storm));
        assert_eq!(w(73, true, 5.0).sky, Some(Sky::Snow));
        assert_eq!(w(45, true, 5.0).sky, Some(Sky::Fog));
        assert!(!w(0, true, 10.0).wind && w(0, true, 40.0).wind);
        // ясная ночь неподвижна; солнце (лучи), тучи (дышат), дождь и ветер — в движении
        assert!(!w(1, false, 5.0).moving() && w(0, true, 5.0).moving() && w(61, true, 5.0).moving() && w(1, false, 40.0).moving());
        let v = parse_weather(r#"{"current":{"temperature_2m":1,"weather_code":0,"is_day":1,"wind_speed_10m":31.5}}"#).unwrap();
        assert_eq!(v.wind, 31.5);
    }

    /// Живой запрос: cargo test live_weather -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_weather() {
        let t = Instant::now();
        let cities = search("Лондон").unwrap();
        println!("{:?} за {:?}", cities.first(), t.elapsed());
        println!("{:?}", cities.first().and_then(fetch).map(|w| w.line()));
    }
}
