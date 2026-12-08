//! «Будильник»: таймеры, будильники и напоминания, заданные фразой.
//!
//! Фразу разбирает сам котик, без нейросети: «через 20 мин чай»,
//! «в 18:00 созвон», «каждый час вода», «завтра в 9 позвонить».
//!
//! Время хранится как «местные секунды» — секунды от 1970 года по часам
//! на стене (без часового пояса): «в 9» — это 9 по твоим часам, даже если
//! Windows перевела время.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// «через 20 мин» — котик ворчит.
    Timer,
    /// «в 18:00», «завтра в 9» — котик машет лапой и разбрасывает «!».
    Alarm,
    /// «каждый час» — котик идёт к курсору.
    Remind,
}

impl Kind {
    pub fn code(self) -> &'static str {
        match self {
            Kind::Timer => "timer",
            Kind::Alarm => "alarm",
            Kind::Remind => "remind",
        }
    }

    pub fn from_code(s: &str) -> Option<Kind> {
        match s {
            "timer" => Some(Kind::Timer),
            "alarm" => Some(Kind::Alarm),
            "remind" => Some(Kind::Remind),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Timer => "Таймер",
            Kind::Alarm => "Будильник",
            Kind::Remind => "Напоминание",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub kind: Kind,
    pub label: String,
    /// Когда сработает (местные секунды).
    pub at: i64,
    /// Повтор, секунд (0 — один раз).
    pub every: i64,
    /// С какой длительности начинался таймер (для «Таймер на 20 мин»).
    pub span: i64,
}

impl Item {
    /// Что написать под названием, пока звенит.
    pub fn ring_sub(&self) -> String {
        match self.kind {
            Kind::Timer => format!("Таймер на {} закончился", fmt_span(self.span)),
            Kind::Alarm => format!("Будильник на {}", hm(self.at)),
            Kind::Remind => format!("Напоминание {}", every_text(self.every, self.at)),
        }
    }

    /// Когда сработает — для списка.
    pub fn when(&self, now: i64) -> String {
        let left = (self.at - now).max(0);
        match self.kind {
            Kind::Timer => format!("через {} · в {}", fmt_span(left.max(1)), hm(self.at)),
            Kind::Alarm => day_hm(self.at, now),
            Kind::Remind => format!("{} · следующее {}", every_text(self.every, self.at), day_hm(self.at, now)),
        }
    }

    /// Следующий раз после `now` (для повторов).
    pub fn advance(&mut self, now: i64) {
        if self.every > 0 {
            while self.at <= now {
                self.at += self.every;
            }
        }
    }
}

// ---------------------------------------------------------------- время

/// Сейчас по местным часам, в секундах от 1970 года.
pub fn local_now() -> i64 {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    let t: windows_sys::Win32::Foundation::SYSTEMTIME = t;
    days_from_civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 86400
        + t.wHour as i64 * 3600
        + t.wMinute as i64 * 60
        + t.wSecond as i64
}

/// Дни от 1970-01-01 (алгоритм Говарда Хиннанта).
pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// (год, месяц, день) из дней от 1970-01-01.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

const MONTHS: [&str; 12] = [
    "января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря",
];

/// «18:05»
pub fn hm(t: i64) -> String {
    let s = t.rem_euclid(86400);
    format!("{}:{:02}", s / 3600, s / 60 % 60)
}

/// «сегодня в 18:00», «завтра в 9:00», «28 ноября в 9:00».
pub fn day_hm(t: i64, now: i64) -> String {
    let (d, today) = (t.div_euclid(86400), now.div_euclid(86400));
    match d - today {
        0 => format!("сегодня в {}", hm(t)),
        1 => format!("завтра в {}", hm(t)),
        2 => format!("послезавтра в {}", hm(t)),
        _ => {
            let (_, m, day) = civil_from_days(d);
            format!("{day} {} в {}", MONTHS[(m - 1) as usize], hm(t))
        }
    }
}

/// «20 мин», «1 ч 30 мин», «45 с», «2 дн.»
pub fn fmt_span(s: i64) -> String {
    let (d, h, m, sec) = (s / 86400, s / 3600 % 24, s / 60 % 60, s % 60);
    let mut parts = Vec::new();
    if d > 0 {
        parts.push(format!("{d} дн."));
    }
    if h > 0 {
        parts.push(format!("{h} ч"));
    }
    if m > 0 {
        parts.push(format!("{m} мин"));
    }
    if sec > 0 && d == 0 && h == 0 {
        parts.push(format!("{sec} с"));
    }
    if parts.is_empty() {
        "0 с".into()
    } else {
        parts.join(" ")
    }
}

/// «каждый час», «каждые 30 мин», «каждый день в 9:00».
fn every_text(every: i64, at: i64) -> String {
    match every {
        3600 => "каждый час".into(),
        86400 => format!("каждый день в {}", hm(at)),
        604800 => format!("каждую неделю в {}", hm(at)),
        60 => "каждую минуту".into(),
        e => format!("каждые {}", fmt_span(e)),
    }
}

// ---------------------------------------------------------------- разбор фразы

/// Что получилось из фразы (без id).
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    pub kind: Kind,
    pub label: String,
    pub at: i64,
    pub every: i64,
    pub span: i64,
}

pub const EXAMPLES: &str = "«через 20 мин чай», «в 18:00 созвон», «каждый час вода», «завтра в 9 позвонить»";

fn number(t: &str) -> Option<f64> {
    if let Ok(v) = t.replace(',', ".").parse::<f64>() {
        return (v.is_finite() && v >= 0.0).then_some(v);
    }
    Some(match t {
        "один" | "одну" | "одна" | "одно" => 1.0,
        "два" | "две" | "пару" | "пара" => 2.0,
        "три" => 3.0,
        "четыре" => 4.0,
        "пять" => 5.0,
        "шесть" => 6.0,
        "семь" => 7.0,
        "восемь" => 8.0,
        "девять" => 9.0,
        "десять" => 10.0,
        "пятнадцать" => 15.0,
        "двадцать" => 20.0,
        "тридцать" => 30.0,
        "сорок" => 40.0,
        "пятьдесят" => 50.0,
        "полтора" | "полторы" => 1.5,
        _ => return None,
    })
}

/// Единица времени после числа: секунд в ней.
fn unit(t: &str) -> Option<i64> {
    Some(match t {
        "с" | "сек" | "секунд" | "секунду" | "секунды" | "секунда" => 1,
        "м" | "мин" | "минут" | "минуту" | "минуты" | "минута" | "минутку" | "минуток" => 60,
        "ч" | "час" | "часа" | "часов" | "часик" | "часика" => 3600,
        "д" | "дн" | "день" | "дня" | "дней" | "сутки" | "суток" => 86400,
        "неделю" | "недели" | "недель" | "неделя" | "нед" => 604800,
        _ => return None,
    })
}

/// Единица, которую можно сказать без числа: «через час», «каждую минуту».
fn bare_unit(t: &str) -> Option<i64> {
    Some(match t {
        "секунду" => 1,
        "минуту" | "минутку" => 60,
        "час" | "часик" => 3600,
        "день" | "сутки" => 86400,
        "неделю" => 604800,
        "полчаса" => 1800,
        "полминуты" => 30,
        _ => return None,
    })
}

/// Длительность с позиции `i`: «20 мин», «1 час 30 минут», «полчаса».
/// Возвращает секунды и сколько слов съела.
fn duration(w: &[String], i: usize) -> Option<(i64, usize)> {
    let mut total = 0.0;
    let mut j = i;
    loop {
        let t = w.get(j)?.as_str();
        let got = if let Some(s) = bare_unit(t) {
            Some((s as f64, 1))
        } else if let (Some(n), Some(u)) = (number(t), w.get(j + 1).and_then(|u| unit(u))) {
            Some((n * u as f64, 2))
        } else {
            None
        };
        match got {
            Some((s, n)) => {
                total += s;
                j += n;
                // «1 час и 30 минут»
                if w.get(j).is_some_and(|t| t == "и") && w.get(j + 1).is_some_and(|t| number(t).is_some() || bare_unit(t).is_some()) {
                    j += 1;
                }
            }
            None if j > i => break,
            None => return None,
        }
        if w.get(j).is_none() {
            break;
        }
    }
    Some((total.round() as i64, j - i))
}

/// Время суток: «18:00», «9.30», «18» (только после «в»). (часы, минуты, слов)
fn clock(w: &[String], i: usize, after_v: bool) -> Option<(i64, i64, usize)> {
    let t = w.get(i)?;
    let (h, m) = if let Some((a, b)) = t.split_once([':', '.']) {
        (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?)
    } else if after_v && t.len() <= 2 {
        (t.parse::<i64>().ok()?, 0)
    } else {
        return None;
    };
    if !(0..=23).contains(&h) || !(0..=59).contains(&m) {
        return None;
    }
    // «в 9 30»
    if after_v && !t.contains([':', '.']) {
        if let Some(mm) = w.get(i + 1).filter(|s| s.len() == 2).and_then(|s| s.parse::<i64>().ok()).filter(|m| (0..=59).contains(m)) {
            return Some((h, mm, 2));
        }
    }
    Some((h, m, 1))
}

/// Слова как написаны (для названия дела).
fn words(s: &str) -> Vec<String> {
    let mut out = String::new();
    let mut prev: Option<char> = None;
    for ch in s.chars() {
        // «20мин» → «20 мин», «18:00,» → «18:00»
        if let Some(p) = prev {
            if (p.is_ascii_digit() && ch.is_alphabetic()) || (p.is_alphabetic() && ch.is_ascii_digit()) {
                out.push(' ');
            }
        }
        if ch.is_alphanumeric() || ch == ':' || ((ch == '.' || ch == ',') && prev.is_some_and(|p| p.is_ascii_digit())) {
            out.push(ch);
        } else {
            out.push(' ');
        }
        prev = Some(ch);
    }
    out.split_whitespace().map(|t| t.trim_end_matches(['.', ',']).to_string()).filter(|t| !t.is_empty()).collect()
}

/// Слова, которые к делу не относятся: «напомни мне», «поставь таймер».
const FILLER: &[&str] = &[
    "напомни", "напомнить", "напоминай", "напоминание", "мне", "поставь", "поставить", "заведи", "таймер", "будильник",
    "пожалуйста", "котик",
];

/// Число словом (как пишет распознавание речи): «восемнадцать» → 18.
fn num_word(t: &str) -> Option<u32> {
    const W: [&str; 20] = [
        "ноль", "один", "два", "три", "четыре", "пять", "шесть", "семь", "восемь", "девять", "десять", "одиннадцать",
        "двенадцать", "тринадцать", "четырнадцать", "пятнадцать", "шестнадцать", "семнадцать", "восемнадцать", "девятнадцать",
    ];
    if let Some(i) = W.iter().position(|w| *w == t) {
        return Some(i as u32);
    }
    Some(match t {
        "одну" | "одна" | "одно" => 1,
        "две" => 2,
        "двадцать" => 20,
        "тридцать" => 30,
        "сорок" => 40,
        "пятьдесят" => 50,
        _ => return None,
    })
}

/// Числа словами — в цифры: «двадцать пять» → «25», «восемнадцать ноль ноль» →
/// «18 00», «ноль пять» → «05». Возвращает слова как написаны и в нижнем регистре.
fn digits(raw: &[String], w: &[String]) -> (Vec<String>, Vec<String>) {
    let (mut r2, mut w2) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < w.len() {
        let t = w[i].replace('-', " ");
        // «ноль-ноль» пришло одним словом
        if t == "ноль ноль" {
            r2.push("00".into());
            w2.push("00".into());
            i += 1;
            continue;
        }
        let Some(n) = num_word(&w[i]) else {
            r2.push(raw[i].clone());
            w2.push(w[i].clone());
            i += 1;
            continue;
        };
        let next = w.get(i + 1).and_then(|x| num_word(x));
        let s = match (n, next) {
            (20 | 30 | 40 | 50, Some(u)) if (1..=9).contains(&u) => {
                i += 1;
                (n + u).to_string()
            }
            (0, Some(u)) if u <= 9 => {
                i += 1;
                format!("0{u}")
            }
            _ => n.to_string(),
        };
        r2.push(s.clone());
        w2.push(s);
        i += 1;
    }
    (r2, w2)
}

fn mark(used: &mut [bool], i: usize, n: usize) {
    used[i..i + n].iter_mut().for_each(|u| *u = true);
}

/// Разбирает фразу. `now` — местные секунды.
pub fn parse(text: &str, now: i64) -> Result<Parsed, String> {
    let raw = words(text);
    let w: Vec<String> = raw.iter().map(|t| t.to_lowercase().replace('ё', "е")).collect();
    let (raw, w) = digits(&raw, &w);
    if w.is_empty() {
        return Err(format!("Напиши, когда и что. Например: {EXAMPLES}"));
    }
    let mut used = vec![false; w.len()];
    let today = now.div_euclid(86400) * 86400;
    let mut found: Option<(Kind, i64, i64, i64)> = None; // (вид, когда, повтор, длительность)

    // день: сегодня / завтра / послезавтра
    let mut day: Option<i64> = None;
    for (i, t) in w.iter().enumerate() {
        let d = match t.as_str() {
            "сегодня" => 0,
            "завтра" => 1,
            "послезавтра" => 2,
            _ => continue,
        };
        day = Some(d);
        mark(&mut used[..], i, 1);
        break;
    }
    // время суток: «в 18:00», «18:00», «в 9 утра», «в полдень»
    let mut tod: Option<(i64, i64)> = None;
    for i in 0..w.len() {
        if used[i] {
            continue;
        }
        let v = w[i] == "в" || w[i] == "во" || w[i] == "к";
        // «раз в 2 часа» — это повтор, а не два часа ночи
        if v && i > 0 && w[i - 1] == "раз" {
            continue;
        }
        let at = if v { i + 1 } else { i };
        // «1.5 часа» — длительность, а не время 1:05
        if !v && w.get(at + 1).is_some_and(|u| unit(u).is_some()) {
            continue;
        }
        let got = match w.get(at).map(String::as_str) {
            Some("полдень") => Some((12, 0, 1)),
            Some("полночь") => Some((0, 0, 1)),
            _ => clock(&w, at, v),
        };
        let Some((mut h, m, n)) = got else { continue };
        let mut n = n + v as usize;
        // «в 6 часов вечера»: до двух уточнений подряд
        for _ in 0..2 {
            match w.get(i + n).map(String::as_str) {
                Some("утра") => n += 1,
                Some("дня") | Some("вечера") => {
                    if h < 12 {
                        h += 12;
                    }
                    n += 1;
                }
                Some("ночи") => {
                    if h == 12 {
                        h = 0;
                    }
                    n += 1;
                }
                Some("часов") | Some("часа") | Some("час") => n += 1,
                _ => break,
            }
        }
        mark(&mut used[..], i, n);
        tod = Some((h, m));
        break;
    }

    // повтор: «каждый час», «каждые 30 мин», «каждый день в 9», «раз в час», «ежедневно»
    for i in 0..w.len() {
        if used[i] {
            continue;
        }
        let t = w[i].as_str();
        let (start, skip) = if t.starts_with("кажд") {
            (i + 1, 1)
        } else if t == "раз" && w.get(i + 1).is_some_and(|x| x == "в") {
            (i + 2, 2)
        } else if t == "ежедневно" {
            mark(&mut used[..], i, 1);
            found = Some((Kind::Remind, 0, 86400, 0));
            break;
        } else {
            continue;
        };
        match w.get(start).map(String::as_str) {
            Some("утро") => {
                mark(&mut used[..], i, skip + 1);
                tod = tod.or(Some((9, 0)));
                found = Some((Kind::Remind, 0, 86400, 0));
            }
            Some("вечер") => {
                mark(&mut used[..], i, skip + 1);
                tod = tod.or(Some((20, 0)));
                found = Some((Kind::Remind, 0, 86400, 0));
            }
            _ => {
                if let Some((s, n)) = duration(&w, start) {
                    mark(&mut used[..], i, skip + n);
                    found = Some((Kind::Remind, 0, s, 0));
                }
            }
        }
        if found.is_some() {
            break;
        }
    }

    // через сколько: «через 20 мин», «на 20 минут», «20 мин»
    if found.is_none() && tod.is_none() && day.is_none() {
        for i in 0..w.len() {
            if used[i] {
                continue;
            }
            let lead = matches!(w[i].as_str(), "через" | "на" | "спустя");
            let Some((s, n)) = duration(&w, i + lead as usize) else { continue };
            // голое «час» без «через» — скорее слово в тексте
            if !lead && bare_unit(&w[i]).is_some() {
                continue;
            }
            mark(&mut used[..], i, n + lead as usize);
            found = Some((Kind::Timer, now + s, 0, s));
            break;
        }
    }

    let (kind, mut at, every, span) = match found {
        Some((Kind::Remind, _, every, _)) => {
            if every < 60 {
                return Err("Чаще раза в минуту котик напоминать не будет.".into());
            }
            let at = match tod {
                // «каждый день в 9»: ближайшие 9:00
                Some((h, m)) => {
                    let mut at = today + h * 3600 + m * 60;
                    while at <= now {
                        at += 86400;
                    }
                    at
                }
                None => now + every,
            };
            (Kind::Remind, at, every, 0)
        }
        Some(f) => f,
        None => {
            let (h, m, explicit) = match tod {
                Some((h, m)) => (h, m, true),
                None if day.is_some() => (9, 0, false),
                None => return Err("Не понял, когда. Напиши, например, «через 20 мин чай» или «в 18:00 созвон».".into()),
            };
            let mut at = today + day.unwrap_or(0) * 86400 + h * 3600 + m * 60;
            if day.is_none() && at <= now {
                // «в 6» в два часа дня — это 18:00, а не завтра утром
                let said_part = text.contains("утра") || text.contains("ночи");
                if explicit && (1..12).contains(&h) && !said_part && at + 12 * 3600 > now {
                    at += 12 * 3600;
                } else {
                    at += 86400;
                }
            }
            if day == Some(0) && at <= now {
                return Err(format!("Сегодня {} уже прошло.", hm(at)));
            }
            (Kind::Alarm, at, 0, 0)
        }
    };
    if kind == Kind::Timer && span < 1 {
        return Err("Таймер на ноль — это сразу. Скажи, на сколько.".into());
    }
    if at - now > 366 * 86400 {
        return Err("Так далеко котик не загадывает: не больше года.".into());
    }
    at = at.max(now + 1);

    // что осталось — это и есть дело
    let rest: Vec<usize> = (0..w.len()).filter(|&i| !used[i] && !FILLER.contains(&w[i].as_str())).collect();
    let mut rest: &[usize] = &rest;
    // «напомни про чай», «в 9 о встрече» — предлоги в начале не нужны
    while let Some((&first, tail)) = rest.split_first() {
        if matches!(w[first].as_str(), "про" | "о" | "об" | "что" | "чтобы" | "и" | "в" | "на" | "через") {
            rest = tail;
        } else {
            break;
        }
    }
    let label = rest.iter().map(|&i| raw[i].as_str()).collect::<Vec<_>>().join(" ");
    let label = match label.chars().next() {
        Some(c) => c.to_uppercase().collect::<String>() + &label[c.len_utf8()..],
        None => kind.title().to_string(),
    };
    Ok(Parsed { kind, label, at, every, span })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 26.11.2026, четверг, 14:00:00
    fn now() -> i64 {
        days_from_civil(2026, 11, 26) * 86400 + 14 * 3600
    }

    fn p(s: &str) -> Parsed {
        parse(s, now()).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    #[test]
    fn calendar_math() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 11, 26)), (2026, 11, 26));
        assert_eq!(civil_from_days(days_from_civil(2028, 2, 29)), (2028, 2, 29));
        assert_eq!(hm(now() + 5 * 60 + 7), "14:05");
        assert_eq!(fmt_span(5400), "1 ч 30 мин");
        assert_eq!(fmt_span(45), "45 с");
    }

    #[test]
    fn timers() {
        let r = p("через 20 мин чай");
        assert_eq!((r.kind, r.label.as_str(), r.at - now(), r.span), (Kind::Timer, "Чай", 1200, 1200));
        assert_eq!(p("чай через 20 минут").label, "Чай");
        assert_eq!(p("через полчаса проверить духовку").at - now(), 1800);
        assert_eq!(p("через 1 час 30 минут выйти").at - now(), 5400);
        assert_eq!(p("через 1,5 часа").at - now(), 5400);
        assert_eq!(p("через 1.5 часа").at - now(), 5400);
        assert_eq!(p("через 5 мин позвонить Пете").label, "Позвонить Пете");
        assert_eq!(p("через полтора часа").at - now(), 5400);
        assert_eq!(p("через час").label, "Таймер");
        assert_eq!(p("таймер на 10 мин").at - now(), 600);
        assert_eq!(p("20мин пельмени").label, "Пельмени");
        assert_eq!(p("через 10 сек тест").at - now(), 10);
        assert_eq!(p("напомни через пару минут про чайник").label, "Чайник");
    }

    #[test]
    fn alarms() {
        let today = now() - 14 * 3600;
        let r = p("в 18:00 созвон");
        assert_eq!((r.kind, r.label.as_str(), r.at), (Kind::Alarm, "Созвон", today + 18 * 3600));
        assert_eq!(p("созвон в 18.30").at, today + 18 * 3600 + 1800);
        assert_eq!(p("завтра в 9 позвонить").at, today + 86400 + 9 * 3600);
        assert_eq!(p("завтра в 9 позвонить").label, "Позвонить");
        assert_eq!(p("в 6 ужин").at, today + 18 * 3600, "в 6 днём — это вечер");
        assert_eq!(p("в 6 утра пробежка").at, today + 86400 + 6 * 3600);
        assert_eq!(p("в 13:00 обед").at, today + 86400 + 13 * 3600, "прошло — завтра");
        assert_eq!(p("в 9 вечера кино").at, today + 21 * 3600);
        assert_eq!(p("в 9 30 вечера кино").at, today + 21 * 3600 + 1800);
        assert_eq!(p("послезавтра врач").at, today + 2 * 86400 + 9 * 3600);
        assert_eq!(p("16:45 забрать посылку").at, today + 16 * 3600 + 45 * 60);
        assert_eq!(p("в полночь спать").at, today + 86400);
        assert!(parse("сегодня в 10 зарядка", now()).is_err());
    }

    #[test]
    fn reminders() {
        let r = p("каждый час вода");
        assert_eq!((r.kind, r.label.as_str(), r.every, r.at - now()), (Kind::Remind, "Вода", 3600, 3600));
        assert_eq!(p("каждые 30 мин размяться").every, 1800);
        assert_eq!(p("пить воду каждые 2 часа").label, "Пить воду");
        let d = p("каждый день в 9 таблетки");
        assert_eq!((d.every, d.at), (86400, now() - 14 * 3600 + 86400 + 9 * 3600));
        assert_eq!(p("раз в час встать").every, 3600);
        let r = p("раз в 2 часа глаза");
        assert_eq!((r.every, r.at - now(), r.label.as_str()), (7200, 7200, "Глаза"));
        assert_eq!(p("каждое утро зарядка").at, now() - 14 * 3600 + 86400 + 9 * 3600);
        assert!(parse("каждые 10 сек", now()).is_err());
    }

    /// Так пишет распознавание речи: числа словами, точки, заглавные.
    #[test]
    fn spoken() {
        let today = now() - 14 * 3600;
        assert_eq!(p("Через двадцать пять минут снять пиццу.").at - now(), 25 * 60);
        assert_eq!(p("Через двадцать пять минут снять пиццу.").label, "Снять пиццу");
        assert_eq!(p("в восемнадцать ноль-ноль созвон").at, today + 18 * 3600);
        assert_eq!(p("в семь вечера кино").at, today + 19 * 3600);
        assert_eq!(p("в 6 часов вечера ужин").at, today + 18 * 3600);
        assert_eq!(p("через одну минуту").at - now(), 60);
        assert_eq!(p("в девять ноль пять выйти").at, today + 86400 + 9 * 3600 + 5 * 60 - 86400 + 12 * 3600, "9:05 днём — это 21:05");
        assert_eq!(p("Каждые сорок минут разминка.").every, 40 * 60);
    }

    #[test]
    fn nonsense() {
        assert!(parse("купить хлеб", now()).is_err());
        assert!(parse("", now()).is_err());
        assert_eq!(p("купить хлеб через час").label, "Купить хлеб");
    }

    #[test]
    fn texts() {
        let mut r = Item { id: 1, kind: Kind::Remind, label: "Вода".into(), at: now() + 3600, every: 3600, span: 0 };
        assert_eq!(r.when(now()), "каждый час · следующее сегодня в 15:00");
        r.advance(now() + 2 * 3600);
        assert_eq!(r.at, now() + 3 * 3600);
        let a = Item { id: 2, kind: Kind::Alarm, label: "X".into(), at: now() + 3 * 86400, every: 0, span: 0 };
        assert_eq!(a.when(now()), "29 ноября в 14:00");
        let t = Item { id: 3, kind: Kind::Timer, label: "Чай".into(), at: now() + 1200, every: 0, span: 1200 };
        assert_eq!(t.ring_sub(), "Таймер на 20 мин закончился");
    }
}
