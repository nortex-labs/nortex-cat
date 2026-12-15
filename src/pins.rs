//! Закреплённое в меню котика: главное действие игрушки или страницы
//! одним пунктом в меню по правому клику, без захода в «Кошкин дом».
//!
//! В config.json — `"pins": ["litter", "picker"]`, до [`MAX`] штук.
//! Закреплённое у выключенной игрушки в меню не показывается, но помнится.

use crate::home::Page;
use crate::toys::Toy;

/// Сколько пунктов можно закрепить: меню должно оставаться коротким.
pub const MAX: usize = 5;

/// Что делает пункт.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// Открыть страницу «Кошкина дома».
    Page(Page),
    /// Лоток: убрать мусор сразу.
    Clean,
    /// Пипетка.
    Picker,
    /// Текст с экрана.
    Ocr,
    /// Кот на клавиатуре: включить или выключить.
    Awake,
    /// Мяу-свитчер: включить или выключить.
    Switch,
    /// Погода сейчас — облачком.
    Weather,
    /// Звук компьютера: выключить или включить (как клавиша на клавиатуре).
    Mute,
}

pub struct Pin {
    pub code: &'static str,
    /// Пункт меню котика.
    pub label: &'static str,
    /// Как называется в «Кошкином доме» (что закрепляем).
    pub what: &'static str,
    /// Нужна игрушка (None — основа котика).
    pub toy: Option<Toy>,
    pub act: Act,
}

/// Всё, что можно закрепить. Котоглаз и терминал в меню уже есть.
pub const ALL: &[Pin] = &[
    Pin { code: "meter", label: "Мурометр", what: "Мурометр", toy: None, act: Act::Page(Page::Meter) },
    Pin { code: "alarm", label: "Будильник", what: "Будильник", toy: None, act: Act::Page(Page::Alarm) },
    Pin { code: "litter", label: "Почистить лоток", what: "Лоток", toy: Some(Toy::Litter), act: Act::Clean },
    Pin { code: "fleas", label: "Блохи", what: "Блохи", toy: Some(Toy::Fleas), act: Act::Page(Page::Fleas) },
    Pin { code: "ears", label: "Звук компьютера", what: "Уши", toy: Some(Toy::Ears), act: Act::Mute },
    Pin { code: "switch", label: "Мяу-свитчер", what: "Мяу-свитчер", toy: Some(Toy::Switch), act: Act::Switch },
    Pin { code: "picker", label: "Пипетка", what: "Пипетка", toy: Some(Toy::Picker), act: Act::Picker },
    Pin { code: "ocr", label: "Текст с экрана", what: "Текст с экрана", toy: Some(Toy::Ocr), act: Act::Ocr },
    Pin { code: "keyboard", label: "Кот на клавиатуре", what: "Кот на клавиатуре", toy: Some(Toy::Keyboard), act: Act::Awake },
    Pin { code: "weather", label: "Погода сейчас", what: "Погода", toy: Some(Toy::Weather), act: Act::Weather },
    Pin { code: "health", label: "Проверить ПК", what: "Здоровье ПК", toy: Some(Toy::Health), act: Act::Page(Page::Health) },
    Pin { code: "updates", label: "Обновить программы", what: "Обновления", toy: Some(Toy::Updates), act: Act::Page(Page::Updates) },
    Pin { code: "tips", label: "Советы кота", what: "Советы кота", toy: Some(Toy::Tips), act: Act::Page(Page::Tips) },
    Pin { code: "week", label: "Кошачья неделя", what: "Кошачья неделя", toy: Some(Toy::Week), act: Act::Page(Page::Week) },
    Pin { code: "tg", label: "Telegram", what: "Telegram", toy: Some(Toy::Telegram), act: Act::Page(Page::Tg) },
];

pub fn by_code(code: &str) -> Option<&'static Pin> {
    ALL.iter().find(|p| p.code == code)
}

/// Что закрепить для страницы «Кошкина дома» (правый клик по ней в боковой панели).
pub fn for_page(page: Page) -> Option<&'static Pin> {
    let code = match page {
        Page::Meter => "meter",
        Page::Alarm => "alarm",
        Page::Litter => "litter",
        Page::Fleas => "fleas",
        Page::Ears => "ears",
        Page::Switch => "switch",
        Page::Health => "health",
        Page::Updates => "updates",
        Page::Tips => "tips",
        Page::Week => "week",
        Page::Tg => "tg",
        _ => return None,
    };
    by_code(code)
}

/// Есть ли у пункта своя страница в «Кошкином доме» (булавка — в её шапке).
pub fn has_page(code: &str) -> bool {
    use Page::*;
    [Meter, Alarm, Litter, Fleas, Ears, Switch, Health, Updates, Tips, Week, Tg].into_iter().any(|p| for_page(p).is_some_and(|q| q.code == code))
}

/// Что закрепить для игрушки из Магазина.
pub fn for_toy(t: Toy) -> Option<&'static Pin> {
    ALL.iter().find(|p| p.toy == Some(t))
}

/// Закрепить или открепить. Возвращает новое состояние или ошибку, если места нет.
/// Меню полное — сначала освобождаем место от закреплённого у выключенных игрушек
/// (в меню его не видно, а открепить его иначе неоткуда).
pub fn toggle(pins: &mut Vec<String>, code: &str, has: impl Fn(Toy) -> bool) -> Result<bool, String> {
    if pins.iter().any(|p| p == code) {
        pins.retain(|p| p != code);
        return Ok(false);
    }
    if by_code(code).is_none() {
        return Err("Это закрепить нельзя".into());
    }
    if pins.len() >= MAX {
        if let Some(i) = pins.iter().position(|c| by_code(c).and_then(|p| p.toy).is_some_and(|t| !has(t))) {
            pins.remove(i);
        }
    }
    if pins.len() >= MAX {
        return Err(format!("Можно {MAX} пунктов — сначала открепи какой-нибудь"));
    }
    pins.push(code.to_string());
    Ok(true)
}

/// Из config.json: только известные, без повторов, не больше [`MAX`].
pub fn from_value(v: &serde_json::Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for code in v.as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
        if by_code(code).is_some() && !out.iter().any(|c| c == code) && out.len() < MAX {
            out.push(code.to_string());
        }
    }
    out
}

/// Что показать в меню: закреплённое, чья игрушка включена, в порядке закрепления.
pub fn visible(pins: &[String], has: impl Fn(Toy) -> bool) -> Vec<&'static Pin> {
    pins.iter().filter_map(|c| by_code(c)).filter(|p| p.toy.is_none_or(&has)).collect()
}

/// Выключить или включить звук компьютера — как клавиша «без звука» на клавиатуре
/// (Windows сама покажет значок громкости).
pub fn press_mute() {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VK_VOLUME_MUTE, wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 },
        },
    };
    let inputs = [key(false), key(true)];
    unsafe { SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn toggle_limit_and_roundtrip() {
        let mut p = from_value(&json!(["litter", "nope", "litter", "picker"]));
        assert_eq!(p, vec!["litter", "picker"]);
        assert_eq!(toggle(&mut p, "litter", |_| true), Ok(false));
        assert_eq!(toggle(&mut p, "litter", |_| true), Ok(true));
        assert!(toggle(&mut p, "nope", |_| true).is_err());
        for c in ["meter", "alarm", "ocr"] {
            assert_eq!(toggle(&mut p, c, |_| true), Ok(true));
        }
        assert_eq!(p.len(), MAX);
        assert!(toggle(&mut p, "week", |_| true).is_err(), "больше пяти нельзя");
        assert_eq!(from_value(&json!(p.clone())), p);
        // игрушка «Лоток» выключена — её пункт не виден и уступает место
        assert_eq!(toggle(&mut p, "week", |t| t != Toy::Litter), Ok(true));
        assert!(!p.iter().any(|c| c == "litter") && p.len() == MAX);
    }

    #[test]
    fn hidden_when_toy_off() {
        let p = vec!["meter".to_string(), "litter".to_string(), "picker".to_string()];
        let v: Vec<_> = visible(&p, |t| t == Toy::Picker).iter().map(|x| x.code).collect();
        assert_eq!(v, vec!["meter", "picker"]);
    }

    #[test]
    fn every_toy_page_has_its_pin() {
        for t in crate::toys::ALL {
            if let Some(pin) = for_toy(t.toy) {
                assert_eq!(pin.toy, Some(t.toy));
            }
        }
        assert_eq!(for_page(Page::Litter).map(|p| p.code), Some("litter"));
        assert!(for_page(Page::Shop).is_none());
    }
}
