//! Сочетания клавиш: разбор («Ctrl+Alt+Space»), показ («Ctrl+Alt+Пробел»)
//! и проверка, не занято ли сочетание чем-то привычным.
//!
//! Windows не даёт занять сочетание, которое уже держит другая программа
//! (`RegisterHotKey` вернёт ошибку), — это проверяется при сохранении. А вот
//! Ctrl+C или Alt+буква никто не «держит», их ловит каждая программа сама:
//! такие сочетания мы знаем по списку и предупреждаем.

pub const ALT: u32 = 0x1;
pub const CTRL: u32 = 0x2;
pub const SHIFT: u32 = 0x4;
pub const WIN: u32 = 0x8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    pub mods: u32,
    pub vk: u32,
}

/// Клавиши, которые можно назначить, кроме букв, цифр и F1–F24: (код, для настроек, для людей).
const NAMED: &[(u32, &str, &str)] = &[
    (0x20, "Space", "Пробел"),
    (0x13, "Pause", "Pause"),
    (0x91, "ScrollLock", "Scroll Lock"),
    (0x2D, "Insert", "Insert"),
    (0x24, "Home", "Home"),
    (0x23, "End", "End"),
    (0x21, "PageUp", "Page Up"),
    (0x22, "PageDown", "Page Down"),
    (0xC0, "Backquote", "`"),
];

/// Можно ли назначить эту клавишу (не модификатор и мы умеем её назвать).
pub fn supported(vk: u32) -> bool {
    key_name(vk, false).is_some()
}

fn key_name(vk: u32, human: bool) -> Option<String> {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => Some((vk as u8 as char).to_string()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        _ => NAMED.iter().find(|n| n.0 == vk).map(|n| if human { n.2 } else { n.1 }.to_string()),
    }
}

impl Combo {
    /// «Ctrl+Alt+Space» → сочетание. Без модификаторов тоже можно (например, F8).
    pub fn parse(s: &str) -> Option<Combo> {
        let mut mods = 0;
        let mut vk = None;
        for part in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            let up = part.to_ascii_uppercase();
            match up.as_str() {
                "ALT" => mods |= ALT,
                "CTRL" | "CONTROL" => mods |= CTRL,
                "SHIFT" => mods |= SHIFT,
                "WIN" => mods |= WIN,
                _ => {
                    let k = if up.len() == 1 && up.chars().all(|c| c.is_ascii_alphanumeric()) {
                        Some(up.as_bytes()[0] as u32)
                    } else if let Some(n) = up.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n)) {
                        Some(0x6F + n)
                    } else {
                        NAMED.iter().find(|n| n.1.eq_ignore_ascii_case(part)).map(|n| n.0)
                    };
                    vk = Some(k?);
                }
            }
        }
        vk.map(|vk| Combo { mods, vk })
    }

    fn join(&self, human: bool) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (m, n) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")] {
            if self.mods & m != 0 {
                parts.push(n.into());
            }
        }
        parts.push(key_name(self.vk, human).unwrap_or_else(|| format!("#{}", self.vk)));
        parts.join("+")
    }

    /// Для config.json: «Ctrl+Alt+Space».
    pub fn code(&self) -> String {
        self.join(false)
    }

    /// Для людей: «Ctrl+Alt+Пробел».
    pub fn text(&self) -> String {
        self.join(true)
    }
}

/// Что известно о сочетании.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Ok,
    /// Скорее всего занято — можно оставить, но предупреждаем.
    Warn(String),
    /// Нельзя: это сочетание Windows или оно сломает набор текста.
    No(String),
}

/// Проверить сочетание. `taken` — уже занятые котиком (Котоглаз).
pub fn check(c: Combo, taken: &[(Combo, &str)]) -> Verdict {
    let m = c.mods;
    let letter = (0x41..=0x5A).contains(&c.vk);
    let digit = (0x30..=0x39).contains(&c.vk);
    let f = (0x70..=0x7B).contains(&c.vk).then(|| c.vk - 0x6F); // F1–F12
    let ch = c.vk as u8 as char;
    if let Some((_, who)) = taken.iter().find(|(t, _)| *t == c) {
        return Verdict::No(format!("{} уже у {who}", c.text()));
    }
    // печатные клавиши без Ctrl/Alt/Win — перестанут печататься
    if m & (CTRL | ALT | WIN) == 0 && (letter || digit || c.vk == 0x20 || c.vk == 0xC0) {
        return Verdict::No(format!("{} нужна для набора текста — добавь Ctrl или Alt", c.text()));
    }
    if m == ALT && f == Some(4) {
        return Verdict::No("Alt+F4 закрывает окна".into());
    }
    if m & WIN != 0 {
        if c.vk == 0x4C {
            return Verdict::No("Win+L блокирует компьютер".into());
        }
        return Verdict::Warn("Сочетания с Win почти все заняты самой Windows".into());
    }
    if m == CTRL && c.vk == 0x20 {
        return Verdict::Warn("Ctrl+Пробел часто переключает язык или вызывает подсказки в редакторах".into());
    }
    if m == ALT && c.vk == 0x20 {
        return Verdict::Warn("Alt+Пробел открывает меню окна (и PowerToys Run, если стоит)".into());
    }
    if m == CTRL && letter {
        let what = match ch {
            'C' => "копировать",
            'V' => "вставить",
            'X' => "вырезать",
            'Z' => "отменить",
            'Y' => "повторить",
            'S' => "сохранить",
            'A' => "выделить всё",
            'F' => "поиск",
            'P' => "печать",
            'N' => "новый документ",
            'O' => "открыть",
            'W' => "закрыть вкладку",
            'T' => "новая вкладка",
            'R' => "обновить страницу",
            'Q' => "выйти из программы",
            'B' | 'I' | 'U' => "жирный, курсив, подчёркнутый",
            'H' => "замена или история",
            'L' => "адресная строка",
            'D' => "закладка",
            'E' | 'K' => "поиск в браузере",
            'G' => "найти дальше",
            'J' => "загрузки",
            _ => "",
        };
        return Verdict::Warn(if what.is_empty() {
            format!("{} — обычная команда в программах", c.text())
        } else {
            format!("{} — это «{what}» почти во всех программах", c.text())
        });
    }
    if m == CTRL | SHIFT && letter {
        return Verdict::Warn(format!("{} часто занято в браузерах и редакторах", c.text()));
    }
    if m == ALT && (letter || digit) {
        return Verdict::Warn(format!("{} открывает меню в программах", c.text()));
    }
    if m == CTRL && matches!(f, Some(4) | Some(5)) {
        return Verdict::Warn(format!("{} — закрыть вкладку или обновить страницу", c.text()));
    }
    if m == 0 {
        if let Some(n) = f {
            let what = match n {
                1 => "справка",
                2 => "переименовать",
                3 => "поиск",
                5 => "обновить",
                6 => "адресная строка",
                10 => "меню",
                11 => "во весь экран",
                12 => "инструменты разработчика",
                _ => "",
            };
            return Verdict::Warn(if what.is_empty() {
                format!("{} без Ctrl/Alt перестанет работать в других программах", c.text())
            } else {
                format!("{} в программах — «{what}», там она работать перестанет", c.text())
            });
        }
        if c.vk != 0x13 && c.vk != 0x91 && !(0x7C..=0x87).contains(&c.vk) {
            return Verdict::Warn(format!("{} без Ctrl/Alt перестанет работать в других программах", c.text()));
        }
    }
    Verdict::Ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> Combo {
        Combo::parse(s).unwrap_or_else(|| panic!("{s}"))
    }

    #[test]
    fn parse_and_show() {
        assert_eq!(c("Ctrl+Alt+Space"), Combo { mods: CTRL | ALT, vk: 0x20 });
        assert_eq!(c("ctrl + alt + space").text(), "Ctrl+Alt+Пробел");
        assert_eq!(c("Ctrl+Alt+Space").code(), "Ctrl+Alt+Space");
        assert_eq!(c("F8").code(), "F8");
        assert_eq!(c("Ctrl+Shift+PageDown").code(), "Ctrl+Shift+PageDown");
        assert_eq!(Combo { mods: WIN | SHIFT, vk: 0x56 }.text(), "Shift+Win+V");
        assert!(Combo::parse("Ctrl+Alt").is_none() && Combo::parse("Ctrl+Enter").is_none());
    }

    #[test]
    fn verdicts() {
        let eye = [(c("Ctrl+Alt+K"), "Котоглаза")];
        assert_eq!(check(c("Ctrl+Alt+Space"), &eye), Verdict::Ok);
        assert_eq!(check(c("Ctrl+Alt+V"), &eye), Verdict::Ok);
        assert!(matches!(check(c("Ctrl+Alt+K"), &eye), Verdict::No(m) if m.contains("Котоглаз")));
        assert!(matches!(check(c("A"), &eye), Verdict::No(_)));
        assert!(matches!(check(c("Shift+A"), &eye), Verdict::No(_)));
        assert!(matches!(check(c("Space"), &eye), Verdict::No(_)));
        assert!(matches!(check(c("Alt+F4"), &eye), Verdict::No(_)));
        assert!(matches!(check(c("Win+L"), &eye), Verdict::No(_)));
        assert!(matches!(check(c("Ctrl+C"), &eye), Verdict::Warn(m) if m.contains("копировать")));
        assert!(matches!(check(c("Alt+Space"), &eye), Verdict::Warn(_)));
        assert!(matches!(check(c("Ctrl+Space"), &eye), Verdict::Warn(_)));
        assert!(matches!(check(c("Win+H"), &eye), Verdict::Warn(_)));
        assert!(matches!(check(c("Alt+F"), &eye), Verdict::Warn(_)));
        assert!(matches!(check(c("F5"), &eye), Verdict::Warn(m) if m.contains("обновить")));
        assert_eq!(check(c("F13"), &eye), Verdict::Ok);
        assert_eq!(check(c("Pause"), &eye), Verdict::Ok);
        assert_eq!(check(c("Ctrl+Shift+F9"), &eye), Verdict::Ok);
    }
}
