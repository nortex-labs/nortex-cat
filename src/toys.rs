//! Магазин игрушек: всё, что не входит в основу котика, включается здесь.
//!
//! Основа (всегда есть): котик, Мурометр, Будильник. Остальное — игрушки.
//! Новый котик включает только Погоду и Праздники; у тех, кто обновился с
//! прошлых версий, остаётся включённым то, что раньше было основой.
//! В config.json — список включённых: `"toys": ["claude", "weather"]`.

/// Игрушка из магазина.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Toy {
    Claude,
    Telegram,
    Tips,
    Updates,
    InUse,
    Weather,
    Holidays,
    Keyboard,
    Picker,
    Ocr,
    Bright,
    Health,
    Week,
    Eye,
    Fleas,
    Litter,
    Drop,
    Ears,
    Switch,
}

/// Что раньше было основой: у обновившихся остаётся включённым.
pub const WAS_CORE: [Toy; 5] = [Toy::Eye, Toy::Fleas, Toy::Litter, Toy::Ears, Toy::Switch];
/// Что включено у нового котика.
pub const FRESH: [Toy; 2] = [Toy::Weather, Toy::Holidays];

pub struct Card {
    pub toy: Toy,
    pub code: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// Иконка из набора «Кошкина дома».
    pub icon: &'static str,
}

/// Все игрушки по порядку витрины: сначала самое полезное почти всем, дальше —
/// по убыванию пользы, забавы и узкие инструменты в конце.
pub const ALL: &[Card] = &[
    Card {
        toy: Toy::Litter,
        code: "litter",
        name: "Лоток",
        about: "Временные файлы, отчёты о сбоях, кэш, остатки установщиков — убирает одной кнопкой или сам раз в день или неделю. Покажет, что занимает место на диске.",
        icon: "litter",
    },
    Card {
        toy: Toy::Fleas,
        code: "fleas",
        name: "Блохи",
        about: "Кто ест память и процессор, кто ведёт себя подозрительно и что запускается с Windows. Проверка Защитником одной кнопкой.",
        icon: "flea",
    },
    Card {
        toy: Toy::Health,
        code: "health",
        name: "Здоровье ПК",
        about: "Ищет то, что реально не так: синие экраны, умирающий диск, выключенный антивирус, давно без обновлений. С датами и одной кнопкой, что сделать. Всё хорошо — молчит.",
        icon: "health",
    },
    Card {
        toy: Toy::Updates,
        code: "updates",
        name: "Обновления",
        about: "Показывает устаревшие программы и обновляет их одной кнопкой.",
        icon: "upd",
    },
    Card {
        toy: Toy::Switch,
        code: "switch",
        name: "Мяу-свитчер",
        about: "Набрал «ghbdtn» или «приет» — у курсора лапка, Tab — станет «привет». Котик слушает клавиатуру, но ничего не записывает и никуда не отправляет.",
        icon: "keys",
    },
    Card {
        toy: Toy::Weather,
        code: "weather",
        name: "Погода",
        about: "Над котиком своя погода: тучка и дождь, снег, ветер, солнце. Подскажет про зонтик и мороз.",
        icon: "weather",
    },
    Card {
        toy: Toy::Telegram,
        code: "telegram",
        name: "Telegram",
        about: "Котик пишет на телефон. Два выключателя: «Напоминания» — будильник, погода, беды компьютера; «Пульт и Claude» — управлять ПК из чата и отвечать Claude. Нужен свой бот: бесплатно, мастер покажет по шагам.",
        icon: "tg",
    },
    Card {
        toy: Toy::Drop,
        code: "drop",
        name: "Перетащи на котика",
        about: "Брось на котика файл или папку: фото — в другой формат, сжать, прочитать текст, в PDF; PDF — в картинки; видео и звук — в MP4, MP3, M4A, WAV, сжать, вытащить звук; любое — в Telegram (папка — zip). Файл боту с телефона попадёт в «Загрузки». Не умеет: сохранять в MKV, WebM, FLAC, OGG и видео в GIF.",
        icon: "drop",
    },
    Card {
        toy: Toy::Tips,
        code: "tips",
        name: "Советы кота",
        about: "Смотрит настройки и программы: убирает рекламу Windows, советует замены. Всё возвращается кнопкой.",
        icon: "tips",
    },
    Card {
        toy: Toy::Eye,
        code: "eye",
        name: "Котоглаз",
        about: "Маленькая плашка с цифрами поверх окон: процессор, память, видеокарта, FPS, часы. Ctrl+Alt+K — показать или спрятать.",
        icon: "eye",
    },
    Card {
        toy: Toy::Claude,
        code: "claude",
        name: "Нейросети за работой",
        about: "Котик показывает, что делают Claude Code, Codex и Gemini CLI: думают, пишут код, ждут тебя. По двойному клику можно открывать терминал с проектом.",
        icon: "ai",
    },
    Card {
        toy: Toy::Ears,
        code: "ears",
        name: "Уши",
        about: "Динамики и микрофон, живые полоски уровня и громкость каждой программы в одном месте.",
        icon: "ears",
    },
    Card {
        toy: Toy::Keyboard,
        code: "keyboard",
        name: "Кот на клавиатуре",
        about: "Home — котик ложится на клавиатуру, и компьютер не засыпает, экран не гаснет. End — всё как обычно. В тексте клавиши работают как раньше.",
        icon: "keyboard",
    },
    Card {
        toy: Toy::InUse,
        code: "inuse",
        name: "Файл занят",
        about: "Проводник не может удалить файл — котик говорит, какая программа его держит, и закрывает её.",
        icon: "flea",
    },
    Card {
        toy: Toy::Ocr,
        code: "ocr",
        name: "Текст с экрана",
        about: "Ctrl+Alt+T — обведи рамкой картинку, видео, кнопку, скан: котик прочитает текст и положит в буфер обмена. Без интернета, языки — из Windows.",
        icon: "ocr",
    },
    Card {
        toy: Toy::Week,
        code: "week",
        name: "Кошачья неделя",
        about: "Котик копит статистику: время за ПК и в программах, нажатия, километры мышкой, игры. Вечером — один факт, в воскресенье — газета за неделю. Только числа, без текстов.",
        icon: "news",
    },
    Card {
        toy: Toy::Holidays,
        code: "holidays",
        name: "Праздники",
        about: "Поздравит с праздниками и днём рождения, вспомнит пятницу и Новый год.",
        icon: "gift",
    },
    Card {
        toy: Toy::Picker,
        code: "picker",
        name: "Пипетка",
        about: "Ctrl+Alt+C — экран замирает, у курсора лупа. Щёлкни по точке: код цвета скопирован, котик скажет его. Стрелки — на пиксель, Esc — отмена.",
        icon: "picker",
    },
    Card {
        toy: Toy::Bright,
        code: "bright",
        name: "Яркость",
        about: "Покрути колесо мыши над котиком — меняется яркость всех экранов сразу: ноутбука и внешних мониторов (если в их меню включён DDC/CI).",
        icon: "bright",
    },
];

/// Категории в Магазине (кнопки над витриной).
pub const TAGS: [&str; 4] = ["Компьютер", "Удобство", "Забавы", "Нейросети и связь"];

impl Toy {
    /// Номер категории в `TAGS`.
    pub fn tag(self) -> usize {
        match self {
            Toy::Fleas | Toy::Litter | Toy::Health | Toy::Updates | Toy::Tips | Toy::InUse | Toy::Eye => 0,
            Toy::Switch | Toy::Keyboard | Toy::Picker | Toy::Ocr | Toy::Drop | Toy::Bright | Toy::Ears => 1,
            Toy::Weather | Toy::Holidays | Toy::Week => 2,
            Toy::Telegram | Toy::Claude => 3,
        }
    }

    pub fn card(self) -> &'static Card {
        ALL.iter().find(|c| c.toy == self).expect("каждая игрушка есть на витрине")
    }
    pub fn code(self) -> &'static str {
        self.card().code
    }
    pub fn from_code(s: &str) -> Option<Toy> {
        ALL.iter().find(|c| c.code == s).map(|c| c.toy)
    }
}

/// Включённые игрушки.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Toys(Vec<Toy>);

impl Toys {
    pub fn has(&self, t: Toy) -> bool {
        self.0.contains(&t)
    }
    pub fn set(&mut self, t: Toy, on: bool) {
        self.0.retain(|x| *x != t);
        if on {
            self.0.push(t);
        }
        // порядок витрины, чтобы файл не прыгал
        self.0.sort_by_key(|t| ALL.iter().position(|c| c.toy == *t));
    }
    pub fn from_value(v: &serde_json::Value) -> Toys {
        let mut t = Toys::default();
        for code in v.as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
            if let Some(toy) = Toy::from_code(code) {
                t.set(toy, true);
            }
        }
        t
    }
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::Value::from(self.0.iter().map(|t| t.code()).collect::<Vec<_>>())
    }
    pub fn count(&self) -> usize {
        self.0.len()
    }
}

/// Включена ли игрушка у работающего котика. Для модулей, у которых нет
/// под рукой настроек (Файл занят, Telegram): берётся из общего списка.
pub fn on(t: Toy) -> bool {
    LIVE.with(|l| l.borrow().has(t))
}

/// Котик сообщает модулям, что включено. Вызывается при запуске и после переключения.
pub fn publish(t: &Toys) {
    LIVE.with(|l| *l.borrow_mut() = t.clone());
    SHARED.store(t.0.iter().fold(0u32, |m, x| m | 1 << (*x as u32)), std::sync::atomic::Ordering::Relaxed);
}

/// Что включено сейчас (как сообщил котик).
pub fn current() -> Toys {
    LIVE.with(|l| l.borrow().clone())
}

/// То же из любого потока.
pub fn on_any_thread(t: Toy) -> bool {
    SHARED.load(std::sync::atomic::Ordering::Relaxed) & (1 << (t as u32)) != 0
}

static SHARED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
thread_local! {
    static LIVE: std::cell::RefCell<Toys> = std::cell::RefCell::new(Toys::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn off_by_default_and_roundtrip() {
        let t = Toys::from_value(&serde_json::Value::Null);
        assert_eq!(t.count(), 0, "после обновления всё выключено");
        let mut t = Toys::from_value(&json!(["weather", "nope", "claude", "claude"]));
        assert!(t.has(Toy::Claude) && t.has(Toy::Weather) && !t.has(Toy::Tips));
        assert_eq!(t.to_value(), json!(["weather", "claude"]));
        t.set(Toy::Claude, false);
        t.set(Toy::Tips, true);
        assert_eq!(Toys::from_value(&t.to_value()), t);
    }

    #[test]
    fn shared_flags() {
        let mut t = Toys::default();
        t.set(Toy::InUse, true);
        publish(&t);
        assert!(on(Toy::InUse) && on_any_thread(Toy::InUse) && !on_any_thread(Toy::Telegram));
    }
}
