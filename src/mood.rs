//! Настроение котика: реакции на компьютер, время суток и на тебя.
//!
//! Раз в 5 секунд котик смотрит на датчики, сеть и «Загрузки», раз в секунду —
//! на часы и на то, трогал ли ты мышь или клавиатуру, а клики, поглаживания
//! и перетаскивание замечает сразу. Реакция — анимация и короткая реплика
//! на плашке на несколько секунд. Важное (диск, интернет, батарея) ещё и
//! всплывает уведомлением.
//!
//! Пока Claude работает (или котика не видно), котик занят и на компьютер
//! не отвлекается: новости откладывает, а устаревшие потом выкидывает.
//! Твои жесты — сразу и поверх всего; новый жест сменяет прошлый.

use crate::art::Anim;
use crate::sensors::{fmt_bytes, fmt_uptime, Snapshot};
use crate::watch::World;
use crate::weather::Weather;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub key: &'static str,
    pub anim: Anim,
    pub line1: String,
    pub line2: String,
    pub until: Instant,
    /// Это сделал ты сам (погладил, тыкнул, потащил): показываем даже поверх работы Claude.
    pub user: bool,
}

/// Уведомление над панелью задач для важного.
#[derive(Debug, PartialEq)]
pub struct Alert {
    pub title: String,
    pub sub: String,
    pub sad: bool,
}

struct Kind {
    key: &'static str,
    anim: Anim,
    secs: u64,
    /// Не чаще, чем раз в столько секунд.
    cooldown: u64,
    important: bool,
    user: bool,
    phrases: &'static [&'static str],
}

const fn k(key: &'static str, anim: Anim, secs: u64, cooldown: u64, phrases: &'static [&'static str]) -> Kind {
    Kind { key, anim, secs, cooldown, important: false, user: false, phrases }
}

const fn important(mut kd: Kind) -> Kind {
    kd.important = true;
    kd
}

const fn user(mut kd: Kind) -> Kind {
    kd.user = true;
    kd
}

const KINDS: &[Kind] = &[
    k("cpu", Anim::Wheel, 8, 900, &["Кто включил турбину?", "Бегу, бегу!", "Процессор пыхтит", "Лапки горят!"]),
    k("ram", Anim::Dizzy, 8, 1200, &["Голова пухнет", "Память забита", "Всё кружится…"]),
    k("gpuhot", Anim::Hot, 8, 1200, &["Видеокарта горячая", "Жарко, дай веер", "Тут жарить можно"]),
    k("hot", Anim::Hot, 8, 1200, &["Ноутбук греется", "Жарко!", "Подуй на меня"]),
    important(k("disk", Anim::Shock, 8, 43200, &["Шкаф трещит!", "Диск почти полный", "Выкинь что-нибудь"])),
    k("usb", Anim::Sniff, 7, 0, &["О, флешка!", "Что это у нас?", "Новая вещь!"]),
    k("download", Anim::Box, 7, 30, &["Посылка пришла!", "Скачалось!", "Доставка!"]),
    important(k("netlost", Anim::Sad, 8, 0, &["Мыши съели интернет", "Интернет пропал", "Где интернет?!"])),
    k("netback", Anim::Happy, 6, 0, &["Интернет нашёлся!", "Сеть вернулась", "Снова онлайн!"]),
    important(k("battery", Anim::Hungry, 8, 1800, &["Кушать хочу…", "Миска пустая", "Батарейка садится"])),
    k("charging", Anim::Eat, 6, 20, &["Ням, зарядка!", "Подкрепимся", "Вкусное электричество"]),
    k("unplug", Anim::Hungry, 6, 20, &["Эй, где зарядка?", "Отобрали миску!", "Живу на запасах"]),
    k("uptime", Anim::Yawn, 8, 86400, &["Глаза слипаются", "Перезагрузи меня", "Я так устал…"]),
    k("back", Anim::Meow, 5, 0, &["О, вернулся!", "Я не спал, честно", "Скучал!"]),
    k("morning", Anim::Happy, 6, 0, &["Доброе утро!", "Утро! Кофе?", "Мяу, утро!"]),
    k("night", Anim::Yawn, 8, 0, &["Иди спать, герой", "Уже ночь…", "Спать пора!"]),
    k("friday", Anim::Dance, 8, 0, &["Пятница!", "Танцуем, пятница!", "Выходные близко!"]),
    k("newyear", Anim::NewYear, 8, 7200, &["Хо-хо-мяу!", "Скоро Новый год!", "Где мой подарок?"]),
    k("chatter", Anim::Confused, 6, 1800, &["Скучно…", "Погладь меня", "Мяу?", "Чем займёмся?"]),
    // пачка 2: что ты делаешь
    k("game", Anim::Game, 7, 0, &["Во что играем?", "Я болею за тебя!", "Дай поиграть!", "Удачи, игрок!"]),
    k("gameover", Anim::Happy, 7, 0, &["Ну как, победил?", "Наигрался?", "Теперь моя очередь!", "Хорошая катка!"]),
    k("call", Anim::Call, 7, 0, &["Тсс, звонок!", "Я тихо-тихо", "Передай привет!", "Мяу в микрофон?"]),
    k("callend", Anim::Meow, 6, 0, &["Наговорился?", "Звонок закончен", "Теперь со мной!"]),
    k("hung", Anim::Facepalm, 7, 120, &["Оно зависло…", "Не отвечает!", "Ну вот опять…", "Подождём чуть-чуть"]),
    k("install", Anim::Box, 7, 60, &["Что ставим?", "Новая программа!", "Распаковываю!", "Помочь с коробкой?"]),
    k("movie", Anim::Headphones, 7, 600, &["Хорошее кино?", "Я тоже смотрел!", "Что дальше смотрим?", "Попкорн кончился?"]),
    k("litter", Anim::Scoop, 8, 0, &["Лоток переполнен!", "Пора убрать лоток", "Мусор копится…", "Уберёмся?"]),
    user(k("cleaned", Anim::Happy, 6, 0, &["Чистота!", "Лоток чистый!", "Вот это порядок!", "Мур, как чисто!"])),
    k("flea", Anim::Scratch, 8, 0, &["Кажется, блоха!", "Чешется что-то…", "Блоха! Глянь", "Кто-то подозрительный"]),
    k("news", Anim::Box, 3600, 0, &["Свежая газета!", "Кошачья неделя!", "Почта пришла!"]),
    important(k("health", Anim::Sad, 10, 0, &["Компьютеру нехорошо", "Что-то не так с ПК", "Глянь «Здоровье ПК»"])),
    // Мяу-свитчер
    k("layout", Anim::Confused, 5, 300, &["Мяу? Раскладка!", "Это по-марсиански?", "Не та раскладка!", "Абракадабра!"]),
    user(k("layoutfix", Anim::Happy, 3, 0, &["Исправил!", "Мур, так лучше", "Вот, по-человечески"])),
    user(k("typofix", Anim::Happy, 3, 90, &[
        "Поймал опечатку!", "Мур, поправил", "Лапкой — раз!", "Вернул буковку", "Склеил, как было",
        "Цап — и без ошибок", "Я внимательный кот", "Пиши, я подчищу", "Мяу, так правильно", "Опечатка поймана",
    ])),
    // пачка 3: погода, праздники, дни рождения, времена года
    k("storm", Anim::Umbrella, 8, 3 * 3600, &["Гроза! Страшно!", "Гремит! Прячусь!", "Ой, гроза идёт"]),
    k("rain", Anim::Umbrella, 7, 6 * 3600, &["Возьми зонтик!", "На улице мокро", "Кап-кап-кап…"]),
    k("snow", Anim::Cold, 7, 6 * 3600, &["Снег идёт!", "Пушистый снег!", "Белым-бело!"]),
    k("frost", Anim::Cold, 7, 0, &["Бррр, мороз!", "Одевайся теплее!", "Лапки мёрзнут"]),
    k("heat", Anim::Hot, 7, 0, &["На улице пекло!", "Жара! Пей воду", "Сиди в тенёчке"]),
    k("nice", Anim::Sun, 7, 0, &["Солнце! Погуляем?", "Отличная погода!", "Иди погрейся!"]),
    important(k("birthday", Anim::Party, 10, 0, &["С днём рождения!", "Мур! Праздник!", "Ура, твой день!"])),
    k("catbday", Anim::Party, 8, 0, &["У меня день рождения!", "Мой праздник! Мур!", "Где мой торт?"]),
    k("valentine", Anim::Purr, 7, 0, &["Люблю тебя, мур!", "С днём влюблённых!", "Мур-валентинка"]),
    k("catday", Anim::Party, 7, 0, &["Сегодня день кошек!", "Мой праздник!", "Где мой подарок?"]),
    k("march8", Anim::Party, 7, 0, &["С 8 Марта!", "Весна и цветы!", "Мур-поздравляю!"]),
    k("april1", Anim::Confused, 7, 0, &["Гав!", "Я вообще-то собака", "Спина белая!"]),
    k("progday", Anim::Party, 7, 0, &["С днём программиста!", "256-й день! Ура!", "Код без багов!"]),
    k("sept1", Anim::Meow, 7, 0, &["1 сентября!", "Пора учиться!", "Новый учебный год"]),
    k("halloween", Anim::Party, 7, 0, &["Буу! Хеллоуин!", "Сладость или гадость!", "Я чёрный кот!"]),
    k("friday13", Anim::Shock, 7, 0, &["Пятница, 13-е!", "Чёрный кот — это я", "Сегодня осторожно!"]),
    k("spring", Anim::Sun, 7, 0, &["Весна пришла!", "Мартовский кот!", "Тает, капель!"]),
    k("summer", Anim::Sun, 7, 0, &["Лето! Ура!", "Лето пришло!", "Каникулы, мур!"]),
    k("autumn", Anim::Umbrella, 7, 0, &["Осень пришла", "Листья падают", "Пора в плед"]),
    k("winter", Anim::Cold, 7, 0, &["Зима пришла!", "Скоро снег!", "Пора в тёплый дом"]),
    user(k("pet", Anim::Purr, 4, 15, &["Мрррр", "Ещё, ещё…", "Мур-мур"])),
    user(k("poke", Anim::Angry, 4, 0, &["Ещё раз — укушу!", "Хватит тыкать!", "Шшшш!"])),
    user(k("drag", Anim::Shock, 3, 0, &["Куда меня?!", "Аккуратнее!", "Я сам дойду!"])),
];

/// Сколько отложенная реакция остаётся новостью. Потом её нет смысла говорить.
fn fresh(key: &str) -> Duration {
    let secs = match key {
        // жесты и болтовню не откладываем вовсе
        "pet" | "poke" | "drag" | "chatter" => 0,
        // важное
        "disk" | "netlost" | "battery" => 10 * 60,
        // погода и блохи
        "storm" | "rain" | "snow" | "frost" | "heat" | "nice" | "flea" | "litter" | "health" => 30 * 60,
        // время суток, праздники, дни рождения — до конца дня
        "morning" | "night" | "friday" | "newyear" | "uptime" | "birthday" | "catbday" | "valentine" | "catday"
        | "march8" | "april1" | "progday" | "sept1" | "halloween" | "friday13" | "spring" | "summer" | "autumn"
        | "winter" => 12 * 3600,
        // события: флешка, загрузка, зарядка, игра, звонок…
        _ => 45,
    };
    Duration::from_secs(secs)
}

/// Противоположное событие отменяет ещё не сказанное: «интернет пропал»
/// после «нашёлся» уже неправда.
fn opposite(key: &str) -> Option<&'static str> {
    Some(match key {
        "netlost" => "netback",
        "netback" => "netlost",
        "charging" => "unplug",
        "unplug" => "charging",
        "call" => "callend",
        "callend" => "call",
        "game" => "gameover",
        "gameover" => "game",
        _ => return None,
    })
}

/// Реакция, которая ждёт своей очереди. Прерванная помнит фразу и сколько ей оставалось.
#[derive(Debug)]
struct Pending {
    key: &'static str,
    line2: String,
    phrase: String,
    left: Option<Duration>,
    since: Instant,
}

/// После того как Claude закончил, котик даёт увидеть «Готово», а потом
/// рассказывает отложенное.
const GRACE: Duration = Duration::from_secs(4);
/// После клика или перетаскивания движения мыши — не поглаживание.
const CALM: Duration = Duration::from_millis(1500);
/// Сколько котик обижается после тычков: мышкой не погладить, только зажать.
const GRUDGE: Duration = Duration::from_secs(10);
/// Меньше этого прерванное не досматриваем.
const MIN_LEFT: Duration = Duration::from_secs(2);

fn kind(key: &str) -> &'static Kind {
    KINDS.iter().find(|k| k.key == key).expect("неизвестная реакция")
}

/// «1 год», «3 года», «5 лет».
fn years(n: u32) -> String {
    let w = match (n % 10, n % 100) {
        (_, 11..=14) => "лет",
        (1, _) => "год",
        (2..=4, _) => "года",
        _ => "лет",
    };
    format!("{n} {w}")
}

fn day_of_year(c: Clock) -> u32 {
    let leap = (c.year.is_multiple_of(4) && !c.year.is_multiple_of(100)) || c.year.is_multiple_of(400);
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    days[..(c.month as usize).saturating_sub(1).min(12)].iter().sum::<u32>() + c.day as u32
}

/// Сколько секунд после запуска котик только присматривается (флешки, зарядка, сеть).
const WARMUP: Duration = Duration::from_secs(20);

/// Время по часам компьютера.
#[derive(Clone, Copy, Debug, Default)]
pub struct Clock {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    /// 0 — воскресенье.
    pub weekday: u8,
    pub hour: u8,
}

impl Clock {
    pub fn now() -> Clock {
        let mut t = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
        Clock { year: t.wYear, month: t.wMonth as u8, day: t.wDay as u8, weekday: t.wDayOfWeek as u8, hour: t.wHour as u8 }
    }

    pub fn date(&self) -> u32 {
        self.year as u32 * 10000 + self.month as u32 * 100 + self.day as u32
    }
}

pub struct Mood {
    /// 0 — молчун (только важное), 1 — иногда, 2 — болтун.
    pub chatty: u8,
    cur: Option<Reaction>,
    last: HashMap<&'static str, Instant>,
    said: HashMap<&'static str, usize>,
    rng: u64,
    born: Instant,
    cpu_since: Option<Instant>,
    ram_since: Option<Instant>,
    net: Option<bool>,
    net_flip: u8,
    ac: Option<bool>,
    removable: Option<Vec<String>>,
    download: Option<SystemTime>,
    away: bool,
    pokes: VecDeque<Instant>,
    pet: i32,
    pet_x: Option<(i32, i32, Instant)>,
    /// Ключ → дата, когда уже говорил («раз в день»).
    daily: HashMap<&'static str, u32>,
    /// Реакции, которые ждут, пока закончится текущая (или пока котик освободится).
    queue: VecDeque<Pending>,
    /// Котик свободен (Claude не работает и котика видно) и с какого момента.
    free: bool,
    free_since: Option<Instant>,
    busy_since: Option<Instant>,
    /// До какого момента движения мыши не считаем поглаживанием.
    calm_until: Option<Instant>,
    /// До какого момента котик обижен после тычков.
    grudge_until: Option<Instant>,
    /// Что котик решил сказать с последнего раза: (ключ, фраза, вторая строка). Забирает Telegram.
    pub said_now: Vec<(&'static str, String, String)>,
    /// Пачка 2: игры (процесс → название и с какого момента), звонок, кино.
    games: HashMap<u32, (String, Instant)>,
    call: Option<(String, Instant)>,
    /// Сколько осмотров подряд звонок есть (или его нет) — чтобы не дёргаться от проверки микрофона.
    call_flip: u8,
    hung_hwnd: Option<usize>,
    installers: HashSet<u32>,
    movie: Option<Instant>,
    /// Игра или видео на весь экран, или звонок: котик не шумит и не болтает.
    dnd: bool,
    /// Твой день рождения (день, месяц) и когда котик поселился у тебя (ГГГГММДД).
    pub birthday: Option<(u8, u8)>,
    pub cat_born: u32,
    /// Игрушка «Праздники»: пятница, праздники, дни рождения.
    pub holidays: bool,
    /// Когда день рождения поменяли в окне: пока листаешь даты, котик не поздравляет.
    birthday_set: Option<Instant>,
    /// Про каких «блох» котик уже сказал.
    fleas_seen: HashSet<String>,
}

/// Больше реакций в очереди не держим: старые новости никому не нужны.
const QUEUE_MAX: usize = 3;

impl Mood {
    pub fn new(chatty: u8, now: Instant) -> Mood {
        let seed = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64);
        Mood {
            chatty,
            cur: None,
            last: HashMap::new(),
            said: HashMap::new(),
            rng: seed | 1,
            born: now,
            cpu_since: None,
            ram_since: None,
            net: None,
            net_flip: 0,
            ac: None,
            removable: None,
            download: None,
            away: false,
            pokes: VecDeque::new(),
            pet: 0,
            pet_x: None,
            daily: HashMap::new(),
            queue: VecDeque::new(),
            free: true,
            free_since: None,
            busy_since: None,
            calm_until: None,
            grudge_until: None,
            said_now: Vec::new(),
            games: HashMap::new(),
            call: None,
            call_flip: 0,
            hung_hwnd: None,
            installers: HashSet::new(),
            movie: None,
            dnd: false,
            birthday: None,
            cat_born: 0,
            holidays: false,
            birthday_set: None,
            fleas_seen: HashSet::new(),
        }
    }

    fn rand(&mut self, n: usize) -> usize {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % n.max(1) as u64) as usize
    }

    /// Текущая реакция, если она ещё не закончилась. Закончилась — следующая
    /// из очереди, если котик свободен.
    /// Котик держит газету — забрать её (клик по котику). Была ли газета.
    pub fn take_news(&mut self, now: Instant) -> bool {
        self.expire(now);
        if self.cur.as_ref().is_some_and(|r| r.key == "news") {
            self.cur = None;
            return true;
        }
        false
    }

    pub fn current(&mut self, now: Instant) -> Option<&Reaction> {
        self.expire(now);
        let settled = self.free_since.is_none_or(|t| now.duration_since(t) >= GRACE);
        if self.cur.is_none() && self.free && settled {
            self.next(now);
        }
        self.cur.as_ref()
    }

    fn expire(&mut self, now: Instant) {
        if self.cur.as_ref().is_some_and(|r| now >= r.until) {
            self.cur = None;
        }
    }

    /// Следующая из очереди: сначала важное, устаревшее выкидываем.
    fn next(&mut self, now: Instant) {
        self.queue.retain(|p| {
            let ok = now.duration_since(p.since) <= fresh(p.key);
            if !ok {
                log(&format!("{}: устарело, не сказал", p.key));
            }
            ok
        });
        let i = self.queue.iter().position(|p| kind(p.key).important).unwrap_or(0);
        if let Some(p) = self.queue.remove(i) {
            self.show(p, now);
        }
    }

    /// Claude работает или котика не видно — котик занят. Начатую реакцию
    /// (кроме твоего жеста) ставит на паузу и досмотрит потом.
    pub fn set_free(&mut self, free: bool, now: Instant) {
        if free == self.free {
            return;
        }
        self.free = free;
        if free {
            // пауза перед отложенным — только после настоящей работы, не после «Мяу»
            let worked = self.busy_since.is_some_and(|t| now.duration_since(t) >= Duration::from_secs(3));
            self.free_since = worked.then_some(now);
        } else {
            self.busy_since = Some(now);
            if self.cur.as_ref().is_some_and(|r| !r.user) {
                self.pause(now);
            }
        }
    }

    /// Убирает текущую реакцию в начало очереди с оставшимся временем.
    fn pause(&mut self, now: Instant) {
        let Some(r) = self.cur.take() else { return };
        let left = r.until.saturating_duration_since(now);
        if r.user || left < MIN_LEFT {
            return;
        }
        self.queue.retain(|p| p.key != r.key);
        self.queue.push_front(Pending { key: r.key, line2: r.line2, phrase: r.line1, left: Some(left), since: now });
    }

    /// Фраза без повтора подряд.
    fn pick(&mut self, key: &'static str) -> String {
        let kd = kind(key);
        let n = kd.phrases.len();
        let mut i = self.rand(n);
        if n > 1 && self.said.get(key) == Some(&i) {
            i = (i + 1 + self.rand(n - 1)) % n;
        }
        self.said.insert(key, i);
        kd.phrases[i].to_string()
    }

    /// Ставит реакцию на плашку.
    fn show(&mut self, p: Pending, now: Instant) {
        let kd = kind(p.key);
        log(&format!("{}: «{}» {}", p.key, p.phrase, p.line2));
        self.cur = Some(Reaction {
            key: p.key,
            anim: kd.anim,
            line1: p.phrase,
            line2: p.line2,
            until: now + p.left.unwrap_or(Duration::from_secs(kd.secs)),
            user: kd.user,
        });
    }

    fn enqueue(&mut self, p: Pending) {
        if fresh(p.key).is_zero() {
            return;
        }
        self.queue.retain(|q| q.key != p.key);
        if self.queue.len() >= QUEUE_MAX {
            // места нет — выкидываем самое старое неважное
            let i = self.queue.iter().position(|q| !kind(q.key).important).unwrap_or(0);
            self.queue.remove(i);
        }
        log(&format!("{}: отложил", p.key));
        self.queue.push_back(p);
    }

    /// Показать реакцию (или отложить, если котик занят). Возвращает
    /// уведомление, если это важно.
    pub fn fire(&mut self, key: &'static str, line2: String, now: Instant) -> Option<Alert> {
        let kd = kind(key);
        if self.chatty == 0 && !kd.important {
            log(&format!("{key}: молчун"));
            return None;
        }
        self.expire(now);
        // то же самое ещё на экране — просто продлеваем
        if let Some(r) = self.cur.as_mut().filter(|r| r.key == key) {
            r.until = r.until.max(now + Duration::from_secs(kd.secs));
            r.line2 = line2;
            return None;
        }
        let cooldown = Duration::from_secs(if self.chatty >= 2 { kd.cooldown / 2 } else { kd.cooldown });
        if self.last.get(key).is_some_and(|&t| now.duration_since(t) < cooldown) {
            return None;
        }
        self.last.insert(key, now);
        // противоположное ещё не сказано (или говорится) — уже неправда
        if let Some(o) = opposite(key) {
            self.queue.retain(|p| p.key != o);
            if self.cur.as_ref().is_some_and(|r| r.key == o) {
                self.cur = None;
            }
        }
        let phrase = self.pick(key);
        if self.said_now.len() < 16 {
            self.said_now.push((key, phrase.clone(), line2.clone()));
        }
        let p = Pending { key, line2: line2.clone(), phrase: phrase.clone(), left: None, since: now };
        let cur = self.cur.as_ref().map(|r| (r.user, kind(r.key).important));
        if kd.user {
            // твой жест — сразу; прошлый жест забываем, остальное досмотрим потом
            if self.cur.as_ref().is_some_and(|r| r.user) {
                self.cur = None;
            }
            self.pause(now);
            self.show(p, now);
        } else if !self.free {
            // котик занят Claude или его не видно — откладываем (болтовню — нет)
            self.enqueue(p);
        } else {
            match cur {
                None => self.show(p, now),
                // важное перебивает обычное
                Some((false, false)) if kd.important => {
                    self.pause(now);
                    self.show(p, now);
                }
                Some(_) => self.enqueue(p),
            }
        }
        kd.important.then(|| Alert { title: phrase, sub: line2, sad: key == "netlost" })
    }

    fn warm(&self, now: Instant) -> bool {
        now.duration_since(self.born) >= WARMUP
    }

    /// Свежие показания датчиков (раз в 5 секунд).
    pub fn on_snapshot(&mut self, s: &Snapshot, now: Instant) -> Option<Alert> {
        let removable: Vec<String> = s.disks.iter().filter(|d| d.removable).map(|d| d.root.clone()).collect();
        let new_usb = self
            .removable
            .as_ref()
            .and_then(|old| s.disks.iter().find(|d| d.removable && !old.contains(&d.root)))
            .map(|d| if d.label.is_empty() { d.root.clone() } else { format!("{} {}", d.root, d.label) });
        if !s.disks.is_empty() {
            self.removable = Some(removable);
        }
        let plugged = s.battery.as_ref().map(|b| b.on_ac);
        let charging = matches!((self.ac, plugged), (Some(false), Some(true)));
        let unplugged = matches!((self.ac, plugged), (Some(true), Some(false)));
        if plugged.is_some() {
            self.ac = plugged;
        }
        if !self.warm(now) {
            return None;
        }
        let mut alert = None;
        let mut take = |a: Option<Alert>| {
            if alert.is_none() {
                alert = a;
            }
        };
        if let Some(name) = new_usb {
            take(self.fire("usb", name, now));
        }
        let pct = s.battery.as_ref().map_or(0, |b| b.percent);
        if charging {
            take(self.fire("charging", format!("заряд {pct}%"), now));
        }
        if unplugged {
            take(self.fire("unplug", format!("заряд {pct}%"), now));
        }
        // процессор и память: только если держится 15 секунд
        let sustained = |since: &mut Option<Instant>, high: bool| {
            if high {
                now.duration_since(*since.get_or_insert(now)) >= Duration::from_secs(15)
            } else {
                *since = None;
                false
            }
        };
        if sustained(&mut self.cpu_since, s.cpu >= 90.0) {
            take(self.fire("cpu", format!("процессор {:.0}%", s.cpu), now));
        }
        let ram = s.ram_pct();
        if sustained(&mut self.ram_since, ram >= 90.0) {
            take(self.fire("ram", format!("память {:.0}%", ram), now));
        }
        if let Some(t) = s.gpus.iter().find(|g| g.nvidia).and_then(|g| g.temp).filter(|&t| t >= 85.0) {
            take(self.fire("gpuhot", format!("видеокарта {:.0}°", t), now));
        }
        if let Some(t) = s.temp.filter(|&t| t >= 85.0) {
            take(self.fire("hot", format!("ноутбук {:.0}°", t), now));
        }
        if let Some(d) = s
            .disks
            .iter()
            .find(|d| !d.removable && (d.free * 20 < d.total || d.free < 5 << 30))
        {
            take(self.fire("disk", format!("{} свободно {}", d.root, fmt_bytes(d.free)), now));
        }
        if let Some(b) = s.battery.as_ref().filter(|b| !b.on_ac && b.percent <= 15) {
            take(self.fire("battery", format!("заряд {}%", b.percent), now));
        }
        if s.uptime >= 7 * 86400 {
            take(self.fire("uptime", format!("без перезагрузки {}", fmt_uptime(s.uptime)), now));
        }
        alert
    }

    /// Есть ли интернет (раз в секунду). Пропажу и возврат подтверждаем тремя замерами подряд.
    pub fn on_net(&mut self, online: bool, now: Instant) -> Option<Alert> {
        match self.net {
            None => {
                self.net = Some(online);
                None
            }
            Some(prev) if prev == online => {
                self.net_flip = 0;
                None
            }
            Some(_) => {
                self.net_flip += 1;
                if self.net_flip < 3 {
                    return None;
                }
                self.net_flip = 0;
                self.net = Some(online);
                if !self.warm(now) {
                    return None;
                }
                if online {
                    self.fire("netback", String::new(), now)
                } else {
                    self.fire("netlost", "нет подключения".into(), now)
                }
            }
        }
    }

    /// Самый свежий файл в «Загрузках» (имя, время изменения).
    pub fn on_download(&mut self, newest: Option<(String, SystemTime)>, now: Instant) -> Option<Alert> {
        let (name, t) = newest?;
        match self.download {
            None => {
                self.download = Some(t);
                None
            }
            Some(seen) if t > seen => {
                self.download = Some(t);
                self.fire("download", name, now)
            }
            _ => None,
        }
    }

    /// Часы и сколько секунд ты ничего не трогал (раз в секунду).
    pub fn on_clock(&mut self, c: Clock, idle: u64, now: Instant) -> Option<Alert> {
        if idle >= 15 * 60 {
            self.away = true;
            return None;
        }
        if self.away && idle < 5 {
            self.away = false;
            return self.fire("back", String::new(), now);
        }
        if idle >= 60 {
            return None;
        }
        let date = c.date();
        let once = |m: &mut Mood, key: &'static str| -> Option<Alert> {
            if m.daily.get(key) == Some(&date) {
                return None;
            }
            m.daily.insert(key, date);
            m.fire(key, String::new(), now)
        };
        if (6..=11).contains(&c.hour) {
            if let Some(a) = once(self, "morning") {
                return Some(a);
            }
        }
        if (1..=4).contains(&c.hour) {
            if let Some(a) = once(self, "night") {
                return Some(a);
            }
        }
        if self.holidays && c.weekday == 5 && c.hour >= 17 {
            if let Some(a) = once(self, "friday") {
                return Some(a);
            }
        }
        // дни рождения и праздники — раз в день, когда ты за компьютером
        if self.holidays && self.warm(now) {
            let settled = self.birthday_set.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(15));
            for (key, line2) in self.today(c) {
                if key == "birthday" && !settled {
                    continue;
                }
                if self.daily.get(key) != Some(&date) {
                    self.daily.insert(key, date);
                    if let Some(a) = self.fire(key, line2, now) {
                        return Some(a);
                    }
                }
            }
        }
        let holidays = (c.month == 12 && c.day >= 20) || (c.month == 1 && c.day <= 7);
        if holidays && self.holidays && self.warm(now) {
            return self.fire("newyear", String::new(), now);
        }
        if self.chatty >= 2 && self.warm(now) && !self.dnd {
            return self.fire("chatter", String::new(), now);
        }
        None
    }

    /// Подозрительные программы (путь, имя) из «Блох». Про каждую — один раз.
    pub fn on_fleas(&mut self, fleas: &[(String, String)], now: Instant) -> Option<Alert> {
        let mut alert = None;
        for (path, name) in fleas {
            if self.fleas_seen.insert(path.to_lowercase()) {
                let a = self.fire("flea", name.clone(), now);
                alert = alert.or(a);
            }
        }
        alert
    }

    /// День рождения поменяли в окне.
    pub fn set_birthday(&mut self, b: Option<(u8, u8)>, now: Instant) {
        if b != self.birthday {
            self.birthday = b;
            self.birthday_set = Some(now);
        }
    }

    /// Что сегодня за день: дни рождения, праздники, первый день времени года.
    fn today(&self, c: Clock) -> Vec<(&'static str, String)> {
        let mut out = Vec::new();
        if self.birthday == Some((c.day, c.month)) {
            out.push(("birthday", "котик дарит тебе мурчание".to_string()));
        }
        let (by, bm, bd) = (self.cat_born / 10000, self.cat_born / 100 % 100, self.cat_born % 100);
        if self.cat_born > 0 && bm == c.month as u32 && bd == c.day as u32 && (c.year as u32) > by {
            out.push(("catbday", format!("мне {}", years(c.year as u32 - by))));
        }
        let holiday = match (c.day, c.month) {
            (14, 2) => Some(("valentine", "14 февраля")),
            (1, 3) | (8, 8) => Some(("catday", "праздник всех котиков")),
            (8, 3) => Some(("march8", "8 Марта")),
            (1, 4) => Some(("april1", "1 апреля, никому не верю")),
            (1, 9) => Some(("sept1", "день знаний")),
            (31, 10) => Some(("halloween", "31 октября")),
            _ => None,
        };
        out.extend(holiday.map(|(k, l)| (k, l.to_string())));
        // день программиста — 256-й день года
        if day_of_year(c) == 256 {
            out.push(("progday", "256-й день года".to_string()));
        }
        if c.weekday == 5 && c.day == 13 {
            out.push(("friday13", "держись рядом со мной".to_string()));
        }
        let season = match (c.day, c.month) {
            (1, 3) => Some("spring"),
            (1, 6) => Some("summer"),
            (1, 9) => Some("autumn"),
            (1, 12) => Some("winter"),
            _ => None,
        };
        out.extend(season.map(|k| (k, String::new())));
        out
    }

    /// Погода (раз в 5 секунд, пока она есть). Дождь и снег — не чаще раза в 6 часов,
    /// мороз, жара и хорошая погода — раз в день. Только когда ты за компьютером.
    pub fn on_weather(&mut self, w: &Weather, city: &str, c: Clock, idle: u64, now: Instant) -> Option<Alert> {
        if !self.warm(now) || idle >= 60 || self.dnd {
            return None;
        }
        let line2 = if city.is_empty() { w.line() } else { format!("{city}: {}", w.line()) };
        let key = if w.storm() {
            "storm"
        } else if w.snow() {
            "snow"
        } else if w.rain() {
            "rain"
        } else if w.temp <= -10.0 {
            "frost"
        } else if w.temp >= 30.0 {
            "heat"
        } else if w.nice() && (9..=19).contains(&c.hour) {
            "nice"
        } else {
            return None;
        };
        if matches!(key, "frost" | "heat" | "nice") {
            if self.daily.get(key) == Some(&c.date()) {
                return None;
            }
            self.daily.insert(key, c.date());
        }
        self.fire(key, line2, now)
    }

    /// Не мешать: идёт игра или видео на весь экран, или звонок. Котик молчит и не пищит.
    pub fn dnd(&self) -> bool {
        self.dnd
    }

    /// Идёт звонок: даже уведомления Claude без звука.
    pub fn in_call(&self) -> bool {
        self.call.is_some()
    }

    /// Что ты делаешь (раз в 2 секунды): игра, звонок, зависание, установка, кино.
    /// До конца «присматривания» после запуска только запоминает, что уже идёт.
    pub fn on_world(&mut self, w: &World, now: Instant) -> Option<Alert> {
        let warm = self.warm(now);
        let mut fired: Vec<(&'static str, String)> = Vec::new();

        // игры: новая на переднем плане — «во что играем», закрылась — «как успехи»
        if let Some(f) = w.fg.as_ref().filter(|f| f.game) {
            if let std::collections::hash_map::Entry::Vacant(e) = self.games.entry(f.pid) {
                e.insert((f.name.clone(), now));
                fired.push(("game", f.name.clone()));
            }
        }
        let gone: Vec<u32> = self.games.keys().filter(|p| !w.pids.contains(p)).copied().collect();
        for pid in gone {
            let (name, since) = self.games.remove(&pid).unwrap();
            let played = now.duration_since(since);
            if played >= Duration::from_secs(120) {
                fired.push(("gameover", format!("{name} · {}", fmt_uptime(played.as_secs()))));
            }
        }

        // звонок: программа для звонков слушает микрофон два осмотра подряд
        let calling = w.calling.first().map(|c| c.1.clone());
        if calling.is_some() == self.call.is_some() {
            self.call_flip = 0;
        } else {
            self.call_flip += 1;
            if self.call_flip >= 2 {
                self.call_flip = 0;
                match (calling, self.call.take()) {
                    (Some(app), _) => {
                        fired.push(("call", app.clone()));
                        self.call = Some((app, now));
                    }
                    (None, Some((app, since))) => {
                        let talk = now.duration_since(since);
                        if talk >= Duration::from_secs(60) {
                            fired.push(("callend", format!("{app} · {}", fmt_uptime(talk.as_secs()))));
                        }
                    }
                    (None, None) => {}
                }
            }
        }

        // зависшее окно — один раз на окно
        match w.fg.as_ref().filter(|f| f.hung) {
            Some(f) if self.hung_hwnd != Some(f.hwnd) => {
                self.hung_hwnd = Some(f.hwnd);
                fired.push(("hung", f.name.clone()));
            }
            Some(_) => {}
            None => self.hung_hwnd = None,
        }

        // установщик открыл окно
        for (pid, title) in &w.installers {
            if self.installers.insert(*pid) {
                fired.push(("install", title.clone()));
            }
        }
        self.installers.retain(|p| w.pids.contains(p));

        // кино: браузер или плеер на весь экран со звуком; вышел из него — «хорошее кино?»
        let watching = w.fg.as_ref().is_some_and(|f| f.fullscreen && f.player && f.playing && !f.game);
        if watching {
            self.movie.get_or_insert(now);
        } else if let Some(since) = self.movie.take() {
            let watched = now.duration_since(since);
            if watched >= Duration::from_secs(180) {
                fired.push(("movie", format!("смотрели {}", fmt_uptime(watched.as_secs()))));
            }
        }

        self.dnd = self.call.is_some() || w.fg.as_ref().is_some_and(|f| f.game || f.fullscreen);
        if !warm {
            return None;
        }
        let mut alert = None;
        for (key, line2) in fired {
            let a = self.fire(key, line2, now);
            alert = alert.or(a);
        }
        alert
    }

    /// Клик по котику. Пять кликов за 4 секунды — котик злится.
    pub fn on_poke(&mut self, now: Instant) -> bool {
        self.pokes.push_back(now);
        while self.pokes.front().is_some_and(|&t| now.duration_since(t) > Duration::from_secs(4)) {
            self.pokes.pop_front();
        }
        self.calm_until = Some(now + CALM);
        // тыкнули — мурчать перестал
        if self.cur.as_ref().is_some_and(|r| r.key == "pet") {
            self.cur = None;
        }
        if self.pokes.len() >= 5 {
            self.pokes.clear();
            self.fire("poke", String::new(), now);
            let angry = self.current(now).is_some_and(|r| r.key == "poke");
            if angry {
                self.grudge_until = Some(now + GRUDGE);
            }
            return angry;
        }
        false
    }

    /// Котика отпустили после перетаскивания.
    pub fn on_drop(&mut self, now: Instant) {
        self.calm_until = Some(now + CALM);
    }

    /// Мышь водит над котиком без кнопки: набрали две с половиной ширины кота — погладили.
    pub fn on_hover(&mut self, x: i32, y: i32, cat_w: i32, now: Instant) {
        // сразу после кликов и перетаскивания, и пока обижен, — не гладят
        let angry = self.cur.as_ref().is_some_and(|r| r.key == "poke");
        let calm = self.calm_until.is_some_and(|t| now < t);
        let grudge = self.grudge_until.is_some_and(|t| now < t);
        if angry || calm || grudge {
            self.pet = 0;
            self.pet_x = None;
            return;
        }
        match self.pet_x {
            Some((px, py, t)) if now.duration_since(t) < Duration::from_millis(800) => {
                self.pet += (x - px).abs() + (y - py).abs()
            }
            _ => self.pet = 0,
        }
        self.pet_x = Some((x, y, now));
        if self.pet >= cat_w.max(8) * 5 / 2 {
            self.pet = 0;
            if self.current(now).is_some_and(|r| r.key == "pet") {
                self.stroke(now);
            } else {
                self.fire("pet", String::new(), now);
            }
        }
    }

    /// Кнопку зажали на котике и держат: мурчит, пока держат. Так можно и помириться.
    pub fn stroke(&mut self, now: Instant) {
        self.grudge_until = None;
        match self.cur.as_mut() {
            Some(r) if r.key == "pet" => r.until = r.until.max(now + Duration::from_millis(1500)),
            _ => {
                self.last.remove("pet");
                self.fire("pet", String::new(), now);
            }
        }
    }

    /// Котика потащили.
    pub fn on_drag(&mut self, now: Instant) {
        self.fire("drag", String::new(), now);
    }
}

// ---------------------------------------------------------------- что видно снаружи

/// Есть ли интернет — так, как его видит сама Windows (значок сети на панели).
/// VPN вроде Radmin держит своё «подключение», поэтому спрашиваем именно про интернет.
pub fn online() -> bool {
    use std::cell::Cell;
    use std::ffi::c_void;
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    const CLSID_NLM: GUID = GUID::from_u128(0xdcb00c01_570f_4a9b_8d69_199fdba5723b);
    const IID_NLM: GUID = GUID::from_u128(0xdcb00000_570f_4a9b_8d69_199fdba5723b);
    thread_local! {
        static NLM: Cell<usize> = const { Cell::new(0) };
    }
    unsafe {
        let mut p = NLM.with(|c| c.get()) as *mut c_void;
        if p.is_null() {
            CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
            if CoCreateInstance(&CLSID_NLM, std::ptr::null_mut(), CLSCTX_ALL, &IID_NLM, &mut p) < 0 || p.is_null() {
                let mut flags = 0u32;
                return windows_sys::Win32::Networking::WinInet::InternetGetConnectedState(&mut flags, 0) != 0;
            }
            NLM.with(|c| c.set(p as usize));
        }
        // IUnknown (3) + IDispatch (4) + GetNetworks… GetNetworkConnection (4) → get_IsConnectedToInternet = 11
        let vt = *(p as *const *const usize);
        let f: unsafe extern "system" fn(*mut c_void, *mut i16) -> i32 = std::mem::transmute(*vt.add(11));
        let mut v: i16 = 0;
        f(p, &mut v) >= 0 && v != 0
    }
}

/// Журнал реакций: `%APPDATA%\ClaudeCat\mood.log` (последние ~64 КБ).
fn log(msg: &str) {
    if cfg!(test) {
        return;
    }
    let path = crate::config::data_dir().join("mood.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 64 * 1024) {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    let c = Clock::now();
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    let line = format!("{:02}.{:02} {:02}:{:02}:{:02} {msg}\n", c.day, c.month, t.wHour, t.wMinute, t.wSecond);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = f.write_all(line.as_bytes());
    }
}

/// Запись в журнал реакций снаружи (котик занят Claude и т.п.).
pub fn note(msg: &str) {
    log(msg);
}

/// Сколько секунд ты не трогал мышь и клавиатуру.
pub fn idle_secs() -> u64 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if unsafe { GetLastInputInfo(&mut li) } == 0 {
        return 0;
    }
    let now = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() };
    (now.wrapping_sub(li.dwTime) / 1000) as u64
}

/// Самый свежий готовый файл в «Загрузках» (недокачанные пропускаем).
pub fn newest_download() -> Option<(String, SystemTime)> {
    let dir = std::path::PathBuf::from(std::env::var_os("USERPROFILE")?).join("Downloads");
    let partial = [".crdownload", ".part", ".partial", ".tmp", ".download", ".opdownload"];
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            if name.starts_with('.') || name.starts_with("~$") || partial.iter().any(|p| lower.ends_with(p)) {
                return None;
            }
            let md = e.metadata().ok()?;
            md.is_file().then_some((name, md.modified().ok()?))
        })
        .max_by_key(|(_, t)| *t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensors::{Battery, Disk};
    use crate::watch::Fg;

    fn warm_mood() -> (Mood, Instant) {
        let t0 = Instant::now();
        let mut m = Mood::new(1, t0);
        m.holidays = true;
        (m, t0 + WARMUP)
    }

    #[test]
    fn every_kind_has_short_phrases() {
        for kd in KINDS {
            assert!(!kd.phrases.is_empty(), "{}", kd.key);
            for p in kd.phrases {
                assert!(p.chars().count() <= 21, "длинная фраза: {p}");
            }
        }
    }

    #[test]
    fn cpu_needs_15_seconds_and_cooldown() {
        let (mut m, t) = warm_mood();
        let s = Snapshot { cpu: 97.0, ..Default::default() };
        assert!(m.on_snapshot(&s, t).is_none());
        assert!(m.current(t).is_none(), "сразу не реагирует");
        m.on_snapshot(&s, t + Duration::from_secs(16));
        let r = m.current(t + Duration::from_secs(16)).unwrap();
        assert_eq!((r.key, r.line2.as_str()), ("cpu", "процессор 97%"));
        let later = t + Duration::from_secs(60);
        m.cur = None;
        m.on_snapshot(&s, later);
        assert!(m.current(later).is_none(), "не чаще раза в 15 минут");
    }

    #[test]
    fn phrases_do_not_repeat_in_a_row() {
        let (mut m, mut t) = warm_mood();
        let mut prev = String::new();
        for _ in 0..30 {
            t += Duration::from_secs(30);
            m.fire("pet", String::new(), t);
            let p = m.current(t).unwrap().line1.clone();
            assert_ne!(p, prev);
            prev = p;
        }
    }

    #[test]
    fn usb_and_charging_are_noticed_after_warmup() {
        let (mut m, t) = warm_mood();
        let mut s = Snapshot {
            disks: vec![Disk { root: "C:".into(), label: String::new(), total: 100 << 30, free: 50 << 30, removable: false }],
            battery: Some(Battery { percent: 40, on_ac: false, ..Default::default() }),
            ..Default::default()
        };
        m.on_snapshot(&s, t);
        s.disks.push(Disk { root: "E:".into(), label: "Ventoy".into(), total: 8 << 30, free: 4 << 30, removable: true });
        m.on_snapshot(&s, t + Duration::from_secs(5));
        assert_eq!(m.current(t + Duration::from_secs(5)).unwrap().line2, "E: Ventoy");
        m.cur = None;
        s.battery.as_mut().unwrap().on_ac = true;
        m.on_snapshot(&s, t + Duration::from_secs(10));
        assert_eq!(m.current(t + Duration::from_secs(10)).unwrap().key, "charging");
    }

    #[test]
    fn important_things_alert_and_silent_mode_keeps_them() {
        let (mut m, t) = warm_mood();
        m.chatty = 0;
        let s = Snapshot {
            disks: vec![Disk { root: "C:".into(), label: String::new(), total: 100 << 30, free: 2 << 30, removable: false }],
            cpu: 99.0,
            ..Default::default()
        };
        let a = m.on_snapshot(&s, t).unwrap();
        assert_eq!(a.sub, "C: свободно 2,0 ГБ");
        assert!(m.fire("pet", String::new(), t).is_none() && m.current(t).unwrap().key == "disk", "молчун не мурчит");
    }

    #[test]
    fn net_flip_needs_two_readings() {
        let (mut m, t) = warm_mood();
        assert!(m.on_net(true, t).is_none());
        assert!(m.on_net(false, t).is_none());
        assert!(m.on_net(true, t).is_none(), "мигнула — не считается");
        assert!(m.on_net(false, t).is_none());
        assert!(m.on_net(false, t).is_none());
        let a = m.on_net(false, t).unwrap();
        assert!(a.sad);
        m.on_net(true, t + Duration::from_secs(9));
        m.on_net(true, t + Duration::from_secs(10));
        m.on_net(true, t + Duration::from_secs(10));
        assert_eq!(m.current(t + Duration::from_secs(10)).unwrap().key, "netback");
    }

    #[test]
    fn pokes_pets_and_clock() {
        let (mut m, t) = warm_mood();
        for i in 0..4 {
            assert!(!m.on_poke(t + Duration::from_millis(i * 300)));
        }
        m.on_poke(t + Duration::from_millis(1300));
        assert_eq!(m.current(t + Duration::from_millis(1300)).unwrap().key, "poke");

        let (mut m, t) = warm_mood();
        for i in 0..4 {
            m.on_hover(if i % 2 == 0 { 0 } else { 40 }, 10, 40, t + Duration::from_millis(i * 100));
        }
        assert_eq!(m.current(t + Duration::from_secs(1)).unwrap().key, "pet");

        let (mut m, t) = warm_mood();
        let fri = Clock { year: 2026, month: 11, day: 27, weekday: 5, hour: 18 };
        m.on_clock(fri, 3, t);
        assert_eq!(m.current(t).unwrap().key, "friday");
        m.cur = None;
        m.on_clock(fri, 3, t + Duration::from_secs(60));
        assert!(m.current(t + Duration::from_secs(60)).is_none(), "раз в день");
        m.on_clock(fri, 2000, t + Duration::from_secs(120));
        m.on_clock(fri, 1, t + Duration::from_secs(121));
        assert_eq!(m.current(t + Duration::from_secs(121)).unwrap().key, "back");
    }

    #[test]
    fn reactions_wait_their_turn() {
        let (mut m, t) = warm_mood();
        m.fire("usb", "E:".into(), t);
        m.fire("download", "a.zip".into(), t + Duration::from_secs(1));
        assert_eq!(m.current(t + Duration::from_secs(2)).unwrap().key, "usb", "флешку не перебили");
        assert_eq!(m.current(t + Duration::from_secs(8)).unwrap().key, "download", "загрузка — следом");
        // твой жест перебивает, прерванное досматриваем потом
        m.fire("pet", String::new(), t + Duration::from_secs(9));
        assert_eq!(m.current(t + Duration::from_secs(9)).unwrap().key, "pet");
        assert_eq!(m.current(t + Duration::from_secs(14)).unwrap().key, "download");
        // важное перебивает обычное
        let (mut m, t) = warm_mood();
        m.fire("usb", "E:".into(), t);
        assert!(m.fire("netlost", String::new(), t + Duration::from_secs(1)).is_some());
        assert_eq!(m.current(t + Duration::from_secs(2)).unwrap().key, "netlost");
        assert_eq!(m.current(t + Duration::from_secs(10)).unwrap().key, "usb");
    }

    #[test]
    fn unplug_is_noticed() {
        let (mut m, t) = warm_mood();
        let mut s = Snapshot { battery: Some(Battery { percent: 80, on_ac: true, ..Default::default() }), ..Default::default() };
        m.on_snapshot(&s, t);
        s.battery.as_mut().unwrap().on_ac = false;
        m.on_snapshot(&s, t + Duration::from_secs(1));
        assert_eq!(m.current(t + Duration::from_secs(1)).unwrap().key, "unplug");
        s.battery.as_mut().unwrap().on_ac = true;
        m.on_snapshot(&s, t + Duration::from_secs(25));
        assert_eq!(m.current(t + Duration::from_secs(25)).unwrap().key, "charging", "подключили снова — снова ест");
    }

    #[test]
    fn holding_keeps_purring() {
        let (mut m, t) = warm_mood();
        m.stroke(t);
        m.stroke(t + Duration::from_secs(3));
        assert_eq!(m.current(t + Duration::from_secs(4)).unwrap().key, "pet", "пока держат — мурчит");
        assert!(m.current(t + Duration::from_secs(6)).is_none());
    }

    fn sec(t: Instant, s: u64) -> Instant {
        t + Duration::from_secs(s)
    }

    fn key(m: &mut Mood, t: Instant) -> Option<&'static str> {
        m.current(t).map(|r| r.key)
    }

    #[test]
    fn gestures_replace_each_other_at_once() {
        let (mut m, t) = warm_mood();
        m.stroke(t);
        assert_eq!(key(&mut m, t), Some("pet"));
        m.on_drag(sec(t, 1));
        assert_eq!(key(&mut m, sec(t, 1)), Some("drag"), "схватили — сразу орёт, а не домурчивает");
        assert_eq!(key(&mut m, sec(t, 5)), None, "мурчание после крика не возвращается");
        // перетаскивание снова — снова кричит, без ожидания
        m.on_drag(sec(t, 6));
        assert_eq!(key(&mut m, sec(t, 6)), Some("drag"));
    }

    #[test]
    fn poking_stops_purring_and_cat_holds_a_grudge() {
        let (mut m, t) = warm_mood();
        let wiggle = |m: &mut Mood, t: Instant| {
            for i in 0..6 {
                m.on_hover(if i % 2 == 0 { 0 } else { 40 }, 10, 40, t + Duration::from_millis(i * 100));
            }
        };
        wiggle(&mut m, t);
        assert_eq!(key(&mut m, sec(t, 1)), Some("pet"));
        m.on_poke(sec(t, 2));
        assert_eq!(key(&mut m, sec(t, 2)), None, "тыкнули — мурчать перестал");
        // между тычками мышь ёрзает по котику — это не поглаживание
        for i in 0..5 {
            let at = sec(t, 3) + Duration::from_millis(i * 400);
            m.on_poke(at);
            wiggle(&mut m, at + Duration::from_millis(50));
        }
        assert_eq!(key(&mut m, sec(t, 5)), Some("poke"));
        // злость прошла, но обида осталась: мышкой не погладить
        wiggle(&mut m, sec(t, 9));
        assert_eq!(key(&mut m, sec(t, 10)), None, "после тычков не мурчит");
        // зажал кнопку — помирились
        m.stroke(sec(t, 10));
        assert_eq!(key(&mut m, sec(t, 10)), Some("pet"));
        // после перетаскивания мышь над котиком — тоже не поглаживание
        let (mut m, t) = warm_mood();
        m.on_drag(t);
        m.on_drop(sec(t, 1));
        wiggle(&mut m, sec(t, 1));
        assert_eq!(key(&mut m, sec(t, 4)), None);
    }

    #[test]
    fn busy_cat_defers_news_and_drops_stale() {
        let (mut m, t) = warm_mood();
        m.set_free(false, t);
        m.fire("usb", "E:".into(), t);
        m.fire("newyear", String::new(), t);
        m.fire("chatter", String::new(), t);
        assert_eq!(key(&mut m, t), None, "пока Claude работает — молчит");
        // твой жест — даже сейчас
        m.fire("pet", String::new(), sec(t, 1));
        assert_eq!(key(&mut m, sec(t, 1)), Some("pet"));
        // Claude закончил через 2 минуты: сначала дать увидеть «Готово»
        m.set_free(true, sec(t, 120));
        assert_eq!(key(&mut m, sec(t, 121)), None);
        assert_eq!(key(&mut m, sec(t, 125)), Some("newyear"), "флешка двухминутной давности — уже не новость");
        assert_eq!(key(&mut m, sec(t, 140)), None, "болтовню не откладывает");
    }

    #[test]
    fn interrupted_reaction_resumes_with_same_phrase() {
        let (mut m, t) = warm_mood();
        m.fire("download", "a.zip".into(), t);
        let phrase = m.current(t).unwrap().line1.clone();
        // клик: «Мяу» на секунду — реакция на паузе, потом без долгой паузы дальше
        m.set_free(false, sec(t, 2));
        assert_eq!(key(&mut m, sec(t, 2)), None);
        m.set_free(true, sec(t, 3));
        let r = m.current(sec(t, 3)).unwrap();
        assert_eq!((r.key, r.line1.as_str()), ("download", phrase.as_str()));
        assert_eq!(key(&mut m, sec(t, 7)), Some("download"));
        assert_eq!(key(&mut m, sec(t, 9)), None, "досматривает только остаток");
    }

    #[test]
    fn opposite_news_cancel_each_other() {
        let (mut m, t) = warm_mood();
        m.set_free(false, t);
        m.fire("netlost", String::new(), t);
        m.fire("netback", String::new(), sec(t, 5));
        m.set_free(true, sec(t, 10));
        assert_eq!(key(&mut m, sec(t, 14)), Some("netback"), "«пропал» уже неправда");
        assert_eq!(key(&mut m, sec(t, 30)), None);
        // отключили зарядку и сразу подключили — сразу ест
        let (mut m, t) = warm_mood();
        m.fire("unplug", String::new(), t);
        m.fire("charging", String::new(), sec(t, 1));
        assert_eq!(key(&mut m, sec(t, 1)), Some("charging"));
        assert_eq!(key(&mut m, sec(t, 8)), None);
    }

    #[test]
    fn important_news_go_first() {
        let (mut m, t) = warm_mood();
        m.set_free(false, t);
        m.fire("morning", String::new(), t);
        m.fire("friday", String::new(), t);
        m.fire("disk", "C:".into(), t);
        m.fire("newyear", String::new(), t);
        m.set_free(true, sec(t, 10));
        assert_eq!(key(&mut m, sec(t, 14)), Some("disk"));
    }

    /// Что видит котик на этом компьютере: cargo test live_world -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_world() {
        let t = Instant::now();
        println!("интернет {} ({:?}), простой {} с, загрузки {:?}", online(), t.elapsed(), idle_secs(), newest_download().map(|d| d.0));
    }

    fn world(fg: Option<Fg>, pids: &[u32]) -> World {
        World { fg, pids: pids.iter().copied().collect(), ..Default::default() }
    }

    #[test]
    fn games_start_and_end() {
        let (mut m, t) = warm_mood();
        let game = Fg { pid: 7, hwnd: 1, name: "Terraria".into(), game: true, fullscreen: true, ..Default::default() };
        m.on_world(&world(Some(game.clone()), &[7]), t);
        assert_eq!(m.current(t).unwrap().line2, "Terraria");
        assert!(m.dnd(), "игра на весь экран — не мешаем");
        m.cur = None;
        m.on_world(&world(Some(game), &[7]), t + Duration::from_secs(5));
        assert!(m.current(t + Duration::from_secs(5)).is_none(), "та же игра — молчим");
        let end = t + Duration::from_secs(3600 + 600);
        m.on_world(&world(None, &[]), end);
        let r = m.current(end).unwrap();
        assert_eq!((r.key, r.line2.as_str()), ("gameover", "Terraria · 1 ч 10 мин"));
        assert!(!m.dnd());
    }

    #[test]
    fn calls_need_two_looks() {
        let (mut m, t) = warm_mood();
        let mut w = world(None, &[3]);
        w.calling = vec![(3, "Discord".into())];
        m.on_world(&w, t);
        assert!(m.current(t).is_none(), "один осмотр — может, проверка микрофона");
        m.on_world(&w, t + Duration::from_secs(2));
        assert_eq!(m.current(t + Duration::from_secs(2)).unwrap().line2, "Discord");
        assert!(m.in_call() && m.dnd());
        let end = t + Duration::from_secs(25 * 60);
        m.on_world(&world(None, &[3]), end);
        m.on_world(&world(None, &[3]), end + Duration::from_secs(2));
        let r = m.current(end + Duration::from_secs(2)).unwrap();
        assert_eq!((r.key, r.line2.as_str()), ("callend", "Discord · 25 мин"));
        assert!(!m.in_call());
    }

    #[test]
    fn hung_install_and_movie() {
        let (mut m, t) = warm_mood();
        let hung = Fg { pid: 5, hwnd: 9, name: "Блокнот".into(), hung: true, ..Default::default() };
        m.on_world(&world(Some(hung.clone()), &[5]), t);
        assert_eq!(m.current(t).unwrap().key, "hung");
        m.cur = None;
        m.on_world(&world(Some(hung), &[5]), t + Duration::from_secs(2));
        assert!(m.current(t + Duration::from_secs(2)).is_none(), "одно окно — одна реакция");

        let (mut m, t) = warm_mood();
        let mut w = world(None, &[4]);
        w.installers = vec![(4, "Установка — Discord".into())];
        m.on_world(&w, t);
        assert_eq!(m.current(t).unwrap().line2, "Установка — Discord");
        m.cur = None;
        m.on_world(&w, t + Duration::from_secs(2));
        assert!(m.current(t + Duration::from_secs(2)).is_none());

        let (mut m, t) = warm_mood();
        let video = Fg { pid: 2, hwnd: 3, name: "YouTube".into(), player: true, fullscreen: true, playing: true, ..Default::default() };
        m.on_world(&world(Some(video), &[2]), t);
        assert!(m.current(t).is_none(), "смотрим — не мешаем");
        let end = t + Duration::from_secs(40 * 60);
        m.on_world(&world(None, &[2]), end);
        assert_eq!(m.current(end).unwrap().line2, "смотрели 40 мин");
    }

    #[test]
    fn already_running_at_start_is_not_news() {
        let t = Instant::now();
        let mut m = Mood::new(1, t);
        let game = Fg { pid: 7, hwnd: 1, name: "Terraria".into(), game: true, ..Default::default() };
        let mut w = world(Some(game), &[7, 4]);
        w.installers = vec![(4, "Setup".into())];
        m.on_world(&w, t);
        m.on_world(&w, t + WARMUP);
        assert!(m.current(t + WARMUP).is_none());
    }

    fn day(year: u16, month: u8, d: u8, weekday: u8) -> Clock {
        Clock { year, month, day: d, weekday, hour: 12 }
    }

    #[test]
    fn birthdays_and_holidays() {
        let (mut m, t) = warm_mood();
        m.birthday = Some((14, 3));
        m.cat_born = 20251126;
        assert_eq!(m.today(day(2026, 3, 14, 6)), vec![("birthday", "котик дарит тебе мурчание".to_string())]);
        assert_eq!(m.today(day(2027, 11, 26, 5)), vec![("catbday", "мне 2 года".to_string())]);
        assert!(m.today(day(2025, 11, 26, 3)).is_empty(), "в день установки ещё не праздник");
        let keys = |m: &Mood, c| m.today(c).into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(keys(&m, day(2026, 3, 1, 0)), ["catday", "spring"]);
        assert_eq!(keys(&m, day(2026, 9, 13, 0)), ["progday"]);
        assert_eq!(keys(&m, day(2024, 9, 12, 4)), ["progday"], "в високосный — 12 сентября");
        assert_eq!(keys(&m, day(2026, 2, 13, 5)), ["friday13"]);
        assert_eq!((years(1), years(3), years(5), years(11), years(21)), ("1 год".into(), "3 года".into(), "5 лет".into(), "11 лет".into(), "21 год".into()));

        // пока листаешь даты — не поздравляет, через 15 секунд — да
        let bd = day(2026, 3, 14, 6);
        m.set_birthday(Some((15, 3)), t);
        m.set_birthday(Some((14, 3)), t);
        assert!(m.on_clock(bd, 2, t + Duration::from_secs(5)).is_none());
        let t = t + Duration::from_secs(16);
        // поздравляет раз в день, важное — с уведомлением
        let a = m.on_clock(bd, 2, t).unwrap();
        assert!(!a.title.is_empty());
        assert_eq!(m.current(t).unwrap().key, "birthday");
        m.cur = None;
        m.on_clock(bd, 2, t + Duration::from_secs(60));
        assert!(m.current(t + Duration::from_secs(60)).is_none_or(|r| r.key != "birthday"));
    }

    #[test]
    fn weather_reactions() {
        let (mut m, t) = warm_mood();
        let w = |temp: f32, code: u8| Weather { temp, code, is_day: true, soon_code: code, soon_prob: 0, wind: 0.0 };
        let noon = day(2026, 7, 1, 3);
        m.on_weather(&w(12.0, 61), "Киев", noon, 3, t);
        let r = m.current(t).unwrap();
        assert_eq!((r.key, r.line2.as_str()), ("rain", "Киев: +12°, дождь"));
        m.cur = None;
        m.on_weather(&w(12.0, 61), "Киев", noon, 3, t + Duration::from_secs(3600));
        assert!(m.current(t + Duration::from_secs(3600)).is_none(), "дождь — не чаще раза в 6 часов");
        assert!(m.on_weather(&w(20.0, 1), "", noon, 600, t).is_none() && m.current(t).is_none(), "тебя нет — молчит");
        m.on_weather(&w(20.0, 1), "", noon, 3, t + Duration::from_secs(10));
        assert_eq!(m.current(t + Duration::from_secs(10)).unwrap().key, "nice");
        m.cur = None;
        m.on_weather(&w(20.0, 1), "", noon, 3, t + Duration::from_secs(9000));
        assert!(m.current(t + Duration::from_secs(9000)).is_none(), "хорошая погода — раз в день");
        let night = Clock { hour: 23, ..noon };
        let (mut m, t) = warm_mood();
        assert!(m.on_weather(&w(20.0, 0), "", night, 3, t).is_none() && m.current(t).is_none(), "ночью гулять не зовёт");
        m.on_weather(&w(-15.0, 0), "", night, 3, t);
        assert_eq!(m.current(t).unwrap().key, "frost");
    }

    #[test]
    fn flea_once() {
        let (mut m, t) = warm_mood();
        let f = vec![("C:/Temp/x.exe".to_string(), "x".to_string())];
        m.on_fleas(&f, t);
        assert_eq!(m.current(t).unwrap().line2, "x");
        m.cur = None;
        m.on_fleas(&f, t + Duration::from_secs(60));
        assert!(m.current(t + Duration::from_secs(60)).is_none(), "про ту же блоху — один раз");
    }

    #[test]
    fn downloads() {
        let (mut m, t) = warm_mood();
        let t1 = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        assert!(m.on_download(Some(("old.zip".into(), t1)), t).is_none());
        m.on_download(Some(("new.pdf".into(), t1 + Duration::from_secs(5))), t);
        assert_eq!(m.current(t).unwrap().line2, "new.pdf");
    }
}
