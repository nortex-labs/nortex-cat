//! «Кошкин дом» — окно котика со страницами слева. Здесь общее: окно,
//! цвета и шрифты, рисование, кнопки, клики, предпросмотр. Страницы —
//! в `pages/`, каждая своим `impl Home`.
//!
//! Окно обычное: заголовок Windows, сворачивается, есть на панели задач.
//! Содержимое рисует свой растеризатор, как плашку котика и меню. Цифры
//! приносит котик раз в секунду (`update`), пока окно открыто.

use crate::audio::{self, Ears, Vol};
use crate::app::CatState;
use crate::canvas::{Canvas, Mask};
use crate::config::City;
use crate::fleas;
use crate::litter;
use crate::alarm;
use std::time::{Duration, Instant};
use crate::config::{Overlay as EyeCfg, OVERLAY_ITEMS};
use crate::overlay;
use crate::scene::px;
use crate::sensors::*;
use crate::sprites::{icons, Img, Sprites};
use std::collections::HashMap;
use crate::text::{font_face, render};
use crate::win::{light_apps, wide};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForMonitor, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

mod pages;

const CLASS: &str = "ClaudeCatHome";
/// Размер окна (логические пиксели) и ширина боковой панели.
const W: i32 = 1280;
const H: i32 = 800;
const SIDE: i32 = 212;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Поиск города закончился (результат в коробке) и Enter в поле города.
const WM_APP_FOUND: u32 = WM_APP + 40;
const WM_APP_SEARCH: u32 = WM_APP + 41;
/// Пришёл результат проверки файла (в коробке).
const WM_APP_CHECK: u32 = WM_APP + 42;

/// Проверка файла на странице «Блохи».
#[derive(Clone, Default)]
struct Check {
    path: String,
    name: String,
    pids: Vec<u32>,
    desc: String,
    sign: Option<fleas::Sign>,
    sha: Option<String>,
    /// Подпись, описание и отпечаток уже посчитаны.
    hashed: bool,
    defender: Option<fleas::Defender>,
    kill_confirm: Option<Instant>,
    killed: Option<usize>,
}

enum CheckMsg {
    Info { path: String, sign: fleas::Sign, desc: String, sha: Option<String> },
    Defender { path: String, res: fleas::Defender },
}
const MONTHS: [&str; 12] = [
    "января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря",
];
/// Таймер живых индикаторов на странице «Уши».
const T_EARS: usize = 7;
/// Таймер анимаций: крутится, только пока что-то движется.
const T_ANIM: usize = 8;
/// Сколько длится: появление страницы, разгорание пункта меню, ход выключателя (мс).
const PAGE_MS: f32 = 150.0;
const HOVER_MS: f32 = 160.0;
const SWITCH_MS: f32 = 160.0;
/// Котик на своей странице моргает раз в столько, кольцо «дышит» с таким периодом (мс).
const BLINK_EVERY: u128 = 5000;
const BLINK_MS: u128 = 170;
const BREATHE_MS: f32 = 3200.0;

/// Плавный конец движения (0..1 → 0..1).
fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

/// Смешать два цвета ARGB: k = 0 — первый, 1 — второй.
fn mix(a: u32, b: u32, k: f32) -> u32 {
    let k = k.clamp(0.0, 1.0);
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 0xFF) as f32, ((b >> s) & 0xFF) as f32);
        ((x + (y - x) * k).round() as u32) << s
    };
    ch(24) | ch(16) | ch(8) | ch(0)
}

/// Ослабить прозрачность цвета в k раз.
fn fade(c: u32, k: f32) -> u32 {
    let a = ((c >> 24) as f32 * k.clamp(0.0, 1.0)).round() as u32;
    (c & 0x00FF_FFFF) | (a << 24)
}

/// Что сейчас движется в Кошкином доме.
#[derive(Default)]
struct Anim {
    /// Когда открыли страницу (проявляется).
    page_at: Option<Instant>,
    /// Пункты меню, что разгораются (true) или гаснут (false) под курсором.
    fades: Vec<(Hit, Instant, bool)>,
    /// Выключатели на странице: где стоит → (включён, когда щёлкнули).
    switches: HashMap<(i32, i32), (bool, Option<Instant>)>,
    /// Кнопка, которую сейчас держат нажатой.
    pressed: Option<Hit>,
    /// Когда открыли Кошкин дом (для моргания котика).
    born: Option<Instant>,
    /// Где нарисован котик на своей странице: центр, радиус и его карточка.
    cat_at: Option<(i32, i32, i32, (i32, i32, i32, i32))>,
    timer: bool,
}
const EARS_MS: u32 = 50;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Meter,
    Eye,
    Ears,
    Cat,
    Fleas,
    Litter,
    Alarm,
    Tg,
    Switch,
    Tips,
    Updates,
    Shop,
    Ai,
    Health,
    Week,
    Prefs,
    Tools,
    Player,
}

/// Разделы боковой панели. Без страницы — «скоро».
/// Раздел виден, когда включено хоть что-то из его игрушек (пусто — всегда).
/// «Здоровье ПК» — это Здоровье и Блохи, «Уход за ПК» — Обновления и Советы:
/// внутри вкладки ([`GROUPS`]).
const SECTIONS: &[(Option<Page>, &str, &str, &[crate::toys::Toy])] = &[
    (Some(Page::Meter), "Мурометр", "meter", &[]),
    (Some(Page::Alarm), "Будильник", "alarm", &[]),
    (Some(Page::Cat), "Котик", "paw", &[]),
    (Some(Page::Eye), "Котоглаз", "eye", &[crate::toys::Toy::Eye]),
    (Some(Page::Litter), "Лоток", "litter", &[crate::toys::Toy::Litter]),
    (Some(Page::Ears), "Уши", "ears", &[crate::toys::Toy::Ears]),
    (Some(Page::Player), "Плеер", "music", &[crate::toys::Toy::Player]),
    (Some(Page::Switch), "Мяу-свитчер", "keys", &[crate::toys::Toy::Switch]),
    (Some(Page::Tools), "Инструменты", "tools", &[crate::toys::Toy::Tools]),
    (Some(Page::Ai), "Нейросети", "ai", &[crate::toys::Toy::Claude]),
    (Some(Page::Week), "Кошачья неделя", "news", &[crate::toys::Toy::Week]),
    (Some(Page::Health), "Здоровье ПК", "health", &[crate::toys::Toy::Health, crate::toys::Toy::Fleas]),
    (Some(Page::Updates), "Уход за ПК", "upd", &[crate::toys::Toy::Updates, crate::toys::Toy::Tips]),
    (Some(Page::Tg), "Telegram", "tg", &[crate::toys::Toy::Telegram]),
    (Some(Page::Shop), "Магазин игрушек", "shop", &[]),
    (Some(Page::Prefs), "Настройки", "gear", &[]),
];

/// Разделы из двух страниц-вкладок: название, (страница, вкладка, игрушка) × 2.
const GROUPS: [(&str, [(Page, &str, crate::toys::Toy); 2]); 2] = [
    ("Здоровье ПК", [(Page::Health, "Проверка", crate::toys::Toy::Health), (Page::Fleas, "Блохи", crate::toys::Toy::Fleas)]),
    ("Уход за ПК", [(Page::Updates, "Обновления", crate::toys::Toy::Updates), (Page::Tips, "Советы", crate::toys::Toy::Tips)]),
];

/// Раздел-вкладки, в который входит страница.
fn group_of(p: Page) -> Option<&'static (&'static str, [(Page, &'static str, crate::toys::Toy); 2])> {
    GROUPS.iter().find(|g| g.1.iter().any(|t| t.0 == p))
}

/// Страница раздела для боковой панели: всегда первая вкладка.
fn group_page(p: Page) -> Page {
    group_of(p).map_or(p, |g| g.1[0].0)
}

/// Какие игрушки нужны странице (пусто — основа котика).
fn page_toys(p: Page) -> &'static [crate::toys::Toy] {
    // вкладки раздела открыты вместе: хватит любой игрушки раздела
    let p = group_of(p).map_or(p, |g| g.1[0].0);
    SECTIONS.iter().find(|s| s.0 == Some(p)).map_or(&[], |s| s.3)
}

/// Включено ли хоть что-то из списка (пусто — да).
fn any_on(toys: &[crate::toys::Toy]) -> bool {
    toys.is_empty() || toys.iter().any(|t| crate::toys::on_any_thread(*t))
}

/// Цвет вкладки по её значку: светится в меню и красит кнопки своей страницы.
fn tab_color(icon: &str) -> u32 {
    match icon {
        "meter" => 0xFFFF5C8A,
        "alarm" => 0xFFFFB547,
        "paw" => 0xFFFF8A3D,
        "eye" => 0xFF4DD8FF,
        "litter" => 0xFF8BEA5B,
        "ears" => 0xFFC08CFF,
        "music" => 0xFFFF6BD5,
        "keys" => 0xFFFFE14D,
        "tools" => 0xFF7FA6FF,
        "ai" => 0xFFA78BFA,
        "news" => 0xFF5CF2D6,
        "health" => 0xFFFF5C5C,
        "upd" => 0xFF3DD68C,
        "tg" => 0xFF4DA3FF,
        "shop" => 0xFFFF9F6B,
        _ => 0xFFB8BCC6,
    }
}

/// Неон для темы: в светлой темнее на треть (на белом так читается), если не просили яркий.
fn neon(c: u32, light: bool, bright: bool) -> u32 {
    if !light || bright {
        return c;
    }
    let k = |v: u32| (v as f32 * 0.68).round() as u32;
    0xFF00_0000 | (k((c >> 16) & 0xFF) << 16) | (k((c >> 8) & 0xFF) << 8) | k(c & 0xFF)
}

/// Значок раздела, к которому относится страница (вкладки — к своему разделу).
fn page_icon(p: Page) -> &'static str {
    let p = group_of(p).map_or(p, |g| g.1[0].0);
    SECTIONS.iter().find(|s| s.0 == Some(p)).map_or("gear", |s| s.2)
}

/// Светлая ли тема: из настройки (0 — как в Windows).
fn theme_light(theme: u8) -> bool {
    match theme {
        1 => true,
        2 => false,
        _ => light_apps(),
    }
}

/// Страница доступна: основная или её игрушка включена.
fn page_open(p: Page) -> bool {
    any_on(page_toys(p))
}

/// Что-то включили или выключили: закрытую страницу сменить на Магазин, перерисовать.
fn toys_changed() {
    with_home(|h| {
        if !page_open(h.page) {
            h.page = Page::Shop;
        }
        h.refresh_kitty();
        h.sync_page();
        h.invalidate();
    });
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Nav(Page),
    /// Только подсказка при наведении, клик ничего не делает.
    Tip(u16),
    /// Закрепить в меню котика (номер в `pins::ALL`) или открепить.
    Pin(u8),
    /// Подсказка «?»: открыть, дальше, назад, закрыть; подложка ловит клики мимо.
    Help,
    TourNext,
    TourBack,
    TourClose,
    TourBlock,
    /// Настройки: тема, цвет, сдвинуть раздел (номер в `SECTIONS`, вверх ли).
    Theme(u8),
    Accent(u8),
    SecMove(u8, bool),
    CatPref(u8),
    /// Версия котика: 0 — проверить, 1 — обновить, 2 — проверять самому, 3 — страница выпусков.
    Upgrade(u8),
    Toy(u8),
    ToyOff(u8),
    /// Полка Магазина (номер в `SHELVES`): включить или выключить всё с неё.
    Shelf(u8, bool),
    /// Выключить раздел слева (номер в `SECTIONS`).
    SecOff(u8),
    /// «Инструменты»: выключатель мелочи (номер в `TOOLS`) и смена сочетания (0 — пипетка, 1 — текст).
    ToolOn(u8),
    ToolKey(u8),
    AgentOn(u8),
    AgentOff(u8),
    ExtInstall(u8),
    ExtCopy,
    EyeOn,
    Corner(u8),
    Dx(i32),
    Dy(i32),
    Row(bool),
    Big(bool),
    Item(usize),
    OutDev(usize),
    InDev(usize),
    Slider(Vol),
    Mute(Vol),
    Settings(&'static str),
    CitySearch,
    CityPick(usize),
    CityOff,
    BdayOn,
    BdayDay(i8),
    BdayMonth(i8),
    Chatty(u8),
    /// Нейросети: двойной клик открывает терминал (true) или Кошкин дом.
    DblTerm(bool),
    Inspect(u16),
    CheckClose,
    Reveal,
    VtOpen,
    VtUpload,
    Kill,
    Clean,
    EmptyBin,
    /// Лоток по расписанию: 0, 1 или 7 дней.
    LitterEvery(u8),
    /// Лоток: показать или спрятать, что убирается.
    LitterMore,
    /// Магазин: категория (0 — все, 1 — включённые, 2… — `toys::TAGS`).
    ShopTag(u8),
    /// 0 — «Загрузки» в Корзину, 1 — итог в Telegram.
    LitterPref(u8),
    OldFile(u16),
    OpenDownloads,
    AlarmAdd,
    AlarmDel(u32),
    /// Будильник: отложить на 5 минут; вставить пример фразы в поле.
    AlarmPlus(u32),
    AlarmEx(u8),
    AlarmSound,
    AlarmTry(u8),
    StartToggle(u16),
    StartDel(u16),
    StartBack(u16),
    /// Мурометр: показать на графике, за сколько, кто грузил в пик.
    MeterPick(u8),
    MeterSeg(u8),
    MeterPeak,
    /// Блохи: вкладка прожорливых (процессор, память, видеокарта, диск, сеть) и «Все программы».
    FleaTab(u8),
    FleaAll,
    /// Блохи: показать или спрятать обычные службы.
    AutosAll,
    /// Задание Планировщика: включить или выключить.
    TaskToggle(u16),
    VoiceOn,
    VoiceRetry,
    VoiceDelete,
    VoiceKey,
    TgBotFather,
    /// Мастер Telegram: шаг вперёд и назад.
    TgNext,
    TgBack,
    TgPaste,
    TgOpenBot,
    TgPref(u8),
    SwOn,
    SwTypos,
    SwAuto,
    SwLayoutAuto,
    SwAsk,
    SwNet,
    /// «Что исправил»: больше не трогать это слово.
    SwFixKeep(u16),
    SwFixKey,
    SwKey,
    SwSkip(u16),
    SwLang,
    SwForget,
    SwWordAdd,
    SwWordDel(u16),
    TgTest,
    TgOff,
    TipScan,
    TipAll,
    TipUndoAll,
    TipDo(u16),
    TipUndo(u16),
    TipInstall(u16),
    TipRemove(u16),
    UpdCheck,
    UpdAll,
    /// «Остановить» очередь обновлений.
    UpdStop,
    UpdOne(u16),
    UpdStore,
    HealthScan,
    /// Что занимает место: посмотреть, зайти в папку, назад, открыть папку.
    SpaceScan,
    SpaceInto(u32),
    SpaceUp,
    SpaceOpen,
    /// Файл (вид: 0 — большие, 1 — одинаковые, 2 — «Загрузки»; номер; номер в группе).
    SpaceShow(u8, u16, u16),
    SpaceTrash(u8, u16, u16),
    WeekBack(i8),
    WeekFacts,
    NewsDay(i8),
    NewsHour(i8),
    HealthFix(u16),
    /// Плеер: место, стиль, ширина, флажок (кнопки, строка, карточка), колесо, тишина.
    PlPlace(u8),
    PlStyle(u8),
    PlSize(u8),
    PlFlag(u8),
    PlWheel(u8),
    PlQuiet(u8),
    /// Визуализатор: режим и цвет.
    PlViz(u8),
    PlVizColor(u8),
}

// ---------------------------------------------------------------- цвета и шрифты

struct Pal {
    bg: u32,
    side: u32,
    card: u32,
    border: u32,
    text: u32,
    sub: u32,
    accent: u32,
    accent_soft: u32,
    on_accent: u32,
    track: u32,
    hover: u32,
    warn: u32,
    bad: u32,
}

/// Палитра страницы: тёмная или светлая основа и неон вкладки как акцент.
fn palette(light: bool, bright: bool, page: Page) -> Pal {
    let mut p = base_palette(light);
    p.accent = neon(tab_color(page_icon(page)), light, bright);
    p.accent_soft = (p.accent & 0x00FF_FFFF) | if light { 0x1F00_0000 } else { 0x2400_0000 };
    p
}

fn base_palette(light: bool) -> Pal {
    if light {
        Pal {
            bg: 0xFFF7F8FA,
            side: 0xFFECEEF2,
            card: 0xFFFFFFFF,
            border: 0xFFD9DDE3,
            text: 0xFF0D0E11,
            sub: 0xFF555A64,
            accent: 0xFF555A64,
            accent_soft: 0x1F555A64,
            on_accent: 0xFFFFFFFF,
            track: 0xFFE6E9EE,
            hover: 0x0F000000,
            warn: 0xFFB07400,
            bad: 0xFFD2383A,
        }
    } else {
        Pal {
            bg: 0xFF0D0E11,
            side: 0xFF090A0C,
            card: 0xFF121418,
            border: 0xFF23262D,
            text: 0xFFE9EAEE,
            sub: 0xFF8A8E98,
            accent: 0xFFB8BCC6,
            accent_soft: 0x24B8BCC6,
            on_accent: 0xFF0D0E11,
            track: 0xFF1D2026,
            hover: 0x12FFFFFF,
            warn: 0xFFFFB547,
            bad: 0xFFFF5C5C,
        }
    }
}

struct Fonts {
    icon: HFONT,
    title: HFONT,
    head: HFONT,
    body: HFONT,
    bold: HFONT,
    small: HFONT,
    big: HFONT,
    mid: HFONT,
    /// Цифры: моноширинный.
    num: HFONT,
    num_mid: HFONT,
    num_big: HFONT,
    num_hero: HFONT,
}

impl Fonts {
    fn new(dpi: u32) -> Fonts {
        let f = |face: &str, size: i32, weight: i32| font_face(face, px(size, dpi), weight, false);
        // старые шрифты удаляются, их номера могут достаться новым
        MASKS.with(|m| m.borrow_mut().clear());
        Fonts {
            icon: f("Segoe MDL2 Assets", 16, 400),
            title: f("Segoe UI Variable Display", 26, 600),
            head: f("Segoe UI Variable Text", 13, 600),
            body: f("Segoe UI Variable Text", 13, 400),
            bold: f("Segoe UI Variable Text", 13, 600),
            small: f("Segoe UI Variable Text", 12, 400),
            big: f("Segoe UI Variable Display", 30, 600),
            mid: f("Segoe UI Variable Display", 20, 600),
            num: f("Cascadia Mono", 12, 600),
            num_mid: f("Cascadia Mono", 17, 700),
            num_big: f("Cascadia Mono", 22, 700),
            num_hero: f("Cascadia Mono", 36, 700),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for f in [self.icon, self.title, self.head, self.body, self.bold, self.small, self.big, self.mid, self.num, self.num_mid, self.num_big, self.num_hero] {
            unsafe { DeleteObject(f as _) };
        }
    }
}

// ---------------------------------------------------------------- рисование

thread_local! {
    /// Готовые строки: «Уши» перерисовываются 20 раз в секунду.
    static MASKS: RefCell<HashMap<(String, usize, i32), Rc<Mask>>> = RefCell::new(HashMap::new());
}

fn mask_of(s: &str, f: HFONT, max_w: i32) -> Rc<Mask> {
    MASKS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 3000 {
            m.clear();
        }
        m.entry((s.to_string(), f as usize, max_w)).or_insert_with(|| Rc::new(render(s, f, max_w))).clone()
    })
}

/// Текст не шире `max_w` (длинный обрезается многоточием).
#[allow(clippy::too_many_arguments)]
fn text_w(c: &mut Canvas, s: &str, f: HFONT, x: i32, y: i32, max_w: i32, color: u32) -> (i32, i32) {
    let m = mask_of(s, f, max_w.max(1));
    c.mask(&m, x, y, color);
    (m.w, m.h)
}

/// Текст левым верхним углом в (x, y). Возвращает (ширина, высота).
fn text(c: &mut Canvas, s: &str, f: HFONT, x: i32, y: i32, color: u32) -> (i32, i32) {
    let m = mask_of(s, f, 4000);
    c.mask(&m, x, y, color);
    (m.w, m.h)
}

/// Текст, прижатый правым краем к `right`.
fn text_r(c: &mut Canvas, s: &str, f: HFONT, right: i32, y: i32, color: u32) -> i32 {
    let m = mask_of(s, f, 4000);
    c.mask(&m, right - m.w, y, color);
    m.w
}

fn text_c(c: &mut Canvas, s: &str, f: HFONT, cx: i32, cy: i32, color: u32) {
    let m = mask_of(s, f, 4000);
    c.mask(&m, cx - m.w / 2, cy - m.h / 2, color);
}

/// Разбивает текст на строки не шире `max_w`.
fn wrap(s: &str, f: HFONT, max_w: i32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ') {
        let try_line = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && mask_of(&try_line, f, 4000).w > max_w {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = try_line;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Текст с переносом по словам. Возвращает высоту.
fn para(c: &mut Canvas, s: &str, f: HFONT, x: i32, y: i32, max_w: i32, color: u32) -> i32 {
    let mut h = 0;
    for l in wrap(s, f, max_w) {
        let (_, lh) = text(c, &l, f, x, y + h, color);
        h += lh;
    }
    h
}

/// Высота `para`, ничего не рисуя.
fn para_h(s: &str, f: HFONT, max_w: i32) -> i32 {
    wrap(s, f, max_w).iter().map(|l| mask_of(l, f, 4000).h).sum()
}

/// Значок «Советы кота»: лампочка.
fn bulb_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32, cy as f32);
    c.ellipse(x, y - p(3.0), p(8.0), p(8.0), 0xFFFF_C83D);
    c.ellipse(x - p(2.5), y - p(5.5), p(2.5), p(2.5), 0xFFFF_EFA8);
    c.round_rect((x - p(4.5)) as i32, (y + p(4.0)) as i32, p(9.0) as i32, p(3.0) as i32, p(1.0), 0xFF9A_A3AE);
    c.round_rect((x - p(3.5)) as i32, (y + p(7.5)) as i32, p(7.0) as i32, p(2.5) as i32, p(1.0), 0xFF7B_8490);
}

/// Значок «Обновления»: зелёный квадрат со стрелкой вверх.
fn upd_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32, cy as f32);
    c.round_rect((x - p(9.0)) as i32, (y - p(9.0)) as i32, p(18.0) as i32, p(18.0) as i32, p(5.0), 0xFF3F_B97A);
    c.poly(&[(x, y - p(6.0)), (x + p(5.5), y), (x + p(2.0), y), (x + p(2.0), y + p(5.5)), (x - p(2.0), y + p(5.5)), (x - p(2.0), y), (x - p(5.5), y)], 0xFFFF_FFFF);
}

/// «1 раз», «2 раза», «5 раз».
fn plural<'a>(n: u64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    match (n % 10, n % 100) {
        (1, x) if x != 11 => one,
        (2..=4, x) if !(12..=14).contains(&x) => few,
        _ => many,
    }
}

/// Карточка: своя поверхность и тонкая рамка, углы 16.
fn card(c: &mut Canvas, pal: &Pal, x: i32, y: i32, w: i32, h: i32, dpi: u32) {
    let r = px(16, dpi) as f32;
    c.round_rect(x, y, w, h, r, pal.card);
    c.round_stroke(x, y, w, h, r, 1.0, pal.border);
}

#[allow(clippy::too_many_arguments)]
fn bar(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, frac: f32, color: u32, track: u32) {
    let r = h as f32 / 2.0;
    c.round_rect(x, y, w, h, r, track);
    let fw = (w as f32 * frac.clamp(0.0, 1.0)).round() as i32;
    if fw > 0 {
        c.round_rect(x, y, fw.max(h), h, r, color);
    }
}

/// График за последнюю минуту: заливка и линия, новые значения справа.
#[allow(clippy::too_many_arguments)]
fn spark(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, data: &VecDeque<f32>, max: f32, color: u32, fill: bool) {
    if data.len() < 2 || w < 2 || max <= 0.0 {
        return;
    }
    let n = HISTORY as f32;
    let start = HISTORY - data.len();
    let at = |col: i32| -> Option<f32> {
        let t = col as f32 / (w - 1) as f32 * (n - 1.0) - start as f32;
        if t < 0.0 {
            return None;
        }
        let i = t.floor() as usize;
        let k = t - i as f32;
        let a = data[i.min(data.len() - 1)];
        let b = data[(i + 1).min(data.len() - 1)];
        Some(a + (b - a) * k)
    };
    let soft = (color & 0x00FF_FFFF) | 0x3000_0000;
    let mut prev: Option<i32> = None;
    for col in 0..w {
        let Some(v) = at(col) else { continue };
        let yv = y + h - ((v / max).clamp(0.0, 1.0) * (h - 2) as f32).round() as i32 - 1;
        if fill {
            c.fill_rect(x + col, yv, 1, y + h - yv, soft);
        }
        let (top, bot) = match prev {
            Some(p) => (p.min(yv), p.max(yv)),
            None => (yv, yv),
        };
        c.fill_rect(x + col, top - 1, 1, bot - top + 2, color);
        prev = Some(yv);
    }
}

/// Уровень сигнала для полоски: шкала в децибелах, от −50 дБ до 0.
fn loud(peak: f32) -> f32 {
    if peak <= 0.0 {
        return 0.0;
    }
    (1.0 + 20.0 * peak.log10() / 50.0).clamp(0.0, 1.0)
}

fn level_color(pal: &Pal, v: f32, warn: f32, bad: f32, normal: u32) -> u32 {
    if v >= bad {
        pal.bad
    } else if v >= warn {
        pal.warn
    } else {
        normal
    }
}

// ---------------------------------------------------------------- окно

struct Home {
    hwnd: HWND,
    dpi: u32,
    page: Page,
    light: bool,
    pal: Pal,
    fonts: Fonts,
    cat: Option<Img>,
    icons: HashMap<String, Img>,
    icon: HICON,
    snap: Snapshot,
    hist: History,
    ready: bool,
    eye: EyeCfg,
    /// Настройки плеера (копия из котика).
    pl: crate::config::Player,
    hotkey_ok: bool,
    hits: Vec<(i32, i32, i32, i32, Hit)>,
    hover: Option<Hit>,
    tracking: bool,
    scroll: i32,
    /// Прокрутка списка разделов слева (когда игрушек больше, чем влезает).
    side_scroll: i32,
    content_h: i32,
    /// Звук: живые объекты Windows (только пока открыта страница) и что показать.
    ears: Option<Ears>,
    ev: audio::View,
    ear_tick: u32,
    ear_sig: Vec<u8>,
    /// Ползунки: где дорожка (x, ширина) — и какой сейчас тащат.
    tracks: Vec<(Vol, i32, i32)>,
    drag: Option<Vol>,
    /// Страница «Котик»: настройки, поле города и что нашлось.
    kitty: Option<CatState>,
    edit: HWND,
    edit_want: (i32, i32, i32, i32),
    edit_at: (i32, i32, i32, i32),
    /// Второе поле: «Не исправлять» на странице «Мяу-свитчер».
    edit2: HWND,
    edit2_want: (i32, i32, i32, i32),
    edit2_at: (i32, i32, i32, i32),
    found: Vec<City>,
    note: String,
    searching: bool,
    /// Страница «Блохи»: последний осмотр, открытая проверка, на что можно нажать, значки программ.
    fleas: Option<fleas::Report>,
    check: Option<Check>,
    targets: Vec<(String, String, Vec<u32>)>,
    exe_icons: HashMap<String, Option<Rc<Img>>>,
    /// Страница «Лоток»: последний подсчёт, сколько убрано за всё время, «Точно?» у Корзины.
    litter: Option<litter::Report>,
    litter_total: u64,
    litter_busy: bool,
    litter_done: Option<litter::Cleaned>,
    bin_confirm: Option<Instant>,
    /// «Точно?» у «Удалить…» в Советах: какой совет и когда нажали.
    tip_confirm: Option<(u16, Instant)>,
    /// «Кошачья неделя»: сколько недель назад смотрим.
    week_back: u32,
    /// «Что занимает место»: какая папка открыта и что ждёт подтверждения.
    space_node: usize,
    space_confirm: Option<((u8, u16, u16), Instant)>,
    /// Страницу только что открыли — пересчитать мусор.
    litter_seen: bool,
    /// Лоток: раскрыто «Что убирается?».
    litter_more: bool,
    /// Магазин: выбранная категория.
    shop_tag: u8,
    /// Страница «Будильник»: список, звук, что ответил котик на фразу.
    alarms: Vec<alarm::Item>,
    alarm_sound: bool,
    alarm_note: (String, bool),
    /// Для какой страницы создано поле ввода (у города и будильника разные подсказки).
    edit_page: Option<Page>,
    /// Автозагрузка на «Блохах»: строки как нарисованы, «Убрать?», что ответила Windows, убранное.
    start_rows: Vec<fleas::Startup>,
    start_confirm: Option<(String, Instant)>,
    start_note: String,
    removed: Vec<crate::autorun::Removed>,
    /// Мурометр: что на большом графике (0 — процессор, 1 — память, 2–3 — видеокарты, 4 — сеть),
    /// за сколько (номер в `sensors::STEPS`), открыт ли список «кто грузил» у пика.
    meter_k: u8,
    meter_seg: u8,
    meter_peak: bool,
    /// Блохи: какая вкладка прожорливых, открыт ли полный список.
    flea_tab: u8,
    flea_all: bool,
    /// Задания и службы как нарисованы; что ответил Планировщик.
    auto_rows: Vec<fleas::Auto>,
    auto_note: String,
    /// Блохи: показать и обычные службы.
    autos_all: bool,
    /// Голос: включён, удалось ли занять клавишу, что с моделью.
    voice_on: bool,
    voice_key: Option<bool>,
    voice_model: crate::voice::Model,
    /// Сочетание голоса, ждём ли новое, что сказать про него (текст, предупреждение ли).
    voice_combo: crate::keys::Combo,
    key_capture: bool,
    voice_note: (String, bool),
    /// Telegram: (токен есть, чат, имя, писать ли, только когда нет), что с ботом,
    /// что сказать под кнопками (текст, предупреждение ли), «Точно?» у «Отключить».
    tg: (bool, i64, String, [bool; 12]),
    /// Погода в Telegram: во сколько утром, выбран ли город.
    tg_wx: (u32, bool),
    tg_status: crate::telegram::Status,
    tg_note: (String, bool),
    /// Шаг мастера подключения Telegram (с нуля).
    tg_step: u8,
    /// Подсказка при наведении: правый край, верх, текст (рисуется поверх всего).
    tip: Option<(i32, i32, String)>,
    /// Вид дома из настроек: тема, цвет, порядок разделов.
    look: (u8, u8, Vec<String>),
    /// Подсказка «?»: номер шага.
    tour: Option<usize>,
    /// Области без кнопок, которые подсказка умеет подсветить (карточки Мурометра).
    marks: Vec<(&'static str, i32, i32, i32, i32)>,
    tg_confirm: Option<Instant>,
    /// Мяу-свитчер: (включён, исключения, сочетание), где была лапка, что сказать про сочетание,
    /// какие программы в списке (для кнопок), ждём ли сочетание для него (а не для голоса).
    sw: (bool, Vec<String>, crate::keys::Combo),
    /// (опечатки, мелочи, раскладка без Tab).
    sw_opts: [bool; 5],
    /// Последние правки, новые — первыми.
    sw_fixes: Vec<crate::switcher::Fixed>,
    sw_seen: Vec<(String, u32)>,
    sw_note: (String, bool),
    sw_rows: Vec<String>,
    /// Слова, которые котик не исправляет: (слово, вписали сами).
    sw_words: Vec<(String, bool)>,
    /// Для чего ждём сочетание: 0 — голос, 1 — свитчер, 2 — пипетка, 3 — текст с экрана.
    capture_for: u8,
    /// Что сказать про сочетания на странице «Инструменты».
    tool_note: (String, bool),
    /// Что сказать под нейросетью после «Подключить».
    ai_note: Vec<(crate::agents::Agent, String)>,
    /// Установка расширения: браузер, шаги (или ошибка) и что скопировано.
    ext_guide: Option<(crate::browser::Browser, Vec<String>, String)>,
    /// Котик моргает (второй кадр «idle»).
    cat_blink: Option<Img>,
    anim: Anim,
}

thread_local! {
    static HOME: RefCell<Option<Home>> = const { RefCell::new(None) };
}

fn with_home<R>(f: impl FnOnce(&mut Home) -> R) -> Option<R> {
    HOME.with(|h| h.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

pub fn is_open() -> bool {
    HOME.with(|h| h.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

/// Свежие цифры от котика.
pub fn update(snap: &Snapshot, hist: &History) {
    with_home(|h| {
        h.snap = snap.clone();
        h.hist = hist.clone();
        h.ready = true;
        if h.page == Page::Cat {
            h.refresh_kitty();
        }
        // пока мышь над списком, строки не переставляем — чтобы не нажать не туда
        if h.page == Page::Fleas && !matches!(h.hover, Some(Hit::Inspect(_) | Hit::StartToggle(_) | Hit::StartDel(_) | Hit::StartBack(_) | Hit::FleaTab(_) | Hit::FleaAll | Hit::TaskToggle(_))) {
            h.fleas = fleas::latest();
        }
        if h.page == Page::Litter {
            h.refresh_litter();
        }
        if matches!(h.page, Page::Alarm | Page::Tg) {
            h.refresh_alarms();
        }
        if h.page == Page::Switch {
            h.refresh_switch();
        }
        h.invalidate();
    });
}

/// Будильники поменялись (добавили, прозвенел, ответили).
pub fn alarms_changed() {
    with_home(|h| {
        if matches!(h.page, Page::Alarm | Page::Tg) {
            h.refresh_alarms();
            h.invalidate();
        }
    });
}

/// Пример списка для предпросмотра.
fn demo_alarms() -> Vec<alarm::Item> {
    let now = alarm::local_now();
    let it = |id, kind, label: &str, at, every, span| alarm::Item { id, kind, label: label.into(), at, every, span };
    vec![
        it(1, alarm::Kind::Timer, "Чай", now + 1200, 0, 1200),
        it(2, alarm::Kind::Alarm, "Созвон с командой", now - now.rem_euclid(86400) + 18 * 3600 + 86400, 0, 0),
        it(3, alarm::Kind::Remind, "Попить воды", now + 2400, 3600, 0),
    ]
}

/// Расширение в браузере отозвалось.
pub fn browser_changed() {
    with_home(|h| {
        if h.page == Page::Ai {
            h.invalidate();
        }
    });
}

/// Самообновление продвинулось.
pub fn upgrade_changed() {
    with_home(|h| {
        if h.page == Page::Cat {
            h.invalidate();
        }
    });
}

/// Настройки Котоглаза поменялись (горячей клавишей или здесь).
/// Поменялись настройки плеера (со страницы или перетаскиванием плашки).
pub fn player_changed() {
    with_home(|h| {
        if let Some(c) = crate::app::player_cfg() {
            h.pl = c;
        }
        if h.page == Page::Player {
            h.invalidate();
        }
    });
}

pub fn eye_changed() {
    with_home(|h| {
        h.refresh_eye();
        h.invalidate();
    });
}

impl Home {
    fn p(&self, v: i32) -> i32 {
        px(v, self.dpi)
    }

    fn invalidate(&self) {
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    fn refresh_eye(&mut self) {
        if let Some((cfg, ok)) = crate::app::overlay_state() {
            self.eye = cfg;
            self.hotkey_ok = ok;
        }
    }

    fn set_dpi(&mut self, dpi: u32) {
        self.dpi = dpi;
        self.fonts = Fonts::new(dpi);
        let face = unsafe { GetSystemMetricsForDpi(SM_CXICON, dpi) } - 2;
        let sprites = Sprites::new(px(58, dpi), face);
        self.cat = sprites.frame("idle", 0).map(clone_img);
        self.cat_blink = sprites.frame("idle", 1).map(clone_img);
        self.icons = icons(px(22, dpi));
        let icon = sprites.frame("face_happy", 0).map(make_icon).unwrap_or(null_mut());
        if !icon.is_null() {
            unsafe {
                SendMessageW(self.hwnd, WM_SETICON, ICON_BIG as usize, icon as isize);
                SendMessageW(self.hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
                if !self.icon.is_null() {
                    DestroyIcon(self.icon);
                }
            }
            self.icon = icon;
        }
    }

    fn apply_theme(&mut self) {
        self.light = theme_light(self.look.0);
        self.pal = palette(self.light, self.look.1 == 1, self.page);
        let (fg, bg) = (self.pal.text, self.pal.track);
        let cref = |c: u32| ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF);
        let brush = unsafe { CreateSolidBrush(cref(bg)) } as isize;
        let old = EDIT_COLORS.with(|c| c.replace((brush, fg, bg))).0;
        if old != 0 {
            unsafe { DeleteObject(old as _) };
        }
        if !self.edit.is_null() {
            unsafe { InvalidateRect(self.edit, null(), 1) };
        }
        if !self.edit2.is_null() {
            unsafe { InvalidateRect(self.edit2, null(), 1) };
        }
        let cref = |c: u32| ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF);
        let dark: i32 = (!self.light) as i32;
        let (cap, txt, brd) = (cref(self.pal.side), cref(self.pal.text), cref(self.pal.border));
        unsafe {
            DwmSetWindowAttribute(self.hwnd, 20, &dark as *const i32 as _, 4); // тёмный заголовок
            DwmSetWindowAttribute(self.hwnd, 35, &cap as *const u32 as _, 4); // цвет заголовка
            DwmSetWindowAttribute(self.hwnd, 36, &txt as *const u32 as _, 4); // цвет текста заголовка
            DwmSetWindowAttribute(self.hwnd, 34, &brd as *const u32 as _, 4); // рамка
        }
    }

    fn client(&self) -> (i32, i32) {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { GetClientRect(self.hwnd, &mut r) };
        (r.right - r.left, r.bottom - r.top)
    }

    fn paint(&mut self, dc: HDC) {
        let (w, h) = self.client();
        if w <= 0 || h <= 0 {
            return;
        }
        // акцент — цвет вкладки открытой страницы
        self.pal = palette(self.light, self.look.1 == 1, self.page);
        let mut c = Canvas::new(w, h, self.pal.bg);
        self.hits.clear();
        self.tracks.clear();
        self.tip = None;
        self.marks.clear();
        self.anim.cat_at = None;
        let max_scroll = (self.content_h - h).max(0);
        self.scroll = self.scroll.clamp(0, max_scroll);
        let bottom = match self.page {
            Page::Meter => self.meter(&mut c),
            Page::Eye => self.eye_page(&mut c),
            Page::Ears => self.ears_page(&mut c),
            Page::Cat => self.cat_page(&mut c),
            Page::Fleas => self.flea_page(&mut c),
            Page::Litter => self.litter_page(&mut c),
            Page::Alarm => self.alarm_page(&mut c),
            Page::Tg => self.tg_page(&mut c),
            Page::Switch => self.switch_page(&mut c),
            Page::Tips => self.tips_page(&mut c),
            Page::Updates => self.updates_page(&mut c),
            Page::Shop => self.shop_page(&mut c),
            Page::Ai => self.ai_page(&mut c),
            Page::Health => self.health_page(&mut c),
            Page::Week => self.week_page(&mut c),
            Page::Prefs => self.prefs_page(&mut c),
            Page::Tools => self.tools_page(&mut c),
            Page::Player => self.player_page(&mut c),
        };
        self.content_h = bottom + self.scroll + self.p(28);
        if self.content_h > h {
            let dpi = self.dpi;
            let p = move |v: i32| px(v, dpi);
            let track_h = h - p(16);
            let th = (track_h * h / self.content_h).max(p(30));
            let ty = p(8) + (track_h - th) * self.scroll / (self.content_h - h).max(1);
            c.round_rect(w - p(8), ty, p(4), th, p(2) as f32, self.pal.border);
        }
        // страница проявляется после перехода
        if let Some(t0) = self.anim.page_at {
            let k = t0.elapsed().as_secs_f32() * 1000.0 / PAGE_MS;
            if k < 1.0 {
                let sw = self.p(SIDE);
                c.fill_rect(sw, 0, w - sw, h, fade(self.pal.bg | 0xFF00_0000, 1.0 - ease_out(k)));
            } else {
                self.anim.page_at = None;
            }
        }
        self.draw_tip(&mut c);
        self.sidebar(&mut c, h);
        self.anim_timer();
        if self.draw_tour(&mut c) {
            // цель подсказки за краем — прокрутили, рисуем заново
            self.invalidate();
        }
        unsafe {
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB as _;
            SetDIBitsToDevice(dc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, c.px.as_ptr() as _, &bi, DIB_RGB_COLORS);
        }
    }

    /// Насколько подсвечен пункт под курсором: 0 — нет, 1 — полностью (разгорается плавно).
    fn hover_k(&self, what: Hit) -> f32 {
        match self.anim.fades.iter().find(|f| f.0 == what) {
            Some(&(_, t0, on)) => {
                let k = ease_out(t0.elapsed().as_secs_f32() * 1000.0 / HOVER_MS);
                if on { k } else { 1.0 - k }
            }
            None => (self.hover == Some(what)) as u8 as f32,
        }
    }

    /// Курсор перешёл с одного пункта на другой: старый гаснет, новый разгорается.
    fn hover_moved(&mut self, from: Option<Hit>, to: Option<Hit>) {
        let now = Instant::now();
        self.anim.fades.retain(|f| f.1.elapsed().as_secs_f32() * 1000.0 < HOVER_MS);
        for (h, on) in [(from, false), (to, true)] {
            if let Some(h @ Hit::Nav(_)) = h {
                // гаснет с того места, где была подсветка
                let k = self.hover_k(h);
                let back = Duration::from_secs_f32(HOVER_MS / 1000.0 * if on { k } else { 1.0 - k });
                self.anim.fades.retain(|f| f.0 != h);
                self.anim.fades.push((h, now.checked_sub(back).unwrap_or(now), on));
            }
        }
    }

    /// Сейчас идёт короткое движение (страница, меню, выключатель) — рисуем всё окно.
    fn anim_fast(&self) -> bool {
        let ms = |t: &Instant| t.elapsed().as_secs_f32() * 1000.0;
        self.anim.page_at.is_some()
            || self.anim.fades.iter().any(|f| ms(&f.1) < HOVER_MS)
            || self.anim.switches.values().any(|s| s.1.is_some_and(|t| ms(&t) < SWITCH_MS))
    }

    /// Что-то движется — перерисовывать часто; котик на своей странице — пореже; иначе таймер стоит.
    fn anim_timer(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        let fast = self.anim_fast();
        let slow = self.page == Page::Cat && unsafe { IsIconic(self.hwnd) } == 0;
        let every = if fast { 15 } else if slow { 66 } else { 0 };
        unsafe {
            if every > 0 {
                SetTimer(self.hwnd, T_ANIM, every, None);
            } else if self.anim.timer {
                KillTimer(self.hwnd, T_ANIM);
            }
        }
        self.anim.timer = every > 0;
    }

    fn hit(&mut self, x: i32, y: i32, w: i32, h: i32, what: Hit) -> bool {
        self.hits.push((x, y, w, h, what));
        self.hover == Some(what)
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|&&(hx, hy, hw, hh, _)| x >= hx && x < hx + hw && y >= hy && y < hy + hh)
            .map(|h| h.4)
    }

    fn sidebar(&mut self, c: &mut Canvas, h: i32) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let sw = p(SIDE);
        c.fill_rect(0, 0, sw, h, self.pal.side);
        c.fill_rect(sw - 1, 0, 1, h, self.pal.border);
        // логотип: контурная голова кота в рамке цвета открытой вкладки
        let acc = self.pal.accent;
        let (lx, ly, ls) = (p(20), p(20), p(34));
        let lr = p(11) as f32;
        c.glow(lx, ly, ls, ls, lr, p(8), (acc & 0x00FF_FFFF) | 0x2400_0000);
        c.round_rect(lx, ly, ls, ls, lr, self.pal.side);
        c.round_stroke(lx, ly, ls, ls, lr, 1.0, (acc & 0x00FF_FFFF) | 0x6600_0000);
        let isz = p(20) as f32;
        crate::icons::draw(c, crate::icons::path("logo"), (lx + (ls - p(20)) / 2) as f32, (ly + (ls - p(20)) / 2) as f32, isz, 1.8, acc);
        let m = mask_of("Кошкин дом", self.fonts.head, 4000);
        c.mask(&m, lx + ls + p(10), ly + (ls - m.h) / 2, self.pal.text);
        // Магазин и Настройки всегда внизу, видны при любом числе игрушек;
        // остальные разделы листаются колесом, если не влезают
        let (x, iw, ih) = (p(12), sw - p(24), p(36));
        let step = ih + p(3);
        let order = pages::section_order(&self.look.2);
        let visible = |i: &usize| any_on(SECTIONS[*i].3);
        let fixed: Vec<usize> = order.iter().copied().filter(|&i| matches!(SECTIONS[i].0, Some(Page::Shop | Page::Prefs))).filter(visible).collect();
        let list: Vec<usize> = order.iter().copied().filter(|i| !fixed.contains(i)).filter(visible).collect();
        let bottom = h - p(12) - fixed.len() as i32 * step;
        let top = p(76);
        let room = (bottom - p(10) - top).max(0);
        let need = list.len() as i32 * step;
        let max_scroll = (need - room).max(0);
        self.side_scroll = self.side_scroll.clamp(0, max_scroll);
        let mut y = top - self.side_scroll;
        for i in list {
            // показываем только то, что целиком влезает в окно списка
            if y >= top && y + ih <= top + room {
                self.side_item(c, i, x, y, iw, ih);
            }
            y += step;
        }
        // есть что листать — стрелки-подсказки
        if self.side_scroll > 0 {
            let m = mask_of("▲", self.fonts.small, 4000);
            c.mask(&m, sw / 2 - m.w / 2, top - m.h - p(2), self.pal.sub);
        }
        if self.side_scroll < max_scroll {
            let m = mask_of("▼ ещё", self.fonts.small, 4000);
            c.mask(&m, sw / 2 - m.w / 2, top + room - p(2), self.pal.sub);
        }
        // черта и закреплённые внизу
        c.fill_rect(x + p(8), bottom - p(6), iw - p(16), 1, self.pal.border);
        let mut y = bottom;
        for i in fixed {
            self.side_item(c, i, x, y, iw, ih);
            y += step;
        }
    }

    fn side_item(&mut self, c: &mut Canvas, i: usize, x: i32, y: i32, iw: i32, ih: i32) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (page, label, icon, _) = SECTIONS[i];
        match page {
            Some(pg) => {
                // вкладки раздела подсвечивают сам раздел
                let active = self.page == pg || group_of(self.page).is_some_and(|g| g.1[0].0 == pg);
                self.hit(x, y, iw, ih, Hit::Nav(pg));
                let k = if active { 0.0 } else { self.hover_k(Hit::Nav(pg)) };
                let hot = k > 0.0;
                // у каждой вкладки свой неон: активная — заливка и рамка, под курсором — только рамка
                let tc = neon(tab_color(icon), self.light, self.look.1 == 1);
                let rgb = tc & 0x00FF_FFFF;
                let r = p(11) as f32;
                if active {
                    c.glow(x, y, iw, ih, r, p(9), rgb | 0x4000_0000);
                    c.round_rect(x, y, iw, ih, r, rgb | 0x2400_0000);
                    c.round_stroke(x, y, iw, ih, r, 1.0, rgb | 0x8C00_0000);
                } else if hot {
                    c.glow(x, y, iw, ih, r, p(9), fade(rgb | 0x2800_0000, k));
                    c.round_rect(x, y, iw, ih, r, fade(rgb | 0x1F00_0000, k));
                    c.round_stroke(x, y, iw, ih, r, 1.0, fade(rgb | 0x7300_0000, k));
                }
                // контурный значок в цвете вкладки; у выбранной — со свечением
                let isz = p(18);
                let (ix, iy) = ((x + p(10)) as f32, (y + (ih - isz) / 2) as f32);
                let d = crate::icons::path(icon);
                let k = if active { 1.0 } else { k };
                if active || hot {
                    crate::icons::draw(c, d, ix, iy, isz as f32, 4.5, fade(rgb | 0x3000_0000, k));
                }
                crate::icons::draw(c, d, ix, iy, isz as f32, 1.8, mix(rgb | 0xCC00_0000, tc, k));
                let f = if active { self.fonts.bold } else { self.fonts.body };
                let col = mix(self.pal.sub, tc, k);
                let m = mask_of(label, f, 4000);
                c.mask(&m, x + p(40), y + (ih - m.h) / 2, col);
            }
            None => {
                if let Some(img) = self.icons.get(icon) {
                    let (ix, iy) = (x + p(17) - img.w / 2, y + (ih - img.h) / 2);
                    c.image(img, ix, iy);
                    // ещё не готово — значок бледнее
                    c.fill_rect(ix, iy, img.w, img.h, (self.pal.side & 0x00FF_FFFF) | 0x9900_0000);
                }
                let m = mask_of(label, self.fonts.body, 4000);
                c.mask(&m, x + p(36), y + (ih - m.h) / 2, self.pal.sub);
                let s = mask_of("скоро", self.fonts.small, 4000);
                c.mask(&s, x + iw - p(10) - s.w, y + (ih - s.h) / 2, (self.pal.sub & 0x00FF_FFFF) | 0x8C00_0000);
            }
        }
    }

    /// Заголовок страницы. Возвращает y, с которого начинается содержимое.
    fn header(&mut self, c: &mut Canvas, x: i32, title: &str, sub: &str) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let y = p(22) - self.scroll;
        let (_, cw) = self.area(c.w);
        // булавка справа: закрепить главное действие страницы в меню котика
        let pin = crate::pins::for_page(self.page).filter(|p| p.toy.is_none_or(crate::toys::on_any_thread));
        let help = !pages::help::steps(self.page).is_empty();
        let room = (pin.is_some() as i32 + help as i32) * p(48) + p(4);
        let group = group_of(self.page);
        let title = group.map_or(title, |g| g.0);
        let (_, th) = text_w(c, title, self.fonts.title, x, y, cw - room, self.pal.accent);
        let (_, mut sh) = text_w(c, sub, self.fonts.body, x, y + th, cw - room, self.pal.sub);
        // обе вкладки включены — переключатель между ними
        if let Some(g) = group {
            let mut tx = x;
            let ty = y + th + sh + p(12);
            for (pg, label, _) in g.1 {
                let w = mask_of(label, self.fonts.bold, 4000).w + p(28);
                self.button(c, tx, ty, w, p(32), label, self.page == pg, Hit::Nav(pg));
                tx += w + p(8);
            }
            sh += p(12) + p(32);
        }
        let mut bx = x + cw - p(40);
        if let Some(pin) = pin {
            self.pin_button(c, bx, y + p(4), pin);
            bx -= p(48);
        }
        if help {
            self.help_button(c, bx, y + p(4));
        }
        y + th + sh + p(18)
    }

    /// Круглая кнопка-булавка. Наведёшь — подсказка, что окажется в меню котика.
    fn pin_button(&mut self, c: &mut Canvas, x: i32, y: i32, pin: &'static crate::pins::Pin) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let s = p(40);
        let i = crate::pins::ALL.iter().position(|q| q.code == pin.code).unwrap_or(0);
        let pinned = crate::app::pins().iter().any(|c| c == pin.code);
        let hot = self.hit(x, y, s, s, Hit::Pin(i as u8));
        let (bg, fg) = if pinned {
            (self.pal.accent, self.pal.on_accent)
        } else if hot {
            (self.pal.accent_soft, self.pal.accent)
        } else {
            (self.pal.track, self.pal.sub)
        };
        let (cx, cy) = ((x + s / 2) as f32, (y + s / 2) as f32);
        c.ellipse(cx, cy, s as f32 / 2.0, s as f32 / 2.0, bg);
        draw_pin(c, cx, cy, p(22) as f32, fg);
        if hot {
            let tip = if pinned {
                format!("В меню котика есть «{}». Нажми — убрать", pin.label)
            } else {
                format!("Закрепить в меню котика: «{}» — правый клик по котику, и сразу там", pin.label)
            };
            self.tip = Some((x + s, y + s + p(6), tip));
        }
    }

    /// Подсказка поверх страницы: правым краем к `x`.
    fn draw_tip(&mut self, c: &mut Canvas) {
        let Some((right, y, s)) = self.tip.take() else { return };
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let f = self.fonts.small;
        let maxw = p(280);
        let lines = wrap(&s, f, maxw);
        let w = lines.iter().map(|l| mask_of(l, f, 4000).w).max().unwrap_or(0) + p(20);
        let h: i32 = lines.iter().map(|l| mask_of(l, f, 4000).h).sum::<i32>() + p(14);
        let x = (right - w).max(p(SIDE) + p(8));
        c.round_rect(x, y, w, h, p(8) as f32, self.pal.border);
        c.round_rect(x + 1, y + 1, w - 2, h - 2, p(7) as f32, self.pal.card);
        let mut ty = y + p(7);
        for l in &lines {
            let (_, lh) = text(c, l, f, x + p(10), ty, self.pal.text);
            ty += lh;
        }
    }

    fn area(&self, cw: i32) -> (i32, i32) {
        let x0 = self.p(SIDE) + self.p(28);
        (x0, cw - x0 - self.p(28))
    }

    /// Поле ввода города — обычное поле Windows поверх нарисованной страницы.
    fn sync_edit(&mut self) {
        let want = (matches!(self.page, Page::Alarm | Page::Switch)
            || (self.page == Page::Cat && crate::toys::on_any_thread(crate::toys::Toy::Weather))
            || (self.page == Page::Fleas && self.flea_all)
        || self.page == Page::Shop)
            && !self.hwnd.is_null();
        unsafe {
            // другая страница — другая подсказка в поле: пересоздаём
            if !self.edit.is_null() && self.edit_page != Some(self.page) {
                DestroyWindow(self.edit);
                self.edit = null_mut();
            }
            if want && self.edit.is_null() {
                let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
                let cls = wide("EDIT");
                let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32;
                self.edit = CreateWindowExW(0, cls.as_ptr(), null(), style, 0, 0, 1, 1, self.hwnd, null_mut(), hinst, null());
                if !self.edit.is_null() {
                    SendMessageW(self.edit, WM_SETFONT, self.fonts.body as usize, 1);
                    self.edit_page = Some(self.page);
                    let cue = wide(match self.page {
                        Page::Alarm => "Например: через 20 мин чай",
                        Page::Switch => "Набери в английской раскладке: ghbdtn rfr ltkf",
                        Page::Fleas => "Найти программу",
                        Page::Shop => "Найти игрушку: погода, текст, Telegram…",
                        _ => "Например, Киев",
                    });
                    SendMessageW(self.edit, 0x1501 /* EM_SETCUEBANNER */, 1, cue.as_ptr() as isize);
                    let old = SetWindowLongPtrW(self.edit, GWLP_WNDPROC, edit_proc as *const () as isize);
                    EDIT_OLD.with(|o| o.set(old));
                    self.edit_at = (0, 0, 0, 0);
                }
            } else if !want && !self.edit.is_null() {
                DestroyWindow(self.edit);
                self.edit = null_mut();
            }
            let want2 = self.page == Page::Switch && !self.hwnd.is_null();
            if want2 && self.edit2.is_null() {
                let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
                let cls = wide("EDIT");
                let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32;
                self.edit2 = CreateWindowExW(0, cls.as_ptr(), null(), style, 0, 0, 1, 1, self.hwnd, null_mut(), hinst, null());
                if !self.edit2.is_null() {
                    SendMessageW(self.edit2, WM_SETFONT, self.fonts.body as usize, 1);
                    SendMessageW(self.edit2, 0x1501 /* EM_SETCUEBANNER */, 1, wide("Впиши слово: ютуб").as_ptr() as isize);
                    let old = SetWindowLongPtrW(self.edit2, GWLP_WNDPROC, edit_proc as *const () as isize);
                    EDIT_OLD.with(|o| o.set(old));
                    self.edit2_at = (0, 0, 0, 0);
                }
            } else if !want2 && !self.edit2.is_null() {
                DestroyWindow(self.edit2);
                self.edit2 = null_mut();
            }
            crate::switcher::set_quiet(self.edit2 as usize);
        }
    }

    fn sync_page(&mut self) {
        self.sync_ears();
        self.sync_edit();
        let fleas_on = self.page == Page::Fleas && !self.hwnd.is_null() && unsafe { IsIconic(self.hwnd) } == 0;
        fleas::set_fast(fleas_on);
        fleas::set_watch(self.page == Page::Meter && !self.hwnd.is_null() && unsafe { IsIconic(self.hwnd) } == 0);
        if fleas_on {
            self.fleas = fleas::latest();
            self.removed = crate::autorun::removed();
        }
        if self.page == Page::Cat {
            self.refresh_kitty();
        }
        if matches!(self.page, Page::Alarm | Page::Tg) {
            self.refresh_alarms();
        }
        if self.page == Page::Switch {
            self.refresh_switch();
        }
        if self.page == Page::Updates && !self.hwnd.is_null() {
            crate::updates::refresh_if_old();
        }
        if self.page == Page::Health && !self.hwnd.is_null() && crate::health::view().scanned.is_none() {
            crate::health::scan();
        }
        if self.page == Page::Tips && !self.hwnd.is_null() && crate::tips::view().scanned.is_none() {
            crate::tips::scan();
        }
        let capture_page = match self.capture_for {
            0 => Page::Alarm,
            1 | 4 => Page::Switch,
            _ => Page::Tools,
        };
        if self.page != capture_page && self.key_capture {
            self.capture_keys(false);
        }
        let litter_on = self.page == Page::Litter && !self.hwnd.is_null();
        if litter_on && !self.litter_seen {
            litter::recount();
            self.litter_done = None;
        }
        self.litter_seen = litter_on;
        if litter_on {
            self.refresh_litter();
        }
    }

    /// Где должно стоять поле ввода (после перерисовки), если сдвинулось.
    fn edit_move(&mut self) -> Option<(HWND, (i32, i32, i32, i32))> {
        if self.edit.is_null() || self.edit_want == self.edit_at {
            return None;
        }
        self.edit_at = self.edit_want;
        Some((self.edit, self.edit_want))
    }

    fn edit2_move(&mut self) -> Option<(HWND, (i32, i32, i32, i32))> {
        if self.edit2.is_null() || self.edit2_want == self.edit2_at {
            return None;
        }
        self.edit2_at = self.edit2_want;
        Some((self.edit2, self.edit2_want))
    }

    /// Переключатель как в Windows.
    fn switch(&mut self, c: &mut Canvas, x: i32, y: i32, on: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (tw, th) = (p(44), p(24));
        // щёлкнули — ручка скользит, цвет переливается
        let key = (x, y + self.scroll);
        let s = self.anim.switches.entry(key).or_insert((on, None));
        if s.0 != on {
            *s = (on, Some(Instant::now()));
        }
        let k = match s.1 {
            Some(t0) => ease_out(t0.elapsed().as_secs_f32() * 1000.0 / SWITCH_MS),
            None => 1.0,
        };
        let k = if on { k } else { 1.0 - k };
        // контур дорожки и кружок: включён — в неоне вкладки и со свечением
        let line = mix(self.pal.border, self.pal.accent, k);
        c.round_stroke(x, y, tw, th, th as f32 / 2.0, p(2).max(1) as f32 * 0.75, line);
        let (x0, x1) = (x + th / 2, x + tw - th / 2);
        let kx = x0 + ((x1 - x0) as f32 * k).round() as i32;
        let r = (th / 2 - p(4)) as f32;
        if k > 0.0 {
            let g = r as i32;
            c.glow(kx - g, y + th / 2 - g, 2 * g, 2 * g, r, p(7), fade((self.pal.accent & 0x00FF_FFFF) | 0x8000_0000, k));
        }
        c.ellipse(kx as f32, (y + th / 2) as f32, r, r, mix(self.pal.sub, self.pal.accent, k));
    }

    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, label: &str, on: bool, what: Hit) {
        let hot = self.hit(x, y, w, h, what);
        // держат нажатой — чуть вжимается
        let (x, y, w, h) = if self.anim.pressed == Some(what) {
            let (dx, dy) = ((w as f32 * 0.025).round().max(1.0) as i32, (h as f32 * 0.04).round().max(1.0) as i32);
            (x + dx, y + dy, w - 2 * dx, h - 2 * dy)
        } else {
            (x, y, w, h)
        };
        // круглые края; главная — неоновый контур и текст, под курсором светится
        let r = (h / 2).min(self.p(18)) as f32;
        let soft = |a: u32| (self.pal.accent & 0x00FF_FFFF) | a;
        if on {
            if hot {
                c.glow(x, y, w, h, r, self.p(10), soft(0x5500_0000));
            }
            c.round_rect(x, y, w, h, r, self.pal.accent_soft);
            c.round_stroke(x, y, w, h, r, 1.5, self.pal.accent);
        } else {
            if hot {
                c.round_rect(x, y, w, h, r, self.pal.hover);
            }
            c.round_stroke(x, y, w, h, r, 1.0, if hot { soft(0x9900_0000) } else { self.pal.border });
        }
        let fg = if on { self.pal.accent } else { self.pal.text };
        text_c(c, label, if on { self.fonts.bold } else { self.fonts.body }, x + w / 2, y + h / 2, fg);
    }

}

/// Булавка (кнопка закрепления): наклонная, шляпка сверху справа.
fn draw_pin(c: &mut Canvas, cx: f32, cy: f32, s: f32, col: u32) {
    // всё в координатах иголки, повёрнутой на 45°
    let (sin, cos) = (std::f32::consts::FRAC_PI_4.sin(), std::f32::consts::FRAC_PI_4.cos());
    let at = |dx: f32, dy: f32| (cx + dx * cos - dy * sin, cy + dx * sin + dy * cos);
    let pts = |v: &[(f32, f32)]| v.iter().map(|&(x, y)| at(x * s, y * s)).collect::<Vec<_>>();
    // шляпка
    c.poly(&pts(&[(-0.22, -0.5), (0.22, -0.5), (0.22, -0.4), (-0.22, -0.4)]), col);
    // корпус
    c.poly(&pts(&[(-0.13, -0.4), (0.13, -0.4), (0.13, -0.05), (-0.13, -0.05)]), col);
    // тарелочка
    c.poly(&pts(&[(-0.3, -0.05), (0.3, -0.05), (0.3, 0.05), (-0.3, 0.05)]), col);
    // иголка
    c.poly(&pts(&[(-0.03, 0.05), (0.03, 0.05), (0.0, 0.5)]), col);
}

/// Кладёт картинку с прозрачностью, обрезая по прямоугольнику.
fn blit(dst: &mut Canvas, src: &Canvas, x0: i32, y0: i32, clip: RECT) {
    for y in 0..src.h {
        let yy = y0 + y;
        if yy < clip.top.max(0) || yy >= clip.bottom.min(dst.h) {
            continue;
        }
        for x in 0..src.w {
            let xx = x0 + x;
            if xx < clip.left.max(0) || xx >= clip.right.min(dst.w) {
                continue;
            }
            let s = src.px[(y * src.w + x) as usize];
            let a = s >> 24;
            if a == 0 {
                continue;
            }
            let i = (yy * dst.w + xx) as usize;
            let d = dst.px[i];
            let inv = 255 - a;
            let ch = |sh: u32| ((s >> sh) & 0xFF) + (((d >> sh) & 0xFF) * inv + 127) / 255;
            dst.px[i] = (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0);
        }
    }
}

fn clone_img(i: &Img) -> Img {
    Img { w: i.w, h: i.h, px: i.px.clone(), ox: i.ox, oy: i.oy }
}

/// Значок окна из мордочки котика (квадрат, прямая альфа).
fn make_icon(img: &Img) -> HICON {
    let s = img.w.max(img.h);
    unsafe {
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = s;
        bi.bmiHeader.biHeight = -s;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB as _;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let color = CreateDIBSection(null_mut(), &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if color.is_null() || bits.is_null() {
            return null_mut();
        }
        let out = std::slice::from_raw_parts_mut(bits as *mut u32, (s * s) as usize);
        out.fill(0);
        let (ox, oy) = ((s - img.w) / 2, (s - img.h) / 2);
        for y in 0..img.h {
            for x in 0..img.w {
                let p = img.px[(y * img.w + x) as usize];
                let a = p >> 24;
                if a == 0 {
                    continue;
                }
                let un = |sh: u32| ((((p >> sh) & 0xFF) * 255 + a / 2) / a).min(255);
                out[((y + oy) * s + x + ox) as usize] = (a << 24) | (un(16) << 16) | (un(8) << 8) | un(0);
            }
        }
        let mask = CreateBitmap(s, s, 1, 1, null());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask as _);
        DeleteObject(color as _);
        icon
    }
}

/// «3 файла», «21 вещь».
fn count(n: u64, one: &str, few: &str, many: &str) -> String {
    let w = match (n % 10, n % 100) {
        (_, 11..=14) => many,
        (1, _) => one,
        (2..=4, _) => few,
        _ => many,
    };
    // 18342 → «18 342»
    let digits = n.to_string();
    let mut num = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && n >= 10_000 && (digits.len() - i).is_multiple_of(3) {
            num.push('\u{a0}');
        }
        num.push(ch);
    }
    format!("{num} {w}")
}

/// «40 дн. назад», «4 мес. назад», «2 года назад».
fn ago(days: u32) -> String {
    match days {
        0..=59 => format!("{days} дн. назад"),
        60..=364 => format!("{} мес. назад", days / 30),
        _ => format!("{} назад", count((days / 365) as u64, "год", "года", "лет")),
    }
}

// ---------------------------------------------------------------- WinAPI

/// Открывает окно (или выводит вперёд уже открытое).
pub fn open(page: Option<Page>) {
    let existing = HOME.with(|h| h.borrow().as_ref().map(|h| h.hwnd));
    if let Some(hwnd) = existing {
        with_home(|h| {
            if let Some(p) = page {
                h.page = if page_open(p) { p } else { Page::Shop };
                h.scroll = 0;
            }
            h.sync_page();
            h.invalidate();
        });
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
        }
        return;
    }
    unsafe {
        let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
        let cls = wide(CLASS);
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls.as_ptr(),
        };
        RegisterClassW(&wc);
        // монитор под курсором
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let (mut dpi, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dpi, &mut dy);
        let dpi = dpi.max(96);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let wa = mi.rcWork;
        // размер как в макете; маленький экран — сколько влезет
        let mut r = RECT { left: 0, top: 0, right: px(W, dpi).min(wa.right - wa.left - px(40, dpi)), bottom: px(H, dpi).min(wa.bottom - wa.top - px(60, dpi)) };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let x = wa.left + ((wa.right - wa.left) - ww) / 2;
        let y = wa.top + (((wa.bottom - wa.top) - wh) / 2).max(0);
        let title = wide("Кошкин дом");
        let hwnd = CreateWindowExW(0, cls.as_ptr(), title.as_ptr(), style, x, y, ww, wh, null_mut(), null_mut(), hinst, null());
        if hwnd.is_null() {
            return;
        }
        let look = crate::app::home_look();
        let light = theme_light(look.0);
        let mut home = Home {
            hwnd,
            dpi,
            page: page.filter(|p| page_open(*p)).unwrap_or(if page.is_some() { Page::Shop } else { Page::Meter }),
            light,
            pal: palette(light, look.1 == 1, Page::Meter),
            fonts: Fonts::new(dpi),
            cat: None,
            icons: HashMap::new(),
            icon: null_mut(),
            snap: Snapshot::default(),
            hist: History::default(),
            ready: false,
            eye: EyeCfg::default(),
            pl: crate::app::player_cfg().unwrap_or_default(),
            hotkey_ok: true,
            hits: Vec::new(),
            hover: None,
            tracking: false,
            scroll: 0,
            side_scroll: 0,
            content_h: 0,
            ears: None,
            ev: audio::View::default(),
            ear_tick: 0,
            ear_sig: Vec::new(),
            tracks: Vec::new(),
            drag: None,
            kitty: None,
            edit: null_mut(),
            edit_want: (0, 0, 0, 0),
            edit_at: (0, 0, 0, 0),
            edit2: null_mut(),
            edit2_want: (0, 0, 0, 0),
            edit2_at: (0, 0, 0, 0),
            found: Vec::new(),
            note: String::new(),
            searching: false,
            fleas: None,
            check: None,
            targets: Vec::new(),
            exe_icons: HashMap::new(),
            litter: None,
            litter_total: 0,
            litter_busy: false,
            litter_done: None,
            bin_confirm: None, tip_confirm: None, week_back: 0, space_node: 0, space_confirm: None,
            litter_seen: false,
            litter_more: false,
            shop_tag: 0,
            alarms: Vec::new(),
            alarm_sound: true,
            alarm_note: (String::new(), false),
            edit_page: None,
            start_rows: Vec::new(),
            start_confirm: None,
            start_note: String::new(),
            removed: Vec::new(),
            meter_k: 0,
            meter_seg: 0,
            meter_peak: false,
            flea_tab: 0,
            flea_all: false,
            auto_rows: Vec::new(),
            auto_note: String::new(),
            autos_all: false,
            voice_on: false,
            voice_key: None,
            voice_model: crate::voice::Model::Missing,
            voice_combo: crate::keys::Combo { mods: 3, vk: 0x20 },
            key_capture: false,
            voice_note: (String::new(), false),
            tg: (false, 0, String::new(), [true, true, true, true, true, false, true, true, true, true, true, true]),
            tg_wx: (8 * 60, false),
            tg_status: Default::default(),
            tg_note: (String::new(), false),
            tg_step: 0,
            tip: None,
            look,
            tour: None,
            marks: Vec::new(),
            tg_confirm: None,
            sw: (true, Vec::new(), crate::keys::Combo::parse(crate::config::DEFAULT_SWITCH_KEY).expect("сочетание")),
            sw_opts: [true, false, false, true, false],
            sw_fixes: Vec::new(),
            sw_seen: vec![("telegram.exe".into(), 3), ("chrome.exe".into(), 1)],
            sw_note: (String::new(), false),
            sw_rows: Vec::new(),
            sw_words: Vec::new(),
            capture_for: 0,
            tool_note: (String::new(), false),
            ai_note: Vec::new(),
            ext_guide: None,
            cat_blink: None,
            anim: Anim { born: Some(Instant::now()), ..Default::default() },
        };
        home.set_dpi(dpi);
        home.apply_theme();
        home.refresh_eye();
        HOME.with(|h| *h.borrow_mut() = Some(home));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        with_home(|h| h.sync_page());
    }
    crate::app::sensors_now();
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            with_home(|h| h.paint(dc));
            EndPaint(hwnd, &ps);
            // поле города едет вместе со страницей
            if let Some((edit, (x, y, w, h))) = with_home(|h| h.edit_move()).flatten() {
                SetWindowPos(edit, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            if let Some((edit, (x, y, w, h))) = with_home(|h| h.edit2_move()).flatten() {
                SetWindowPos(edit, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            with_home(|h| {
                if h.drag.is_some() {
                    h.slide(x);
                    return;
                }
                if !h.tracking {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    h.tracking = TrackMouseEvent(&mut t) != 0;
                }
                let now = h.hit_at(x, y);
                if now != h.hover {
                    let was = h.hover;
                    h.hover_moved(was, now);
                    h.hover = now;
                    // ушли с нажатой кнопки — отжать
                    if h.anim.pressed.is_some() && h.anim.pressed != now {
                        h.anim.pressed = None;
                    }
                    h.invalidate();
                }
            });
            return 0;
        }
        WM_MOUSELEAVE => {
            with_home(|h| {
                h.tracking = false;
                h.anim.pressed = None;
                if let Some(was) = h.hover.take() {
                    h.hover_moved(Some(was), None);
                    h.invalidate();
                }
            });
            return 0;
        }
        WM_SETCURSOR if (lp & 0xFFFF) as u32 == HTCLIENT => {
            let hand = with_home(|h| h.hover.is_some()).unwrap_or(false);
            SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
            return 1;
        }
        WM_LBUTTONDOWN => {
            let (x, y) = xy();
            let grabbed = with_home(|h| match h.hit_at(x, y) {
                Some(Hit::Slider(v)) => {
                    h.drag = Some(v);
                    h.slide(x);
                    true
                }
                Some(hit) => {
                    h.anim.pressed = Some(hit);
                    h.invalidate();
                    false
                }
                _ => false,
            });
            if grabbed == Some(true) {
                SetCapture(hwnd);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            if with_home(|h| h.drag.take()).flatten().is_some() {
                ReleaseCapture();
                return 0;
            }
            with_home(|h| {
                if h.anim.pressed.take().is_some() {
                    h.invalidate();
                }
            });
            if let Some(hit) = with_home(|h| h.hit_at(x, y)).flatten() {
                click(hit);
            }
            return 0;
        }
        WM_RBUTTONUP => {
            // правый клик по разделу в боковой панели — закрепить его в меню котика
            let (x, y) = xy();
            if let Some(Some(Hit::Nav(page))) = with_home(|h| h.hit_at(x, y)) {
                pin_menu(page);
            }
            return 0;
        }
        WM_CAPTURECHANGED => {
            with_home(|h| h.drag = None);
            return 0;
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT { x: (lp & 0xFFFF) as i16 as i32, y: ((lp >> 16) & 0xFFFF) as i16 as i32 };
            ScreenToClient(hwnd, &mut pt);
            with_home(|h| {
                // колесо над ползунком меняет громкость, в остальных местах листает
                if let Some(Hit::Slider(v)) = h.hit_at(pt.x, pt.y) {
                    if let Some((cur, _)) = h.ev.volume(v) {
                        let to = ((cur + delta as f32 / 120.0 * 0.02) * 50.0).round() / 50.0;
                        if let Some(e) = &mut h.ears {
                            e.set_volume(v, to);
                            h.ev = e.view.clone();
                        }
                    }
                } else if pt.x < h.p(SIDE) {
                    // над боковой панелью листаем разделы
                    h.side_scroll -= delta * h.p(40) / 120;
                } else {
                    h.scroll -= delta * h.p(56) / 120;
                }
                h.invalidate();
            });
            return 0;
        }
        WM_TIMER if wp == T_ANIM => {
            with_home(|h| {
                if h.anim_fast() || h.page != Page::Cat {
                    h.invalidate();
                } else if IsIconic(hwnd) != 0 {
                    // свёрнуто — не тратить процессор; развернут — перерисуется и заведёт снова
                    KillTimer(hwnd, T_ANIM);
                    h.anim.timer = false;
                } else {
                    h.paint_cat();
                }
            });
            return 0;
        }
        WM_TIMER if wp == T_EARS => {
            with_home(|h| h.ears_tick());
            return 0;
        }
        WM_SIZE => {
            with_home(|h| h.sync_page());
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if with_home(|h| h.key_capture).unwrap_or(false) => {
            with_home(|h| h.captured(wp as u32));
            return 0;
        }
        // пока ждём сочетание, Alt+Пробел не открывает меню окна и не пищит
        WM_CHAR | WM_SYSCHAR | WM_KEYUP | WM_SYSKEYUP if with_home(|h| h.key_capture).unwrap_or(false) => return 0,
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => {
            DestroyWindow(hwnd);
            return 0;
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            let dpi = (wp & 0xFFFF) as u32;
            with_home(|h| {
                h.set_dpi(dpi);
                h.invalidate();
            });
            return 0;
        }
        WM_SETTINGCHANGE => {
            with_home(|h| {
                h.apply_theme();
                h.invalidate();
            });
        }
        // поиск по программам на «Блохах» — сразу по мере набора
        WM_COMMAND if (wp >> 16) as u32 == 0x0300 /* EN_CHANGE */ => {
            with_home(|h| {
                if matches!(h.page, Page::Fleas | Page::Shop) {
                    h.invalidate();
                }
            });
            return 0;
        }
        WM_CTLCOLOREDIT => {
            let (brush, fg, bg) = EDIT_COLORS.with(|c| c.get());
            let cref = |c: u32| ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF);
            SetTextColor(wp as HDC, cref(fg));
            SetBkColor(wp as HDC, cref(bg));
            if brush != 0 {
                return brush as LRESULT;
            }
        }
        WM_APP_FOUND => {
            let r = Box::from_raw(lp as *mut Result<Vec<City>, String>);
            with_home(|h| h.found(*r));
            return 0;
        }
        WM_APP_CHECK => {
            let m = Box::from_raw(lp as *mut CheckMsg);
            with_home(|h| h.checked(*m));
            return 0;
        }
        WM_APP_SEARCH => {
            with_home(|h| match h.page {
                Page::Alarm => h.add_alarm(),
                Page::Cat => h.start_search(),
                Page::Switch if wp != 0 && wp == h.edit2 as usize => h.add_word(),
                _ => {}
            });
            return 0;
        }
        WM_DESTROY => {
            fleas::set_watch(false);
            if with_home(|h| h.key_capture).unwrap_or(false) {
                crate::app::voice_capture(false);
            }
            let gone = HOME.with(|h| h.try_borrow_mut().ok().and_then(|mut g| g.take()));
            if let Some(h) = gone {
                if !h.icon.is_null() {
                    DestroyIcon(h.icon);
                }
            }
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn kitty_changed() {
    with_home(|h| {
        h.refresh_kitty();
        h.invalidate();
    });
}

thread_local! {
    /// Прежний обработчик поля города и его цвета (кисть, текст, фон).
    static EDIT_OLD: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static EDIT_COLORS: std::cell::Cell<(isize, u32, u32)> = const { std::cell::Cell::new((0, 0, 0)) };
}

/// Поле города: Enter — искать (и без писка Windows).
unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_KEYDOWN && wp as u16 == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_RETURN {
        PostMessageW(GetParent(hwnd), WM_APP_SEARCH, hwnd as usize, 0);
        return 0;
    }
    if msg == WM_CHAR && wp == 13 {
        return 0;
    }
    let old = EDIT_OLD.with(|o| o.get());
    let old: WNDPROC = std::mem::transmute::<isize, WNDPROC>(old);
    CallWindowProcW(old, hwnd, msg, wp, lp)
}

/// Меню по правому клику на разделе: закрепить его главное действие в меню котика.
unsafe fn pin_menu(page: Page) {
    let Some(pin) = crate::pins::for_page(page) else { return };
    let pinned = crate::app::pins().iter().any(|c| c == pin.code);
    let items = if pinned {
        vec![crate::menu::Item::new(1, "Убрать из меню котика").hint(pin.label)]
    } else {
        vec![crate::menu::Item::new(1, "Закрепить в меню котика").hint(pin.label)]
    };
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let dpi = with_home(|h| h.dpi).unwrap_or(96);
    if crate::menu::popup(items, pt.x, pt.y, dpi) == Some(1) {
        let _ = crate::app::toggle_pin(pin.code);
        with_home(|h| h.invalidate());
    }
}

fn click(hit: Hit) {
    match hit {
        Hit::Help => {
            with_home(|h| {
                h.tour = Some(0);
                h.tip = None;
                h.invalidate();
            });
        }
        Hit::TourNext | Hit::TourBack | Hit::TourClose => {
            with_home(|h| {
                h.tour = match (hit, h.tour) {
                    (Hit::TourNext, Some(i)) => {
                        let n = h.tour_len();
                        (i + 1 < n).then_some(i + 1)
                    }
                    (Hit::TourBack, Some(i)) => Some(i.saturating_sub(1)),
                    _ => None,
                };
                h.invalidate();
            });
        }
        Hit::TourBlock => {}
        Hit::Theme(_) | Hit::Accent(_) | Hit::SecMove(..) => {
            with_home(|h| {
                match hit {
                    Hit::Theme(t) => h.look.0 = t,
                    Hit::Accent(a) => h.look.1 = a,
                    Hit::SecMove(i, up) => h.look.2 = pages::moved(&h.look.2, i as usize, up),
                    _ => {}
                }
                crate::app::set_home_look(h.look.0, h.look.1, h.look.2.clone());
                h.apply_theme();
                h.invalidate();
            });
        }
        Hit::Pin(i) => {
            if let Some(pin) = crate::pins::ALL.get(i as usize) {
                let _ = crate::app::toggle_pin(pin.code);
            }
            with_home(|h| h.invalidate());
        }
        Hit::ExtInstall(i) => {
            let Some(b) = crate::browser::ALL.into_iter().find(|b| *b as u8 == i) else { return };
            let guide = match crate::browser::start_install(b) {
                Ok(g) => (b, g.steps, g.copied),
                Err(e) => (b, vec![e], String::new()),
            };
            crate::mood::note(&format!("браузер: установка расширения в {}", b.code()));
            with_home(|h| {
                h.ext_guide = Some(guide);
                h.invalidate();
            });
        }
        Hit::ExtCopy => {
            if let Some(path) = with_home(|h| h.ext_guide.as_ref().map(|g| g.2.clone())).flatten() {
                crate::switcher::clipboard_set(&path);
            }
        }
        Hit::AgentOn(i) | Hit::AgentOff(i) => {
            let Some(a) = crate::agents::ALL.into_iter().find(|a| *a as u8 == i) else { return };
            let note = pages::toggle_agent(a, matches!(hit, Hit::AgentOn(_)));
            with_home(|h| {
                h.ai_note.retain(|(x, _)| *x != a);
                h.ai_note.push((a, note));
                h.invalidate();
            });
        }
        Hit::CatPref(i) => {
            crate::app::cat_pref(i);
            with_home(|h| h.invalidate());
        }
        Hit::Upgrade(i) => {
            crate::app::upgrade_cmd(i);
            with_home(|h| h.invalidate());
        }
        Hit::Shelf(i, on) => {
            let Some(shelf) = crate::toys::SHELVES.get(i as usize) else { return };
            for &t in shelf.toys {
                crate::app::set_toy(t, on);
            }
            toys_changed();
        }
        Hit::SecOff(i) => {
            let Some(s) = SECTIONS.get(i as usize) else { return };
            for &t in s.3 {
                crate::app::set_toy(t, false);
            }
            toys_changed();
        }
        Hit::ToolOn(i) => {
            let Some(&t) = crate::toys::TOOLS.get(i as usize) else { return };
            let on = !crate::app::toy_picked(t);
            crate::app::set_toy(t, on);
            toys_changed();
        }
        Hit::ToolKey(i) => {
            with_home(|h| {
                let on = !(h.key_capture && h.capture_for == 2 + i);
                if h.key_capture {
                    h.capture_keys(false);
                }
                if on {
                    h.capture_for = 2 + i;
                    h.capture_keys(true);
                }
            });
        }
        Hit::Toy(i) | Hit::ToyOff(i) => {
            let Some(card) = crate::toys::ALL.iter().find(|c| c.toy as u8 == i) else { return };
            let on = matches!(hit, Hit::Toy(_));
            crate::app::set_toy(card.toy, on);
            with_home(|h| {
                if !page_open(h.page) {
                    h.page = Page::Shop;
                }
                h.refresh_kitty();
                h.sync_page();
                h.invalidate();
            });
        }
        Hit::Nav(p) => {
            with_home(|h| {
                let to = if page_open(p) { p } else { group_page(p) };
                if to != h.page {
                    h.anim.page_at = Some(Instant::now());
                    h.anim.switches.clear();
                }
                h.page = to;
                h.scroll = 0;
                h.content_h = 0;
                h.sync_page();
                h.invalidate();
            });
        }
        Hit::EyeOn => crate::app::change_overlay(|o| o.on = !o.on),
        Hit::Corner(c) => crate::app::change_overlay(|o| o.corner = c),
        Hit::Tip(_) => {}
        Hit::Dx(d) => crate::app::change_overlay(|o| o.dx = (o.dx + d).clamp(0, 600)),
        Hit::Dy(d) => crate::app::change_overlay(|o| o.dy = (o.dy + d).clamp(0, 600)),
        Hit::Row(r) => crate::app::change_overlay(|o| o.row = r),
        Hit::PlPlace(v) => crate::app::change_player(|c| c.place = v),
        Hit::PlStyle(v) => crate::app::change_player(|c| c.style = v),
        Hit::PlSize(v) => crate::app::change_player(|c| c.size = v),
        Hit::PlWheel(v) => crate::app::change_player(|c| c.wheel = v),
        Hit::PlQuiet(v) => crate::app::change_player(|c| c.quiet = v),
        Hit::PlViz(v) => crate::app::change_player(|c| c.viz = v),
        Hit::PlVizColor(v) => crate::app::change_player(|c| c.viz_color = v),
        Hit::PlFlag(i) => crate::app::change_player(|c| match i {
            0 => c.buttons = !c.buttons,
            1 => c.scroll = !c.scroll,
            _ => c.card = !c.card,
        }),
        Hit::Big(b) => crate::app::change_overlay(|o| o.big = b),
        Hit::Item(i) => {
            let key = OVERLAY_ITEMS[i].0;
            crate::app::change_overlay(|o| o.toggle_item(key));
        }
        Hit::OutDev(i) | Hit::InDev(i) => {
            with_home(|h| {
                if let Some(e) = &mut h.ears {
                    e.set_default(matches!(hit, Hit::InDev(_)), i);
                    h.ev = e.view.clone();
                }
                h.invalidate();
            });
        }
        Hit::Mute(v) => {
            with_home(|h| {
                if let Some(e) = &mut h.ears {
                    e.toggle_mute(v);
                    h.ev = e.view.clone();
                }
                h.invalidate();
            });
        }
        Hit::Slider(_) => {}
        Hit::Settings(uri) => crate::win::open_uri(uri),
        Hit::CitySearch => {
            with_home(|h| h.start_search());
        }
        Hit::CityPick(i) => {
            let city = with_home(|h| {
                let c = h.found.get(i).cloned();
                h.found.clear();
                h.note.clear();
                if !h.edit.is_null() {
                    unsafe { SetWindowTextW(h.edit, wide("").as_ptr()) };
                }
                c
            })
            .flatten();
            if let Some(c) = city {
                crate::app::change_cat(|cfg| cfg.city = Some(c));
            }
            kitty_changed();
        }
        Hit::CityOff => {
            crate::app::change_cat(|cfg| cfg.city = None);
            kitty_changed();
        }
        Hit::BdayOn => {
            crate::app::change_cat(|cfg| cfg.birthday = if cfg.birthday.is_some() { None } else { Some((1, 1)) });
            kitty_changed();
        }
        Hit::BdayDay(d) => {
            crate::app::change_cat(|cfg| {
                if let Some((day, m)) = cfg.birthday {
                    let max = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m as usize - 1];
                    cfg.birthday = Some(((day as i32 - 1 + d as i32).rem_euclid(max) as u8 + 1, m));
                }
            });
            kitty_changed();
        }
        Hit::BdayMonth(d) => {
            crate::app::change_cat(|cfg| {
                if let Some((day, m)) = cfg.birthday {
                    let m = ((m as i32 - 1 + d as i32).rem_euclid(12) + 1) as u8;
                    let max = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m as usize - 1];
                    cfg.birthday = Some((day.min(max), m));
                }
            });
            kitty_changed();
        }
        Hit::Inspect(i) => {
            with_home(|h| h.inspect(i as usize));
        }
        Hit::CheckClose => {
            with_home(|h| {
                h.check = None;
                h.invalidate();
            });
        }
        Hit::Reveal => {
            if let Some(path) = with_home(|h| h.check.as_ref().map(|c| c.path.clone())).flatten() {
                fleas::reveal(&path);
            }
        }
        Hit::VtOpen => {
            if let Some(sha) = with_home(|h| h.check.as_ref().and_then(|c| c.sha.clone())).flatten() {
                crate::win::open_uri(&format!("https://www.virustotal.com/gui/file/{sha}"));
            }
        }
        Hit::VtUpload => {
            if let Some(path) = with_home(|h| h.check.as_ref().map(|c| c.path.clone())).flatten() {
                crate::win::open_uri("https://www.virustotal.com/gui/home/upload");
                fleas::reveal(&path);
            }
        }
        Hit::Kill => {
            with_home(|h| {
                if let Some(c) = h.check.as_mut() {
                    if c.killed.is_some() {
                        return;
                    }
                    // первый клик — «Точно?», второй в течение 5 секунд — закрыть
                    if c.kill_confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
                        c.killed = Some(fleas::kill(&c.pids));
                        crate::mood::note(&format!("закрыл по кнопке: {} ({} проц.)", c.path, c.killed.unwrap_or(0)));
                    } else {
                        c.kill_confirm = Some(Instant::now());
                    }
                }
                h.invalidate();
            });
        }
        Hit::Clean => {
            litter::clean_now();
            with_home(|h| {
                h.litter_busy = true;
                h.invalidate();
            });
        }
        Hit::LitterMore => {
            with_home(|h| {
                h.litter_more = !h.litter_more;
                h.invalidate();
            });
        }
        Hit::ShopTag(t) => {
            with_home(|h| {
                h.shop_tag = t;
                h.invalidate();
            });
        }
        Hit::LitterEvery(d) => {
            crate::app::litter_every(d);
            with_home(|h| h.invalidate());
        }
        Hit::LitterPref(i) => {
            let now = crate::app::litter_sched().map(|s| if i == 0 { s.1 } else { s.2 }).unwrap_or(false);
            crate::app::litter_pref(i, !now);
            with_home(|h| h.invalidate());
        }
        Hit::EmptyBin => {
            with_home(|h| {
                if h.litter_busy {
                    return;
                }
                // первый клик — «Точно?», второй в течение 5 секунд — очистить
                if h.bin_confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
                    h.bin_confirm = None;
                    h.litter_busy = true;
                    litter::empty_bin_now();
                } else {
                    h.bin_confirm = Some(Instant::now());
                }
                h.invalidate();
            });
        }
        Hit::OldFile(i) => {
            if let Some(path) = with_home(|h| h.litter.as_ref().and_then(|r| r.downloads.get(i as usize)).map(|o| o.path.clone())).flatten() {
                fleas::reveal(&path);
            }
        }
        Hit::OpenDownloads => {
            if let Some(dir) = with_home(|h| h.litter.as_ref().map(|r| r.downloads_dir.clone())).flatten().filter(|d| !d.is_empty()) {
                crate::win::open_uri(&dir);
            }
        }
        Hit::AlarmAdd => {
            with_home(|h| h.add_alarm());
        }
        Hit::AlarmDel(id) => {
            crate::app::remove_alarm(id as u64);
            alarms_changed();
        }
        Hit::AlarmPlus(id) => {
            crate::app::postpone_alarm(id as u64, 300);
            alarms_changed();
        }
        Hit::AlarmEx(i) => {
            with_home(|h| {
                if let Some(ex) = pages::ALARM_EXAMPLES.get(i as usize) {
                    if !h.edit.is_null() {
                        unsafe {
                            SetWindowTextW(h.edit, wide(ex).as_ptr());
                            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(h.edit);
                        }
                    }
                }
            });
        }
        Hit::AlarmSound => {
            let on = with_home(|h| !h.alarm_sound).unwrap_or(true);
            crate::app::set_alarm_sound(on);
            alarms_changed();
        }
        Hit::AlarmTry(k) => {
            let kind = [alarm::Kind::Timer, alarm::Kind::Alarm, alarm::Kind::Remind][k as usize % 3];
            crate::app::test_ring(kind);
        }
        Hit::StartToggle(i) => {
            with_home(|h| {
                let Some(s) = h.start_rows.get(i as usize).cloned() else { return };
                match crate::autorun::set_enabled(&s.loc, !s.on) {
                    Ok(()) => {
                        h.start_note.clear();
                        // сразу видно, не дожидаясь следующего осмотра
                        if let Some(r) = h.fleas.as_mut() {
                            for x in r.startup.iter_mut().filter(|x| x.loc == s.loc) {
                                x.on = !s.on;
                            }
                        }
                        crate::mood::note(&format!("автозагрузка: «{}» {}", s.name, if s.on { "выключил" } else { "включил" }));
                    }
                    Err(e) => h.start_note = e,
                }
                h.invalidate();
            });
        }
        Hit::StartDel(i) => {
            with_home(|h| {
                let Some(s) = h.start_rows.get(i as usize).cloned() else { return };
                let key = format!("{}|{}", s.source, s.name);
                let sure = h.start_confirm.as_ref().is_some_and(|(k, t)| *k == key && t.elapsed() < Duration::from_secs(5));
                if !sure {
                    h.start_confirm = Some((key, Instant::now()));
                } else {
                    h.start_confirm = None;
                    match crate::autorun::remove(&s.name, s.source, &s.loc, &s.command) {
                        Ok(()) => {
                            h.start_note.clear();
                            if let Some(r) = h.fleas.as_mut() {
                                r.startup.retain(|x| x.loc != s.loc);
                            }
                            h.removed = crate::autorun::removed();
                        }
                        Err(e) => h.start_note = e,
                    }
                }
                h.invalidate();
            });
        }
        Hit::FleaTab(t) => {
            with_home(|h| {
                h.flea_tab = t;
                h.invalidate();
            });
        }
        Hit::TaskToggle(i) => {
            with_home(|h| {
                let Some(t) = h.auto_rows.get(i as usize).cloned() else { return };
                match crate::sched::set_enabled(&t.id, !t.on) {
                    Ok(()) => {
                        h.auto_note.clear();
                        if let Some(r) = h.fleas.as_mut() {
                            for x in r.autos.iter_mut().filter(|x| x.task && x.id == t.id) {
                                x.on = !t.on;
                            }
                        }
                        fleas::startup_changed();
                        crate::mood::note(&format!("задание: «{}» {}", t.name, if t.on { "выключил" } else { "включил" }));
                    }
                    Err(e) => h.auto_note = e,
                }
                h.invalidate();
            });
        }
        Hit::AutosAll => {
            with_home(|h| {
                h.autos_all = !h.autos_all;
                h.invalidate();
            });
        }
        Hit::MeterPick(_) | Hit::MeterSeg(_) | Hit::MeterPeak => {
            with_home(|h| {
                match hit {
                    Hit::MeterPick(k) => h.meter_k = k,
                    Hit::MeterSeg(i) => h.meter_seg = i,
                    _ => {}
                }
                h.meter_peak = hit == Hit::MeterPeak && !h.meter_peak;
                h.invalidate();
            });
        }
        Hit::FleaAll => {
            with_home(|h| {
                h.flea_all = !h.flea_all;
                h.sync_edit();
                h.invalidate();
            });
        }
        Hit::StartBack(i) => {
            with_home(|h| {
                match crate::autorun::restore(i as usize) {
                    Ok(()) => h.start_note.clear(),
                    Err(e) => h.start_note = e,
                }
                h.removed = crate::autorun::removed();
                h.invalidate();
            });
        }
        Hit::VoiceOn => {
            let on = with_home(|h| !h.voice_on).unwrap_or(false);
            crate::app::set_voice(on);
            alarms_changed();
        }
        Hit::VoiceRetry => {
            crate::voice::download();
            alarms_changed();
        }
        Hit::VoiceKey => {
            with_home(|h| {
                let on = !h.key_capture;
                h.capture_keys(on);
            });
        }
        Hit::VoiceDelete => {
            crate::voice::delete_model();
            alarms_changed();
        }
        Hit::SwOn => {
            if let Some(on) = with_home(|h| !h.sw.0) {
                crate::app::sw_set_on(on);
            }
            with_home(|h| {
                h.refresh_switch();
                h.invalidate();
            });
        }
        Hit::SwTypos | Hit::SwAuto | Hit::SwLayoutAuto | Hit::SwAsk | Hit::SwNet => {
            let which = match hit {
                Hit::SwTypos => 0,
                Hit::SwAuto => 1,
                Hit::SwAsk => 3,
                Hit::SwNet => 4,
                _ => 2,
            };
            if let Some(on) = with_home(|h| !h.sw_opts[which as usize]) {
                crate::app::sw_set_opt(which, on);
            }
            with_home(|h| {
                h.refresh_switch();
                h.invalidate();
            });
        }
        Hit::SwKey | Hit::SwFixKey => {
            let what = if matches!(hit, Hit::SwFixKey) { 4 } else { 1 };
            with_home(|h| {
                let on = !(h.key_capture && h.capture_for == what);
                if h.key_capture {
                    h.capture_keys(false);
                }
                if on {
                    h.capture_for = what;
                    h.capture_keys(true);
                }
            });
        }
        Hit::SwSkip(i) => {
            if let Some(exe) = with_home(|h| h.sw_rows.get(i as usize).cloned()).flatten() {
                crate::app::sw_toggle_skip(&exe);
            }
            with_home(|h| {
                h.refresh_switch();
                h.invalidate();
            });
        }
        Hit::SwLang => crate::win::open_uri("ms-settings:regionlanguage"),
        Hit::SwForget => {
            crate::switcher::forget();
            with_home(|h| {
                h.refresh_switch();
                h.invalidate();
            });
        }
        Hit::SwWordAdd => {
            with_home(|h| h.add_word());
        }
        Hit::SwFixKeep(i) => {
            if let Some(f) = with_home(|h| h.sw_fixes.get(i as usize).cloned()).flatten() {
                crate::switcher::keep_add(&f.was);
            }
            with_home(|h| {
                h.refresh_switch();
                h.invalidate();
            });
        }
        Hit::SwWordDel(i) => {
            if let Some((w, _)) = with_home(|h| h.sw_words.get(i as usize).cloned()).flatten() {
                crate::switcher::keep_remove(&w);
            }
            with_home(|h| {
                h.refresh_switch();
                h.invalidate();
            });
        }
        Hit::TgBotFather => crate::win::open_uri("https://t.me/BotFather"),
        Hit::TgNext | Hit::TgBack => {
            with_home(|h| {
                h.tg_step = if matches!(hit, Hit::TgNext) { (h.tg_step + 1).min(2) } else { h.tg_step.saturating_sub(1) };
                h.tg_note = (String::new(), false);
                h.invalidate();
            });
        }
        Hit::TgOpenBot => {
            if let Some(bot) = with_home(|h| h.tg_status.bot.clone()).filter(|b| !b.is_empty()) {
                crate::win::open_uri(&format!("https://t.me/{bot}"));
            }
        }
        Hit::TgPaste => {
            with_home(|h| h.tg_paste());
        }
        Hit::TgPref(i) => {
            if let Some(v) = with_home(|h| !h.tg.3[i as usize]) {
                crate::app::tg_set(i as usize, v);
            }
            alarms_changed();
        }
        Hit::TgTest => {
            crate::app::tg_test();
            with_home(|h| h.tg_note = ("Отправил проверку — посмотри в Telegram и нажми кнопку.".into(), false));
            alarms_changed();
        }
        Hit::TipScan => crate::tips::scan(),
        Hit::TipAll => {
            let (ok, errs) = crate::tips::apply_all();
            if !errs.is_empty() {
                crate::tips::note("", &format!("Сделано {ok}, не вышло {}: {}", errs.len(), errs.join("; ")), false);
            }
        }
        Hit::TipUndoAll => {
            let _ = crate::tips::undo_all();
        }
        Hit::TipDo(i) | Hit::TipUndo(i) | Hit::TipInstall(i) | Hit::TipRemove(i) => {
            let Some(t) = crate::tips::view().tips.get(i as usize).cloned() else { return };
            match hit {
                Hit::TipDo(_) => {
                    if let Err(e) = crate::tips::apply(&t.id) {
                        crate::tips::note(&t.id, &e, false);
                    }
                }
                Hit::TipUndo(_) => match &t.kind {
                    crate::tips::Kind::Replace { alt, .. } => {
                        crate::tips::note(&t.id, &format!("Убираю {alt}…"), true);
                        let id = t.id.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = crate::tips::undo(&id) {
                                crate::tips::note(&id, &e, false);
                            } else {
                                crate::tips::note(&id, "Убрано, как было.", true);
                            }
                        });
                    }
                    _ => {
                        if let Err(e) = crate::tips::undo(&t.id) {
                            crate::tips::note(&t.id, &e, false);
                        }
                    }
                },
                Hit::TipInstall(_) => crate::tips::install(&t.id),
                _ => match &t.kind {
                    crate::tips::Kind::Info { uri: Some(u) } => crate::win::open_uri(u),
                    _ => {
                        let sure = with_home(|h| h.tip_confirm.is_some_and(|(k, at)| k == i && at.elapsed() < Duration::from_secs(5))).unwrap_or(false);
                        if sure {
                            with_home(|h| h.tip_confirm = None);
                            crate::tips::uninstall(&t.id);
                        } else {
                            with_home(|h| h.tip_confirm = Some((i, Instant::now())));
                        }
                    }
                },
            }
            with_home(|h| h.invalidate());
        }
        Hit::UpdCheck => crate::updates::refresh(),
        Hit::UpdStop => {
            crate::updates::stop();
            with_home(|h| h.invalidate());
        }
        Hit::UpdAll => {
            let ids: Vec<String> = crate::updates::view().list.unwrap_or_default().into_iter().map(|p| p.id).collect();
            crate::updates::upgrade(&ids);
        }
        Hit::UpdOne(i) => {
            if let Some(p) = crate::updates::view().list.unwrap_or_default().get(i as usize) {
                crate::updates::upgrade(std::slice::from_ref(&p.id));
            }
        }
        Hit::UpdStore => crate::win::open_uri("ms-windows-store://pdp/?productid=9NBLGGH4NNS1"),
        Hit::HealthScan => crate::health::scan(),
        Hit::SpaceScan => {
            crate::space::scan();
            with_home(|h| h.space_node = 0);
        }
        Hit::SpaceInto(k) => {
            with_home(|h| {
                h.space_node = k as usize;
                h.invalidate();
            });
        }
        Hit::SpaceUp => {
            let up = crate::space::view().report.and_then(|r| with_home(|h| r.nodes.get(h.space_node).and_then(|n| n.parent)).flatten());
            with_home(|h| {
                h.space_node = up.unwrap_or(0);
                h.invalidate();
            });
        }
        Hit::SpaceOpen => {
            let path = crate::space::view().report.and_then(|r| with_home(|h| r.nodes.get(h.space_node).map(|n| n.path.clone())).flatten());
            if let Some(p) = path.filter(|p| !p.is_empty()) {
                crate::win::open_uri(&p);
            }
        }
        Hit::SpaceShow(k, a, b) => {
            if let Some((path, _)) = with_home(|h| pages::space_path(h, k, a, b)).flatten() {
                fleas::reveal(&path);
            }
        }
        Hit::SpaceTrash(k, a, b) => {
            let id = (k, a, b);
            let sure = with_home(|h| h.space_confirm.is_some_and(|(x, at)| x == id && at.elapsed() < Duration::from_secs(5))).unwrap_or(false);
            if !sure {
                with_home(|h| {
                    h.space_confirm = Some((id, Instant::now()));
                    h.invalidate();
                });
                return;
            }
            let got = with_home(|h| {
                h.space_confirm = None;
                pages::space_path(h, k, a, b).map(|p| (p, h.hwnd))
            })
            .flatten();
            if let Some(((path, true), hwnd)) = got {
                crate::space::trash(&path, hwnd);
                if k == 2 {
                    litter::recount();
                }
            }
            with_home(|h| h.invalidate());
        }
        Hit::WeekBack(d) => with_home(|h| {
            h.week_back = (h.week_back as i32 + d as i32).clamp(0, 9) as u32;
            h.invalidate();
        })
        .unwrap_or(()),
        Hit::WeekFacts => crate::week::set(|s| s.facts = !s.facts),
        Hit::NewsDay(d) => crate::week::set(|s| s.news_day = (s.news_day as i32 + d as i32).rem_euclid(7) as u8),
        Hit::NewsHour(d) => crate::week::set(|s| s.news_hour = (s.news_hour as i32 + d as i32).rem_euclid(24) as u8),
        Hit::HealthFix(i) => {
            let Some(pr) = crate::health::view().problems.get(i as usize).cloned() else { return };
            match pr.fix {
                crate::health::Fix::None => {}
                crate::health::Fix::DefenderUpdate => crate::health::defender_update(),
                crate::health::Fix::Open { uri, .. } => crate::win::open_uri(&uri),
                crate::health::Fix::Litter => with_home(|h| {
                        h.page = Page::Litter;
                        h.scroll = 0;
                        h.content_h = 0;
                        h.sync_page();
                        h.invalidate();
                    })
                    .unwrap_or(()),
                crate::health::Fix::Fleas => with_home(|h| {
                        h.page = Page::Fleas;
                        h.scroll = 0;
                        h.content_h = 0;
                        h.sync_page();
                        h.invalidate();
                    })
                    .unwrap_or(()),
                crate::health::Fix::Restart => {
                    let sure = with_home(|h| h.tip_confirm.is_some_and(|(k, at)| k == 1000 + i && at.elapsed() < Duration::from_secs(5))).unwrap_or(false);
                    if sure {
                        with_home(|h| h.tip_confirm = None);
                        crate::health::restart();
                    } else {
                        with_home(|h| h.tip_confirm = Some((1000 + i, Instant::now())));
                    }
                }
            }
            with_home(|h| h.invalidate());
        }
        Hit::TgOff => {
            let sure = with_home(|h| {
                if h.tg_confirm.is_some() {
                    h.tg_confirm = None;
                    true
                } else {
                    h.tg_confirm = Some(Instant::now());
                    false
                }
            })
            .unwrap_or(false);
            if sure {
                crate::app::tg_connect("");
                with_home(|h| h.tg_note = ("Telegram отключён. Бота можно удалить в @BotFather (/deletebot).".into(), false));
            }
            alarms_changed();
        }
        Hit::Chatty(n) => {
            crate::app::change_cat(|cfg| cfg.chatty = n);
            kitty_changed();
        }
        Hit::DblTerm(on) => {
            crate::app::set_dbl_term(on);
            with_home(|h| h.invalidate());
        }
    }
}

// ---------------------------------------------------------------- предпросмотр

/// Рисует страницу без окна — для `examples/preview` и проверки глазами.
#[allow(clippy::too_many_arguments)]
pub fn render_page(
    page: Page,
    snap: &Snapshot,
    hist: &History,
    eye: &EyeCfg,
    ears: &audio::View,
    kitty: &CatState,
    fleas: Option<&fleas::Report>,
    litter: Option<&litter::Report>,
    light: bool,
    dpi: u32,
) -> Canvas {
    let mut h = Home {
        hwnd: null_mut(),
        dpi,
        page,
        light,
        pal: palette(light, false, page),
        fonts: Fonts::new(dpi),
        cat: None,
        icons: icons(px(22, dpi)),
        icon: null_mut(),
        snap: snap.clone(),
        hist: hist.clone(),
        ready: true,
        eye: eye.clone(),
        pl: Default::default(),
        hotkey_ok: true,
        hits: Vec::new(),
        hover: None,
        tracking: false,
        scroll: 0,
        side_scroll: 0,
        content_h: 0,
        ears: None,
        ev: ears.clone(),
        ear_tick: 0,
        ear_sig: Vec::new(),
        tracks: Vec::new(),
        drag: None,
        kitty: Some(kitty.clone()),
        edit: null_mut(),
        edit_want: (0, 0, 0, 0),
        edit_at: (0, 0, 0, 0),
        edit2: null_mut(),
        edit2_want: (0, 0, 0, 0),
        edit2_at: (0, 0, 0, 0),
        found: Vec::new(),
        note: String::new(),
        searching: false,
        fleas: fleas.cloned(),
        check: None,
        targets: Vec::new(),
        exe_icons: HashMap::new(),
        litter: litter.cloned(),
        litter_total: 25 << 30,
        litter_busy: false,
        litter_done: None,
        bin_confirm: None, tip_confirm: None, week_back: 0, space_node: 0, space_confirm: None,
        litter_seen: false,
        litter_more: false,
        shop_tag: 0,
        alarms: demo_alarms(),
        alarm_sound: true,
        alarm_note: ("Готово: таймер «Чай» — через 20 мин · в 14:20".into(), true),
        edit_page: None,
        start_rows: Vec::new(),
        start_confirm: None,
        start_note: String::new(),
        removed: Vec::new(),
        meter_k: 0,
        meter_seg: 0,
        // снимок с открытым списком «кто грузил»
        meter_peak: std::env::var_os("CLAUDECAT_PREVIEW_PEAK").is_some(),
        flea_tab: 0,
        flea_all: false,
        auto_rows: Vec::new(),
        auto_note: String::new(),
        autos_all: false,
        voice_on: true,
        voice_key: Some(true),
        voice_model: crate::voice::Model::Downloading { done: 61 << 20, total: 147 << 20 },
        voice_combo: crate::keys::Combo { mods: 3, vk: 0x20 },
        key_capture: false,
        voice_note: ("Готово, но: Ctrl+C — это «копировать» почти во всех программах".into(), true),
        tg: (true, 1, "Аня".into(), [true, true, true, true, true, false, true, true, true, true, true, true]),
        tg_wx: (8 * 60, true),
        tg_status: crate::telegram::Status { bot: "my_cat_bot".into(), ..Default::default() },
        tg_note: (String::new(), false),
        tg_step: 0,
        tip: None,
        look: Default::default(),
        tour: None,
        marks: Vec::new(),
        tg_confirm: None,
        sw: (true, Vec::new(), crate::keys::Combo::parse(crate::config::DEFAULT_SWITCH_KEY).expect("сочетание")),
            sw_opts: [true, false, false, true, true],
        sw_fixes: {
            use crate::switcher::{Fixed, How};
            [("етеб", "тебе", How::Net), ("вопрсо", "вопрос", How::Typo), ("ghbdtn rfr ltkf", "привет как дела", How::Layout), ("молко", "молоко", How::You), ("Приве т", "Привет", How::Typo), ("здравству", "здравствуй", How::Net), ("преподователь", "преподаватель", How::Typo)]
                .map(|(a, b, how)| Fixed { was: a.into(), now: b.into(), how })
                .to_vec()
        },
        sw_seen: vec![("telegram.exe".into(), 3), ("chrome.exe".into(), 1)],
        sw_note: (String::new(), false),
        sw_rows: Vec::new(),
        sw_words: [("ютуб", true), ("мурчалка", true), ("github", true), ("приве т", false), ("гошан", false), ("котэ", false)].map(|(w, m)| (w.to_string(), m)).to_vec(),
        capture_for: 0,
        tool_note: (String::new(), false),
        ai_note: Vec::new(),
        ext_guide: None,
        cat_blink: None,
        anim: Anim::default(),
    };
    // предпросмотр подсказки у булавки: CLAUDECAT_PREVIEW_PIN=1
    if std::env::var_os("CLAUDECAT_PREVIEW_PIN").is_some() {
        if let Some(pin) = crate::pins::for_page(page) {
            let i = crate::pins::ALL.iter().position(|q| q.code == pin.code).unwrap_or(0);
            h.hover = Some(Hit::Pin(i as u8));
        }
    }
    // предпросмотр мастера Telegram: CLAUDECAT_PREVIEW_TG=1..4
    if let Some(n) = std::env::var("CLAUDECAT_PREVIEW_TG").ok().and_then(|v| v.parse::<u8>().ok()) {
        h.tg = (n == 4, 0, String::new(), h.tg.3);
        h.tg_step = n.saturating_sub(1);
        if n < 4 {
            h.tg_status.bot.clear();
        }
    }
    // предпросмотр шагов установки расширения: CLAUDECAT_PREVIEW_EXT=edge|firefox|chrome
    if let Some(b) = std::env::var("CLAUDECAT_PREVIEW_EXT").ok().as_deref().and_then(crate::browser::Browser::from_code) {
        let g = crate::browser::guide(b, false);
        h.ext_guide = Some((b, g.steps, g.copied));
    }
    let sprites = Sprites::new(px(58, dpi), px(30, dpi));
    h.cat = sprites.frame("idle", 0).map(clone_img);
    // ширина окна для снимка: CLAUDECAT_PREVIEW_W=1280
    let ww = std::env::var("CLAUDECAT_PREVIEW_W").ok().and_then(|v| v.parse().ok()).unwrap_or(W);
    let (w, hh) = (px(ww, dpi), px(H, dpi));
    // первый проход меряет высоту содержимого, второй рисует во всю высоту
    let mut c = Canvas::new(w, hh, h.pal.bg);
    let bottom = match page {
        Page::Meter => h.meter(&mut c),
        Page::Eye => h.eye_page(&mut c),
        Page::Ears => h.ears_page(&mut c),
        Page::Cat => h.cat_page(&mut c),
        Page::Fleas => h.flea_page(&mut c),
        Page::Litter => h.litter_page(&mut c),
        Page::Alarm => h.alarm_page(&mut c),
        Page::Tg => h.tg_page(&mut c),
        Page::Switch => h.switch_page(&mut c),
        Page::Tips => h.tips_page(&mut c),
        Page::Updates => h.updates_page(&mut c),
        Page::Shop => h.shop_page(&mut c),
        Page::Ai => h.ai_page(&mut c),
        Page::Health => h.health_page(&mut c),
        Page::Week => h.week_page(&mut c),
        Page::Prefs => h.prefs_page(&mut c),
        Page::Tools => h.tools_page(&mut c),
        Page::Player => h.player_page(&mut c),
    };
    let full = (bottom + px(28, dpi)).max(hh);
    let mut c = Canvas::new(w, full, h.pal.bg);
    h.hits.clear();
    match page {
        Page::Meter => h.meter(&mut c),
        Page::Eye => h.eye_page(&mut c),
        Page::Ears => h.ears_page(&mut c),
        Page::Cat => h.cat_page(&mut c),
        Page::Fleas => h.flea_page(&mut c),
        Page::Litter => h.litter_page(&mut c),
        Page::Alarm => h.alarm_page(&mut c),
        Page::Tg => h.tg_page(&mut c),
        Page::Switch => h.switch_page(&mut c),
        Page::Tips => h.tips_page(&mut c),
        Page::Updates => h.updates_page(&mut c),
        Page::Shop => h.shop_page(&mut c),
        Page::Ai => h.ai_page(&mut c),
        Page::Health => h.health_page(&mut c),
        Page::Week => h.week_page(&mut c),
        Page::Prefs => h.prefs_page(&mut c),
        Page::Tools => h.tools_page(&mut c),
        Page::Player => h.player_page(&mut c),
    };
    h.draw_tip(&mut c);
    h.sidebar(&mut c, full);
    // предпросмотр подсказки «?»: CLAUDECAT_PREVIEW_TOUR=номер шага
    if let Some(n) = std::env::var("CLAUDECAT_PREVIEW_TOUR").ok().and_then(|v| v.parse::<usize>().ok()) {
        h.tour = Some(n.saturating_sub(1));
        h.draw_tour(&mut c);
    }
    c
}
