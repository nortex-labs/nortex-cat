//! Настройки в %APPDATA%\ClaudeCat\config.json.
//! Для тестов папку можно подменить переменной CLAUDECAT_DATA_DIR.

use serde_json::{json, Value};
use std::path::PathBuf;

/// Проект, терминал которого открывается из меню двойного клика.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub name: String,
    pub path: String,
}

impl Project {
    /// Имя проекта — имя папки: «D:\Projects\Cat Game» → «Cat Game».
    pub fn from_path(path: &str) -> Project {
        let path = path.trim().trim_end_matches(['\\', '/']);
        let name = path.rsplit(['\\', '/']).next().filter(|n| !n.is_empty()).unwrap_or(path);
        Project { name: name.to_string(), path: path.to_string() }
    }
}

pub struct Config {
    /// Сдвиг влево от области трея, в логических пикселях (перетаскивание мышью).
    pub offset: i32,
    /// Ширина плашки в логических пикселях.
    pub width: i32,
    /// Звук и всплывающее окошко, когда Claude закончил или ждёт тебя.
    pub notify: bool,
    /// Сообщать о завершении, только если работа длилась хотя бы столько секунд.
    pub notify_min_secs: u64,
    /// Папка, в которой открывается Claude по двойному клику (пусто = домашняя).
    pub start_dir: String,
    /// Команда, которая запускается в cmd по двойному клику.
    pub command: String,
    /// Сохранённые проекты для меню двойного клика.
    pub projects: Vec<Project>,
    /// Котоглаз — плашка с цифрами поверх всех окон.
    pub overlay: Overlay,
    pub player: Player,
    /// Болтливость котика: 0 — молчун, 1 — иногда, 2 — болтун.
    pub chatty: u8,
    /// Город для погоды. Нет города — котик за погодой в интернет не ходит.
    pub city: Option<City>,
    /// Твой день рождения: (день, месяц).
    pub birthday: Option<(u8, u8)>,
    /// Когда котик поселился у тебя (ГГГГММДД) — его день рождения.
    pub born: u32,
    /// Лоток: сколько убрано за всё время (байты) и когда котик последний раз жаловался (секунды Unix).
    pub litter_total: u64,
    pub litter_nag: u64,
    /// Лоток по расписанию: 0 — выключен, 1 — раз в день, 7 — раз в неделю.
    pub litter_auto: u8,
    /// Когда убирал по расписанию (секунды Unix) и сколько убрал.
    pub litter_auto_at: u64,
    pub litter_auto_got: u64,
    /// По расписанию класть в Корзину старое из «Загрузок».
    pub litter_old_dl: bool,
    /// Итог уборки по расписанию — в Telegram.
    pub litter_tg: bool,
    /// Будильник: таймеры, будильники, напоминания — и звенеть ли со звуком.
    pub alarms: Vec<crate::alarm::Item>,
    pub alarm_sound: bool,
    /// Голосовой ввод (Ctrl+Alt+Пробел). Включается на странице «Будильник».
    pub voice_on: bool,
    /// Клавиша голоса: «Ctrl+Alt+Space».
    pub voice_hotkey: String,
    /// Telegram: токен своего бота (в файле — зашифрован DPAPI), чат после /start
    /// (0 — ещё не написали), чьё имя, писать ли про звонки, только когда тебя нет.
    pub tg_token: String,
    pub tg_chat: i64,
    pub tg_name: String,
    pub tg_on: bool,
    pub tg_away: bool,
    /// О чём ещё писать: Claude закончил, Claude ждёт тебя, важное о компьютере;
    /// печатать ли ответы из Telegram в терминал Claude.
    pub tg_done: bool,
    pub tg_need: bool,
    pub tg_pc: bool,
    pub tg_reply: bool,
    /// Пульт: управлять компьютером из чата (/menu).
    pub tg_remote: bool,
    /// Погода: утренняя сводка, во сколько (минуты от полуночи), в какой день ушла; «скоро дождь».
    pub tg_wx_morning: bool,
    pub tg_wx_at: u32,
    pub tg_wx_day: i64,
    pub tg_wx_rain: bool,
    /// Claude в Telegram: у каждого проекта своя ветка.
    pub tg_topics: bool,
    /// Два главных выключателя Telegram: «Напоминания» (будильник, погода, важное,
    /// итог Лотка) и «Пульт и Claude» (пульт, сообщения Claude, ответы в терминал).
    pub tg_easy: bool,
    pub tg_power: bool,
    /// Самообновление: проверять ли новую версию; о какой версии уже сказали.
    pub upd_auto: bool,
    pub upd_seen: String,
    /// Мяу-свитчер: включён ли, программы-исключения (имя exe), сочетание для выделенного.
    pub sw_on: bool,
    /// Лапка с вариантом для опечаток; мелочи (пробелы, заглавные, «i» → «I») — сразу.
    pub sw_typos: bool,
    pub sw_auto: bool,
    /// Раскладка сама, без Tab; сочетание «исправить выделенное».
    pub sw_layout_auto: bool,
    /// Не уверен, как исправить, — спросить.
    pub sw_ask: bool,
    /// Не уверен и не ответили — решает нейросеть на этом компьютере (модель скачивается).
    pub sw_net: bool,
    pub sw_fix_hotkey: String,
    pub sw_skip: Vec<String>,
    pub sw_hotkey: String,
    /// Сочетания Пипетки и «Текста с экрана».
    pub pick_hotkey: String,
    pub ocr_hotkey: String,
    /// Котик мяукает сам (Claude закончил, ждёт, ошибка, важное о ПК) вместо сигналов Windows.
    pub cat_voice: bool,
    /// Включённые игрушки из магазина. Нет в файле (старая версия) — всё выключено.
    pub toys: crate::toys::Toys,
    /// Двойной клик по котику (когда включены Нейросети): терминал, а не Кошкин дом.
    pub dbl_term: bool,
    /// Закреплённое в меню котика (коды из `pins::ALL`).
    pub pins: Vec<String>,
    /// Кошкин дом: тема (0 — как в Windows, 1 — светлая, 2 — тёмная), цвет, порядок разделов.
    pub home_theme: u8,
    pub home_accent: u8,
    pub home_order: Vec<String>,
}

/// Город из поиска Open-Meteo.
#[derive(Clone, Debug, PartialEq)]
pub struct City {
    /// «Киев»
    pub name: String,
    /// «Киев, Украина»
    pub full: String,
    pub lat: f64,
    pub lon: f64,
}

/// Что умеет показывать Котоглаз (ключ, название в настройках).
pub const OVERLAY_ITEMS: &[(&str, &str)] = &[
    ("cpu", "Процессор"),
    ("ram", "Память"),
    ("gpu", "Видеокарта"),
    ("gputemp", "Температура видеокарты"),
    ("temp", "Температура ноутбука"),
    ("net", "Сеть"),
    ("fps", "FPS (нужен админ)"),
    ("disk", "Диск"),
    ("battery", "Батарея"),
    ("clock", "Часы"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Overlay {
    pub on: bool,
    /// Угол экрана: 0 — слева сверху, 1 — справа сверху, 2 — слева снизу, 3 — справа снизу.
    pub corner: u8,
    /// Отступ от края экрана, логические пиксели.
    pub dx: i32,
    pub dy: i32,
    /// Ключи из OVERLAY_ITEMS по порядку.
    pub items: Vec<String>,
    /// В строку, а не столбиком.
    pub row: bool,
    /// Крупный шрифт.
    pub big: bool,
    /// Горячая клавиша «включить/выключить».
    pub hotkey: String,
}

impl Default for Overlay {
    fn default() -> Self {
        Overlay {
            on: false,
            corner: 1,
            dx: 16,
            dy: 16,
            items: ["cpu", "ram", "gpu", "gputemp", "net"].iter().map(|s| s.to_string()).collect(),
            row: false,
            big: false,
            hotkey: "Ctrl+Alt+K".into(),
        }
    }
}

impl Overlay {
    fn from_value(v: &Value) -> Overlay {
        let d = Overlay::default();
        if !v.is_object() {
            return d;
        }
        let items = v["items"].as_array().map(|a| {
            // только известные ключи, в порядке списка настроек
            OVERLAY_ITEMS
                .iter()
                .filter(|(k, _)| a.iter().any(|x| x.as_str() == Some(k)))
                .map(|(k, _)| k.to_string())
                .collect()
        });
        Overlay {
            on: v["on"].as_bool().unwrap_or(d.on),
            corner: v["corner"].as_u64().map_or(d.corner, |c| c.min(3) as u8),
            dx: v["dx"].as_i64().map_or(d.dx, |x| x.clamp(0, 2000) as i32),
            dy: v["dy"].as_i64().map_or(d.dy, |x| x.clamp(0, 2000) as i32),
            items: items.unwrap_or(d.items),
            row: v["row"].as_bool().unwrap_or(d.row),
            big: v["big"].as_bool().unwrap_or(d.big),
            hotkey: v["hotkey"].as_str().map_or(d.hotkey, str::to_string),
        }
    }

    fn to_value(&self) -> Value {
        json!({
            "on": self.on,
            "corner": self.corner,
            "dx": self.dx,
            "dy": self.dy,
            "items": self.items,
            "row": self.row,
            "big": self.big,
            "hotkey": self.hotkey,
        })
    }

    pub fn has(&self, key: &str) -> bool {
        self.items.iter().any(|k| k == key)
    }

    /// Включает или выключает пункт, сохраняя порядок списка настроек.
    pub fn toggle_item(&mut self, key: &str) {
        let on = !self.has(key);
        self.items = OVERLAY_ITEMS
            .iter()
            .map(|(k, _)| *k)
            .filter(|k| if *k == key { on } else { self.has(k) })
            .map(str::to_string)
            .collect();
    }
}

/// Плеер на панели задач (страница «Плеер»).
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    /// Где: 0 — слева, 1 — правее значков, 2 — рядом с котиком, 3 — где поставили мышью.
    pub place: u8,
    /// Своё место: отступ от левого края панели, логические пиксели.
    pub x: i32,
    /// Стиль: номер в `plate::STYLES`.
    pub style: u8,
    /// Ширина: 0 — узкая, 1 — обычная, 2 — широкая.
    pub size: u8,
    pub buttons: bool,
    pub scroll: bool,
    pub card: bool,
    /// Колесо: 0 — громкость программы, 1 — громкость всей системы, 2 — ничего.
    pub wheel: u8,
    /// В тишине: 0 — прятать через 15 минут, 1 — не прятать, 2 — прятать через минуту.
    pub quiet: u8,
    /// Визуализатор: номер в `viz::MODES` (0 — выкл).
    pub viz: u8,
    /// Цвет визуализатора: номер в `viz::COLORS`.
    pub viz_color: u8,
}

impl Default for Player {
    fn default() -> Self {
        Player { place: 0, x: 0, style: 0, size: 1, buttons: true, scroll: true, card: true, wheel: 0, quiet: 0, viz: 1, viz_color: 0 }
    }
}

impl Player {
    pub fn from_value(v: &Value) -> Player {
        let d = Player::default();
        if !v.is_object() {
            return d;
        }
        let n = |k: &str, max: u8, def: u8| v[k].as_u64().map_or(def, |x| x.min(max as u64) as u8);
        Player {
            place: n("place", 3, d.place),
            x: v["x"].as_i64().map_or(d.x, |x| x.clamp(0, 8000) as i32),
            style: n("style", 4, d.style),
            size: n("size", 2, d.size),
            buttons: v["buttons"].as_bool().unwrap_or(d.buttons),
            scroll: v["scroll"].as_bool().unwrap_or(d.scroll),
            card: v["card"].as_bool().unwrap_or(d.card),
            wheel: n("wheel", 2, d.wheel),
            quiet: n("quiet", 2, d.quiet),
            viz: n("viz", 3, d.viz),
            viz_color: n("viz_color", 2, d.viz_color),
        }
    }

    pub fn to_value(&self) -> Value {
        json!({
            "place": self.place,
            "x": self.x,
            "style": self.style,
            "size": self.size,
            "buttons": self.buttons,
            "scroll": self.scroll,
            "card": self.card,
            "wheel": self.wheel,
            "quiet": self.quiet,
            "viz": self.viz,
            "viz_color": self.viz_color,
        })
    }
}

pub const DEFAULT_VOICE_KEY: &str = "Ctrl+Alt+Space";
/// Мяу-свитчер: перевести выделенный текст в другую раскладку.
pub const DEFAULT_SWITCH_KEY: &str = "Ctrl+Alt+X";
pub const DEFAULT_PICK_KEY: &str = "Ctrl+Alt+C";
pub const DEFAULT_OCR_KEY: &str = "Ctrl+Alt+T";
pub const DEFAULT_FIX_KEY: &str = "Ctrl+Alt+F";

/// «Ctrl+Alt+K» → (модификаторы MOD_*, код клавиши). Буквы, цифры, F1–F24, Space.
pub fn parse_hotkey(s: &str) -> Option<(u32, u32)> {
    let mut mods = 0u32;
    let mut key = None;
    for part in s.split('+').map(|p| p.trim().to_ascii_uppercase()) {
        match part.as_str() {
            "ALT" => mods |= 0x1,
            "CTRL" | "CONTROL" => mods |= 0x2,
            "SHIFT" => mods |= 0x4,
            "WIN" => mods |= 0x8,
            "SPACE" => key = Some(0x20),
            p if p.len() == 1 && p.chars().all(|c| c.is_ascii_alphanumeric()) => key = Some(p.as_bytes()[0] as u32),
            p if p.starts_with('F') && p[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => {
                key = Some(0x70 + p[1..].parse::<u32>().unwrap() - 1)
            }
            _ => return None,
        }
    }
    if mods == 0 {
        return None;
    }
    key.map(|k| (mods, k))
}

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("CLAUDECAT_DATA_DIR") {
        return PathBuf::from(d);
    }
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("ClaudeCat")
}

impl Config {
    // Что писать в Telegram на самом деле: отдельный переключатель и главный выключатель его группы.
    pub fn tg_on(&self) -> bool {
        self.tg_easy && self.tg_on
    }
    pub fn tg_wx_morning(&self) -> bool {
        self.tg_easy && self.tg_wx_morning
    }
    pub fn tg_wx_rain(&self) -> bool {
        self.tg_easy && self.tg_wx_rain
    }
    pub fn tg_pc(&self) -> bool {
        self.tg_easy && self.tg_pc
    }
    pub fn litter_tg(&self) -> bool {
        self.tg_easy && self.litter_tg
    }
    pub fn tg_done(&self) -> bool {
        self.tg_power && self.tg_done
    }
    pub fn tg_need(&self) -> bool {
        self.tg_power && self.tg_need
    }
    pub fn tg_reply(&self) -> bool {
        self.tg_power && self.tg_reply
    }
    pub fn tg_remote(&self) -> bool {
        self.tg_power && self.tg_remote
    }
    pub fn tg_topics(&self) -> bool {
        // ветки убраны: всё в одном чате (ответы на кнопки терялись в другой ветке)
        false
    }

    pub fn load() -> Config {
        let v: Value = std::fs::read(data_dir().join("config.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or(Value::Null);
        Config::from_value(&v)
    }

    pub fn from_value(v: &Value) -> Config {
        let i = |k: &str, d: i64| v[k].as_i64().unwrap_or(d);
        let s = |k: &str, d: &str| v[k].as_str().unwrap_or(d).to_string();
        // котик уже жил у тебя (файл от прошлой версии)
        let old_user = v["born"].as_u64().is_some_and(|b| b > 0);
        Config {
            offset: i("offset", 0).clamp(0, 4000) as i32,
            width: i("width", 190).clamp(60, 600) as i32,
            notify: v["notify"].as_bool().unwrap_or(true),
            notify_min_secs: i("notify_min_secs", 10).max(0) as u64,
            start_dir: s("start_dir", ""),
            command: s("command", "claude"),
            projects: v["projects"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|p| {
                            let path = p["path"].as_str()?.trim();
                            if path.is_empty() {
                                return None;
                            }
                            let mut pr = Project::from_path(path);
                            if let Some(n) = p["name"].as_str().map(str::trim).filter(|n| !n.is_empty()) {
                                pr.name = n.to_string();
                            }
                            Some(pr)
                        })
                        .collect()
                })
                .unwrap_or_default(),
            overlay: Overlay::from_value(&v["overlay"]),
            player: Player::from_value(&v["player"]),
            chatty: i("chatty", 1).clamp(0, 2) as u8,
            city: (|| {
                let c = &v["city"];
                Some(City {
                    name: c["name"].as_str()?.to_string(),
                    full: c["full"].as_str().unwrap_or("").to_string(),
                    lat: c["lat"].as_f64()?,
                    lon: c["lon"].as_f64()?,
                })
            })(),
            birthday: (|| {
                let b = v["birthday"].as_array()?;
                let (d, m) = (b.first()?.as_u64()?, b.get(1)?.as_u64()?);
                ((1..=31).contains(&d) && (1..=12).contains(&m)).then_some((d as u8, m as u8))
            })(),
            born: i("born", 0).clamp(0, 99991231) as u32,
            litter_total: v["litter_total"].as_u64().unwrap_or(0),
            litter_nag: v["litter_nag"].as_u64().unwrap_or(0),
            litter_auto: match v["litter_auto"].as_u64() {
                Some(1) => 1,
                Some(7) => 7,
                _ => 0,
            },
            litter_auto_at: v["litter_auto_at"].as_u64().unwrap_or(0),
            litter_auto_got: v["litter_auto_got"].as_u64().unwrap_or(0),
            litter_old_dl: v["litter_old_dl"].as_bool().unwrap_or(false),
            litter_tg: v["litter_tg"].as_bool().unwrap_or(true),
            alarms: v["alarms"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| {
                            Some(crate::alarm::Item {
                                id: x["id"].as_u64()?,
                                kind: crate::alarm::Kind::from_code(x["kind"].as_str()?)?,
                                label: x["label"].as_str().unwrap_or("").to_string(),
                                at: x["at"].as_i64()?,
                                every: x["every"].as_i64().unwrap_or(0).max(0),
                                span: x["span"].as_i64().unwrap_or(0).max(0),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            alarm_sound: v["alarm_sound"].as_bool().unwrap_or(true),
            voice_on: v["voice_on"].as_bool().unwrap_or(false),
            voice_hotkey: v["voice_hotkey"]
                .as_str()
                .and_then(crate::keys::Combo::parse)
                .map_or_else(|| DEFAULT_VOICE_KEY.to_string(), |c| c.code()),
            tg_token: crate::telegram::unprotect(v["tg_token"].as_str().unwrap_or("")),
            tg_chat: v["tg_chat"].as_i64().unwrap_or(0),
            tg_name: v["tg_name"].as_str().unwrap_or("").to_string(),
            tg_on: v["tg_on"].as_bool().unwrap_or(true),
            tg_away: v["tg_away"].as_bool().unwrap_or(false),
            tg_done: v["tg_done"].as_bool().unwrap_or(true),
            tg_need: v["tg_need"].as_bool().unwrap_or(true),
            tg_pc: v["tg_pc"].as_bool().unwrap_or(true),
            tg_reply: v["tg_reply"].as_bool().unwrap_or(true),
            tg_remote: v["tg_remote"].as_bool().unwrap_or(true),
            tg_wx_morning: v["tg_wx_morning"].as_bool().unwrap_or(true),
            tg_wx_at: v["tg_wx_at"].as_u64().filter(|&m| m < 24 * 60).unwrap_or(8 * 60) as u32,
            tg_wx_day: v["tg_wx_day"].as_i64().unwrap_or(0),
            tg_wx_rain: v["tg_wx_rain"].as_bool().unwrap_or(true),
            tg_topics: v["tg_topics"].as_bool().unwrap_or(true),
            tg_easy: v["tg_easy"].as_bool().unwrap_or(true),
            // кто подключил бота до появления выключателя — у того всё остаётся как было
            tg_power: v["tg_power"].as_bool().unwrap_or(!v["tg_token"].as_str().unwrap_or("").is_empty()),
            upd_auto: v["upd_auto"].as_bool().unwrap_or(true),
            upd_seen: v["upd_seen"].as_str().unwrap_or("").to_string(),
            sw_on: v["sw_on"].as_bool().unwrap_or(true),
            sw_typos: v["sw_typos"].as_bool().unwrap_or(true),
            sw_auto: v["sw_auto"].as_bool().unwrap_or(false),
            sw_layout_auto: v["sw_layout_auto"].as_bool().unwrap_or(false),
            sw_ask: v["sw_ask"].as_bool().unwrap_or(true),
            sw_net: v["sw_net"].as_bool().unwrap_or(false),
            sw_fix_hotkey: v["sw_fix_hotkey"].as_str().and_then(crate::keys::Combo::parse).map_or_else(|| DEFAULT_FIX_KEY.to_string(), |c| c.code()),
            sw_skip: v["sw_skip"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            sw_hotkey: v["sw_hotkey"]
                .as_str()
                .and_then(crate::keys::Combo::parse)
                .map_or_else(|| DEFAULT_SWITCH_KEY.to_string(), |c| c.code()),
            pick_hotkey: v["pick_hotkey"].as_str().and_then(crate::keys::Combo::parse).map_or_else(|| DEFAULT_PICK_KEY.to_string(), |c| c.code()),
            ocr_hotkey: v["ocr_hotkey"].as_str().and_then(crate::keys::Combo::parse).map_or_else(|| DEFAULT_OCR_KEY.to_string(), |c| c.code()),
            cat_voice: v["cat_voice"].as_bool().unwrap_or(true),
            toys: {
                let mut t = crate::toys::Toys::from_value(&v["toys"]);
                // до 1.3 Котоглаз, Блохи, Лоток, Уши и Мяу-свитчер были всегда —
                // у обновившихся оставляем их, новому котику — только самое нужное
                if v["toys_v"].as_u64().unwrap_or(0) < 2 {
                    let add: &[crate::toys::Toy] = if old_user { &crate::toys::WAS_CORE } else { &crate::toys::FRESH };
                    for &x in add {
                        t.set(x, true);
                    }
                }
                // 1.5: мелочи переехали в раздел «Инструменты» — у кого что-то из них
                // было включено, раздел включаем, чтобы всё работало как раньше
                if v["toys_v"].as_u64().unwrap_or(0) < 3 && crate::toys::TOOLS.iter().any(|x| t.picked(*x)) {
                    t.set(crate::toys::Toy::Tools, true);
                }
                t
            },
            dbl_term: v["dbl_term"].as_bool().unwrap_or(old_user),
            pins: crate::pins::from_value(&v["pins"]),
            home_theme: v["home_theme"].as_u64().unwrap_or(0).min(2) as u8,
            home_accent: v["home_accent"].as_u64().unwrap_or(0).min(4) as u8,
            home_order: v["home_order"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).take(32).collect(),
        }
    }

    /// Добавляет проект, если этой папки ещё нет в списке. Возвращает true, если добавил.
    pub fn add_project(&mut self, path: &str) -> bool {
        let p = Project::from_path(path);
        if p.path.is_empty() || self.projects.iter().any(|q| q.path.eq_ignore_ascii_case(&p.path)) {
            return false;
        }
        self.projects.push(p);
        true
    }

    pub fn to_value(&self) -> Value {
        json!({
            "offset": self.offset,
            "width": self.width,
            "notify": self.notify,
            "notify_min_secs": self.notify_min_secs,
            "start_dir": self.start_dir,
            "command": self.command,
            "projects": self.projects.iter().map(|p| json!({"name": p.name, "path": p.path})).collect::<Vec<_>>(),
            "overlay": self.overlay.to_value(),
            "player": self.player.to_value(),
            "chatty": self.chatty,
            "city": self.city.as_ref().map(|c| json!({"name": c.name, "full": c.full, "lat": c.lat, "lon": c.lon})),
            "birthday": self.birthday.map(|(d, m)| json!([d, m])),
            "born": self.born,
            "litter_total": self.litter_total,
            "litter_nag": self.litter_nag,
            "litter_auto": self.litter_auto,
            "litter_auto_at": self.litter_auto_at,
            "litter_auto_got": self.litter_auto_got,
            "litter_old_dl": self.litter_old_dl,
            "litter_tg": self.litter_tg,
            "alarms": self.alarms.iter().map(|a| json!({
                "id": a.id, "kind": a.kind.code(), "label": a.label, "at": a.at, "every": a.every, "span": a.span,
            })).collect::<Vec<_>>(),
            "alarm_sound": self.alarm_sound,
            "voice_on": self.voice_on,
            "voice_hotkey": self.voice_hotkey,
            "tg_token": crate::telegram::protect(&self.tg_token),
            "tg_chat": self.tg_chat,
            "tg_name": self.tg_name,
            "tg_on": self.tg_on,
            "tg_away": self.tg_away,
            "tg_done": self.tg_done,
            "tg_need": self.tg_need,
            "tg_pc": self.tg_pc,
            "tg_reply": self.tg_reply,
            "tg_remote": self.tg_remote,
            "tg_wx_morning": self.tg_wx_morning,
            "tg_wx_at": self.tg_wx_at,
            "tg_wx_day": self.tg_wx_day,
            "tg_wx_rain": self.tg_wx_rain,
            "tg_topics": self.tg_topics,
            "tg_easy": self.tg_easy,
            "tg_power": self.tg_power,
            "upd_auto": self.upd_auto,
            "upd_seen": self.upd_seen,
            "sw_on": self.sw_on,
            "sw_typos": self.sw_typos,
            "sw_auto": self.sw_auto,
            "sw_layout_auto": self.sw_layout_auto,
            "sw_ask": self.sw_ask,
            "sw_net": self.sw_net,
            "sw_fix_hotkey": self.sw_fix_hotkey,
            "sw_skip": self.sw_skip,
            "sw_hotkey": self.sw_hotkey,
            "pick_hotkey": self.pick_hotkey,
            "ocr_hotkey": self.ocr_hotkey,
            "cat_voice": self.cat_voice,
            "toys": self.toys.to_value(),
            "toys_v": 3,
            "dbl_term": self.dbl_term,
            "pins": self.pins,
            "home_theme": self.home_theme,
            "home_accent": self.home_accent,
            "home_order": self.home_order,
        })
    }

    pub fn save(&self) {
        let v = self.to_value();
        let dir = data_dir();
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(text) = serde_json::to_string_pretty(&v) {
            let _ = std::fs::write(dir.join("config.json"), text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_hotkey, Config, Overlay, Project};
    use serde_json::json;

    #[test]
    fn project_name_from_folder() {
        assert_eq!(Project::from_path(r"D:\Projects\Cat Game").name, "Cat Game");
        assert_eq!(Project::from_path(r"D:\Projects\Cat Game\").path, r"D:\Projects\Cat Game");
        assert_eq!(Project::from_path(r"D:\").name, "D:");
    }

    #[test]
    fn projects_roundtrip() {
        let mut c = Config::from_value(&json!({"projects": [
            {"name": "Игра", "path": r"D:\Projects\Cat Game"},
            {"path": r"C:\Work\Site"},
            {"name": "пусто", "path": ""},
        ]}));
        assert_eq!(c.projects.len(), 2);
        assert_eq!(c.projects[0].name, "Игра");
        assert_eq!(c.projects[1].name, "Site");
        assert!(!c.add_project(r"d:\projects\cat game\"), "дубликат");
        assert!(c.add_project(r"E:\New"));
        let again = Config::from_value(&c.to_value());
        assert_eq!(again.projects, c.projects);
        assert!(Config::from_value(&json!({})).projects.is_empty());
    }

    #[test]
    fn toys_for_new_and_old_cats() {
        use crate::toys::Toy;
        // новый котик: только Погода и Праздники, двойной клик — Кошкин дом
        let fresh = Config::from_value(&json!({}));
        assert!(fresh.toys.has(Toy::Weather) && fresh.toys.has(Toy::Holidays));
        assert!(!fresh.toys.has(Toy::Switch) && !fresh.toys.has(Toy::Eye) && !fresh.toys.has(Toy::Claude));
        assert!(!fresh.dbl_term);
        // обновился с прошлой версии: прежняя основа остаётся, двойной клик — как был
        let old = Config::from_value(&json!({"born": 20261126, "toys": ["claude"]}));
        for t in crate::toys::WAS_CORE {
            assert!(old.toys.has(t), "{t:?}");
        }
        assert!(old.toys.has(Toy::Claude) && !old.toys.has(Toy::Weather) && old.dbl_term);
        // выключенное после обновления назад не включается
        let mut c = old;
        c.toys.set(Toy::Switch, false);
        c.dbl_term = false;
        let again = Config::from_value(&c.to_value());
        assert!(!again.toys.has(Toy::Switch) && !again.dbl_term);
    }

    #[test]
    fn city_and_birthdays_roundtrip() {
        let mut c = Config::from_value(&json!({}));
        assert!(c.city.is_none() && c.birthday.is_none() && c.born == 0);
        c.city = Some(super::City { name: "Киев".into(), full: "Киев, Украина".into(), lat: 50.45, lon: 30.52 });
        c.birthday = Some((14, 3));
        c.born = 20261126;
        let again = Config::from_value(&c.to_value());
        assert_eq!((again.city, again.birthday, again.born), (c.city, c.birthday, c.born));
        assert!(Config::from_value(&json!({"birthday": [32, 1]})).birthday.is_none());
    }

    #[test]
    fn hotkeys() {
        assert_eq!(parse_hotkey("Ctrl+Alt+K"), Some((0x3, b'K' as u32)));
        assert_eq!(parse_hotkey("Win+Shift+F2"), Some((0xC, 0x71)));
        assert_eq!(parse_hotkey("K"), None);
        assert_eq!(parse_hotkey("Alt+Foo"), None);
    }

    #[test]
    fn player_roundtrip() {
        let mut c = Config::from_value(&json!({}));
        assert_eq!(c.player, super::Player::default());
        c.player.style = 3;
        c.player.place = 3;
        c.player.x = 640;
        c.player.card = false;
        assert_eq!(Config::from_value(&c.to_value()).player, c.player);
        assert_eq!(Config::from_value(&json!({"player": {"style": 99, "wheel": 7}})).player.style, 4);
    }

    #[test]
    fn overlay_roundtrip() {
        let mut c = Config::from_value(&json!({}));
        assert_eq!(c.overlay, Overlay::default());
        c.overlay.on = true;
        c.overlay.corner = 2;
        c.overlay.toggle_item("clock");
        c.overlay.toggle_item("cpu");
        let again = Config::from_value(&c.to_value());
        assert_eq!(again.overlay, c.overlay);
        assert_eq!(again.overlay.items, vec!["ram", "gpu", "gputemp", "net", "clock"]);
        let bad = Config::from_value(&json!({"overlay": {"corner": 9, "items": ["clock", "nope", "cpu"]}}));
        assert_eq!(bad.overlay.corner, 3);
        assert_eq!(bad.overlay.items, vec!["cpu", "clock"]);
    }
}
