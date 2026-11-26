//! «Кошкин дом» — окно котика: Мурометр (состояние компьютера), Котоглаз
//! (настройки плашки поверх окон) и Уши (звук). Остальные разделы — в следующих версиях.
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

const CLASS: &str = "ClaudeCatHome";
/// Размер окна (логические пиксели) и ширина боковой панели.
const W: i32 = 920;
const H: i32 = 650;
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
    Modes,
}

/// Разделы боковой панели. Без страницы — «скоро».
const SECTIONS: &[(Option<Page>, &str, &str)] = &[
    (Some(Page::Meter), "Мурометр", "meter"),
    (Some(Page::Eye), "Котоглаз", "eye"),
    (Some(Page::Fleas), "Блохи", "flea"),
    (Some(Page::Litter), "Лоток", "litter"),
    (Some(Page::Ears), "Уши", "ears"),
    (Some(Page::Alarm), "Будильник", "alarm"),
    (Some(Page::Tg), "Telegram", "tg"),
    (Some(Page::Switch), "Мяу-свитчер", "keys"),
    (Some(Page::Modes), "Режимы", "modes"),
    (Some(Page::Cat), "Котик", "paw"),
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Nav(Page),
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
    Inspect(u16),
    CheckClose,
    Reveal,
    VtOpen,
    VtUpload,
    Kill,
    Clean,
    EmptyBin,
    OldFile(u16),
    OpenDownloads,
    AlarmAdd,
    AlarmDel(u32),
    AlarmSound,
    AlarmTry(u8),
    StartToggle(u16),
    StartDel(u16),
    StartBack(u16),
    VoiceOn,
    VoiceRetry,
    VoiceDelete,
    VoiceKey,
    TgBotFather,
    TgPaste,
    TgOpenBot,
    TgPref(u8),
    SwOn,
    SwKey,
    SwSkip(u16),
    SwLang,
    ModeRun(u8),
    ModeEdit(u8),
    ModeDone,
    ModeDel,
    ModeNew,
    ModeAddRun,
    ModeBrowse,
    ModeAddClose,
    ModeRunDel(u16),
    ModeCloseDel(u16),
    ModeDev(bool),
    TgTest,
    TgOff,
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
    screen: u32,
}

fn palette(light: bool) -> Pal {
    if light {
        Pal {
            bg: 0xFFFFF6EC,
            side: 0xFFFBEADB,
            card: 0xFFFFFFFF,
            border: 0xFFF0D9C4,
            text: 0xFF2E1C12,
            sub: 0xFF7D6252,
            accent: 0xFFE07434,
            accent_soft: 0x2EE07434,
            on_accent: 0xFFFFFFFF,
            track: 0xFFF5E6D8,
            hover: 0x14000000,
            warn: 0xFFC98A0E,
            bad: 0xFFD2483A,
            screen: 0xFF3A4654,
        }
    } else {
        Pal {
            bg: 0xFF2A2220,
            side: 0xFF231C1A,
            card: 0xFF372E2A,
            border: 0xFF4D4039,
            text: 0xFFFAF1EA,
            sub: 0xFFC9B6A8,
            accent: 0xFFEE8C52,
            accent_soft: 0x3AEE8C52,
            on_accent: 0xFF2A1A12,
            track: 0xFF4A3D37,
            hover: 0x1EFFFFFF,
            warn: 0xFFF0C04A,
            bad: 0xFFF07A6A,
            screen: 0xFF1C2630,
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
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for f in [self.icon, self.title, self.head, self.body, self.bold, self.small, self.big, self.mid] {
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

/// Значок «Режимы»: четыре цветные плитки.
fn modes_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let (t, g) = (px(9, dpi), px(2, dpi));
    let cols = [0xFFF0_8A4B, 0xFF5B_8DEF, 0xFF4C_B782, 0xFFE5_5A7B];
    for (i, col) in cols.into_iter().enumerate() {
        let (dx, dy) = ((i % 2) as i32, (i / 2) as i32);
        c.round_rect(cx - t - g / 2 + dx * (t + g), cy - t - g / 2 + dy * (t + g), t, t, px(3, dpi) as f32, col);
    }
}

/// «1 раз», «2 раза», «5 раз».
fn plural<'a>(n: u64, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    match (n % 10, n % 100) {
        (1, x) if x != 11 => one,
        (2..=4, x) if !(12..=14).contains(&x) => few,
        _ => many,
    }
}

fn card(c: &mut Canvas, pal: &Pal, x: i32, y: i32, w: i32, h: i32, dpi: u32) {
    let r = px(12, dpi) as f32;
    c.round_rect(x, y, w, h, r, pal.border);
    c.round_rect(x + 1, y + 1, w - 2, h - 2, r - 1.0, pal.card);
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
    hotkey_ok: bool,
    hits: Vec<(i32, i32, i32, i32, Hit)>,
    hover: Option<Hit>,
    tracking: bool,
    scroll: i32,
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
    /// Страницу только что открыли — пересчитать мусор.
    litter_seen: bool,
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
    tg: (bool, i64, String, [bool; 6]),
    tg_status: crate::telegram::Status,
    tg_note: (String, bool),
    tg_confirm: Option<Instant>,
    /// Мяу-свитчер: (включён, исключения, сочетание), где была лапка, что сказать про сочетание,
    /// какие программы в списке (для кнопок), ждём ли сочетание для него (а не для голоса).
    sw: (bool, Vec<String>, crate::keys::Combo),
    sw_seen: Vec<(String, u32)>,
    sw_note: (String, bool),
    sw_rows: Vec<String>,
    capture_sw: bool,
    /// Режимы: список, какой открыт на правку, «Точно?» у «Удалить».
    modes: Vec<crate::modes::Mode>,
    mode_edit: Option<usize>,
    mode_confirm: Option<Instant>,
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
        if h.page == Page::Fleas && !matches!(h.hover, Some(Hit::Inspect(_) | Hit::StartToggle(_) | Hit::StartDel(_) | Hit::StartBack(_))) {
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

/// Настройки Котоглаза поменялись (горячей клавишей или здесь).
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
        self.light = light_apps();
        self.pal = palette(self.light);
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
        let mut c = Canvas::new(w, h, self.pal.bg);
        self.hits.clear();
        self.tracks.clear();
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
            Page::Modes => self.modes_page(&mut c),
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
        self.sidebar(&mut c, h);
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
        let mut ty = p(24);
        if let Some(img) = &self.cat {
            c.image(img, p(18) - img.ox.min(0), p(20));
            ty = p(20) + (img.h - p(40)) / 2;
        }
        let tx = p(18) + self.cat.as_ref().map_or(0, |i| i.w) + p(6);
        let (_, th) = text(c, "Кошкин дом", self.fonts.bold, tx, ty, self.pal.text);
        text(c, "котик следит за ПК", self.fonts.small, tx, ty + th, self.pal.sub);
        let mut y = p(104);
        for &(page, label, icon) in SECTIONS {
            let (x, iw, ih) = (p(12), sw - p(24), p(38));
            match page {
                Some(pg) => {
                    let active = self.page == pg;
                    let hot = self.hit(x, y, iw, ih, Hit::Nav(pg));
                    if active {
                        c.round_rect(x, y, iw, ih, p(10) as f32, self.pal.accent_soft);
                    } else if hot {
                        c.round_rect(x, y, iw, ih, p(10) as f32, self.pal.hover);
                    }
                    match self.icons.get(icon) {
                        Some(img) => c.image(img, x + p(17) - img.w / 2, y + (ih - img.h) / 2),
                        None if icon == "tg" => c.plane((x + p(17)) as f32, (y + ih / 2) as f32, p(22) as f32, 0xFF6EC6F5, 0xFF2F8FD0),
                        None if icon == "modes" => modes_icon(c, x + p(17), y + ih / 2, dpi),
                        None if active => c.paw((x + p(16)) as f32, (y + ih / 2) as f32, p(13) as f32, self.pal.accent),
                        None => {}
                    }
                    let f = if active { self.fonts.bold } else { self.fonts.body };
                    let col = if active { self.pal.accent } else { self.pal.text };
                    let m = mask_of(label, f, 4000);
                    c.mask(&m, x + p(36), y + (ih - m.h) / 2, col);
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
            y += ih + p(2);
        }
    }

    /// Заголовок страницы. Возвращает y, с которого начинается содержимое.
    fn header(&self, c: &mut Canvas, x: i32, title: &str, sub: &str) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let y = p(22) - self.scroll;
        let (_, th) = text(c, title, self.fonts.title, x, y, self.pal.text);
        let (_, sh) = text(c, sub, self.fonts.body, x, y + th, self.pal.sub);
        y + th + sh + p(18)
    }

    fn area(&self, cw: i32) -> (i32, i32) {
        let x0 = self.p(SIDE) + self.p(28);
        (x0, cw - x0 - self.p(28))
    }

    // ------------------------------------------------------------ Мурометр

    fn meter(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Мурометр", "Что происходит с компьютером. Цифры обновляются каждую секунду.");
        if !self.ready {
            text(c, "Котик меряет…", self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        }
        let (pal, f) = (&self.pal, &self.fonts);
        let s = &self.snap;
        let gap = p(14);
        let w2 = (cw - gap) / 2;
        let pad = p(16);

        // процессор
        let hc = p(160);
        card(c, pal, x0, y, w2, hc, self.dpi);
        text(c, "Процессор", f.head, x0 + pad, y + pad, pal.sub);
        if let Some(m) = s.cpu_mhz {
            text_r(c, &fmt_mhz(m), f.small, x0 + w2 - pad, y + pad, pal.sub);
        }
        let col = level_color(pal, s.cpu, 70.0, 90.0, pal.text);
        let (bw, _) = text(c, &format!("{:.0}%", s.cpu), f.big, x0 + pad, y + p(36), col);
        let sx = x0 + pad + bw.max(p(70)) + p(14);
        spark(c, sx, y + p(42), x0 + w2 - pad - sx, p(36), &self.hist.cpu, 100.0, pal.accent, true);
        let n = s.cores.len() as i32;
        if n > 0 {
            let (ax, aw, ay, ah) = (x0 + pad, w2 - 2 * pad, y + p(94), p(30));
            let g = p(3);
            let cwid = ((aw - g * (n - 1)) / n).max(1);
            for (i, v) in s.cores.iter().enumerate() {
                let cx = ax + i as i32 * (cwid + g);
                c.round_rect(cx, ay, cwid, ah, p(2) as f32, pal.track);
                let fh = (ah as f32 * v / 100.0).round() as i32;
                if fh > 0 {
                    c.round_rect(cx, ay + ah - fh, cwid, fh, p(2) as f32, level_color(pal, *v, 85.0, 97.0, pal.accent));
                }
            }
            text(c, &format!("{} потоков", n), f.small, ax, ay + ah + p(6), pal.sub);
        }

        // память
        let x1 = x0 + w2 + gap;
        card(c, pal, x1, y, w2, hc, self.dpi);
        text(c, "Память", f.head, x1 + pad, y + pad, pal.sub);
        text_r(c, &format!("всего {}", fmt_bytes(s.ram_total)), f.small, x1 + w2 - pad, y + pad, pal.sub);
        let pct = s.ram_pct();
        let col = level_color(pal, pct, 80.0, 92.0, pal.text);
        let (bw, _) = text(c, &format!("{:.0}%", pct), f.big, x1 + pad, y + p(36), col);
        let sx = x1 + pad + bw.max(p(70)) + p(14);
        spark(c, sx, y + p(42), x1 + w2 - pad - sx, p(36), &self.hist.ram, 100.0, pal.accent, true);
        bar(c, x1 + pad, y + p(100), w2 - 2 * pad, p(8), pct / 100.0, level_color(pal, pct, 80.0, 92.0, pal.accent), pal.track);
        let free = s.ram_total.saturating_sub(s.ram_used);
        text(
            c,
            &format!("занято {} · свободно {}", fmt_bytes(s.ram_used), fmt_bytes(free)),
            f.small,
            x1 + pad,
            y + p(118),
            pal.sub,
        );
        y += hc + gap;

        // видеокарты
        let rows = s.gpus.len().max(1) as i32;
        let hg = p(48) + rows * p(52);
        card(c, pal, x0, y, cw, hg, self.dpi);
        text(c, "Видеокарты", f.head, x0 + pad, y + pad, pal.sub);
        if s.gpus.is_empty() {
            text(c, "Windows не рассказала о видеокартах", f.body, x0 + pad, y + p(48), pal.sub);
        }
        for (i, g) in s.gpus.iter().enumerate() {
            let ry = y + p(46) + i as i32 * p(52);
            if i > 0 {
                c.fill_rect(x0 + pad, ry - p(6), cw - 2 * pad, 1, pal.border);
            }
            text(c, &short_gpu_name(&g.name), f.bold, x0 + pad, ry + p(2), pal.text);
            let kind = if g.nvidia || g.vram_total >= 1 << 30 { "дискретная" } else { "встроенная" };
            text(c, kind, f.small, x0 + pad, ry + p(22), pal.sub);
            let sx = x0 + pad + p(170);
            if let Some(hh) = self.hist.gpu.get(&g.luid) {
                spark(c, sx, ry + p(4), p(140), p(34), hh, 100.0, pal.accent, true);
            }
            let col = level_color(pal, g.load, 80.0, 95.0, pal.text);
            text(c, &format!("{:.0}%", g.load), f.mid, sx + p(156), ry + p(6), col);
            let vx = sx + p(230);
            text(c, "видеопамять", f.small, vx, ry + p(2), pal.sub);
            let vram = if g.vram_total > 0 {
                format!("{} из {}", fmt_bytes(g.vram_used), fmt_bytes(g.vram_total))
            } else {
                fmt_bytes(g.vram_used)
            };
            text(c, &vram, f.body, vx, ry + p(20), pal.text);
            let right = x0 + cw - pad;
            if g.nvidia {
                match g.temp {
                    Some(t) => {
                        text_r(c, &format!("{:.0} °C", t), f.mid, right, ry + p(2), level_color(pal, t, 80.0, 87.0, pal.text));
                        if let Some(pw) = g.power {
                            text_r(c, &format!("{:.0} Вт", pw), f.small, right, ry + p(30), pal.sub);
                        }
                    }
                    None => {
                        text_r(c, "спит", f.bold, right, ry + p(2), pal.sub);
                        text_r(c, "бережём батарею", f.small, right, ry + p(22), pal.sub);
                    }
                }
            }
        }
        y += hg + gap;

        // диски и сеть
        let nd = s.disks.len().max(1) as i32;
        let hd = (p(48) + nd * p(48) + p(26)).max(p(168));
        card(c, pal, x0, y, w2, hd, self.dpi);
        text(c, "Диски", f.head, x0 + pad, y + pad, pal.sub);
        for (i, d) in s.disks.iter().enumerate() {
            let ry = y + p(44) + i as i32 * p(48);
            let name = if !d.label.is_empty() {
                d.label.clone()
            } else if d.removable {
                "флешка".into()
            } else {
                String::new()
            };
            let (rw, _) = text(c, &d.root, f.bold, x0 + pad, ry, pal.text);
            if !name.is_empty() {
                text(c, &name, f.small, x0 + pad + rw + p(8), ry + p(2), pal.sub);
            }
            text_r(c, &format!("свободно {} из {}", fmt_bytes(d.free), fmt_bytes(d.total)), f.small, x0 + w2 - pad, ry + p(2), pal.sub);
            let used = 100.0 - d.free as f32 * 100.0 / d.total as f32;
            bar(c, x0 + pad, ry + p(24), w2 - 2 * pad, p(8), used / 100.0, level_color(pal, used, 85.0, 95.0, pal.accent), pal.track);
        }
        text(
            c,
            &format!("чтение {} · запись {} · занят {:.0}%", fmt_rate(s.disk_read), fmt_rate(s.disk_write), s.disk_active),
            f.small,
            x0 + pad,
            y + hd - pad - p(14),
            pal.sub,
        );
        card(c, pal, x1, y, w2, hd, self.dpi);
        text(c, "Сеть", f.head, x1 + pad, y + pad, pal.sub);
        let (dw, dh) = text(c, &format!("↓ {}", fmt_rate(s.net_down)), f.mid, x1 + pad, y + p(38), pal.text);
        text(c, "загрузка", f.small, x1 + pad + dw + p(8), y + p(38) + dh - p(20), pal.sub);
        let (uw, uh) = text(c, &format!("↑ {}", fmt_rate(s.net_up)), f.bold, x1 + pad, y + p(72), pal.sub);
        text(c, "отдача", f.small, x1 + pad + uw + p(8), y + p(72) + uh - p(17), pal.sub);
        let max = self.hist.down.iter().chain(self.hist.up.iter()).fold(64.0 * 1024.0, |m: f32, v| m.max(*v));
        let (gy, gh) = (y + p(100), hd - p(100) - pad);
        spark(c, x1 + pad, gy, w2 - 2 * pad, gh, &self.hist.up, max, pal.sub, false);
        spark(c, x1 + pad, gy, w2 - 2 * pad, gh, &self.hist.down, max, pal.accent, true);
        y += hd + gap;

        // батарея и компьютер
        let hb = p(150);
        card(c, pal, x0, y, w2, hb, self.dpi);
        text(c, "Батарея", f.head, x0 + pad, y + pad, pal.sub);
        match &s.battery {
            None => {
                text(c, "Батареи нет, компьютер работает от сети", f.body, x0 + pad, y + p(44), pal.sub);
            }
            Some(b) => {
                let low = if b.on_ac { 0.0 } else { 100.0 - b.percent as f32 };
                let col = level_color(pal, low, 70.0, 85.0, pal.text);
                let (bw, _) = text(c, &format!("{}%", b.percent), f.big, x0 + pad, y + p(36), col);
                let tx = x0 + pad + bw + p(16);
                let state = if b.charging {
                    "Заряжается"
                } else if b.on_ac {
                    "От сети"
                } else {
                    "От батареи"
                };
                text(c, state, f.bold, tx, y + p(42), pal.text);
                let mut detail = Vec::new();
                if let Some(r) = b.rate_w.filter(|r| r.abs() >= 0.1) {
                    detail.push(format!("{}{:.1} Вт", if r > 0.0 { "+" } else { "−" }, r.abs()).replace('.', ","));
                }
                if let Some(sl) = b.secs_left {
                    detail.push(format!("осталось {}", fmt_uptime(sl)));
                }
                if detail.is_empty() && b.on_ac && !b.charging {
                    detail.push("заряжена".into());
                }
                text(c, &detail.join(" · "), f.small, tx, y + p(62), pal.sub);
                let bc = if col == pal.text { pal.accent } else { col };
                bar(c, x0 + pad, y + p(96), w2 - 2 * pad, p(8), b.percent as f32 / 100.0, bc, pal.track);
                if let Some(hl) = b.health {
                    let note = format!("износ: держит {:.0}% от новой ёмкости", hl);
                    text(c, &note, f.small, x0 + pad, y + p(116), if hl < 75.0 { pal.warn } else { pal.sub });
                }
            }
        }
        card(c, pal, x1, y, w2, hb, self.dpi);
        text(c, "Компьютер", f.head, x1 + pad, y + pad, pal.sub);
        text(c, "температура ноутбука", f.small, x1 + pad, y + p(42), pal.sub);
        match s.temp {
            Some(t) => {
                text(c, &format!("{:.0} °C", t), f.mid, x1 + pad, y + p(58), level_color(pal, t, 80.0, 90.0, pal.text));
            }
            None => {
                text(c, "Windows не сообщает", f.body, x1 + pad, y + p(62), pal.sub);
            }
        }
        text(c, "без перезагрузки", f.small, x1 + pad, y + p(96), pal.sub);
        let up_col = level_color(pal, s.uptime as f32, 7.0 * 86400.0, 14.0 * 86400.0, pal.text);
        text(c, &fmt_uptime(s.uptime), f.mid, x1 + pad, y + p(112), up_col);
        y + hb
    }

    // ------------------------------------------------------------ Уши

    /// Микрофоны открыты и индикаторы живут, только пока страница «Уши» на экране.
    fn sync_ears(&mut self) {
        let want = self.page == Page::Ears && !self.hwnd.is_null() && unsafe { IsIconic(self.hwnd) } == 0;
        if want && self.ears.is_none() {
            self.ears = Ears::new(self.p(24));
            self.ev = self.ears.as_ref().map(|e| e.view.clone()).unwrap_or_default();
            self.ear_tick = 0;
            unsafe { SetTimer(self.hwnd, T_EARS, EARS_MS, None) };
        } else if !want && self.ears.is_some() {
            self.ears = None;
            self.drag = None;
            unsafe { KillTimer(self.hwnd, T_EARS) };
        }
    }

    fn ears_tick(&mut self) {
        let Some(e) = &mut self.ears else { return };
        self.ear_tick = self.ear_tick.wrapping_add(1);
        // раз в секунду — новые устройства и программы (пока тащишь ползунок, строки не двигаем)
        let full = self.ear_tick.is_multiple_of(1000 / EARS_MS) && self.drag.is_none();
        if full {
            e.refresh();
        }
        e.poll();
        // перерисовка, только если полоски сдвинулись хотя бы на процент: в тишине окно не трудится
        let v = &e.view;
        let sig: Vec<u8> = v
            .outs
            .iter()
            .chain(v.ins.iter())
            .map(|d| d.level)
            .chain(v.apps.iter().map(|a| a.level))
            .map(|l| (loud(l) * 100.0) as u8)
            .collect();
        if full || sig != self.ear_sig {
            self.ear_sig = sig;
            self.ev = e.view.clone();
            self.invalidate();
        }
    }

    /// Тащат ползунок: громкость по положению мыши.
    fn slide(&mut self, x: i32) {
        let Some(v) = self.drag else { return };
        let Some(&(_, tx, tw)) = self.tracks.iter().find(|t| t.0 == v) else { return };
        let val = ((x - tx) as f32 / tw.max(1) as f32).clamp(0.0, 1.0);
        if let Some(e) = &mut self.ears {
            e.set_volume(v, (val * 100.0).round() / 100.0);
            self.ev = e.view.clone();
        }
        self.invalidate();
    }

    /// Ползунок громкости; `cy` — середина дорожки.
    #[allow(clippy::too_many_arguments)]
    fn slider(&mut self, c: &mut Canvas, x: i32, cy: i32, w: i32, v: Vol, value: f32, muted: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let k = p(9);
        let hot = self.hit(x - k, cy - p(14), w + 2 * k, p(28), Hit::Slider(v)) || self.drag == Some(v);
        self.tracks.push((v, x, w));
        let col = if muted { self.pal.sub } else { self.pal.accent };
        bar(c, x, cy - p(3), w, p(6), value, col, self.pal.track);
        let kx = (x + (w as f32 * value.clamp(0.0, 1.0)).round() as i32) as f32;
        let r = if hot { p(9) } else { p(8) } as f32;
        c.ellipse(kx, cy as f32, r, r, col);
        c.ellipse(kx, cy as f32, r - p(3) as f32, r - p(3) as f32, self.pal.card);
    }

    /// Кнопка «без звука»: динамик или микрофон, красная, когда звук выключен.
    #[allow(clippy::too_many_arguments)]
    fn mute_btn(&mut self, c: &mut Canvas, x: i32, y: i32, s: i32, v: Vol, muted: bool, mic: bool) {
        let hot = self.hit(x, y, s, s, Hit::Mute(v));
        let r = self.p(8) as f32;
        if muted {
            c.round_rect(x, y, s, s, r, (self.pal.bad & 0x00FF_FFFF) | 0x2E00_0000);
        } else if hot {
            c.round_rect(x, y, s, s, r, self.pal.hover);
        }
        let glyph = match (mic, muted) {
            (true, _) => "\u{E720}",
            (false, true) => "\u{E74F}",
            (false, false) => "\u{E767}",
        };
        text_c(c, glyph, self.fonts.icon, x + s / 2, y + s / 2, if muted { self.pal.bad } else { self.pal.text });
    }

    /// Строка устройства: кружок «основное», название, живой уровень.
    #[allow(clippy::too_many_arguments)]
    fn dev_row(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, d: &audio::Dev, what: Hit, mic: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let h = p(58);
        let hot = self.hit(x, y, w, h, what);
        let r = p(10) as f32;
        if d.default {
            c.round_rect(x, y, w, h, r, self.pal.accent_soft);
        } else if hot {
            c.round_rect(x, y, w, h, r, self.pal.hover);
        }
        let (cx, cy) = ((x + p(20)) as f32, (y + p(20)) as f32);
        let rr = p(8) as f32;
        if d.default {
            c.ellipse(cx, cy, rr, rr, self.pal.accent);
            c.ellipse(cx, cy, p(3) as f32, p(3) as f32, self.pal.on_accent);
        } else {
            c.ellipse(cx, cy, rr, rr, self.pal.sub);
            c.ellipse(cx, cy, rr - p(2) as f32, rr - p(2) as f32, self.pal.card);
            if hot {
                c.ellipse(cx, cy, rr - p(2) as f32, rr - p(2) as f32, self.pal.hover);
            }
        }
        let tx = x + p(38);
        let tw = w - p(38) - p(12);
        let (_, nh) = text_w(c, &d.name, self.fonts.bold, tx, y + p(10), tw, self.pal.text);
        let mut sub = d.sub.clone();
        if d.calls {
            sub = if sub.is_empty() { "для звонков".into() } else { format!("{sub} · для звонков") };
        }
        if !sub.is_empty() {
            text_w(c, &sub, self.fonts.small, tx, y + p(10) + nh, tw, self.pal.sub);
        }
        let on = d.level > 0.003;
        let col = if on { self.pal.accent } else { self.pal.border };
        let track = if mic { self.pal.track } else { (self.pal.track & 0x00FF_FFFF) | 0x9900_0000 };
        bar(c, tx, y + h - p(11), tw, p(4), loud(d.level), col, track);
    }

    /// Карточка устройств. Возвращает её высоту.
    #[allow(clippy::too_many_arguments)]
    fn dev_card(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, mic: bool, v: &audio::View) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        card(c, &self.pal, x, y, w, h, self.dpi);
        let (title, empty) = if mic {
            ("Тебя слышит", "Микрофонов не нашлось")
        } else {
            ("Звук идёт в", "Колонок и наушников не нашлось")
        };
        text(c, title, self.fonts.head, x + pad, y + pad, self.pal.sub);
        let list = if mic { &v.ins } else { &v.outs };
        if list.is_empty() {
            text(c, empty, self.fonts.body, x + pad, y + p(48), self.pal.sub);
        }
        for (i, d) in list.iter().enumerate() {
            let hit = if mic { Hit::InDev(i) } else { Hit::OutDev(i) };
            self.dev_row(c, x + p(6), y + p(40) + i as i32 * p(60), w - p(12), d, hit, mic);
        }
        let (vol, which) = if mic { (v.in_vol, Vol::In) } else { (v.out_vol, Vol::Out) };
        if let Some((val, muted)) = vol {
            let ry = y + h - p(52);
            c.fill_rect(x + pad, ry, w - 2 * pad, 1, self.pal.border);
            let bs = p(32);
            let by = ry + p(10);
            self.mute_btn(c, x + p(10), by, bs, which, muted, mic);
            let sx = x + p(10) + bs + p(14);
            let right = x + w - pad;
            let pw = p(40);
            self.slider(c, sx, by + bs / 2, right - pw - sx - p(10), which, val, muted);
            let label = if muted { "выкл".to_string() } else { format!("{:.0}", val * 100.0) };
            text_r(c, &label, self.fonts.bold, right, by + p(6), if muted { self.pal.sub } else { self.pal.text });
        }
    }

    fn ears_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Уши", "Куда идёт звук, какой микрофон тебя слышит и кто сколько шумит.");
        let v = self.ev.clone();
        if !v.ok {
            let msg = if self.ears.is_none() && !self.hwnd.is_null() { "Windows не показывает звуковые устройства" } else { "Котик прислушивается…" };
            text(c, msg, self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        }
        let gap = p(14);
        let pad = p(16);
        let w2 = (cw - gap) / 2;

        // устройства: вывод слева, микрофоны справа, одной высоты
        let rows = v.outs.len().max(v.ins.len()).max(1) as i32;
        let has_vol = v.out_vol.is_some() || v.in_vol.is_some();
        let hd = p(44) + rows * p(60) + if has_vol { p(56) } else { p(8) };
        self.dev_card(c, x0, y, w2, hd, false, &v);
        self.dev_card(c, x0 + w2 + gap, y, w2, hd, true, &v);
        y += hd + p(10);
        if v.mic_blocked {
            let h = para(
                c,
                "Windows не даёт программам слушать микрофон, поэтому полоски стоят на месте.",
                self.fonts.small,
                x0,
                y,
                cw - p(200),
                self.pal.warn,
            );
            self.button(c, x0 + cw - p(190), y - p(4), p(190), p(30), "Открыть настройки", false, Hit::Settings("ms-settings:privacy-microphone"));
            y += h.max(p(26)) + p(8);
        } else {
            y += para(
                c,
                "Скажи что-нибудь — полоска покажет, какой микрофон тебя слышит. Пока открыта эта страница, Windows показывает значок микрофона: котик слушает, но ничего не записывает.",
                self.fonts.small,
                x0,
                y,
                cw,
                self.pal.sub,
            );
        }
        y += gap;

        // микшер
        let n = v.apps.len() as i32;
        let row = p(52);
        let hm = p(48) + n.max(1) * row + p(6);
        card(c, &self.pal, x0, y, cw, hm, self.dpi);
        text(c, "Микшер", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        text_r(c, "программы, которые играют звук", self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        if n == 0 {
            text(c, "Сейчас тихо. Включи музыку или видео — программа появится здесь.", self.fonts.body, x0 + pad, y + p(50), self.pal.sub);
        }
        let right = x0 + cw - pad;
        for (i, a) in v.apps.iter().enumerate() {
            let ry = y + p(44) + i as i32 * row;
            if i > 0 {
                c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            }
            let cy = ry + row / 2;
            let is = p(24);
            let icon = if a.system { self.icons.get("ears").map(clone_img).map(Rc::new) } else { a.icon.clone() };
            match icon {
                Some(img) => c.image(&img, x0 + pad + (is - img.w) / 2, cy - img.h / 2),
                None => {
                    let r = is as f32 / 2.0;
                    c.ellipse((x0 + pad) as f32 + r, cy as f32, r, r, self.pal.track);
                    let first: String = a.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    text_c(c, &first, self.fonts.bold, x0 + pad + is / 2, cy, self.pal.text);
                }
            }
            let nx = x0 + pad + is + p(12);
            let nw = p(190);
            let m = mask_of(&a.name, self.fonts.bold, nw);
            let col = if a.level > 0.003 && !a.muted { self.pal.text } else { self.pal.sub };
            c.mask(&m, nx, cy - m.h / 2 - p(3), col);
            // живой уровень под названием
            bar(c, nx, cy + m.h / 2 + p(1), p(80), p(3), loud(a.level), self.pal.accent, self.pal.track);
            let bs = p(32);
            self.mute_btn(c, right - bs + p(6), cy - bs / 2, bs, Vol::App(i), a.muted, false);
            let pr = right - bs - p(4);
            let label = if a.muted { "выкл".to_string() } else { format!("{:.0}", a.volume * 100.0) };
            text_r(c, &label, self.fonts.bold, pr, cy - p(9), if a.muted { self.pal.sub } else { self.pal.text });
            let sx = nx + nw + p(18);
            self.slider(c, sx, cy, pr - p(46) - sx, Vol::App(i), a.volume, a.muted);
        }
        y += hm + gap;

        let bw = p(210);
        self.button(c, x0, y, bw, p(34), "Параметры звука Windows", false, Hit::Settings("ms-settings:sound"));
        self.button(c, x0 + bw + p(8), y, p(240), p(34), "Звук программ в Windows", false, Hit::Settings("ms-settings:apps-volume"));
        y + p(34)
    }

    // ------------------------------------------------------------ Блохи

    fn exe_icon(&mut self, path: &str) -> Option<Rc<Img>> {
        let size = self.p(22);
        self.exe_icons.entry(path.to_lowercase()).or_insert_with(|| audio::exe_icon(path, size).map(Rc::new)).clone()
    }

    /// Открыть проверку файла: подпись, описание, отпечаток — сразу, Защитник — следом.
    fn inspect(&mut self, i: usize) {
        let Some((path, name, pids)) = self.targets.get(i).cloned() else { return };
        self.check = Some(Check { path: path.clone(), name, pids, ..Default::default() });
        self.scroll = 0;
        let hwnd = self.hwnd as usize;
        std::thread::spawn(move || {
            let post = |m: CheckMsg| unsafe {
                PostMessageW(hwnd as HWND, WM_APP_CHECK, 0, Box::into_raw(Box::new(m)) as isize);
            };
            let sign = fleas::signature(&path);
            let desc = audio::file_description(&path).unwrap_or_default();
            let sha = fleas::sha256(&path);
            post(CheckMsg::Info { path: path.clone(), sign, desc, sha });
            post(CheckMsg::Defender { path: path.clone(), res: fleas::defender_scan(&path) });
        });
        self.invalidate();
    }

    fn checked(&mut self, m: CheckMsg) {
        let Some(c) = self.check.as_mut() else { return };
        match m {
            CheckMsg::Info { path, sign, desc, sha } if path == c.path => {
                c.sign = Some(sign);
                c.desc = desc;
                c.sha = sha;
                c.hashed = true;
            }
            CheckMsg::Defender { path, res } if path == c.path => c.defender = Some(res),
            _ => {}
        }
        self.invalidate();
    }

    /// Строка «подпись — значение» в карточке проверки.
    #[allow(clippy::too_many_arguments)]
    fn kv(&self, c: &mut Canvas, x: i32, y: i32, w: i32, k: &str, v: &str, col: u32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        text(c, k, self.fonts.small, x, y + p(2), self.pal.sub);
        text_w(c, v, self.fonts.body, x + p(96), y, w - p(96), col);
        p(26)
    }

    fn check_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let Some(ch) = self.check.clone() else { return 0 };
        let h = p(318) + if ch.pids.is_empty() { 0 } else { p(46) };
        card(c, &self.pal, x0, y, cw, h, self.dpi);
        let icon = self.exe_icon(&ch.path);
        let mut tx = x0 + pad;
        if let Some(img) = icon {
            c.image(&img, tx, y + pad);
            tx += img.w + p(10);
        }
        text_w(c, &format!("Проверка: {}", ch.name), self.fonts.mid, tx, y + p(12), cw - p(120), self.pal.text);
        self.button(c, x0 + cw - pad - p(34), y + p(12), p(34), p(30), "×", false, Hit::CheckClose);
        let mut ry = y + p(54);
        let vw = cw - 2 * pad - p(170);
        ry += self.kv(c, x0 + pad, ry, vw, "Файл", &ch.path, self.pal.text);
        self.button(c, x0 + cw - pad - p(160), ry - p(30), p(160), p(30), "Показать в папке", false, Hit::Reveal);
        let desc = if !ch.hashed { "…" } else if ch.desc.is_empty() { "описания нет" } else { &ch.desc };
        ry += self.kv(c, x0 + pad, ry, vw, "Что это", desc, self.pal.text);
        let (sign, col) = match &ch.sign {
            None => ("проверяю…".to_string(), self.pal.sub),
            Some(s @ fleas::Sign::Signed(_)) => (format!("{} — подпись в порядке", s.text()), self.pal.text),
            Some(s) => (s.text(), self.pal.warn),
        };
        ry += self.kv(c, x0 + pad, ry, vw, "Издатель", &sign, col);
        let (def, col) = match &ch.defender {
            None => ("проверяет файл на этом компьютере…".to_string(), self.pal.sub),
            Some(fleas::Defender::Clean) => ("угроз не нашёл".to_string(), self.pal.text),
            Some(fleas::Defender::Threat) => ("нашёл угрозу! Открой «Безопасность Windows»".to_string(), self.pal.bad),
            Some(fleas::Defender::Unavailable(m)) => (m.clone(), self.pal.sub),
        };
        ry += self.kv(c, x0 + pad, ry, cw - 2 * pad, "Защитник", &def, col);
        let sha = match &ch.sha {
            Some(s) => format!("отпечаток SHA-256 {}…{}", &s[..12], &s[s.len() - 8..]),
            None if ch.hashed => "файл не прочитался".into(),
            None => "считаю отпечаток…".into(),
        };
        ry += self.kv(c, x0 + pad, ry, cw - 2 * pad, "VirusTotal", &sha, self.pal.sub);
        ry += p(6);
        let bw = (cw - 2 * pad - p(8)) / 2;
        self.button(c, x0 + pad, ry, bw, p(34), "Открыть на VirusTotal", ch.sha.is_some(), Hit::VtOpen);
        self.button(c, x0 + pad + bw + p(8), ry, bw, p(34), "Нет в базе? Загрузить", false, Hit::VtUpload);
        ry += p(42);
        ry += para(
            c,
            "VirusTotal откроется в браузере. Если файла там нет — откроется загрузка и папка с файлом: перетащи его мышкой.",
            self.fonts.small,
            x0 + pad,
            ry,
            cw - 2 * pad,
            self.pal.sub,
        );
        if !ch.pids.is_empty() {
            ry += p(12);
            let sure = ch.kill_confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
            let label = match ch.killed {
                Some(n) => format!("Закрыто процессов: {n}"),
                None if sure => "Точно закрыть? Несохранённое пропадёт".into(),
                None => format!("Закрыть программу ({} проц.)", ch.pids.len()),
            };
            let bw = p(320);
            let hot = self.hit(x0 + pad, ry, bw, p(34), Hit::Kill);
            let bg = if sure { self.pal.bad } else if hot { self.pal.hover } else { self.pal.track };
            c.round_rect(x0 + pad, ry, bw, p(34), p(9) as f32, (self.pal.bad & 0x00FF_FFFF) | 0x2E00_0000);
            if sure || hot {
                c.round_rect(x0 + pad, ry, bw, p(34), p(9) as f32, bg);
            }
            text_c(c, &label, self.fonts.bold, x0 + pad + bw / 2, ry + p(17), if sure { self.pal.on_accent } else { self.pal.bad });
        }
        h
    }

    /// Строка программы: значок, имя, подпись под ним, значение справа. Клик — проверка.
    #[allow(clippy::too_many_arguments)]
    fn prog_row(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, path: &str, name: &str, sub: &str, sub_col: u32, value: &str, pids: Vec<u32>) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let h = p(46);
        let idx = self.targets.len();
        self.targets.push((path.to_string(), name.to_string(), pids));
        let hot = self.hit(x, y, w, h, Hit::Inspect(idx as u16));
        if hot {
            c.round_rect(x, y, w, h, p(9) as f32, self.pal.hover);
        }
        let is = p(22);
        match self.exe_icon(path) {
            Some(img) => c.image(&img, x + p(10), y + (h - img.h) / 2),
            None => {
                let r = is as f32 / 2.0;
                c.ellipse((x + p(10)) as f32 + r, (y + h / 2) as f32, r, r, self.pal.track);
            }
        }
        let tx = x + p(10) + is + p(10);
        let vw = if value.is_empty() { 0 } else { mask_of(value, self.fonts.bold, 4000).w + p(12) };
        let tw = w - (tx - x) - vw - p(10);
        if sub.is_empty() {
            text_w(c, name, self.fonts.bold, tx, y + p(13), tw, self.pal.text);
        } else {
            text_w(c, name, self.fonts.bold, tx, y + p(4), tw, self.pal.text);
            text_w(c, sub, self.fonts.small, tx, y + p(24), tw, sub_col);
        }
        if !value.is_empty() {
            text_r(c, value, self.fonts.bold, x + w - p(10), y + p(13), self.pal.text);
        }
    }

    fn flea_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Блохи", "Кто ест память и процессор, кто ведёт себя подозрительно и что запускается с Windows.");
        self.targets.clear();
        let gap = p(14);
        let pad = p(16);
        if self.check.is_some() {
            y += self.check_card(c, x0, y, cw) + gap;
        }
        let Some(r) = self.fleas.clone() else {
            text(c, "Котик ищет блох… Первый раз это занимает несколько секунд.", self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        };

        // подозрительные
        let sus: Vec<&fleas::Prog> = r.progs.iter().filter(|p| p.suspicious).collect();
        let sus_start: Vec<&fleas::Startup> = r.startup.iter().filter(|s| s.suspicious).collect();
        let n = (sus.len() + sus_start.len()) as i32;
        let hs = p(44) + n.max(1) * p(50) + if n == 0 { p(18) } else { p(6) };
        card(c, &self.pal, x0, y, cw, hs, self.dpi);
        text(c, "Подозрительные", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        if n == 0 {
            let note = format!(
                "Блох не нашлось. Котик посмотрел {} программ; системные службы Windows обычной программе не показывает.",
                r.progs.len()
            );
            para(c, &note, self.fonts.body, x0 + pad, y + p(46), cw - 2 * pad, self.pal.sub);
        }
        let mut ry = y + p(42);
        for pr in sus {
            let why = pr.reasons.join("; ");
            self.prog_row(c, x0 + p(6), ry, cw - p(12), &pr.path, &pr.name, &why, self.pal.warn, "Проверить", pr.pids.clone());
            ry += p(50);
        }
        for s in sus_start {
            let why = format!("автозагрузка: {}", s.reasons.join("; "));
            self.prog_row(c, x0 + p(6), ry, cw - p(12), &s.path, &s.name, &why, self.pal.warn, "Проверить", Vec::new());
            ry += p(50);
        }
        y += hs + gap;

        // прожорливые
        let w2 = (cw - gap) / 2;
        let top = 7usize;
        let rows = r.progs.len().min(top) as i32;
        let hh = p(44) + rows.max(1) * p(48) + p(8);
        card(c, &self.pal, x0, y, w2, hh, self.dpi);
        text(c, "Больше всего памяти", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let mem: Vec<fleas::Prog> = r.progs.iter().take(top).cloned().collect();
        for (i, pr) in mem.iter().enumerate() {
            let count = if pr.pids.len() > 1 { format!("{} процессов", pr.pids.len()) } else { String::new() };
            self.prog_row(c, x0 + p(6), y + p(42) + i as i32 * p(48), w2 - p(12), &pr.path, &pr.name, &count, self.pal.sub, &fmt_bytes(pr.mem), pr.pids.clone());
        }
        let x1 = x0 + w2 + gap;
        card(c, &self.pal, x1, y, w2, hh, self.dpi);
        text(c, "Больше всего процессора", self.fonts.head, x1 + pad, y + pad, self.pal.sub);
        let mut cpu: Vec<fleas::Prog> = r.progs.iter().filter(|p| p.cpu >= 0.1).cloned().collect();
        cpu.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        if cpu.is_empty() {
            text(c, "Сейчас все отдыхают", self.fonts.body, x1 + pad, y + p(50), self.pal.sub);
        }
        for (i, pr) in cpu.iter().take(top).enumerate() {
            let v = format!("{:.1}%", pr.cpu).replace('.', ",");
            self.prog_row(c, x1 + p(6), y + p(42) + i as i32 * p(48), w2 - p(12), &pr.path, &pr.name, "", self.pal.sub, &v, pr.pids.clone());
        }
        y += hh + gap;

        // автозагрузка
        self.start_rows = r.startup.clone();
        let ns = r.startup.len() as i32;
        let removed = self.removed.clone();
        let nr = removed.len() as i32;
        let note_h = if self.start_note.is_empty() { 0 } else { p(40) };
        let rem_h = if nr > 0 { p(36) + nr * p(44) } else { 0 };
        let ha = p(44) + ns.max(1) * p(50) + rem_h + note_h + p(54);
        card(c, &self.pal, x0, y, cw, ha, self.dpi);
        text(c, "Автозагрузка", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        text_r(c, "переключатель — запускать ли, × — убрать из списка", self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        if ns == 0 {
            text(c, "Ничего не запускается — чисто!", self.fonts.body, x0 + pad, y + p(50), self.pal.sub);
        }
        let ctl = p(100);
        for (i, s) in r.startup.clone().iter().enumerate() {
            let ry = y + p(42) + i as i32 * p(50);
            let mut sub = s.source.to_string();
            let mut col = self.pal.sub;
            let running = s.exists && r.progs.iter().any(|pr| pr.path.eq_ignore_ascii_case(&s.path));
            if !s.on {
                sub = format!("выключено · {sub}");
            }
            if !s.reasons.is_empty() {
                sub = format!("{} · {sub}", s.reasons.join("; "));
                if s.suspicious {
                    col = self.pal.warn;
                }
            } else if let fleas::Sign::Signed(pb) = &s.sign {
                sub = format!("{pb} · {sub}");
            }
            if running {
                sub = format!("запущена сейчас · {sub}");
            }
            let value = if s.exists { "" } else { "нет файла" };
            if s.exists {
                self.prog_row(c, x0 + p(6), ry, cw - p(12) - ctl, &s.path, &s.name, &sub, col, value, Vec::new());
            } else {
                text(c, &s.name, self.fonts.bold, x0 + p(48), ry + p(4), self.pal.sub);
                text_w(c, &sub, self.fonts.small, x0 + p(48), ry + p(24), cw - p(60) - ctl - p(90), self.pal.sub);
                text_r(c, value, self.fonts.small, x0 + cw - pad - ctl, ry + p(14), self.pal.sub);
            }
            if running {
                // зелёная точка у значка: программа работает
                c.ellipse((x0 + p(36)) as f32, (ry + p(34)) as f32, p(5) as f32, p(5) as f32, self.pal.card);
                c.ellipse((x0 + p(36)) as f32, (ry + p(34)) as f32, p(4) as f32, p(4) as f32, 0xFF3FB950);
            }
            // переключатель и «убрать»
            let sx = x0 + cw - pad - ctl + p(6);
            let hot = self.hit(sx - p(4), ry + p(8), p(52), p(32), Hit::StartToggle(i as u16));
            if hot {
                c.round_rect(sx - p(4), ry + p(8), p(52), p(32), p(16) as f32, self.pal.hover);
            }
            self.switch(c, sx, ry + p(12), s.on);
            let key = format!("{}|{}", s.source, s.name);
            let sure = self.start_confirm.as_ref().is_some_and(|(k, t)| *k == key && t.elapsed() < Duration::from_secs(5));
            let (bw, bx) = if sure { (p(96), x0 + cw - pad - p(96)) } else { (p(34), x0 + cw - pad - p(34)) };
            if sure {
                // второй клик — убрать: кнопка становится красной и шире, поверх переключателя
                let hot = self.hit(bx, ry + p(9), bw, p(30), Hit::StartDel(i as u16));
                c.round_rect(bx, ry + p(9), bw, p(30), p(9) as f32, if hot { self.pal.bad } else { (self.pal.bad & 0x00FF_FFFF) | 0xD800_0000 });
                text_c(c, "Убрать?", self.fonts.bold, bx + bw / 2, ry + p(24), self.pal.on_accent);
            } else {
                self.button(c, bx, ry + p(9), bw, p(30), "×", false, Hit::StartDel(i as u16));
            }
        }
        let mut by = y + p(42) + ns.max(1) * p(50);
        if nr > 0 {
            c.fill_rect(x0 + pad, by + p(4), cw - 2 * pad, 1, self.pal.border);
            text(c, "Убрано котиком — можно вернуть", self.fonts.head, x0 + pad, by + p(12), self.pal.sub);
            by += p(36);
            for (i, rm) in removed.iter().enumerate() {
                let ry = by + i as i32 * p(44);
                text_w(c, &rm.name, self.fonts.bold, x0 + pad, ry + p(4), cw - 2 * pad - p(140), self.pal.text);
                text_w(c, &rm.source, self.fonts.small, x0 + pad, ry + p(23), cw - 2 * pad - p(140), self.pal.sub);
                self.button(c, x0 + cw - pad - p(120), ry + p(4), p(120), p(32), "Вернуть", false, Hit::StartBack(i as u16));
            }
            by += nr * p(44);
        }
        if !self.start_note.is_empty() {
            text_w(c, &self.start_note.clone(), self.fonts.small, x0 + pad, by + p(10), cw - 2 * pad, self.pal.warn);
        }
        self.button(c, x0 + pad, y + ha - p(46), p(270), p(32), "Автозагрузка в настройках Windows", false, Hit::Settings("ms-settings:startupapps"));
        y += ha + p(10);
        y + para(
            c,
            "Нажми на программу, чтобы проверить её: подпись и издатель, Защитник Windows на этом компьютере и VirusTotal в браузере. Котик пишет «подозрительный», а не «вирус», и ничего не удаляет и не закрывает сам.",
            self.fonts.small,
            x0,
            y,
            cw,
            self.pal.sub,
        )
    }

    // ------------------------------------------------------------ Лоток

    fn refresh_litter(&mut self) {
        self.litter = litter::latest().or(self.litter.take());
        self.litter_busy = litter::busy();
        self.litter_done = litter::last_cleaned().or(self.litter_done);
        if let Some(t) = crate::app::litter_total() {
            self.litter_total = t;
        }
    }

    fn litter_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Лоток", "Мусор, который Windows и программы забыли за собой. Нужное котик не трогает.");
        let gap = p(14);
        let pad = p(16);
        let Some(r) = self.litter.clone() else {
            text(c, "Котик считает мусор… Это несколько секунд.", self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        };

        // сколько можно убрать и кнопка
        let junk = r.junk();
        let done = self.litter_done.filter(|d| !d.bin);
        let note_h = if done.is_some() { p(26) } else { 0 };
        let hh = p(112) + note_h + 3 * p(48);
        card(c, &self.pal, x0, y, cw, hh, self.dpi);
        text(c, "Можно убрать", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let big = if junk == 0 { "Чисто!".to_string() } else { fmt_bytes(junk) };
        let (_, bh) = text(c, &big, self.fonts.title, x0 + pad, y + p(36), self.pal.text);
        let total = if self.litter_total > 0 {
            format!("убрано за всё время: {}", fmt_bytes(self.litter_total))
        } else {
            "котик ещё ни разу не убирал".into()
        };
        text(c, &total, self.fonts.small, x0 + pad, y + p(36) + bh, self.pal.sub);
        let (bw, bh2) = (p(190), p(40));
        let label = if self.litter_busy { "Котик занят…" } else { "Убрать" };
        self.button(c, x0 + cw - pad - bw, y + p(40), bw, bh2, label, junk > 0 && !self.litter_busy, Hit::Clean);
        let mut ry = y + p(104);
        if let Some(d) = done {
            let mut s = if d.bytes > 0 { format!("Убрано {}.", fmt_bytes(d.bytes)) } else { "Убирать было нечего.".into() };
            if d.stuck > 0 {
                s += &format!(" {} не удалось: файлы заняты программами. Котик попробует в другой раз.", fmt_bytes(d.stuck_bytes));
            }
            text_w(c, &s, self.fonts.small, x0 + pad, ry, cw - 2 * pad, if d.stuck > 0 { self.pal.warn } else { self.pal.accent });
            ry += note_h;
        }
        for k in litter::Kind::ALL {
            let pl = r.pile(k);
            c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            text(c, k.title(), self.fonts.bold, x0 + pad, ry + p(7), self.pal.text);
            text_w(c, k.about(), self.fonts.small, x0 + pad, ry + p(27), cw - 2 * pad - p(140), self.pal.sub);
            let v = if pl.files == 0 { "пусто".to_string() } else { fmt_bytes(pl.bytes) };
            text_r(c, &v, self.fonts.bold, x0 + cw - pad, ry + p(7), if pl.files == 0 { self.pal.sub } else { self.pal.text });
            if pl.files > 0 {
                text_r(c, &count(pl.files as u64, "файл", "файла", "файлов"), self.fonts.small, x0 + cw - pad, ry + p(27), self.pal.sub);
            }
            ry += p(48);
        }
        y += hh + gap;

        // Корзина
        let hb = p(96);
        card(c, &self.pal, x0, y, cw, hb, self.dpi);
        text(c, "Корзина", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        text_r(c, "только по кнопке", self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        let bin_done = self.litter_done.filter(|d| d.bin);
        let (s, has) = match r.bin {
            None => ("Котик не смог заглянуть в Корзину".to_string(), false),
            Some((_, 0)) => (bin_done.map_or("Корзина пуста".into(), |d| format!("Корзина очищена: {}", fmt_bytes(d.bytes))), false),
            Some((b, n)) => (format!("{} · {}", fmt_bytes(b), count(n, "вещь", "вещи", "вещей")), true),
        };
        text(c, &s, self.fonts.mid, x0 + pad, y + p(44), if has { self.pal.text } else { self.pal.sub });
        if has {
            let sure = self.bin_confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
            let label = if self.litter_busy { "Котик занят…" } else if sure { "Точно? Не вернуть" } else { "Очистить корзину" };
            let bw = p(220);
            let (bx, by) = (x0 + cw - pad - bw, y + p(44));
            let hot = self.hit(bx, by, bw, p(36), Hit::EmptyBin);
            c.round_rect(bx, by, bw, p(36), p(9) as f32, (self.pal.bad & 0x00FF_FFFF) | 0x2E00_0000);
            if sure || hot {
                c.round_rect(bx, by, bw, p(36), p(9) as f32, if sure { self.pal.bad } else { self.pal.hover });
            }
            text_c(c, label, self.fonts.bold, bx + bw / 2, by + p(18), if sure { self.pal.on_accent } else { self.pal.bad });
        }
        y += hb + gap;

        // старое в «Загрузках»
        let top = r.downloads.len().min(8);
        let hd = p(44) + (top.max(1) as i32) * p(48) + p(56);
        card(c, &self.pal, x0, y, cw, hd, self.dpi);
        text(c, "Старое в «Загрузках»", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let sum: u64 = r.downloads.iter().map(|o| o.bytes).sum();
        let right = if r.downloads.is_empty() {
            "не трогали 3+ месяца".to_string()
        } else {
            format!("{} · {}", count(r.downloads.len() as u64, "вещь", "вещи", "вещей"), fmt_bytes(sum))
        };
        text_r(c, &right, self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        if r.downloads.is_empty() {
            text(c, "Ничего старого: всё в «Загрузках» трогали за последние 3 месяца.", self.fonts.body, x0 + pad, y + p(50), self.pal.sub);
        }
        for (i, o) in r.downloads.iter().take(top).enumerate() {
            let ry = y + p(42) + i as i32 * p(48);
            let (rx, rw, rh) = (x0 + p(6), cw - p(12), p(46));
            if self.hit(rx, ry, rw, rh, Hit::OldFile(i as u16)) {
                c.round_rect(rx, ry, rw, rh, p(9) as f32, self.pal.hover);
            }
            let is = p(22);
            let exe = !o.dir && o.name.to_lowercase().ends_with(".exe");
            match if exe { self.exe_icon(&o.path) } else { None } {
                Some(img) => c.image(&img, rx + p(10), ry + (rh - img.h) / 2),
                None => {
                    // папка — с «ушком», файл — просто листок
                    let (ix, iy) = (rx + p(10), ry + (rh - is) / 2);
                    if o.dir {
                        c.round_rect(ix, iy + p(2), is / 2, p(5), p(2) as f32, self.pal.warn);
                        c.round_rect(ix, iy + p(4), is, is - p(6), p(3) as f32, self.pal.warn);
                    } else {
                        c.round_rect(ix + p(3), iy, is - p(6), is, p(3) as f32, self.pal.track);
                    }
                }
            }
            let tx = rx + p(10) + is + p(10);
            let v = fmt_bytes(o.bytes);
            let tw = rw - (tx - rx) - mask_of(&v, self.fonts.bold, 4000).w - p(24);
            text_w(c, &o.name, self.fonts.bold, tx, ry + p(4), tw, self.pal.text);
            let sub = format!("{}{}", ago(o.days), if o.dir { " · папка" } else { "" });
            text(c, &sub, self.fonts.small, tx, ry + p(24), self.pal.sub);
            text_r(c, &v, self.fonts.bold, rx + rw - p(10), ry + p(13), self.pal.text);
        }
        let by = y + hd - p(46);
        self.button(c, x0 + pad, by, p(200), p(32), "Открыть «Загрузки»", false, Hit::OpenDownloads);
        text_w(c, "Котик отсюда ничего не удаляет. Нажми на файл — покажу его в папке.", self.fonts.small, x0 + pad + p(214), by + p(8), cw - 2 * pad - p(214), self.pal.sub);
        y += hd + gap;

        // что не трогаем
        let hn = p(140);
        card(c, &self.pal, x0, y, cw, hn, self.dpi);
        text(c, "Что котик не трогает", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        para(
            c,
            "Кэш шейдеров (иначе игры подтормаживают, пока не соберут его заново), кэш браузеров (иначе слетят входы на сайты) и «Загрузки». Обновления Windows и старую Windows.old убирает сама Windows: там нужны права администратора.",
            self.fonts.small,
            x0 + pad,
            y + p(40),
            cw - 2 * pad,
            self.pal.sub,
        );
        self.button(c, x0 + pad, y + hn - p(44), p(230), p(30), "Очистка диска в Windows", false, Hit::Settings("ms-settings:storagesense"));
        y + hn
    }

    // ------------------------------------------------------------ Будильник

    fn refresh_alarms(&mut self) {
        if let Some((list, sound)) = crate::app::alarm_state() {
            self.alarms = list;
            self.alarm_sound = sound;
        }
        if let Some((on, key, combo)) = crate::app::voice_state() {
            self.voice_on = on;
            self.voice_key = key;
            self.voice_combo = combo;
            self.voice_model = crate::voice::model_state();
        }
        if let Some(t) = crate::app::tg_state() {
            self.tg = t;
            self.tg_status = crate::telegram::status();
        }
        if self.tg_confirm.is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
            self.tg_confirm = None;
        }
    }

    /// «Вставить токен»: берём из буфера обмена (можно всё сообщение @BotFather).
    fn tg_paste(&mut self) {
        let clip = crate::telegram::clipboard_text().unwrap_or_default();
        match crate::telegram::find_token(&clip) {
            Some(t) => {
                crate::app::tg_connect(&t);
                self.tg_note = (String::new(), false);
            }
            None => {
                self.tg_note = ("В буфере обмена нет токена. В @BotFather скопируй строку вида 123456789:AAE… и нажми ещё раз.".into(), true);
            }
        }
        self.refresh_alarms();
        self.invalidate();
    }

    /// Карточка «Telegram». Возвращает низ карточки.
    fn tg_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let tw = cw - 2 * pad;
        let (has_token, chat, name, _) = self.tg.clone();
        let st = self.tg_status.clone();
        let bot = format!("@{}", st.bot);
        let confirm = self.tg_confirm.is_some();
        let off = (if confirm { "Точно?" } else { "Отключить" }, p(130), confirm, Hit::TgOff);
        let ready = has_token && chat != 0 && !st.bot.is_empty() && st.bad.is_none();
        let (small, body) = (self.fonts.small, self.fonts.body);
        let (txt, sub, warn, accent) = (self.pal.text, self.pal.sub, self.pal.warn, self.pal.accent);

        // что под шапкой: абзацы (текст, шрифт, цвет), строка «только когда нет», кнопки
        let mut paras: Vec<(String, HFONT, u32)> = Vec::new();
        let mut buttons: Vec<(&str, i32, bool, Hit)> = Vec::new();
        let open_bot = format!("Открыть {bot}");
        if !has_token {
            for s in [
                "1. В Telegram открой @BotFather, отправь /newbot, придумай имя и адрес бота (на «bot»). Бесплатно, 1 минута.",
                "2. Он пришлёт токен — длинную строку вида 123456789:AAE… Скопируй её (можно всё сообщение) и нажми «Вставить токен».",
                "3. Напиши своему новому боту /start — котик запомнит, куда писать.",
            ] {
                paras.push((s.into(), small, txt));
            }
            buttons.push(("Открыть @BotFather", p(190), false, Hit::TgBotFather));
            buttons.push(("Вставить токен", p(170), true, Hit::TgPaste));
        } else if st.checking {
            paras.push(("Проверяю токен…".into(), body, sub));
            buttons.push(off);
        } else if let Some(bad) = st.bad.clone() {
            paras.push((bad, small, warn));
            buttons.push(("Вставить токен", p(170), true, Hit::TgPaste));
            buttons.push(off);
        } else if chat == 0 {
            paras.push((format!("Бот {bot} готов. Напиши ему /start — котик запомнит, куда писать."), body, accent));
            buttons.push((&open_bot, p(220), true, Hit::TgOpenBot));
            buttons.push(off);
        } else {
            paras.push((
                "Звонки повторяет каждые 5 минут, до 6 раз. Боту можно написать фразу — «через 20 мин чай» — и она встанет в Будильник; /list — что стоит. Ответ на сообщение от Claude уходит в его терминал.".into(),
                small,
                sub,
            ));
            buttons.push(("Проверить", p(130), false, Hit::TgTest));
            buttons.push(off);
        }
        let mut after: Vec<(String, u32)> = Vec::new();
        if let Some(n) = st.net.clone() {
            after.push((format!("Нет связи с Telegram: {n}"), warn));
        }
        if !self.tg_note.0.is_empty() {
            after.push((self.tg_note.0.clone(), if self.tg_note.1 { warn } else { accent }));
        }

        // высота заранее: карточка рисуется первой
        let pgap = p(6);
        let away_h = 0;
        let paras_h: i32 = paras.iter().map(|(s, f, _)| para_h(s, *f, tw) + pgap).sum();
        let after_h: i32 = after.iter().map(|(s, _)| para_h(s, small, tw) + pgap).sum();
        let h = p(74) + away_h + paras_h + p(6) + p(32) + if after.is_empty() { 0 } else { p(12) + after_h } + p(14);
        card(c, &self.pal, x0, y, cw, h, dpi);

        text(c, if ready { "Подключено" } else { "Подключить бота" }, self.fonts.bold, x0 + pad, y + p(12), txt);
        let line = if ready {
            let who = if name.is_empty() { String::new() } else { format!("Чат «{name}» · ") };
            format!("{who}бот {bot}")
        } else {
            "Котик напишет на телефон и будет повторять, пока не нажмёшь «Сделал»".to_string()
        };
        text_w(c, &line, small, x0 + pad, y + p(33), tw - p(60), sub);
        c.fill_rect(x0 + pad, y + p(62), tw, 1, self.pal.border);
        let mut yy = y + p(74);

        yy += away_h;
        for (s, f, col) in &paras {
            yy += para(c, s, *f, x0 + pad, yy, tw, *col) + pgap;
        }
        yy += p(6);
        let mut bx = x0 + pad;
        for (label, w, main, what) in buttons {
            self.button(c, bx, yy, w, p(32), label, main, what);
            bx += w + p(10);
        }
        yy += p(32) + p(12);
        for (s, col) in &after {
            yy += para(c, s, small, x0 + pad, yy, tw, *col) + pgap;
        }
        y + h
    }

    /// Enter или «Добавить»: разобрать фразу из поля.
    fn add_alarm(&mut self) {
        if self.edit.is_null() {
            return;
        }
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
        let q = String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_string();
        if q.is_empty() {
            return;
        }
        match crate::app::add_alarm(&q) {
            Ok(it) => {
                let now = alarm::local_now();
                self.alarm_note = (format!("Готово: {} «{}» — {}", it.kind.title().to_lowercase(), it.label, it.when(now)), true);
                unsafe { SetWindowTextW(self.edit, wide("").as_ptr()) };
            }
            Err(e) => self.alarm_note = (e, false),
        }
        self.refresh_alarms();
        self.invalidate();
    }

    /// Начать или отменить ожидание нового сочетания для голоса.
    fn capture_keys(&mut self, on: bool) {
        if self.key_capture == on {
            return;
        }
        self.key_capture = on;
        self.capture_sw = on && self.page == Page::Switch;
        if !self.capture_sw {
            crate::app::voice_capture(on);
        }
        if on {
            self.voice_note = (String::new(), false);
            self.sw_note = (String::new(), false);
            // клавиши — окну, а не полю фразы
            unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(self.hwnd) };
        }
        self.invalidate();
    }

    /// Нажали клавишу, пока ждём сочетание.
    fn captured(&mut self, vk: u32) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
        use crate::keys::{check, Combo, Verdict, ALT, CTRL, SHIFT, WIN};
        // одни модификаторы — ждём основную клавишу
        if matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return;
        }
        if vk == 0x1B {
            self.capture_keys(false);
            return;
        }
        if !crate::keys::supported(vk) {
            self.voice_note = ("Эту клавишу не назначить. Подойдут буквы, цифры, F1–F24, Пробел, Pause, Scroll Lock, Insert, Home, End, Page Up/Down.".into(), true);
            self.invalidate();
            return;
        }
        let down = |k: i32| unsafe { GetKeyState(k) } < 0;
        let mut mods = 0;
        if down(0x11) {
            mods |= CTRL;
        }
        if down(0x12) {
            mods |= ALT;
        }
        if down(0x10) {
            mods |= SHIFT;
        }
        if down(0x5B) || down(0x5C) {
            mods |= WIN;
        }
        let combo = Combo { mods, vk };
        let sw = self.capture_sw;
        let mut taken: Vec<(Combo, &str)> = crate::app::eye_combo().map(|e| (e, "Котоглаза")).into_iter().collect();
        if sw {
            if let Some((_, _, v)) = crate::app::voice_state() {
                taken.push((v, "голоса"));
            }
        } else if let Some((_, _, c)) = crate::app::sw_state() {
            taken.push((c, "Мяу-свитчера"));
        }
        let verdict = check(combo, &taken);
        let note = |h: &mut Home, n: (String, bool)| if sw { h.sw_note = n } else { h.voice_note = n };
        if let Verdict::No(m) = &verdict {
            note(self, (format!("Нельзя: {m}. Нажми другое сочетание."), true));
            self.invalidate();
            return;
        }
        let r = if sw { crate::app::set_switch_hotkey(combo) } else { crate::app::set_voice_hotkey(combo) };
        match r {
            Ok(()) => {
                let n = match verdict {
                    Verdict::Warn(m) => (format!("Поставил {}, но учти: {m}.", combo.text()), true),
                    _ => (format!("Готово: теперь {}", combo.text()), false),
                };
                note(self, n);
                self.capture_keys(false);
                self.refresh_alarms();
                self.refresh_switch();
            }
            Err(e) => note(self, (e, true)),
        }
        self.invalidate();
    }

    fn alarm_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Будильник", "Таймеры, будильники и напоминания. Напиши фразой — котик поймёт.");
        let gap = p(14);
        let pad = p(16);

        // новая фраза
        let h1 = p(44) + p(36) + p(30) + p(26) + p(8);
        card(c, &self.pal, x0, y, cw, h1, self.dpi);
        text(c, "Что напомнить", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let iy = y + p(44);
        let bw = p(120);
        let fw = cw - 2 * pad - bw - p(8);
        c.round_rect(x0 + pad, iy, fw, p(36), p(9) as f32, self.pal.track);
        let eh = p(22);
        self.edit_want = (x0 + pad + p(12), iy + (p(36) - eh) / 2, fw - p(24), eh);
        self.button(c, x0 + pad + fw + p(8), iy, bw, p(36), "Добавить", true, Hit::AlarmAdd);
        let ny = iy + p(36) + p(8);
        let (note, ok) = self.alarm_note.clone();
        if note.is_empty() {
            text(c, "Например:", self.fonts.small, x0 + pad, ny, self.pal.sub);
        } else {
            text_w(c, &note, self.fonts.small, x0 + pad, ny, cw - 2 * pad, if ok { self.pal.accent } else { self.pal.warn });
        }
        text_w(
            c,
            "через 20 мин чай · в 18:00 созвон · каждый час вода · завтра в 9 позвонить",
            self.fonts.small,
            x0 + pad,
            ny + p(24),
            cw - 2 * pad,
            self.pal.sub,
        );
        y += h1 + gap;

        // голосом
        let note_h = if self.voice_note.0.is_empty() { 0 } else { p(44) };
        let hv = p(132) + note_h;
        card(c, &self.pal, x0, y, cw, hv, self.dpi);
        let hot = self.hit(x0, y, cw, p(60), Hit::VoiceOn);
        if hot {
            c.round_rect(x0 + 1, y + 1, cw - 2, p(60), p(11) as f32, self.pal.hover);
        }
        let combo = self.voice_combo.text();
        text(c, &format!("Голосом: {combo}"), self.fonts.bold, x0 + pad, y + p(12), self.pal.text);
        text_w(c, "Зажми, скажи фразу, отпусти — распознаёт прямо на компьютере", self.fonts.small, x0 + pad, y + p(33), cw - 2 * pad - p(230), self.pal.sub);
        self.switch(c, x0 + cw - pad - p(44), y + p(18), self.voice_on);
        let voice_capture = self.key_capture && !self.capture_sw;
        let label = if voice_capture { "Жду сочетание…" } else { "Сменить сочетание" };
        self.button(c, x0 + cw - pad - p(44) - p(12) - p(160), y + p(14), p(160), p(32), label, voice_capture, Hit::VoiceKey);
        c.fill_rect(x0 + pad, y + p(62), cw - 2 * pad, 1, self.pal.border);
        let sy = y + p(74);
        if !self.voice_note.0.is_empty() {
            let (n, warn) = self.voice_note.clone();
            para(c, &n, self.fonts.small, x0 + pad, y + hv - p(50), cw - 2 * pad, if warn { self.pal.warn } else { self.pal.accent });
        }
        if self.key_capture {
            c.round_rect(x0 + pad, sy - p(4), cw - 2 * pad, p(46), p(9) as f32, self.pal.accent_soft);
            text(c, "Нажми новое сочетание клавиш, например Ctrl+Alt+Пробел или F8. Esc — отмена.", self.fonts.body, x0 + pad + p(12), sy + p(9), self.pal.accent);
            y += hv + gap;
        } else {
        let mb = |b: u64| (b >> 20).to_string();
        match self.voice_model.clone() {
            crate::voice::Model::Downloading { done, total } => {
                let t = if total > 0 { format!("Скачиваю модель распознавания: {} из {} МБ", mb(done), mb(total)) } else { format!("Скачиваю модель распознавания: {} МБ", mb(done)) };
                text(c, &t, self.fonts.small, x0 + pad, sy, self.pal.text);
                let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                bar(c, x0 + pad, sy + p(24), cw - 2 * pad, p(6), frac, self.pal.accent, self.pal.track);
            }
            crate::voice::Model::Failed(e) => {
                text_w(c, &format!("Модель не скачалась: {e}"), self.fonts.small, x0 + pad, sy + p(8), cw - 2 * pad - p(140), self.pal.warn);
                self.button(c, x0 + cw - pad - p(120), sy, p(120), p(32), "Ещё раз", false, Hit::VoiceRetry);
            }
            crate::voice::Model::Ready if self.voice_on => {
                let (t, col) = match self.voice_key {
                    Some(false) => (format!("{combo} уже занято другой программой — голос не сработает. Выбери другое сочетание."), self.pal.warn),
                    _ => (format!("Готово. Зажми {combo} и говори — котик наденет наушники. Пока распознаёт, берёт ~360 МБ памяти на секунду-две."), self.pal.sub),
                };
                para(c, &t, self.fonts.small, x0 + pad, sy, cw - 2 * pad, col);
            }
            crate::voice::Model::Ready => {
                text(c, "Модель скачана (~142 МБ). Голос выключен.", self.fonts.small, x0 + pad, sy + p(8), self.pal.sub);
                self.button(c, x0 + cw - pad - p(160), sy, p(160), p(32), "Удалить модель", false, Hit::VoiceDelete);
            }
            crate::voice::Model::Missing => {
                para(
                    c,
                    "При включении один раз скачается модель ~142 МБ с huggingface.co. Пока говоришь, котик берёт ~200 МБ памяти на пару секунд, потом отдаёт.",
                    self.fonts.small,
                    x0 + pad,
                    sy,
                    cw - 2 * pad,
                    self.pal.sub,
                );
            }
        }
        y += hv + gap;
        }

        // список
        let now = alarm::local_now();
        let mut list = self.alarms.clone();
        list.sort_by_key(|a| a.at);
        let rows = list.len().max(1) as i32;
        let h2 = p(44) + rows * p(52) + p(8);
        card(c, &self.pal, x0, y, cw, h2, self.dpi);
        text(c, "Скоро", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        if list.is_empty() {
            text(c, "Пока ничего. Котик свободен.", self.fonts.body, x0 + pad, y + p(50), self.pal.sub);
        }
        for (i, it) in list.iter().enumerate() {
            let ry = y + p(42) + i as i32 * p(52);
            if i > 0 {
                c.fill_rect(x0 + pad, ry - p(2), cw - 2 * pad, 1, self.pal.border);
            }
            // цвет вида: таймер — оранжевый, будильник — красный, напоминание — синий
            let col = match it.kind {
                alarm::Kind::Timer => self.pal.accent,
                alarm::Kind::Alarm => self.pal.bad,
                alarm::Kind::Remind => 0xFF5B8DEF,
            };
            let r = p(5) as f32;
            c.ellipse((x0 + pad + p(5)) as f32, (ry + p(24)) as f32, r, r, col);
            let tx = x0 + pad + p(20);
            let tw = cw - 2 * pad - p(20) - p(150);
            text_w(c, &it.label, self.fonts.bold, tx, ry + p(6), tw, self.pal.text);
            text_w(c, &it.when(now), self.fonts.small, tx, ry + p(27), tw, self.pal.sub);
            text_r(c, it.kind.title(), self.fonts.small, x0 + cw - pad - p(44), ry + p(16), self.pal.sub);
            self.button(c, x0 + cw - pad - p(34), ry + p(9), p(34), p(30), "×", false, Hit::AlarmDel(it.id as u32));
        }
        y += h2 + gap;

        // как котик зовёт
        let h3 = p(176);
        card(c, &self.pal, x0, y, cw, h3, self.dpi);
        let hot = self.hit(x0, y, cw, p(60), Hit::AlarmSound);
        if hot {
            c.round_rect(x0 + 1, y + 1, cw - 2, p(60), p(11) as f32, self.pal.hover);
        }
        text(c, "Со звуком", self.fonts.bold, x0 + pad, y + p(12), self.pal.text);
        text(c, "Котик мяукает и ворчит. В игре, во время звонка и кино — всегда без звука.", self.fonts.small, x0 + pad, y + p(33), self.pal.sub);
        self.switch(c, x0 + cw - pad - p(44), y + p(18), self.alarm_sound);
        c.fill_rect(x0 + pad, y + p(62), cw - 2 * pad, 1, self.pal.border);
        para(
            c,
            "Таймер — котик ворчит. Будильник — машет лапой и разбрасывает «!». Напоминание — идёт к курсору и садится рядом. Без звука: яркий пузырь с красной рамкой или полупрозрачное облачко.",
            self.fonts.small,
            x0 + pad,
            y + p(72),
            cw - 2 * pad,
            self.pal.sub,
        );
        let by = y + h3 - pad - p(32);
        let (lw, _) = text(c, "Проба:", self.fonts.small, x0 + pad, by + p(8), self.pal.sub);
        let bw = (cw - 2 * pad - lw - p(10) - 2 * p(8)) / 3;
        let bx = x0 + pad + lw + p(10);
        for (i, (k, label)) in [(0u8, "Таймер"), (1, "Будильник"), (2, "Напоминание")].into_iter().enumerate() {
            self.button(c, bx + i as i32 * (bw + p(8)), by, bw, p(32), label, false, Hit::AlarmTry(k));
        }
        y += h3 + gap;
        let hl = p(56);
        card(c, &self.pal, x0, y, cw, hl, self.dpi);
        let hot = self.hit(x0, y, cw, hl, Hit::Nav(Page::Tg));
        if hot {
            c.round_rect(x0 + 1, y + 1, cw - 2, hl - 2, p(11) as f32, self.pal.hover);
        }
        c.plane((x0 + pad + p(11)) as f32, (y + hl / 2) as f32, p(22) as f32, 0xFF6EC6F5, 0xFF2F8FD0);
        let on = self.tg.1 != 0 && self.tg.3[0];
        let t = if on { "Telegram: звонки дублируются на телефон" } else { "Звонки на телефон — через Telegram" };
        text(c, t, self.fonts.body, x0 + pad + p(32), y + (hl - p(20)) / 2, self.pal.text);
        text_r(c, "Настроить ›", self.fonts.small, x0 + cw - pad, y + (hl - p(18)) / 2, self.pal.accent);
        y + hl
    }

    // ------------------------------------------------------------ Режимы

    fn save_modes(&mut self) {
        crate::app::set_modes(self.modes.clone());
        self.invalidate();
    }

    /// Название из поля — в режим, который правим.
    fn take_mode_name(&mut self) {
        let Some(i) = self.mode_edit else { return };
        if self.edit.is_null() {
            return;
        }
        let mut buf = [0u16; 64];
        let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
        let name = String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_string();
        if let Some(m) = self.modes.get_mut(i) {
            if !name.is_empty() && name != m.name {
                m.name = name;
                crate::app::set_modes(self.modes.clone());
            }
        }
    }

    fn mode_start_edit(&mut self, i: usize) {
        self.take_mode_name();
        self.mode_edit = Some(i);
        self.mode_confirm = None;
        self.sync_edit();
        if let Some(m) = self.modes.get(i) {
            unsafe { SetWindowTextW(self.edit, wide(&m.name).as_ptr()) };
        }
        self.invalidate();
    }

    /// «Готово» или Enter в поле названия.
    fn mode_done(&mut self) {
        self.take_mode_name();
        self.mode_edit = None;
        self.sync_edit();
        self.invalidate();
    }

    fn modes_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Режимы", "Одна кнопка — нужные программы, звук и порядок. Включаются и из меню котика.");
        let (gap, pad) = (p(14), p(16));
        let tw = cw - 2 * pad;
        let (small, body, bold) = (self.fonts.small, self.fonts.body, self.fonts.bold);
        if let Some((name, what, when)) = crate::app::LAST_MODE.lock().ok().and_then(|l| l.clone()) {
            text_w(c, &format!("В {when} включён «{name}»: {what}"), small, x0 + p(4), y - p(4), cw, self.pal.accent);
            y += p(22);
        }
        let modes = self.modes.clone();
        if modes.is_empty() {
            text(c, "Режимов нет — добавь первый.", body, x0 + p(4), y, self.pal.sub);
            y += p(30);
        }
        for (i, m) in modes.iter().enumerate() {
            let editing = self.mode_edit == Some(i);
            if !editing {
                let h = p(72);
                card(c, &self.pal, x0, y, cw, h, dpi);
                text(c, &m.name, bold, x0 + pad, y + p(14), self.pal.text);
                text_w(c, &m.summary(), small, x0 + pad, y + p(40), tw - p(250), self.pal.sub);
                self.button(c, x0 + cw - pad - p(120), y + p(20), p(120), p(32), "Включить", true, Hit::ModeRun(i as u8));
                self.button(c, x0 + cw - pad - p(240), y + p(20), p(110), p(32), "Изменить", false, Hit::ModeEdit(i as u8));
                y += h + gap;
                continue;
            }
            // правка
            let rows = |n: usize| if n == 0 { p(28) } else { n as i32 * p(44) };
            let close_hint = "Вежливо, как крестиком: несохранённое программа спросит сама. Проводник котик не закрывает.";
            let h = p(16) + p(36) + p(18)
                + p(30) + rows(m.run.len()) + p(42)
                + p(30) + 2 * p(44)
                + p(30) + para_h(close_hint, small, tw) + p(6) + rows(m.close.len()) + p(42)
                + p(8);
            card(c, &self.pal, x0, y, cw, h, dpi);
            let mut yy = y + p(16);
            // название
            let (bw1, bw2) = (p(110), p(110));
            let fw = tw - bw1 - bw2 - p(16);
            c.round_rect(x0 + pad, yy, fw, p(36), p(9) as f32, self.pal.track);
            let eh = p(22);
            self.edit_want = (x0 + pad + p(12), yy + (p(36) - eh) / 2, fw - p(24), eh);
            self.button(c, x0 + pad + fw + p(8), yy, bw1, p(36), "Готово", true, Hit::ModeDone);
            let del = if self.mode_confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) { "Точно?" } else { "Удалить" };
            self.button(c, x0 + cw - pad - bw2, yy, bw2, p(36), del, false, Hit::ModeDel);
            yy += p(36) + p(18);
            // запустить
            text(c, "Запустить", self.fonts.head, x0 + pad, yy, self.pal.sub);
            yy += p(30);
            if m.run.is_empty() {
                text(c, "Ничего — добавь программы ниже.", small, x0 + pad, yy + p(4), self.pal.sub);
            }
            for (j, pr) in m.run.iter().enumerate() {
                self.mode_row(c, x0, yy + j as i32 * p(44), cw, pr, Hit::ModeRunDel(j as u16));
            }
            yy += rows(m.run.len()) + p(4);
            self.button(c, x0 + pad, yy, p(190), p(30), "+ Из открытых сейчас", false, Hit::ModeAddRun);
            self.button(c, x0 + pad + p(200), yy, p(120), p(30), "Обзор…", false, Hit::ModeBrowse);
            yy += p(38);
            // звук
            text(c, "Звук", self.fonts.head, x0 + pad, yy, self.pal.sub);
            yy += p(30);
            for (capture, label, dev) in [(false, "Динамики", &m.out), (true, "Микрофон", &m.mic)] {
                text(c, label, body, x0 + pad, yy + p(8), self.pal.text);
                let v = dev.as_ref().map_or("не менять".to_string(), |d| d.name.clone());
                text_w(c, &v, body, x0 + pad + p(110), yy + p(8), tw - p(110) - p(130), if dev.is_some() { self.pal.accent } else { self.pal.sub });
                self.button(c, x0 + cw - pad - p(120), yy + p(2), p(120), p(30), "Выбрать", false, Hit::ModeDev(capture));
                yy += p(44);
            }
            // закрыть
            text(c, "Закрыть", self.fonts.head, x0 + pad, yy, self.pal.sub);
            yy += p(30);
            yy += para(c, close_hint, small, x0 + pad, yy, tw, self.pal.sub) + p(6);
            if m.close.is_empty() {
                text(c, "Ничего не закрывать.", small, x0 + pad, yy + p(4), self.pal.sub);
            }
            for (j, pr) in m.close.iter().enumerate() {
                self.mode_row(c, x0, yy + j as i32 * p(44), cw, pr, Hit::ModeCloseDel(j as u16));
            }
            yy += rows(m.close.len()) + p(4);
            self.button(c, x0 + pad, yy, p(190), p(30), "+ Из открытых сейчас", false, Hit::ModeAddClose);
            y += h + gap;
        }
        self.button(c, x0, y, p(200), p(36), "+ Новый режим", false, Hit::ModeNew);
        y + p(36)
    }

    /// Строка программы: имя, путь, «×».
    fn mode_row(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, pr: &crate::modes::Prog, del: Hit) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        text_w(c, &pr.name, self.fonts.body, x0 + pad, y + p(2), cw - 2 * pad - p(50), self.pal.text);
        text_w(c, &crate::win::short_path(&pr.path, 70), self.fonts.small, x0 + pad, y + p(22), cw - 2 * pad - p(50), self.pal.sub);
        self.button(c, x0 + cw - pad - p(34), y + p(4), p(34), p(30), "×", false, del);
    }

    // ------------------------------------------------------------ Мяу-свитчер

    fn refresh_switch(&mut self) {
        if let Some(st) = crate::app::sw_state() {
            self.sw = st;
            self.sw_seen = crate::switcher::seen();
        }
    }

    fn switch_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Мяу-свитчер", "Котик замечает текст в неправильной раскладке и исправляет его по Tab.");
        let (gap, pad) = (p(14), p(16));
        let tw = cw - 2 * pad;
        let (small, body) = (self.fonts.small, self.fonts.body);
        let (on, skip, combo) = self.sw.clone();

        // включатель, как работает, поле для пробы
        let how = "Пишешь «ghbdtn» вместо «привет» — у курсора появляется лапка с «Tab». Нажми Tab: котик сотрёт неправильные слова, напечатает правильные и переключит раскладку. Без лапки Tab работает как обычно.";
        let dict = crate::switcher::dictionaries();
        let dict_msg = "В Windows нет словаря русского или английского языка — котику нечем проверять слова. Добавь язык в «Параметрах».";
        let dict_h = if dict == Some(false) { para_h(dict_msg, small, tw) + p(48) } else { 0 };
        let h1 = p(74) + para_h(how, small, tw) + p(12) + p(24) + p(40) + dict_h + p(12);
        card(c, &self.pal, x0, y, cw, h1, dpi);
        if self.hit(x0, y, cw, p(60), Hit::SwOn) {
            c.round_rect(x0 + 1, y + 1, cw - 2, p(60), p(11) as f32, self.pal.hover);
        }
        text(c, "Исправлять раскладку", self.fonts.bold, x0 + pad, y + p(12), self.pal.text);
        text_w(c, "Русский ↔ английский: «ghbdtn» → «привет», «руддщ» → «hello»", small, x0 + pad, y + p(33), tw - p(60), self.pal.sub);
        self.switch(c, x0 + cw - pad - p(44), y + p(18), on);
        c.fill_rect(x0 + pad, y + p(62), tw, 1, self.pal.border);
        let mut yy = y + p(74);
        yy += para(c, how, small, x0 + pad, yy, tw, self.pal.sub) + p(12);
        text(c, "Попробуй здесь:", small, x0 + pad, yy, self.pal.sub);
        yy += p(24);
        c.round_rect(x0 + pad, yy, tw, p(36), p(9) as f32, self.pal.track);
        let eh = p(22);
        self.edit_want = (x0 + pad + p(12), yy + (p(36) - eh) / 2, tw - p(24), eh);
        yy += p(40);
        if dict == Some(false) {
            yy += p(8);
            yy += para(c, dict_msg, small, x0 + pad, yy, tw, self.pal.warn) + p(6);
            self.button(c, x0 + pad, yy, p(200), p(30), "Языки в Параметрах", false, Hit::SwLang);
        }
        y += h1 + gap;

        // выделенный текст
        let capture = self.key_capture && self.capture_sw;
        let busy = crate::switcher::hotkey_ok() == Some(false);
        let line = if capture {
            "Нажми новое сочетание, например Ctrl+Alt+X или Pause. Esc — отмена.".to_string()
        } else if busy {
            format!("{} уже занято другой программой — выбери другое сочетание.", combo.text())
        } else {
            "Выдели текст в любой программе и нажми — котик перепечатает его в другой раскладке. Буфер обмена вернёт как было.".to_string()
        };
        let note = self.sw_note.clone();
        let note_h = if note.0.is_empty() { 0 } else { para_h(&note.0, small, tw) + p(8) };
        let h2 = p(74) + para_h(&line, small, tw) + note_h + p(14);
        card(c, &self.pal, x0, y, cw, h2, dpi);
        text(c, &format!("Выделенный текст: {}", combo.text()), self.fonts.bold, x0 + pad, y + p(12), self.pal.text);
        text_w(c, "Перевести выделенное в другую раскладку", small, x0 + pad, y + p(33), tw - p(180), self.pal.sub);
        let label = if capture { "Жду сочетание…" } else { "Сменить сочетание" };
        self.button(c, x0 + cw - pad - p(160), y + p(14), p(160), p(32), label, capture, Hit::SwKey);
        c.fill_rect(x0 + pad, y + p(62), tw, 1, self.pal.border);
        let mut yy = y + p(74);
        let col = if capture { self.pal.accent } else if busy { self.pal.warn } else { self.pal.sub };
        yy += para(c, &line, small, x0 + pad, yy, tw, col) + p(8);
        if !note.0.is_empty() {
            para(c, &note.0, small, x0 + pad, yy, tw, if note.1 { self.pal.warn } else { self.pal.accent });
        }
        y += h2 + gap;

        // где не работает
        let mut rows: Vec<(String, u32, bool)> = self.sw_seen.iter().map(|(e, n)| (e.clone(), *n, skip.contains(e))).collect();
        for e in &skip {
            if !rows.iter().any(|r| r.0 == *e) {
                rows.push((e.clone(), 0, true));
            }
        }
        rows.retain(|r| !r.0.is_empty());
        self.sw_rows = rows.iter().map(|r| r.0.clone()).collect();
        let intro = "Всегда молчит в полях паролей, в играх и видео на весь экран. Ещё — в программах, которые ты исключишь:";
        let rh = p(48);
        let list_h = if rows.is_empty() { p(30) } else { rows.len() as i32 * rh };
        let h3 = p(44) + para_h(intro, small, tw) + p(8) + list_h + p(8);
        card(c, &self.pal, x0, y, cw, h3, dpi);
        text(c, "Где не работает", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let mut yy = y + p(44);
        yy += para(c, intro, small, x0 + pad, yy, tw, self.pal.sub) + p(8);
        if rows.is_empty() {
            text(c, "Лапка пока нигде не появлялась.", body, x0 + pad, yy + p(4), self.pal.sub);
        }
        for (i, (exe, n, skipped)) in rows.iter().enumerate() {
            let ry = yy + i as i32 * rh;
            if i > 0 {
                c.fill_rect(x0 + pad, ry, tw, 1, self.pal.border);
            }
            text(c, exe, body, x0 + pad, ry + p(6), if *skipped { self.pal.sub } else { self.pal.text });
            let sub = match (*skipped, *n) {
                (true, _) => "исключена — лапки здесь не будет".to_string(),
                (false, n) => format!("лапка появлялась {n} {}", plural(n as u64, "раз", "раза", "раз")),
            };
            text(c, &sub, small, x0 + pad, ry + p(26), self.pal.sub);
            let label = if *skipped { "Вернуть" } else { "Исключить" };
            self.button(c, x0 + cw - pad - p(120), ry + p(8), p(120), p(32), label, false, Hit::SwSkip(i as u16));
        }
        y += h3 + gap;

        // что помнит
        let privacy = "Котик держит в памяти только последние слова в текущем поле — до клика мышью, Enter или смены окна. Ничего не записывает на диск и никуда не отправляет. Слова проверяет словарями самой Windows, без интернета.";
        let h4 = p(44) + para_h(privacy, small, tw) + p(14);
        card(c, &self.pal, x0, y, cw, h4, dpi);
        text(c, "Что котик помнит", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        para(c, privacy, small, x0 + pad, y + p(44), tw, self.pal.sub);
        y + h4
    }

    // ------------------------------------------------------------ Telegram

    fn tg_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let y = self.header(c, x0, "Telegram", "Котик пишет на телефон: звонки, Claude, важное о компьютере. Отвечать можно прямо в чате.");
        let y = self.tg_card(c, x0, y, cw);
        let (has_token, chat) = (self.tg.0, self.tg.1);
        if !has_token || chat == 0 {
            return y;
        }
        let y = y + p(14);
        self.tg_prefs(c, x0, y, cw)
    }

    /// Карточка «О чём писать».
    fn tg_prefs(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let prefs = self.tg.3;
        let rows: [(u8, &str, &str); 6] = [
            (0, "Будильник", "Таймеры, будильники, напоминания — с кнопками «Сделал» и «Отложить»"),
            (1, "Claude закончил", "Проект, сколько работал и его последний ответ"),
            (2, "Claude ждёт тебя", "Нужно разрешение, задал вопрос или ждёт одобрения плана"),
            (4, "Отвечать Claude из Telegram", "Ответь на его сообщение — котик напечатает текст в тот терминал и нажмёт Enter"),
            (3, "Важное о компьютере", "Батарея садится, диск почти полный, блоха, лоток переполнен"),
            (5, "Только когда тебя нет за компьютером", "Пишет, если минуту не трогал мышь и клавиатуру"),
        ];
        let rh = p(60);
        let h = p(44) + rows.len() as i32 * rh + p(8);
        card(c, &self.pal, x0, y, cw, h, dpi);
        text(c, "О чём писать", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        for (n, (i, title, sub)) in rows.into_iter().enumerate() {
            let ry = y + p(42) + n as i32 * rh;
            if n > 0 {
                c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            }
            if self.hit(x0, ry + 1, cw, rh - 2, Hit::TgPref(i)) {
                c.round_rect(x0 + 1, ry + 1, cw - 2, rh - 2, p(9) as f32, self.pal.hover);
            }
            text(c, title, self.fonts.body, x0 + pad, ry + p(10), self.pal.text);
            text_w(c, sub, self.fonts.small, x0 + pad, ry + p(33), cw - 2 * pad - p(60), self.pal.sub);
            self.switch(c, x0 + cw - pad - p(44), ry + p(18), prefs[i as usize]);
        }
        y + h
    }

    // ------------------------------------------------------------ Котик

    fn refresh_kitty(&mut self) {
        if !self.hwnd.is_null() {
            self.kitty = crate::app::cat_state();
        }
    }

    /// Поле ввода города — обычное поле Windows поверх нарисованной страницы.
    fn sync_edit(&mut self) {
        let want = (matches!(self.page, Page::Cat | Page::Alarm | Page::Switch) || (self.page == Page::Modes && self.mode_edit.is_some())) && !self.hwnd.is_null();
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
                        Page::Modes => "Название режима",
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
        }
    }

    fn sync_page(&mut self) {
        self.sync_ears();
        self.sync_edit();
        let fleas_on = self.page == Page::Fleas && !self.hwnd.is_null() && unsafe { IsIconic(self.hwnd) } == 0;
        fleas::set_fast(fleas_on);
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
        if self.page == Page::Modes {
            self.modes = crate::app::modes();
        } else {
            self.mode_edit = None;
        }
        let capture_page = if self.capture_sw { Page::Switch } else { Page::Alarm };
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

    fn start_search(&mut self) {
        if self.edit.is_null() || self.searching {
            return;
        }
        let mut buf = [0u16; 128];
        let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
        let q = String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_string();
        if q.is_empty() {
            return;
        }
        self.searching = true;
        self.found.clear();
        self.note = "Ищу…".into();
        let hwnd = self.hwnd as usize;
        std::thread::spawn(move || {
            let r = Box::new(crate::weather::search(&q));
            unsafe { PostMessageW(hwnd as HWND, WM_APP_FOUND, 0, Box::into_raw(r) as isize) };
        });
        self.invalidate();
    }

    fn found(&mut self, r: Result<Vec<City>, String>) {
        self.searching = false;
        match r {
            Ok(list) if list.is_empty() => self.note = "Такого города не нашлось. Попробуй по-другому.".into(),
            Ok(list) => {
                self.note = if list.len() > 1 { "Какой из них?".into() } else { String::new() };
                self.found = list;
            }
            Err(e) => self.note = e,
        }
        self.invalidate();
    }

    /// Переключатель как в Windows.
    fn switch(&self, c: &mut Canvas, x: i32, y: i32, on: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (tw, th) = (p(44), p(24));
        c.round_rect(x, y, tw, th, th as f32 / 2.0, if on { self.pal.accent } else { self.pal.track });
        let kx = if on { x + tw - th / 2 } else { x + th / 2 };
        let r = (th / 2 - p(3)) as f32;
        c.ellipse(kx as f32, (y + th / 2) as f32, r, r, if on { self.pal.on_accent } else { self.pal.sub });
    }

    fn cat_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Котик", "Погода, праздники и сколько котик болтает.");
        let gap = p(14);
        let pad = p(16);
        let st = self.kitty.clone().unwrap_or_default();

        // погода
        let mut h1 = p(48) + p(40);
        h1 += self.found.len() as i32 * p(42);
        if !self.note.is_empty() {
            h1 += p(24);
        }
        h1 += if st.city.is_some() { p(84) } else { p(56) };
        card(c, &self.pal, x0, y, cw, h1, self.dpi);
        text(c, "Погода", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let mut iy = y + p(44);
        let bw = p(110);
        let fw = cw - 2 * pad - bw - p(8);
        c.round_rect(x0 + pad, iy, fw, p(36), p(9) as f32, self.pal.track);
        let eh = p(22);
        self.edit_want = (x0 + pad + p(12), iy + (p(36) - eh) / 2, fw - p(24), eh);
        let label = if self.searching { "Ищу…" } else { "Найти" };
        self.button(c, x0 + pad + fw + p(8), iy, bw, p(36), label, true, Hit::CitySearch);
        iy += p(36) + p(8);
        if !self.note.is_empty() {
            text(c, &self.note.clone(), self.fonts.small, x0 + pad, iy, self.pal.sub);
            iy += p(24);
        }
        for (i, city) in self.found.clone().iter().enumerate() {
            let hot = self.hit(x0 + pad, iy, cw - 2 * pad, p(38), Hit::CityPick(i));
            c.round_rect(x0 + pad, iy, cw - 2 * pad, p(38), p(9) as f32, if hot { self.pal.accent_soft } else { self.pal.hover });
            let (nw, _) = text(c, &city.name, self.fonts.bold, x0 + pad + p(12), iy + p(9), self.pal.text);
            let rest = city.full.strip_prefix(&city.name).unwrap_or(&city.full).trim_start_matches(", ");
            text_w(c, rest, self.fonts.small, x0 + pad + p(12) + nw + p(10), iy + p(11), cw - 2 * pad - nw - p(40), self.pal.sub);
            iy += p(42);
        }
        match &st.city {
            Some(city) => {
                c.fill_rect(x0 + pad, iy + p(4), cw - 2 * pad, 1, self.pal.border);
                let now = match &st.weather {
                    Some(w) => format!("{}: {}", city.name, w.line()),
                    None => format!("{}: узнаю погоду…", city.name),
                };
                text(c, &now, self.fonts.mid, x0 + pad, iy + p(16), self.pal.text);
                text_w(c, &city.full, self.fonts.small, x0 + pad, iy + p(48), cw - 2 * pad - p(190), self.pal.sub);
                self.button(c, x0 + cw - pad - p(180), iy + p(20), p(180), p(32), "Не следить за погодой", false, Hit::CityOff);
            }
            None => {
                para(
                    c,
                    "Напиши свой город — котик подскажет про зонтик, снег, мороз и хорошую погоду. Погода приходит с open-meteo.com раз в полчаса, без ключей и регистрации.",
                    self.fonts.small,
                    x0 + pad,
                    iy + p(4),
                    cw - 2 * pad,
                    self.pal.sub,
                );
            }
        }
        y += h1 + gap;

        // день рождения и болтливость
        let w2 = (cw - gap) / 2;
        let h2 = p(190);
        card(c, &self.pal, x0, y, w2, h2, self.dpi);
        let hot = self.hit(x0, y, w2, p(56), Hit::BdayOn);
        if hot {
            c.round_rect(x0 + 1, y + 1, w2 - 2, p(56), p(11) as f32, self.pal.hover);
        }
        text(c, "Поздравь меня с днём рождения", self.fonts.bold, x0 + pad, y + p(18), self.pal.text);
        self.switch(c, x0 + w2 - pad - p(44), y + p(16), st.birthday.is_some());
        let by = y + p(66);
        match st.birthday {
            Some((d, m)) => {
                let used = self.stepper(c, x0 + pad - p(10), by, "", &d.to_string(), p(36), Hit::BdayDay(-1), Hit::BdayDay(1));
                self.stepper(c, x0 + pad - p(10) + used + p(6), by, "", MONTHS[m as usize - 1], p(84), Hit::BdayMonth(-1), Hit::BdayMonth(1));
                let note = format!("Котик поздравит тебя {d} {}.", MONTHS[m as usize - 1]);
                text(c, &note, self.fonts.small, x0 + pad, by + p(40), self.pal.sub);
            }
            None => {
                text(c, "Включи и выбери день — котик поздравит.", self.fonts.small, x0 + pad, by + p(6), self.pal.sub);
            }
        }
        if st.born > 0 {
            let (yy, mm, dd) = (st.born / 10000, st.born / 100 % 100, st.born % 100);
            let line = format!("А его день рождения — {dd} {}: живёт у тебя с {yy} года.", MONTHS[(mm as usize).clamp(1, 12) - 1]);
            para(c, &line, self.fonts.small, x0 + pad, y + h2 - pad - p(34), w2 - 2 * pad, self.pal.sub);
        }

        let x1 = x0 + w2 + gap;
        card(c, &self.pal, x1, y, w2, h2, self.dpi);
        text(c, "Болтливость", self.fonts.head, x1 + pad, y + pad, self.pal.sub);
        let names = [("Молчун", "только важное: диск, интернет, батарея"), ("Иногда", "реагирует, но не надоедает"), ("Болтун", "говорит чаще и сам заводит разговор")];
        let bw3 = (w2 - 2 * pad - p(16)) / 3;
        for (i, (n, _)) in names.iter().enumerate() {
            self.button(c, x1 + pad + i as i32 * (bw3 + p(8)), y + p(44), bw3, p(34), n, st.chatty == i as u8, Hit::Chatty(i as u8));
        }
        para(c, names[st.chatty.min(2) as usize].1, self.fonts.small, x1 + pad, y + p(90), w2 - 2 * pad, self.pal.sub);
        para(
            c,
            "Пока идёт игра, видео на весь экран или звонок, котик молчит.",
            self.fonts.small,
            x1 + pad,
            y + h2 - pad - p(34),
            w2 - 2 * pad,
            self.pal.sub,
        );
        y += h2 + gap;

        // праздники
        let h3 = p(96);
        card(c, &self.pal, x0, y, cw, h3, self.dpi);
        text(c, "Праздники", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        para(
            c,
            "Котик знает: Новый год, 14 февраля, день кошек (1 марта и 8 августа), 8 Марта, 1 апреля, день программиста, 1 сентября, Хеллоуин, пятницу 13-е и первый день каждого времени года.",
            self.fonts.small,
            x0 + pad,
            y + p(42),
            cw - 2 * pad,
            self.pal.sub,
        );
        y + h3
    }

    // ------------------------------------------------------------ Котоглаз

    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, label: &str, on: bool, what: Hit) {
        let hot = self.hit(x, y, w, h, what);
        let r = self.p(9) as f32;
        let (bg, fg) = if on {
            (self.pal.accent, self.pal.on_accent)
        } else {
            (self.pal.track, self.pal.text)
        };
        c.round_rect(x, y, w, h, r, bg);
        if hot && !on {
            c.round_rect(x, y, w, h, r, self.pal.hover);
        }
        text_c(c, label, if on { self.fonts.bold } else { self.fonts.body }, x + w / 2, y + h / 2, fg);
    }

    #[allow(clippy::too_many_arguments)]
    /// «подпись [−] значение [+]»; `vw` — место под значение. Возвращает ширину.
    fn stepper(&mut self, c: &mut Canvas, x: i32, y: i32, label: &str, value: &str, vw: i32, minus: Hit, plus: Hit) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (lw, _) = text(c, label, self.fonts.small, x, y + p(6), self.pal.sub);
        let bx = x + lw + p(10);
        let bs = p(28);
        self.button(c, bx, y, bs, bs, "−", false, minus);
        text_c(c, value, self.fonts.bold, bx + bs + vw / 2, y + bs / 2, self.pal.text);
        self.button(c, bx + bs + vw, y, bs, bs, "+", false, plus);
        bx + bs * 2 + vw - x
    }

    fn eye_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Котоглаз", "Плашка с цифрами поверх всех окон. Клики проходят сквозь неё.");
        let gap = p(14);
        let pad = p(16);
        let lw = p(330);
        let eye = self.eye.clone();

        // включатель
        let h1 = p(76);
        card(c, &self.pal, x0, y, lw, h1, self.dpi);
        let hot = self.hit(x0, y, lw, h1, Hit::EyeOn);
        if hot {
            c.round_rect(x0 + 1, y + 1, lw - 2, h1 - 2, p(11) as f32, self.pal.hover);
        }
        text(c, "Показывать Котоглаз", self.fonts.bold, x0 + pad, y + p(18), self.pal.text);
        let hint = if self.hotkey_ok {
            format!("{} — включить или выключить", eye.hotkey)
        } else {
            format!("{} занято другой программой", eye.hotkey)
        };
        text(c, &hint, self.fonts.small, x0 + pad, y + p(40), if self.hotkey_ok { self.pal.sub } else { self.pal.warn });
        let (tw, th) = (p(44), p(24));
        let (tx, ty) = (x0 + lw - pad - tw, y + (h1 - th) / 2);
        c.round_rect(tx, ty, tw, th, th as f32 / 2.0, if eye.on { self.pal.accent } else { self.pal.track });
        let kx = if eye.on { tx + tw - th / 2 } else { tx + th / 2 };
        c.ellipse(kx as f32, (ty + th / 2) as f32, (th / 2 - p(3)) as f32, (th / 2 - p(3)) as f32, if eye.on { self.pal.on_accent } else { self.pal.sub });
        let top_right = y;
        y += h1 + gap;

        // угол и отступ
        let h2 = p(170);
        card(c, &self.pal, x0, y, lw, h2, self.dpi);
        text(c, "Угол экрана", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let bw = (lw - 2 * pad - p(8)) / 2;
        let bh = p(34);
        let names = ["Слева сверху", "Справа сверху", "Слева снизу", "Справа снизу"];
        for (i, name) in names.iter().enumerate() {
            let bx = x0 + pad + (i as i32 % 2) * (bw + p(8));
            let by = y + p(42) + (i as i32 / 2) * (bh + p(8));
            self.button(c, bx, by, bw, bh, name, eye.corner == i as u8, Hit::Corner(i as u8));
        }
        let sy = y + p(42) + 2 * (bh + p(8)) + p(6);
        let used = self.stepper(c, x0 + pad, sy, "сбоку", &eye.dx.to_string(), p(38), Hit::Dx(-8), Hit::Dx(8));
        let top = if eye.corner < 2 { "сверху" } else { "снизу" };
        self.stepper(c, x0 + pad + used + p(14), sy, top, &eye.dy.to_string(), p(38), Hit::Dy(-8), Hit::Dy(8));
        y += h2 + gap;

        // вид
        let h3 = p(128);
        card(c, &self.pal, x0, y, lw, h3, self.dpi);
        text(c, "Вид", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let by = y + p(42);
        self.button(c, x0 + pad, by, bw, bh, "Столбиком", !eye.row, Hit::Row(false));
        self.button(c, x0 + pad + bw + p(8), by, bw, bh, "В строку", eye.row, Hit::Row(true));
        self.button(c, x0 + pad, by + bh + p(8), bw, bh, "Обычный", !eye.big, Hit::Big(false));
        self.button(c, x0 + pad + bw + p(8), by + bh + p(8), bw, bh, "Крупный", eye.big, Hit::Big(true));
        y += h3 + gap;

        // что показывать
        let rows = (OVERLAY_ITEMS.len() as i32 + 1) / 2;
        let h4 = p(48) + rows * p(34);
        card(c, &self.pal, x0, y, lw, h4, self.dpi);
        text(c, "Что показывать", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let colw = (lw - 2 * pad) / 2;
        for (i, (key, name)) in OVERLAY_ITEMS.iter().enumerate() {
            let ix = x0 + pad + (i as i32 % 2) * colw;
            let iy = y + p(42) + (i as i32 / 2) * p(34);
            let hot = self.hit(ix - p(4), iy - p(4), colw, p(30), Hit::Item(i));
            if hot {
                c.round_rect(ix - p(4), iy - p(4), colw - p(4), p(30), p(8) as f32, self.pal.hover);
            }
            let on = eye.has(key);
            let bs = p(18);
            let by = iy + p(1);
            if on {
                c.round_rect(ix, by, bs, bs, p(5) as f32, self.pal.accent);
                c.paw((ix + bs / 2) as f32, (by + bs / 2) as f32, p(12) as f32, self.pal.on_accent);
            } else {
                c.round_rect(ix, by, bs, bs, p(5) as f32, self.pal.border);
                c.round_rect(ix + p(2), by + p(2), bs - p(4), bs - p(4), p(3) as f32, self.pal.card);
            }
            let short = name.replace("Температура ", "t° ");
            let m = mask_of(&short, self.fonts.body, colw - bs - p(14));
            c.mask(&m, ix + bs + p(8), by + (bs - m.h) / 2, self.pal.text);
        }
        let left_bottom = y + h4;

        // предпросмотр
        let rx = x0 + lw + p(24);
        let rw = cw - lw - p(24);
        let mut ry = top_right;
        let (_, hh) = text(c, "Так он выглядит", self.fonts.head, rx, ry, self.pal.sub);
        ry += hh + p(8);
        let sh = rw * 10 / 16;
        c.round_rect(rx, ry, rw, sh, p(10) as f32, self.pal.screen);
        // окно на «экране» для масштаба
        c.round_rect(rx + rw / 6, ry + sh / 5, rw * 2 / 3, sh * 3 / 5, p(6) as f32, 0x22FFFFFF);
        if self.ready {
            let mut demo = eye.clone();
            demo.dx /= 3;
            demo.dy /= 3;
            let img = overlay::paint(&demo, &self.snap, self.dpi);
            if img.w > 1 {
                let scr = RECT { left: rx, top: ry, right: rx + rw, bottom: ry + sh };
                let (ox, oy) = overlay::place(&demo, scr, img.w, img.h, self.dpi);
                blit(c, &img, ox, oy, scr);
            }
        }
        ry += sh + p(10);
        let state = if eye.on { "Сейчас включён." } else { "Сейчас выключен." };
        let (_, st) = text(c, state, self.fonts.bold, rx, ry, if eye.on { self.pal.accent } else { self.pal.sub });
        ry += st + p(4);
        ry += para(
            c,
            "Поверх игр в эксклюзивном полноэкранном режиме Windows его не покажет. В оконном режиме без рамки он виден.",
            self.fonts.small,
            rx,
            ry,
            rw,
            self.pal.sub,
        );
        left_bottom.max(ry)
    }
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
                h.page = p;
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
        let mut r = RECT { left: 0, top: 0, right: px(W, dpi), bottom: px(H, dpi).min(wa.bottom - wa.top - px(60, dpi)) };
        AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi);
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        let x = wa.left + ((wa.right - wa.left) - ww) / 2;
        let y = wa.top + (((wa.bottom - wa.top) - wh) / 2).max(0);
        let title = wide("Кошкин дом");
        let hwnd = CreateWindowExW(0, cls.as_ptr(), title.as_ptr(), style, x, y, ww, wh, null_mut(), null_mut(), hinst, null());
        if hwnd.is_null() {
            return;
        }
        let light = light_apps();
        let mut home = Home {
            hwnd,
            dpi,
            page: page.unwrap_or(Page::Meter),
            light,
            pal: palette(light),
            fonts: Fonts::new(dpi),
            cat: None,
            icons: HashMap::new(),
            icon: null_mut(),
            snap: Snapshot::default(),
            hist: History::default(),
            ready: false,
            eye: EyeCfg::default(),
            hotkey_ok: true,
            hits: Vec::new(),
            hover: None,
            tracking: false,
            scroll: 0,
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
            bin_confirm: None,
            litter_seen: false,
            alarms: Vec::new(),
            alarm_sound: true,
            alarm_note: (String::new(), false),
            edit_page: None,
            start_rows: Vec::new(),
            start_confirm: None,
            start_note: String::new(),
            removed: Vec::new(),
            voice_on: false,
            voice_key: None,
            voice_model: crate::voice::Model::Missing,
            voice_combo: crate::keys::Combo { mods: 3, vk: 0x20 },
            key_capture: false,
            voice_note: (String::new(), false),
            tg: (false, 0, String::new(), [true, true, true, true, true, false]),
            tg_status: Default::default(),
            tg_note: (String::new(), false),
            tg_confirm: None,
            sw: (true, Vec::new(), crate::keys::Combo::parse(crate::config::DEFAULT_SWITCH_KEY).expect("сочетание")),
            sw_seen: vec![("telegram.exe".into(), 3), ("chrome.exe".into(), 1)],
            sw_note: (String::new(), false),
            sw_rows: Vec::new(),
            capture_sw: false,
            modes: crate::modes::Mode::presets(),
            mode_edit: None,
            mode_confirm: None,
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
                    h.hover = now;
                    h.invalidate();
                }
            });
            return 0;
        }
        WM_MOUSELEAVE => {
            with_home(|h| {
                h.tracking = false;
                if h.hover.take().is_some() {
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
            if let Some(hit) = with_home(|h| h.hit_at(x, y)).flatten() {
                click(hit);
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
                } else {
                    h.scroll -= delta * h.p(56) / 120;
                }
                h.invalidate();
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
                Page::Modes => h.mode_done(),
                _ => {}
            });
            return 0;
        }
        WM_DESTROY => {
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
        PostMessageW(GetParent(hwnd), WM_APP_SEARCH, 0, 0);
        return 0;
    }
    if msg == WM_CHAR && wp == 13 {
        return 0;
    }
    let old = EDIT_OLD.with(|o| o.get());
    let old: WNDPROC = std::mem::transmute::<isize, WNDPROC>(old);
    CallWindowProcW(old, hwnd, msg, wp, lp)
}

fn click(hit: Hit) {
    match hit {
        Hit::Nav(p) => {
            with_home(|h| {
                h.page = p;
                h.scroll = 0;
                h.content_h = 0;
                h.sync_page();
                h.invalidate();
            });
        }
        Hit::EyeOn => crate::app::change_overlay(|o| o.on = !o.on),
        Hit::Corner(c) => crate::app::change_overlay(|o| o.corner = c),
        Hit::Dx(d) => crate::app::change_overlay(|o| o.dx = (o.dx + d).clamp(0, 600)),
        Hit::Dy(d) => crate::app::change_overlay(|o| o.dy = (o.dy + d).clamp(0, 600)),
        Hit::Row(r) => crate::app::change_overlay(|o| o.row = r),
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
        Hit::SwKey => {
            with_home(|h| {
                let on = !h.key_capture;
                h.capture_keys(on);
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
        Hit::ModeRun(i) => {
            with_home(|h| h.take_mode_name());
            crate::app::run_mode(i as usize);
            with_home(|h| h.invalidate());
        }
        Hit::ModeEdit(i) => {
            with_home(|h| h.mode_start_edit(i as usize));
        }
        Hit::ModeDone => {
            with_home(|h| h.mode_done());
        }
        Hit::ModeDel => {
            with_home(|h| {
                let Some(i) = h.mode_edit else { return };
                if h.mode_confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
                    h.modes.remove(i.min(h.modes.len().saturating_sub(1)));
                    h.mode_edit = None;
                    h.mode_confirm = None;
                    h.save_modes();
                    h.sync_edit();
                } else {
                    h.mode_confirm = Some(Instant::now());
                    h.invalidate();
                }
            });
        }
        Hit::ModeNew => {
            with_home(|h| {
                h.take_mode_name();
                h.modes.push(crate::modes::Mode::new(&format!("Режим {}", h.modes.len() + 1)));
                h.save_modes();
                let i = h.modes.len() - 1;
                h.mode_start_edit(i);
            });
        }
        Hit::ModeAddRun | Hit::ModeAddClose => {
            let close = hit == Hit::ModeAddClose;
            let Some((dpi, i, have)) = with_home(|h| {
                let i = h.mode_edit?;
                let m = h.modes.get(i)?;
                let have: Vec<String> = if close { &m.close } else { &m.run }.iter().map(|p| p.path.to_lowercase()).collect();
                Some((h.dpi, i, have))
            })
            .flatten() else { return };
            let apps: Vec<crate::modes::Prog> = crate::modes::running_apps().into_iter().filter(|a| !have.contains(&a.path.to_lowercase())).collect();
            let items: Vec<crate::menu::Item> = if apps.is_empty() {
                vec![crate::menu::Item::new(1, "Нет открытых программ").enabled(false)]
            } else {
                apps.iter().enumerate().map(|(k, a)| crate::menu::Item::new(10 + k, &a.name).hint(&crate::win::short_path(&a.path, 40))).collect()
            };
            let mut pt = POINT { x: 0, y: 0 };
            unsafe { GetCursorPos(&mut pt) };
            if let Some(k) = crate::menu::popup(items, pt.x, pt.y, dpi).and_then(|id| id.checked_sub(10)) {
                if let Some(a) = apps.get(k).cloned() {
                    with_home(|h| {
                        if let Some(m) = h.modes.get_mut(i) {
                            if close { m.close.push(a) } else { m.run.push(a) }
                        }
                        h.save_modes();
                    });
                }
            }
        }
        Hit::ModeBrowse => {
            let Some(i) = with_home(|h| h.mode_edit).flatten() else { return };
            let picked = crate::win::pick_file("Что запускать в режиме", "Добавить", None, ("Программы и ярлыки", "*.exe;*.lnk;*.bat;*.cmd;*.url"));
            if let Some(path) = picked {
                let prog = crate::modes::Prog { name: crate::modes::prog_name(&path), path };
                with_home(|h| {
                    if let Some(m) = h.modes.get_mut(i) {
                        m.run.push(prog);
                    }
                    h.save_modes();
                });
            }
        }
        Hit::ModeRunDel(j) | Hit::ModeCloseDel(j) => {
            let close = matches!(hit, Hit::ModeCloseDel(_));
            with_home(|h| {
                let Some(m) = h.mode_edit.and_then(|i| h.modes.get_mut(i)) else { return };
                let list = if close { &mut m.close } else { &mut m.run };
                if (j as usize) < list.len() {
                    list.remove(j as usize);
                }
                h.save_modes();
            });
        }
        Hit::ModeDev(capture) => {
            let Some((dpi, i)) = with_home(|h| h.mode_edit.map(|i| (h.dpi, i))).flatten() else { return };
            let devs: Vec<crate::audio::Dev> = crate::audio::Ears::new(16).map(|e| if capture { e.view.ins.clone() } else { e.view.outs.clone() }).unwrap_or_default();
            let mut items = vec![crate::menu::Item::new(1, "Не менять")];
            items.extend(devs.iter().enumerate().map(|(k, d)| crate::menu::Item::new(10 + k, &d.name).hint(&d.sub)));
            let mut pt = POINT { x: 0, y: 0 };
            unsafe { GetCursorPos(&mut pt) };
            let Some(id) = crate::menu::popup(items, pt.x, pt.y, dpi) else { return };
            let dev = id.checked_sub(10).and_then(|k| devs.get(k)).map(|d| crate::modes::Device { id: d.id.clone(), name: d.name.clone() });
            with_home(|h| {
                if let Some(m) = h.modes.get_mut(i) {
                    if capture { m.mic = dev } else { m.out = dev }
                }
                h.save_modes();
            });
        }
        Hit::TgBotFather => crate::win::open_uri("https://t.me/BotFather"),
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
        pal: palette(light),
        fonts: Fonts::new(dpi),
        cat: None,
        icons: icons(px(22, dpi)),
        icon: null_mut(),
        snap: snap.clone(),
        hist: hist.clone(),
        ready: true,
        eye: eye.clone(),
        hotkey_ok: true,
        hits: Vec::new(),
        hover: None,
        tracking: false,
        scroll: 0,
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
        bin_confirm: None,
        litter_seen: false,
        alarms: demo_alarms(),
        alarm_sound: true,
        alarm_note: ("Готово: таймер «Чай» — через 20 мин · в 14:20".into(), true),
        edit_page: None,
        start_rows: Vec::new(),
        start_confirm: None,
        start_note: String::new(),
        removed: Vec::new(),
        voice_on: true,
        voice_key: Some(true),
        voice_model: crate::voice::Model::Downloading { done: 61 << 20, total: 147 << 20 },
        voice_combo: crate::keys::Combo { mods: 3, vk: 0x20 },
        key_capture: false,
        voice_note: ("Готово, но: Ctrl+C — это «копировать» почти во всех программах".into(), true),
        tg: (true, 1, "Аня".into(), [true, true, true, true, true, false]),
        tg_status: crate::telegram::Status { bot: "my_cat_bot".into(), ..Default::default() },
        tg_note: (String::new(), false),
        tg_confirm: None,
        sw: (true, Vec::new(), crate::keys::Combo::parse(crate::config::DEFAULT_SWITCH_KEY).expect("сочетание")),
        sw_seen: vec![("telegram.exe".into(), 3), ("chrome.exe".into(), 1)],
        sw_note: (String::new(), false),
        sw_rows: Vec::new(),
        capture_sw: false,
        modes: crate::modes::Mode::presets(),
        mode_edit: None,
        mode_confirm: None,
    };
    let sprites = Sprites::new(px(58, dpi), px(30, dpi));
    h.cat = sprites.frame("idle", 0).map(clone_img);
    let (w, hh) = (px(W, dpi), px(H, dpi));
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
        Page::Modes => h.modes_page(&mut c),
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
        Page::Modes => h.modes_page(&mut c),
    };
    h.sidebar(&mut c, full);
    c
}
