//! Окно котика на панели задач и всплывающее уведомление.

use crate::art::Anim;
use crate::menu;
use crate::config::{parse_hotkey, Config};
use crate::home;
use crate::mood::{self, Clock, Mood};
use crate::overlay;
use crate::sensors::Sensors;
use crate::event::Ev;
use crate::hook::{self, COPYDATA_MAGIC, WIDGET_CLASS};
use crate::scene::{self, art_size, px, Face};
use crate::sprites::Sprites;
use crate::state::{fmt_secs, Display, Notice, State};
use crate::toys::Toy;
use crate::text::{Fonts, TextCache};
use crate::win::{
    ensure_surface, Surface, autostart_enabled, focus_window, light_taskbar, pick_folder, play_sound, set_autostart, short_path, spawn, trim_memory, wide,
};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, CREATE_NEW_CONSOLE};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_NOREPEAT, GetAsyncKeyState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const BUBBLE_CLASS: &str = "ClaudeCatBubble";
const T_FRAME: usize = 1;
/// Шире этого (логические пиксели) котик под длинную фразу не растягивается.
const MAX_WIDTH: i32 = 420;
const T_BUBBLE: usize = 2;
const WM_APP_FG: u32 = WM_APP + 1;
/// Снять показания датчиков прямо сейчас (окно открылось, настройки поменялись).
const WM_APP_SENSORS: u32 = WM_APP + 2;
const T_SENSORS: usize = 3;
/// Ждём, будет ли после двойного клика третий.
const T_DBL: usize = 4;
/// Открыть «Кошкин дом» (`claudecat.exe home`).
const WM_APP_HOME: u32 = WM_APP + 3;
/// Горячая клавиша Котоглаза.
const HOTKEY_EYE: i32 = 1;
/// Голос: Ctrl+Alt+Пробел, проверка «отпустил ли» и готовый текст (в коробке).
const HOTKEY_VOICE: i32 = 2;
/// Проба: свободно ли сочетание (сразу отпускаем).
const HOTKEY_PROBE: i32 = 3;
/// Пипетка (Ctrl+Alt+C, меняется в «Инструментах»), пока она включена.
const HOTKEY_PICK: i32 = 4;
/// Текст с экрана (Ctrl+Alt+T), пока он включён.
const HOTKEY_OCR: i32 = 5;
/// Пипетка или «Текст с экрана» ответили: wParam — `pick::PICKED | цвет`,
/// `pick::AREA` (текст в коробке в lParam) или 0.
const WM_APP_PICK: u32 = WM_APP + 10;
/// «Почему тормозит?» нашёл: lParam — `Box<Vec<slow::Finding>>`, wParam 1 — итог закрытия (`Box<(String, String)>`).
const WM_APP_SLOW: u32 = WM_APP + 11;
/// Тестовый котик: «бросили» файлы (Box<Vec<PathBuf>> в lParam).
const WM_APP_DROP: u32 = WM_APP + 12;
/// Боту написали /start — спросить «Это ты?».
const WM_APP_TGASK: u32 = WM_APP + 13;
/// Самообновление: проверка или установка продвинулась (wparam 1 — есть новая версия).
const WM_APP_UPGRADE: u32 = WM_APP + 15;
/// Папку для «Перетащи» измерили — показать меню.
const WM_APP_DROPREADY: u32 = WM_APP + 14;
const T_VOICE: usize = 5;
/// Нажали клавишу Котоглаза, когда котик был занят, — повторяем, а не теряем.
const T_EYE_RETRY: usize = 6;
const WM_APP_VOICE: u32 = WM_APP + 4;
/// Пришло из Telegram (в коробке `telegram::Incoming`).
const WM_APP_TG: u32 = WM_APP + 5;
/// Мяу-свитчер: лапка появилась (1) или текст исправлен (2).
const WM_APP_SWITCH: u32 = WM_APP + 6;
/// «Файл занят»: кто держит файл (в коробке `inuse::Found`).
const WM_APP_INUSE: u32 = WM_APP + 7;
/// Показать фразу котика из другого потока (в коробке: заголовок и строка).
const WM_APP_BUBBLE: u32 = WM_APP + 8;
/// Кот на клавиатуре: wParam 1 — Home (не засыпать), 0 — End.
const WM_APP_AWAKE: u32 = WM_APP + 9;

/// Что сейчас с голосом.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VoicePhase {
    Idle,
    Listening,
    Thinking,
}

const IDM_OPEN: usize = 1;
const IDM_NOTIFY: usize = 2;
const IDM_AUTOSTART: usize = 3;
const IDM_RESET: usize = 4;
const IDM_DEMO: usize = 5;
const IDM_EXIT: usize = 6;
const IDM_HOME: usize = 7;
const IDM_EYE: usize = 8;
const IDM_CHATTY: usize = 9;
const IDM_CAT_VOICE: usize = 12;
const IDM_SHOP: usize = 13;
const IDM_SLOW: usize = 14;
const IDM_POWER_CANCEL: usize = 15;
const IDM_DROP_CANCEL: usize = 16;
// меню терминалов (двойной клик)
const IDM_TERM_HOME: usize = 20;
const IDM_TERM_ADD: usize = 21;
const IDM_TERM_REMOVE: usize = 22;
/// Проекты: IDM_PROJECT + номер в списке.
const IDM_PROJECT: usize = 100;
/// Закреплённые пункты: IDM_PIN + номер в `pins::ALL`.
const IDM_PIN: usize = 60;

/// Кадр мини-мира (дождь, снег, ветер), мс.
const WORLD_MS: u32 = 100;
/// Капли, снег и ветер — чаще, чтобы летели плавно.
const WORLD_FAST_MS: u32 = 60;
const DEMO_STEP: Duration = Duration::from_millis(3000);
/// Пока котик спрятан вместе с панелью задач, проверяем её 10 раз в секунду,
/// чтобы котик появлялся одновременно с ней.
const HIDDEN_CHECK_MS: u32 = 100;
/// Сколько проверок подряд панель должна быть закрыта, чтобы котик спрятался
/// (короткие всплывашки поверх панели не в счёт).
const COVERED_CHECKS: u8 = 2;
/// Через сколько секунд в спрятанном виде отдать картинки и память.
const FREE_AFTER_HIDDEN: Duration = Duration::from_secs(30);
/// Через сколько секунд сна отдать неиспользуемую память.
const TRIM_AFTER_SLEEP: Duration = Duration::from_secs(30);
const ANIM_HOLD: Duration = Duration::from_millis(1200);

static MAIN: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static TASKBAR_MSG: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Даёт доступ к приложению. Если оно уже занято (повторный вход в оконную
/// процедуру во время SetWindowPos, меню и т.п.), просто ничего не делает.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

// ---------------------------------------------------------------- геометрия

#[derive(Clone, Copy, PartialEq)]
struct Layout {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dpi: u32,
    /// Панель задач сверху экрана — тогда уведомление выезжает вниз.
    top_edge: bool,
    tb_top: i32,
    tb_bottom: i32,
    tb_left: i32,
    tb_right: i32,
    /// Насколько далеко влево можно утащить котика (логические пиксели).
    max_off: i32,
    /// Куда котик может отойти сам, не уходя из своей зоны панели:
    /// (min, max) сдвига от своего места, логические пиксели. None — некуда.
    room: Option<(i32, i32)>,
}

fn rect_of(h: HWND) -> Option<RECT> {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    (!h.is_null() && unsafe { GetWindowRect(h, &mut r) } != 0 && r.right > r.left).then_some(r)
}

fn child(parent: HWND, class: &str) -> HWND {
    let c = wide(class);
    unsafe { FindWindowExW(parent, null_mut(), c.as_ptr(), null()) }
}

/// `grow` — на сколько (логических пикселей) расширить котика влево,
/// чтобы фраза влезла целиком.
fn compute_layout(cfg: &Config, grow: i32, wander: i32) -> Option<Layout> {
    unsafe {
        let cls = wide("Shell_TrayWnd");
        let tb = FindWindowW(cls.as_ptr(), null());
        if tb.is_null() || IsWindowVisible(tb) == 0 {
            return None;
        }
        let r = rect_of(tb)?;
        let (tw, th) = (r.right - r.left, r.bottom - r.top);
        if tw <= th {
            return None; // вертикальная панель — не поддерживаем
        }
        // Панель целиком на своём мониторе? Автоскрытая панель уезжает за край.
        let mon = MonitorFromWindow(tb, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if mon.is_null() || GetMonitorInfoW(mon, &mut mi) == 0 {
            return None;
        }
        let m = mi.rcMonitor;
        if r.top < m.top - 1 || r.bottom > m.bottom + 1 {
            return None; // панель спрятана или выезжает
        }
        let sh = m.bottom;
        let dpi = GetDpiForWindow(tb).max(96);
        let tray_left = rect_of(child(tb, "TrayNotifyWnd"))
            .map(|t| t.left)
            .filter(|&l| l > r.left)
            .unwrap_or(r.right - px(260, dpi));
        // Где кончаются значки программ: точно — по UI Automation (фоновый
        // подсчёт), иначе по окну значков, которое в Windows 11 отстаёт.
        let icons = crate::taskbar::icons(tb);
        let min_x = match icons {
            Some(i) => i.hi + px(8, dpi),
            None => rect_of(child(tb, "ReBarWindow32"))
                .map(|t| t.right + px(8, dpi))
                .unwrap_or(r.left + px(8, dpi)),
        };
        let base_w = px(cfg.width, dpi);
        let width = px(cfg.width + grow, dpi);
        let base_right = tray_left - px(2, dpi);
        // Слева от значков (в Windows 11 они по центру) тоже есть место.
        // Котик перепрыгивает значки, а не ложится поверх них.
        let left_lo = icons.and_then(|i| i.left_end).unwrap_or(r.left) + px(8, dpi);
        let left_hi = match icons {
            Some(i) => Some(i.lo),
            None => [child(tb, "Start"), child(tb, "ReBarWindow32")]
                .into_iter()
                .filter_map(rect_of)
                .map(|t| t.left)
                .min(),
        }
        .filter(|&l| l > r.left)
        .map(|l| l - px(8, dpi))
        .filter(|&hi| hi - left_lo >= base_w);
        let want = base_right - px(cfg.offset + wander, dpi);
        // (левый край зоны, правый край зоны, правый край котика)
        let (lo, hi, right) = match left_hi {
            Some(hi) if want - base_w < min_x => {
                if want - base_w / 2 > (hi + min_x) / 2 {
                    (min_x, base_right, min_x + base_w)
                } else {
                    (left_lo, hi, want.clamp(left_lo + base_w, hi))
                }
            }
            _ => (min_x, base_right, want),
        };
        // гулять можно в правой зоне, пока котик не упрётся в значки
        let room = match left_hi {
            Some(_) if want - base_w < min_x => None,
            _ => {
                let zone = ((base_right - base_w - min_x).max(0) * 96) / dpi as i32;
                Some((-cfg.offset, zone - cfg.offset)).filter(|r| r.1 > r.0)
            }
        };
        // фразе не хватает места — котик отодвигается, сколько позволяет зона
        let mut x = (right - width).max(lo);
        if x + width > hi {
            x = (hi - width).max(lo);
        }
        let w = width.min(hi - x);
        if w < art_size(th).1 + px(4, dpi) {
            return None;
        }
        let far = if left_hi.is_some() { left_lo } else { min_x };
        let max_off = ((base_right - base_w - far).max(0) * 96) / dpi as i32;
        Some(Layout {
            x,
            y: r.top,
            w,
            h: th,
            dpi,
            top_edge: r.top <= 0 && r.bottom < sh / 2,
            tb_top: r.top,
            tb_bottom: r.bottom,
            tb_left: r.left,
            tb_right: r.right,
            max_off,
            room,
        })
    }
}

/// Закрыта ли панель другим окном (игра, видео во весь экран и т.п.).
/// Смотрим, чьё окно видно в нескольких точках панели: если хоть в одной
/// видна сама панель — она на экране. Свои окна (котик, меню) не считаем.
fn taskbar_covered(l: &Layout, me: u32) -> bool {
    let y = (l.tb_top + l.tb_bottom) / 2;
    let xs = [
        l.tb_left + px(8, l.dpi),
        l.tb_left + (l.tb_right - l.tb_left) / 3,
        l.tb_right - px(4, l.dpi),
    ];
    let mut others = 0;
    for x in xs {
        if x >= l.x && x < l.x + l.w {
            continue; // под котиком
        }
        unsafe {
            let h = WindowFromPoint(POINT { x, y });
            if h.is_null() {
                continue;
            }
            let root = GetAncestor(h, GA_ROOT);
            let mut pid = 0;
            GetWindowThreadProcessId(root, &mut pid);
            if pid == me {
                continue;
            }
            let mut cls = [0u16; 32];
            let n = GetClassNameW(root, cls.as_mut_ptr(), cls.len() as i32).max(0) as usize;
            if String::from_utf16_lossy(&cls[..n]) == "Shell_TrayWnd" {
                return false;
            }
        }
        others += 1;
    }
    others > 0
}

fn cursor() -> POINT {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    p
}

// ---------------------------------------------------------------- приложение

struct Drag {
    start_x: i32,
    start_off: i32,
    moved: bool,
    /// Когда нажали: держат дольше 0,6 с на месте — гладят.
    since: Instant,
    petted: bool,
}

/// Что делает кнопка в облачке.
#[derive(Clone, Debug, Default)]
enum BubbleAct {
    #[default]
    None,
    /// Отменить долгую работу «Перетащи на котика».
    Cancel,
    /// Открыть отчёт об ошибке после падения.
    Report(crate::crash::Last),
    /// Поставить новую версию котика.
    Update,
}

struct Bubble {
    x: i32,
    y: i32,
    born: Instant,
    life: Duration,
    steady: bool,
    /// Левый край кнопки в облачке (своими пикселями); None — кнопки нет.
    btn_x: Option<i32>,
}

struct App {
    hwnd: HWND,
    bubble_hwnd: HWND,
    state: State,
    cfg: Config,
    layout: Option<Layout>,
    visible: bool,
    light: bool,
    fonts: Option<Fonts>,
    cache: TextCache,
    anim: Anim,
    anim_since: Instant,
    tick: u32,
    interval: u32,
    surface: Option<Surface>,
    last_hash: u64,
    last_house: Instant,
    last_top: Instant,
    top_again: u8,
    drag: Option<Drag>,
    bubble: Option<Bubble>,
    bubble_surface: Option<Surface>,
    demo: Option<Instant>,
    trimmed: bool,
    /// Сколько проверок подряд панель задач закрыта другим окном.
    covered: u8,
    hidden_since: Instant,
    pid: u32,
    sprites: Option<Sprites>,
    /// Датчики живут, только пока открыт «Кошкин дом» или включён Котоглаз.
    sensors: Option<Sensors>,
    watcher: crate::watch::Watcher,
    weather: crate::weather::Service,
    /// Какая горячая клавиша Котоглаза занята нами (пусто — никакая).
    hotkey: String,
    hotkey_ok: bool,
    /// Какое сочетание занято пипеткой и «Текстом с экрана» (None — никакое).
    pick_key: Option<String>,
    ocr_key: Option<String>,
    /// Яркость колесом: когда крутили и недокрученный остаток (тачпады шлют мелко).
    wheel_at: Option<Instant>,
    wheel_acc: i32,
    /// Голос: запись, что сейчас происходит, удалось ли занять Ctrl+Alt+Пробел.
    rec: Option<crate::voice::Recorder>,
    voice: VoicePhase,
    voice_key: Option<bool>,
    /// Какое сочетание сейчас должно быть занято (None — никакое) и меняют ли его на странице.
    voice_want: Option<crate::keys::Combo>,
    voice_capture: bool,
    /// Реакции на компьютер, время и на тебя.
    mood: Mood,
    /// Был двойной клик: меню терминалов откроется, если не будет третьего.
    menu_pending: bool,
    /// Счётчик секунд: датчики для настроения меряем раз в 5 секунд.
    sense_tick: u32,
    /// Уведомление про Claude (клик ведёт к нему) или от котика.
    bubble_claude: bool,
    /// Облачко «Кошачьей недели»: клик открывает газету.
    bubble_week: bool,
    /// «Перетащи на котика»: что делаем (подпись облачка с процентами).
    drop_label: String,
    /// Облачко «Где ты живёшь?»: клик открывает страницу «Котик».
    bubble_city: bool,
    /// Облачко «Тут ошибка»: щелчок открывает список вариантов.
    bubble_doubt: bool,
    /// Что делает кнопка в облачке, если она есть.
    bubble_act: BubbleAct,
    /// Первое знакомство: какую подсказку показать следующей (0 — всё показано) и когда.
    hello: u8,
    hello_at: Instant,
    /// Когда в следующий раз спросить GitHub про новую версию.
    upd_next: Instant,
    /// Человек сам нажал «Обновить» — о неудаче сказать облачком.
    upd_asked: bool,
    /// Насколько котик сейчас расширен влево под длинную фразу (лог. пиксели).
    grow: i32,
    /// Последняя измеренная фраза: (текст, dpi, ширина).
    fit_w: (String, u32, i32),
    /// Telegram: про какой звонок пишем, сколько раз написали и когда последний раз.
    tg_ring: Option<(u64, u32, Option<Instant>)>,
    tg_wx: crate::tgweather::Watch,
    /// Telegram, важное о ПК: уже написали про батарею и про какие диски
    /// (снова — когда беда прошла и вернулась).
    tg_pc_sent: (bool, Vec<String>),
    /// Своя жизнь в простое и куда котик смотрит, пока идёт.
    life: crate::life::Life,
    flip: bool,
    /// Уборку лотка попросили из меню: сказать итог, даже если убирать было нечего.
    clean_asked: bool,
    /// «Почему тормозит?» уже ищет.
    slow_busy: bool,
}

impl App {
    /// Занимает горячую клавишу Котоглаза. Если её держит другая программа,
    /// пробуем снова раз в секунду.
    fn try_hotkey(&mut self) {
        let want = if self.cfg.toys.has(Toy::Eye) { self.cfg.overlay.hotkey.clone() } else { String::new() };
        if self.hotkey_ok && self.hotkey == want {
            return;
        }
        unsafe {
            if self.hotkey_ok {
                UnregisterHotKey(self.hwnd, HOTKEY_EYE);
            }
            self.hotkey_ok = parse_hotkey(&want).is_some_and(|(mods, vk)| {
                RegisterHotKey(self.hwnd, HOTKEY_EYE, mods as HOT_KEY_MODIFIERS | MOD_NOREPEAT, vk) != 0
            });
        }
        self.hotkey = want;
    }

    /// Сочетания пипетки и «Текста с экрана» заняты, только пока они включены.
    /// Занято другой программой — пробуем снова на следующем кадре.
    fn sync_pick_key(&mut self) {
        let hwnd = self.hwnd;
        let sync = |held: &mut Option<String>, want: Option<&String>, id: i32| unsafe {
            if held.as_ref() == want {
                return;
            }
            if held.take().is_some() {
                UnregisterHotKey(hwnd, id);
            }
            if let Some(c) = want.and_then(|w| crate::keys::Combo::parse(w)) {
                if RegisterHotKey(hwnd, id, c.mods | MOD_NOREPEAT, c.vk) != 0 {
                    *held = want.cloned();
                }
            }
        };
        let pick = self.cfg.toys.has(Toy::Picker).then_some(&self.cfg.pick_hotkey);
        let ocr = self.cfg.toys.has(Toy::Ocr).then_some(&self.cfg.ocr_hotkey);
        sync(&mut self.pick_key, pick, HOTKEY_PICK);
        sync(&mut self.ocr_key, ocr, HOTKEY_OCR);
    }

    /// Колесо мыши над котиком — яркость всех экранов.
    fn wheel(&mut self, delta: i32) {
        if !self.cfg.toys.has(Toy::Bright) {
            return;
        }
        self.wheel_acc += delta;
        let notches = self.wheel_acc / 120;
        self.wheel_acc %= 120;
        if notches == 0 {
            return;
        }
        let now = Instant::now();
        // давно не крутили — яркость могли поменять клавишами: читаем заново
        let fresh = self.wheel_at.is_none_or(|t| now.duration_since(t) > Duration::from_secs(3)) || crate::bright::known().is_none();
        self.wheel_at = Some(now);
        if fresh {
            let main = self.hwnd as isize;
            std::thread::spawn(move || {
                let v = crate::bright::read();
                crate::bright::store(v.clone());
                let msg = brightness_say(&v, notches);
                let b = Box::into_raw(Box::new(msg));
                unsafe {
                    if PostMessageW(main as HWND, WM_APP_BUBBLE, 0, b as isize) == 0 {
                        drop(Box::from_raw(b));
                    }
                }
            });
            return;
        }
        let v = crate::bright::known().unwrap_or_default();
        let (title, sub) = brightness_say(&v, notches);
        self.bubble_claude = false;
        self.show_bubble(&title, &sub, Face::Happy, 2);
        self.render(now);
    }

    /// «Текст с экрана» прочитал (или нет).
    fn read_text(&mut self, r: Result<String, String>) {
        self.bubble_claude = false;
        match r {
            Ok(t) => {
                crate::switcher::clipboard_set(&t);
                crate::mood::note(&format!("текст с экрана: {} симв.", t.chars().count()));
                self.show_bubble("Скопировал текст", &crate::ocr::preview(&t, 34), Face::Happy, 6);
            }
            Err(e) => {
                crate::mood::note(&format!("текст с экрана: {e}"));
                self.show_bubble("Не прочитал", &e, Face::Sad, 6);
            }
        }
        self.render(Instant::now());
    }

    /// Пипетка взяла цвет: код в буфер обмена, котик говорит цвет.
    fn picked(&mut self, rgb: u32) {
        let hex = crate::pick::hex(rgb);
        crate::switcher::clipboard_set(&hex);
        crate::mood::note(&format!("пипетка: {hex}"));
        self.bubble_claude = false;
        self.show_bubble(&format!("Цвет {hex}"), &format!("Скопировал · RGB {}", crate::pick::rgb_text(rgb)), Face::Happy, 6);
        self.render(Instant::now());
    }

    /// Ctrl+Alt+Пробел занят, только пока голос включён и модель скачана.
    fn voice_combo(&self) -> crate::keys::Combo {
        crate::keys::Combo::parse(&self.cfg.voice_hotkey)
            .or_else(|| crate::keys::Combo::parse(crate::config::DEFAULT_VOICE_KEY))
            .expect("клавиша по умолчанию разбирается")
    }

    /// Клавиша голоса занята, только пока голос включён, модель скачана и
    /// сочетание сейчас не меняют на странице.
    fn sync_voice_key(&mut self) {
        // голос включён, а модели нет (перезапуск посреди скачивания) — докачиваем
        if self.cfg.voice_on && crate::voice::model_state() == crate::voice::Model::Missing {
            crate::voice::download();
        }
        let want = (self.cfg.voice_on && crate::voice::model_ready() && !self.voice_capture).then(|| self.voice_combo());
        if want == self.voice_want {
            return;
        }
        self.voice_want = want;
        unsafe {
            if self.voice_key == Some(true) {
                UnregisterHotKey(self.hwnd, HOTKEY_VOICE);
            }
            self.voice_key = want.map(|c| RegisterHotKey(self.hwnd, HOTKEY_VOICE, c.mods | MOD_NOREPEAT, c.vk) != 0);
        }
        if let (Some(c), Some(ok)) = (want, self.voice_key) {
            crate::mood::note(&format!("голос: {} {}", c.text(), if ok { "занят котиком" } else { "занят другой программой" }));
        }
    }

    /// Зажали клавишу голоса — слушаем, пока не отпустят.
    fn voice_start(&mut self) {
        if self.voice != VoicePhase::Idle {
            return;
        }
        match crate::voice::Recorder::start() {
            Ok(r) => {
                self.rec = Some(r);
                self.voice = VoicePhase::Listening;
                unsafe { SetTimer(self.hwnd, T_VOICE, crate::voice::POLL.as_millis() as u32, None) };
            }
            Err(e) => self.show_bubble("Не слышу", &e, Face::Sad, 6),
        }
        self.render(Instant::now());
    }

    fn voice_tick(&mut self) {
        let vk = self.voice_combo().vk;
        let Some(rec) = self.rec.as_mut() else {
            unsafe { KillTimer(self.hwnd, T_VOICE) };
            return;
        };
        rec.poll();
        let held = unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000 != 0;
        let long = rec.started.elapsed() >= Duration::from_secs(crate::voice::MAX_SECS);
        if held && !long {
            return;
        }
        unsafe { KillTimer(self.hwnd, T_VOICE) };
        let samples = self.rec.take().map(|r| r.finish()).unwrap_or_default();
        self.voice_recognize(samples);
    }

    /// Звук записан — распознать в фоне, ответ придёт в WM_APP_VOICE.
    fn voice_recognize(&mut self, samples: Vec<f32>) {
        let prepared = match crate::voice::prepare(samples) {
            Ok(s) => s,
            Err(e) => {
                self.voice = VoicePhase::Idle;
                self.show_bubble("Не расслышал", &e, Face::Sad, 6);
                self.render(Instant::now());
                return;
            }
        };
        self.voice = VoicePhase::Thinking;
        self.render(Instant::now());
        let hwnd = self.hwnd as usize;
        std::thread::spawn(move || {
            let t = Instant::now();
            let r = crate::voice::transcribe(&prepared);
            crate::mood::note(&format!("голос: {:?} за {:.1} с", r, t.elapsed().as_secs_f32()));
            unsafe { PostMessageW(hwnd as HWND, WM_APP_VOICE, 0, Box::into_raw(Box::new(r)) as isize) };
        });
    }

    /// Распознано: это фраза для Будильника.
    fn voice_done(&mut self, r: Result<String, String>) {
        self.voice = VoicePhase::Idle;
        match r {
            Ok(text) => match add_alarm_here(self, &text) {
                Ok(it) => {
                    let now = crate::alarm::local_now();
                    let title = format!("{}: {}", it.kind.title(), it.label);
                    self.show_bubble(&title, &it.when(now), Face::Happy, 7);
                }
                Err(e) => self.show_bubble(&format!("«{text}»"), &e, Face::Alert, 8),
            },
            Err(e) => self.show_bubble("Не расслышал", &e, Face::Sad, 6),
        }
        self.render(Instant::now());
        home::alarms_changed();
    }

    fn set_interval(&mut self, ms: u32) {
        if self.interval != ms {
            self.interval = ms;
            unsafe { SetTimer(self.hwnd, T_FRAME, ms, None) };
        }
    }

    fn raise(&mut self) {
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
            crate::plate::raise();
            if self.bubble.is_some() {
                SetWindowPos(self.bubble_hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
            }
        }
        self.last_top = Instant::now();
    }

    /// Котик виден ровно тогда, когда видна панель задач: прячется вместе
    /// с автоскрытой панелью и под полноэкранными окнами. Зовётся каждый кадр.
    fn check_taskbar(&mut self, now: Instant) {
        let layout = compute_layout(&self.cfg, self.grow, self.life.wander());
        let covered = layout.as_ref().is_some_and(|l| taskbar_covered(l, self.pid));
        self.covered = if covered { self.covered.saturating_add(1) } else { 0 };
        let show = layout.is_some() && self.covered < COVERED_CHECKS;
        // значки считаем, только пока котика видно (в играх не тратим время)
        crate::taskbar::watch(show);
        if let (Some(l), true) = (&layout, show) {
            if self.fonts.as_ref().is_none_or(|f| f.dpi != l.dpi) {
                self.fonts = Some(Fonts::new(l.dpi));
                self.cache.clear();
            }
        }
        if layout != self.layout {
            self.last_hash = 0;
        }
        self.layout = layout;
        let cat_w = self.layout.map_or(0, |l| px(2, l.dpi) + art_size(l.h).1);
        crate::doubt::set_cat(self.hwnd as usize, self.bubble_hwnd as usize, show, cat_w);
        // плашка плеера стоит на панели рядом с котиком и прячется вместе с ним
        if self.cfg.toys.has(Toy::Player) {
            let spot = self.layout.filter(|_| show).map(|l| crate::plate::Spot {
                tb: RECT { left: l.tb_left, top: l.tb_top, right: l.tb_right, bottom: l.tb_bottom },
                dpi: l.dpi,
                cat: (l.x, l.w),
                light: self.light,
            });
            crate::plate::frame(spot);
        }
        if show != self.visible {
            self.visible = show;
            self.last_hash = 0;
            unsafe { ShowWindow(self.hwnd, if show { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
            if show {
                self.raise();
                self.render(now);
            } else {
                self.hide_bubble();
                // котика не видно (игра, кино на весь экран) — новости ждут
                self.mood.set_free(false, now);
                self.hidden_since = now;
                self.set_interval(HIDDEN_CHECK_MS);
            }
        }
    }

    fn housekeeping(&mut self, now: Instant) {
        self.last_house = now;
        self.light = light_taskbar();
        let show = self.visible;
        if !show && self.sprites.is_some() && now.duration_since(self.hidden_since) >= FREE_AFTER_HIDDEN {
            // Котика давно не видно — освобождаем картинки, шрифты и лишнюю память.
            self.surface = None;
            self.bubble_surface = None;
            self.fonts = None;
            self.sprites = None;
            self.cache.clear();
            trim_memory();
            self.trimmed = true;
        } else if show
            && self.anim == Anim::Sleep
            && !self.trimmed
            && now.duration_since(self.anim_since) > TRIM_AFTER_SLEEP
        {
            self.cache.clear();
            trim_memory();
            self.trimmed = true;
        }
        self.state.check_interrupts(now);
        self.state.update_tokens(now);
        self.try_hotkey();
        self.sync_pick_key();
        if show && now.duration_since(self.last_top) >= Duration::from_secs(2) {
            self.raise();
        }
    }

    /// Реакция котика поверх того, что показывает Claude.
    fn with_mood(&mut self, mut d: Display, now: Instant) -> Display {
        // пока Claude работает, котик новости откладывает (жесты — сразу)
        let free = matches!(d.anim, Anim::Idle | Anim::Sleep | Anim::Wake);
        self.mood.set_free(free, now);
        if let Some(r) = self.mood.current(now) {
            if r.user || free {
                d.anim = r.anim;
                d.line1 = r.line1.clone();
                d.line2 = r.line2.clone();
                d.accent = false;
                d.progress = None;
                d.fit = true;
                return d;
            }
        }
        d
    }

    /// Простой: котик живёт сам (гуляет, умывается, дремлет). Занят чем-то
    /// (Claude, новость, будильник, голос) — жизнь на паузе.
    fn with_life(&mut self, mut d: Display, now: Instant) -> Display {
        let free = matches!(d.anim, Anim::Idle | Anim::Sleep) && self.drag.is_none() && self.mood.current(now).is_none();
        if !free {
            self.life.pause(now);
            return d;
        }
        let ctx = crate::life::Ctx {
            away: mood::idle_secs(),
            hour: mood::Clock::now().hour,
            room: self.layout.and_then(|l| l.room),
        };
        let p = self.life.tick(now, ctx);
        d.anim = p.anim;
        if p.anim == Anim::Walk {
            self.flip = p.flip;
        }
        d
    }

    fn display(&mut self, now: Instant) -> Display {
        if let Some(start) = self.demo {
            let i = (now.duration_since(start).as_millis() / DEMO_STEP.as_millis()) as usize;
            if let Some(&anim) = Anim::ALL.get(i) {
                return Display {
                    anim,
                    line1: anim.name().to_string(),
                    line2: format!("Демо {}/{}", i + 1, Anim::ALL.len()),
                    accent: anim == Anim::Alert,
                    progress: (anim == Anim::Plan).then_some((2, 5)),
                    fit: true,
                };
            }
            self.demo = None;
        }
        let d = self.state.display(now);
        let d = self.with_mood(d, now);
        let d = self.with_ring(d);
        self.with_life(d, now)
    }

    /// Пока звенит будильник, котик на панели занят им.
    fn with_ring(&self, mut d: Display) -> Display {
        let listen = match self.voice {
            VoicePhase::Listening => Some((Anim::Headphones, "Слушаю…", "отпусти, когда скажешь")),
            VoicePhase::Thinking => Some((Anim::Think, "Разбираю…", "секунду")),
            VoicePhase::Idle => None,
        };
        if let Some((anim, l1, l2)) = listen {
            d.anim = anim;
            d.line1 = l1.into();
            d.line2 = l2.into();
            d.accent = true;
            d.progress = None;
            d.fit = true;
            return d;
        }
        let Some((_, kind, mode, title)) = crate::ring::status() else { return d };
        let (anim, line2) = match (kind, mode) {
            (_, crate::ring::Mode::Walk | crate::ring::Mode::Sit) => (Anim::Away, "Ушёл к тебе"),
            (crate::alarm::Kind::Timer, _) => (Anim::Angry, "Время вышло!"),
            (crate::alarm::Kind::Alarm, _) => (Anim::Alarm, "Будильник!"),
            (crate::alarm::Kind::Remind, _) => (Anim::Meow, "Не забудь!"),
        };
        d.anim = anim;
        d.line1 = title;
        d.line2 = line2.into();
        d.accent = true;
        d.progress = None;
        d.fit = false;
        d
    }

    /// Раз в секунду: не пора ли звенеть. Звенит по одному; разовое остаётся
    /// в списке, пока не нажмёшь «Сделал» (выключил компьютер — прозвенит потом).
    fn alarm_tick(&mut self) {
        if crate::ring::status().is_some() {
            return;
        }
        let now = crate::alarm::local_now();
        let Some(i) = self.cfg.alarms.iter().enumerate().filter(|(_, a)| a.at <= now).min_by_key(|(_, a)| a.at).map(|(i, _)| i) else {
            return;
        };
        let item = self.cfg.alarms[i].clone();
        if item.every > 0 {
            self.cfg.alarms[i].advance(now);
            self.cfg.save();
        }
        crate::mood::note(&format!("будильник: {} «{}»", item.kind.title(), item.label));
        self.ring(&item);
        home::alarms_changed();
    }

    fn ring(&mut self, item: &crate::alarm::Item) {
        let sound = self.cfg.alarm_sound && !self.mood.dnd();
        let anchor = match self.layout {
            Some(l) => crate::ring::Anchor { x: l.x, y: l.y, w: l.w, h: l.h, top_edge: l.top_edge, dpi: l.dpi, light: self.light },
            None => {
                let mut r = RECT { left: 0, top: 0, right: 1280, bottom: 720 };
                unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut r as *mut RECT as _, 0) };
                crate::ring::Anchor { x: r.right - 200, y: r.bottom, w: 190, h: 40, top_edge: false, dpi: 96, light: self.light }
            }
        };
        crate::ring::start(crate::ring::Spec {
            id: item.id,
            kind: item.kind,
            title: item.label.clone(),
            sub: item.ring_sub(),
            sound,
            anchor,
        });
        self.render(Instant::now());
    }

    /// Раз в секунду: звенит — пишем в Telegram (сразу, потом каждые 5 минут,
    /// до 6 раз). Звонок кончился без ответа (убрали, перебил другой) — убираем кнопки.
    /// Писать в Telegram сейчас: подключён, и (если просили) тебя нет за компьютером.
    fn tg_can(&self) -> bool {
        crate::telegram::ready() && (!self.cfg.tg_away || mood::idle_secs() >= TG_AWAY_SECS)
    }

    /// Claude закончил или ждёт тебя — в Telegram, с последним ответом и кнопкой «Ответить».
    fn tg_claude(&self, n: &Notice) {
        if !self.cfg.toys.has(Toy::Telegram) {
            return;
        }
        let (want, mut from) = match n {
            Notice::Done { from, .. } => (self.cfg.tg_done(), from.clone()),
            Notice::Need { from, .. } => (self.cfg.tg_need(), from.clone()),
        };
        // «ждёт тебя» без подробностей — не подставлять старый ответ из журнала
        if matches!(n, Notice::Need { .. }) && from.ask.is_empty() {
            from.transcript.clear();
        }
        // задачу или ответ дали из Telegram — ответ этого Claude туда же, всегда
        let asked = tg_asked(from.pid, &from.dir);
        if !asked && (!want || !self.tg_can()) {
            return;
        }
        if asked && !crate::telegram::ready() {
            return;
        }
        let (head, project) = match n {
            Notice::Done { project, failed: true, .. } => (format!("⚠️ {} остановился с ошибкой · {project}", from.who), project.clone()),
            Notice::Done { project, secs, .. } => (format!("✅ {} закончил · {project} · {}", from.who, fmt_secs(*secs)), project.clone()),
            Notice::Need { project, text, .. } => (format!("⏳ {text} · {project}"), project.clone()),
        };
        let can_reply = self.cfg.tg_reply() && from.pid != 0;
        // в ветке проекта отвечают просто сообщением — кнопка «Ответить» нужна только в общем чате
        let in_topics = self.cfg.tg_topics() && crate::telegram::status().topics.is_none();
        let need = match n {
            Notice::Need { text, .. } if can_reply && from.who == "Claude" => text.clone(),
            _ => String::new(),
        };
        // журнал дописывается чуть позже хука — ждём секунду в своём потоке
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1200));
            // ждёт тебя — что спрашивает; закончил — его последний ответ
            let mut body = if from.ask.is_empty() { crate::event::last_reply(&from.transcript) } else { from.ask.clone() };
            if body.chars().count() > 3000 {
                body = body.chars().take(3000).collect::<String>() + "…";
            }
            let text = if body.is_empty() { head } else { format!("{head}\n\n{body}") };
            let kb = claude_kb(&need, &from.ask, can_reply && !in_topics, from.need);
            let tag = format!("{}|{project}", from.pid);
            crate::telegram::send_project(&project, &from.dir, &text, kb, can_reply.then_some(tag.as_str()));
        });
    }

    /// Важное о компьютере — в Telegram, только критичное: батарея почти села,
    /// диск почти полный. По одному сообщению, пока беда не пройдёт.
    fn tg_pc(&mut self) {
        let said = std::mem::take(&mut self.mood.said_now);
        if said.iter().any(|s| s.0 == "flea") && self.cfg.notify && self.cfg.cat_voice && !self.mood.dnd() {
            crate::meow::play(crate::meow::Voice::Alert);
        }
        let Some(snap) = self.sensors.as_ref().map(|s| &s.snap) else { return };
        let (low, full) = pc_critical(snap);
        let mut msgs = Vec::new();
        let sent = &mut self.tg_pc_sent;
        match (&low, sent.0) {
            (Some(pct), false) => {
                sent.0 = true;
                msgs.push(format!("🔋 Батарея почти села: {pct}%
Поставь на зарядку, а то ноутбук уснёт"));
            }
            (None, true) if snap.battery.as_ref().is_none_or(|b| b.on_ac || b.percent > 15) => sent.0 = false,
            _ => {}
        }
        for (root, free) in &full {
            if !sent.1.contains(root) {
                sent.1.push(root.clone());
                msgs.push(format!("💾 Диск {root} почти полный: свободно {}
Загляни в Лоток", crate::sensors::fmt_bytes(*free)));
            }
        }
        // снова напишем, когда место освободится (больше 5 ГБ) и опять кончится
        sent.1.retain(|r| snap.disks.iter().any(|d| d.root == *r && d.free < 5 << 30));
        if msgs.is_empty() || !self.cfg.tg_pc() || !self.tg_can() {
            return;
        }
        for text in msgs {
            crate::telegram::send(&text, crate::telegram::Kb::None);
        }
    }

    /// Уборка по расписанию закончилась: облачко и, если можно, Telegram.
    fn litter_auto_done(&mut self, d: &crate::litter::Cleaned) {
        use crate::sensors::fmt_bytes;
        if d.bytes == 0 && d.moved == 0 {
            return;
        }
        let head = if d.bytes > 0 { format!("Убрал {}", fmt_bytes(d.bytes)) } else { "Прибрался".to_string() };
        if !self.mood.dnd() {
            self.bubble_claude = false;
            self.bubble_week = false;
            self.show_bubble(&head, "Лоток по расписанию", Face::Happy, 8);
        }
        if !(self.cfg.litter_tg() && self.cfg.toys.has(Toy::Telegram) && self.tg_can()) {
            return;
        }
        let mut lines = vec![format!("🧹 {head} — лоток по расписанию")];
        let junk = d.bytes - d.bin_old;
        if junk > 0 {
            lines.push(format!("• временные файлы и кэш — {}", fmt_bytes(junk)));
        }
        if d.bin_old > 0 {
            lines.push(format!("• из Корзины, что лежало там 30+ дней — {}", fmt_bytes(d.bin_old)));
        }
        if d.moved > 0 {
            lines.push(format!("• старое из «Загрузок» в Корзину — {} шт., {}", d.moved, fmt_bytes(d.moved_bytes)));
        }
        crate::telegram::send(&lines.join("\n"), crate::telegram::Kb::None);
    }

    /// Первое знакомство: три подсказки по очереди, когда ты у компьютера.
    fn hello_tick(&mut self, idle: u64, now: Instant) {
        if self.hello == 0 || now < self.hello_at || idle >= 60 || self.bubble.is_some() || self.mood.dnd() {
            return;
        }
        crate::mood::note(&format!("знакомство: подсказка {} (виден: {})", self.hello, self.visible));
        self.bubble_claude = false;
        self.bubble_week = false;
        let secs = 9;
        match self.hello {
            1 => self.show_bubble("Мяу! Теперь я живу у тебя", "Зажми на мне мышку — помурчу", Face::Happy, secs),
            2 => self.show_bubble("Правый клик по мне — меню", "Там Кошкин дом и Магазин игрушек", Face::Happy, secs),
            _ => {
                if self.cfg.city.is_none() && self.cfg.toys.has(Toy::Weather) {
                    self.show_bubble("Где ты живёшь?", "Кликни — покажу погоду над собой", Face::Happy, 14);
                    self.bubble_city = true;
                }
                self.hello = 0;
                return;
            }
        }
        self.hello += 1;
        self.hello_at = now + Duration::from_secs(secs + 2);
    }

    /// Передать настройки Мяу-свитчера его потокам.
    fn sync_switcher(&self) {
        let combo = crate::keys::Combo::parse(&self.cfg.sw_hotkey);
        let auto = crate::switcher::Auto { typos: self.cfg.sw_typos, tidy: self.cfg.sw_auto, layout: self.cfg.sw_layout_auto, ask: self.cfg.sw_ask };
        let fix = crate::keys::Combo::parse(&self.cfg.sw_fix_hotkey);
        crate::switcher::configure(self.cfg.sw_on && self.cfg.toys.has(Toy::Switch), auto, &self.cfg.sw_skip, combo, fix);
    }

    /// Погода в Telegram: утренняя сводка и «скоро дождь».
    fn tg_weather(&mut self) {
        self.tg_wx.collect();
        let d = crate::tgweather::take_sent_day();
        if d != 0 {
            self.cfg.tg_wx_day = d;
            self.cfg.save();
        }
        let soon_ok = self.tg_can();
        let c = &self.cfg;
        self.tg_wx.tick(crate::tgweather::Prefs { city: c.city.as_ref(), morning: c.tg_wx_morning(), at: c.tg_wx_at, sent_day: c.tg_wx_day, soon: c.tg_wx_rain(), soon_ok });
    }

    fn tg_tick(&mut self) {
        if !self.cfg.toys.has(Toy::Telegram) {
            return;
        }
        self.tg_pc();
        self.tg_weather();
        let ringing = crate::ring::status().filter(|s| s.0 != 0);
        if let Some((id, ..)) = self.tg_ring {
            if ringing.as_ref().map(|s| s.0) != Some(id) {
                self.tg_ring = None;
                crate::telegram::close(id, "Звонок убран");
            }
        }
        let Some((id, kind, _, title)) = ringing else { return };
        if !self.cfg.tg_on() || !crate::telegram::ready() {
            return;
        }
        let st = self.tg_ring.get_or_insert((id, 0, None));
        if st.1 >= crate::telegram::REPEATS || st.2.is_some_and(|t| t.elapsed() < crate::telegram::REPEAT_EVERY) {
            return;
        }
        // «только когда меня нет»: 15 минут без мыши и клавиатуры
        if self.cfg.tg_away && mood::idle_secs() < TG_AWAY_SECS {
            return;
        }
        let Some(item) = self.cfg.alarms.iter().find(|x| x.id == id) else { return };
        let icon = match kind {
            crate::alarm::Kind::Timer => "⏲",
            crate::alarm::Kind::Alarm => "⏰",
            crate::alarm::Kind::Remind => "🔔",
        };
        let again = if st.1 > 0 { "\n(напоминаю ещё раз)" } else { "" };
        let text = format!("{icon} {title}\n{}{again}", item.ring_sub());
        st.1 += 1;
        st.2 = Some(Instant::now());
        crate::telegram::ring(id, &text);
    }

    fn on_frame(&mut self) {
        let now = Instant::now();
        // кнопку держат на котике — гладят
        if let Some(d) = self.drag.as_mut() {
            if !d.moved && now.duration_since(d.since) >= Duration::from_millis(600) {
                d.petted = true;
                self.mood.stroke(now);
            }
        }
        self.check_taskbar(now);
        if now.duration_since(self.last_house) >= Duration::from_secs(1) {
            self.housekeeping(now);
        }
        if self.top_again > 0 && self.visible {
            self.top_again -= 1;
            self.raise();
        }
        if !self.visible {
            return;
        }
        self.tick = self.tick.wrapping_add(1);
        self.render(now);
    }

    /// Мини-мир над котиком: погода, если включена игрушка «Погода» и выбран город.
    fn world(&self) -> scene::World {
        let awake = crate::awake::is_on() && self.demo.is_none();
        // проверка тестовым котиком: CLAUDECAT_TEST_SKY=rain|downpour|storm|snow|… и «+wind»
        if let Ok(v) = std::env::var("CLAUDECAT_TEST_SKY") {
            let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
            let sky = crate::weather::sky_from_code(v.split('+').next().unwrap_or(""));
            return scene::World { sky, wind: v.contains("wind"), t: (ms % 1_000_000_000) as u32, awake };
        }
        if self.demo.is_some() || !self.cfg.toys.has(Toy::Weather) || self.cfg.city.is_none() {
            return scene::World { awake, ..Default::default() };
        }
        let Some(w) = self.weather.latest() else { return scene::World { awake, ..Default::default() } };
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        scene::World { t: (ms % 1_000_000_000) as u32, awake, ..w.world() }
    }

    fn render(&mut self, now: Instant) {
        let Some(l) = self.layout else { return };
        if !self.visible {
            return;
        }
        let world = self.world();
        let mut d = self.display(now);
        d.anim = world.dress(d.anim);
        if d.anim != self.anim {
            let urgent = matches!(d.anim, Anim::Alert | Anim::Happy | Anim::Sad | Anim::Meow | Anim::Wake)
                || self.mood.current(now).is_some()
                || matches!(self.anim, Anim::Sleep | Anim::Wake | Anim::Meow)
                || self.demo.is_some();
            if urgent || now.duration_since(self.anim_since) >= ANIM_HOLD {
                self.anim = d.anim;
                self.anim_since = now;
                self.tick = 0;
                self.trimmed = false;
            }
        }
        // дождь, снег и ветер двигаются плавно, даже когда котик спит
        let ms = if world.moving() { self.anim.frame_ms().min(if world.busy() { WORLD_FAST_MS } else { WORLD_MS }) } else { self.anim.frame_ms() };
        self.set_interval(ms);
        self.ensure_sprites(&l);
        let grow = self.grow_for(&d, &l);
        if grow != self.grow {
            self.grow = grow;
            self.layout = compute_layout(&self.cfg, grow, self.life.wander());
        }
        let Some(l) = self.layout else { return };
        let (Some(fonts), Some(sprites)) = (self.fonts.as_ref(), self.sprites.as_ref()) else { return };
        let canvas = scene::widget(&d, self.anim, self.tick, self.flip && self.anim == Anim::Walk, l.w, l.h, self.light, fonts, &mut self.cache, sprites, &world);
        let hash = canvas.hash() ^ ((l.x as u64) << 40) ^ ((l.y as u64) << 20);
        if hash == self.last_hash {
            return;
        }
        self.last_hash = hash;
        let hwnd = self.hwnd;
        if let Some(s) = ensure_surface(&mut self.surface, l.w, l.h) {
            s.load(&canvas);
            s.present(hwnd, l.x, l.y, 255);
        }
    }

    /// Сколько добавить к ширине котика, чтобы заготовленная фраза влезла.
    fn grow_for(&mut self, d: &Display, l: &Layout) -> i32 {
        let (Some(fonts), Some(sprites)) = (self.fonts.as_ref(), self.sprites.as_ref()) else { return 0 };
        if !d.fit || d.line1.is_empty() {
            return 0;
        }
        if self.fit_w.0 != d.line1 || self.fit_w.1 != l.dpi {
            self.fit_w = (d.line1.clone(), l.dpi, fonts.width(&d.line1, true));
        }
        // как в scene::widget: отступ, котик, зазор, текст, поле справа
        let need = px(2, l.dpi) + sprites.box_w + px(3, l.dpi) + self.fit_w.2 + px(4, l.dpi);
        let extra = need - px(self.cfg.width, l.dpi);
        if extra <= 0 {
            return 0;
        }
        let grow = (extra * 96 + l.dpi as i32 - 1) / l.dpi as i32;
        grow.min(MAX_WIDTH - self.cfg.width).max(0)
    }

    fn on_event(&mut self, raw: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(raw) else { return };
        let now = Instant::now();
        if v["e"] == "__demo" {
            self.demo = Some(now);
        } else if v["e"] == "__browser" {
            // расширение в браузере на связи: впервые — котик радуется
            let code = v["b"].as_str().unwrap_or("");
            if crate::browser::mark_seen(code) {
                let name = crate::browser::Browser::from_code(code).map_or("браузер", |b| b.title());
                crate::mood::note(&format!("браузер: расширение в {code} на связи"));
                self.bubble_claude = false;
                self.show_bubble("Расширение работает ✓", &format!("{name}: вижу ChatGPT, Claude и Gemini"), Face::Happy, 8);
            }
            home::browser_changed();
        } else if v["e"] == "__home" {
            let page = page_code(v["p"].as_str().unwrap_or(""));
            unsafe { PostMessageW(self.hwnd, WM_APP_HOME, page, 0) };
        } else if v["e"] == "__crash" && std::env::var_os("CLAUDECAT_DATA_DIR").is_some() {
            // только у тестового котика: проверить, что после падения он встанет и скажет
            std::thread::spawn(|| {
                crate::crash::doing("«проверка.jpg»");
                panic!("проверка падения");
            });
        } else if v["e"] == "__drop" && std::env::var_os("CLAUDECAT_DATA_DIR").is_some() {
            // только у тестового котика: «бросить» файлы без мыши (пути через |)
            let paths: Vec<std::path::PathBuf> = v["p"].as_str().unwrap_or("").split('|').filter(|s| !s.is_empty()).map(Into::into).collect();
            let msg = Box::into_raw(Box::new(paths));
            unsafe { PostMessageW(self.hwnd, WM_APP_DROP, 0, msg as isize) };
        } else if v["e"] == "__voicewav" && std::env::var_os("CLAUDECAT_DATA_DIR").is_some() {
            // только у тестового котика: распознать WAV вместо микрофона
            let b = std::fs::read(v["p"].as_str().unwrap_or("")).unwrap_or_default();
            let s: Vec<f32> = b.get(44..).unwrap_or(&[]).chunks(2).filter(|c| c.len() == 2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
            self.voice_recognize(s);
        } else {
            // без игрушки «Нейросети за работой» котик на Claude не смотрит
            if !self.cfg.toys.has(Toy::Claude) {
                return;
            }
            let ev = Ev::from_json(&v);
            // писали из Telegram — ответ пришлём, даже если он быстрый (короче «не беспокоить до N секунд»)
            if matches!(ev.e.as_str(), "Stop" | "StopFailure") && tg_asked(ev.cp, &ev.cd) {
                self.state.expect_reply(ev.cp);
            }
            let before = self.state.live(ev.cp);
            let n = self.state.apply(&ev, now);
            // ответили на компьютере или ход кончился — старые кнопки в Telegram убрать
            if let Some(b) = before {
                let after = self.state.live(ev.cp);
                if after.is_none_or(|a| a.need != b.need || (b.working && !a.working)) {
                    crate::telegram::strip_claude(ev.cp);
                }
            }
            if let Some(n) = n {
                self.notify(n);
            }
        }
        self.render(now);
    }

    fn notify(&mut self, n: Notice) {
        self.tg_claude(&n);
        if !self.cfg.notify {
            return;
        }
        // во время звонка — без звука, только облачко
        let quiet = self.mood.in_call();
        let cat = self.cfg.cat_voice;
        // котик мяукает сам или, если голос выключен, звучит сигнал Windows
        let play_sound = |voice: crate::meow::Voice, f: &str| {
            if quiet {
            } else if cat {
                crate::meow::play(voice);
            } else {
                play_sound(f);
            }
        };
        self.bubble_claude = true;
        match n {
            Notice::Done { project, secs, failed, from } => {
                let who = from.who;
                if failed {
                    play_sound(crate::meow::Voice::Sad, "Windows Notify Messaging.wav");
                    self.show_bubble(&format!("{who} остановился с ошибкой"), &project, Face::Sad, 8);
                } else {
                    play_sound(crate::meow::Voice::Happy, "Windows Notify System Generic.wav");
                    let sub = format!("{project} · {}", fmt_secs(secs));
                    self.show_bubble(&format!("{who} закончил ✓"), &sub, Face::Happy, 6);
                }
            }
            Notice::Need { project, text, from } => {
                play_sound(crate::meow::Voice::Need, "Windows Notify Messaging.wav");
                let sub = format!("{project} · {} ждёт тебя", from.who);
                self.show_bubble(&text, &sub, Face::Alert, 12);
            }
        }
    }

    /// Кадры котика под текущую высоту панели (пересобираются при смене DPI).
    fn ensure_sprites(&mut self, l: &Layout) {
        let unit = art_size(l.h).0;
        let fh = scene::face_h(l.dpi);
        if self.sprites.as_ref().is_none_or(|s| s.unit != unit || s.face_h != fh) {
            self.sprites = Some(Sprites::new(unit, fh));
        }
    }

    /// Кот на клавиатуре: Home — компьютер не засыпает, End — как обычно.
    fn set_awake(&mut self, on: bool) {
        if !self.cfg.toys.has(Toy::Keyboard) || crate::awake::is_on() == on {
            return;
        }
        crate::awake::keep_awake(on);
        crate::mood::note(if on { "кот на клавиатуре: не засыпать" } else { "кот на клавиатуре: как обычно" });
        self.bubble_claude = false;
        if on {
            self.show_bubble("Лёг на клавиатуру", "Компьютер не уснёт. End — слезу", Face::Happy, 4);
        } else {
            self.show_bubble("Слез с клавиатуры", "Компьютер засыпает как обычно", Face::Happy, 3);
        }
        self.render(Instant::now());
    }

    fn show_bubble(&mut self, title: &str, sub: &str, face: Face, secs: u64) {
        self.show_bubble_btn(title, sub, face, secs, None);
    }

    /// Облачко с кнопкой справа (`button` — её надпись).
    fn show_bubble_btn(&mut self, title: &str, sub: &str, face: Face, secs: u64, button: Option<&str>) {
        self.bubble_city = false;
        self.bubble_doubt = false;
        self.bubble_act = BubbleAct::None;
        let (Some(l), true) = (self.layout, self.visible) else { return };
        self.ensure_sprites(&l);
        let (Some(fonts), Some(sprites)) = (self.fonts.as_ref(), self.sprites.as_ref()) else { return };
        // заголовок и подпись целиком: облачко расширяется под них (до 580)
        let face_w = sprites.frame(face.key(), 0).map_or(0, |i| i.w);
        let btn_w = button.map_or(0, |b| scene::bubble_button_w(b, fonts) + px(10, l.dpi));
        let need = px(24, l.dpi) + face_w + fonts.width(title, true).max(fonts.width(sub, false)) + px(12, l.dpi) + btn_w;
        let w = need.clamp(px(260, l.dpi), px(580, l.dpi) + btn_w);
        let h = px(56, l.dpi);
        let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        let x = (l.x + l.w - w).min(sw - w - px(8, l.dpi)).max(px(8, l.dpi));
        let y = if l.top_edge { l.tb_bottom + px(10, l.dpi) } else { l.tb_top - h - px(10, l.dpi) };
        let canvas = scene::bubble(title, sub, face, w, h, self.light, fonts, &mut self.cache, sprites, button);
        let btn_x = button.map(|b| w - scene::bubble_button_w(b, fonts) - px(10, l.dpi));
        if let Some(s) = ensure_surface(&mut self.bubble_surface, w, h) {
            s.load(&canvas);
        } else {
            return;
        }
        self.bubble = Some(Bubble { x, y, born: Instant::now(), life: Duration::from_secs(secs), steady: false, btn_x });
        unsafe {
            ShowWindow(self.bubble_hwnd, SW_SHOWNOACTIVATE);
            SetTimer(self.hwnd, T_BUBBLE, 15, None);
        }
        self.on_bubble_tick();
        self.raise();
    }

    fn hide_bubble(&mut self) {
        if self.bubble.take().is_some() {
            unsafe {
                ShowWindow(self.bubble_hwnd, SW_HIDE);
                KillTimer(self.hwnd, T_BUBBLE);
            }
        }
    }

    fn on_bubble_tick(&mut self) {
        let Some(b) = self.bubble.as_mut() else {
            unsafe { KillTimer(self.hwnd, T_BUBBLE) };
            return;
        };
        let slide = Duration::from_millis(240);
        let age = b.born.elapsed();
        let k = if age < slide {
            age.as_secs_f32() / slide.as_secs_f32()
        } else if age < b.life {
            1.0
        } else if age < b.life + slide {
            1.0 - (age - b.life).as_secs_f32() / slide.as_secs_f32()
        } else {
            self.hide_bubble();
            return;
        };
        let steady = k >= 1.0;
        if steady != b.steady {
            b.steady = steady;
            unsafe { SetTimer(self.hwnd, T_BUBBLE, if steady { 250 } else { 15 }, None) };
        }
        let e = 1.0 - (1.0 - k).powi(3);
        let Some(l) = self.layout else { return };
        let shift = ((1.0 - e) * px(18, l.dpi) as f32) as i32;
        let y = if l.top_edge { b.y - shift } else { b.y + shift };
        if let Some(s) = &self.bubble_surface {
            s.present(self.bubble_hwnd, b.x, y, (e * 255.0) as u8);
        }
    }

    /// Открывает cmd с Claude Code в папке `dir` (None — обычный терминал).
    fn open_claude(&self, dir: Option<&str>) {
        let dir = match dir {
            Some(d) => d.to_string(),
            None if self.cfg.start_dir.is_empty() => std::env::var("USERPROFILE").unwrap_or_default(),
            None => self.cfg.start_dir.clone(),
        };
        crate::win::refresh_path();
        // «claude» → полный путь к exe: не зависим от PATH консоли.
        let command = match self.cfg.command.trim().split_once(' ') {
            _ if self.cfg.command.trim().eq_ignore_ascii_case("claude") => crate::win::find_claude()
                .map(|p| format!("\"{}\"", p.display()))
                .unwrap_or_else(|| self.cfg.command.clone()),
            Some((first, rest)) if first.eq_ignore_ascii_case("claude") => crate::win::find_claude()
                .map(|p| format!("\"{}\" {}", p.display(), rest))
                .unwrap_or_else(|| self.cfg.command.clone()),
            _ => self.cfg.command.clone(),
        };
        let cmd = format!("cmd.exe /k {}", command);
        spawn(&cmd, (!dir.is_empty()).then_some(dir.as_str()), CREATE_NEW_CONSOLE);
    }

    /// Claude Code в папке проекта сразу с задачей (из Telegram).
    fn open_claude_task(&self, dir: &str, task: &str) -> bool {
        crate::win::refresh_path();
        let exe = crate::win::find_claude().map_or_else(|| "claude".to_string(), |p| format!("\"{}\"", p.display()));
        // задача идёт через переменную окружения: cmd подставит её один раз и не
        // станет разбирать & | < > внутри кавычек; свои кавычки меняем на '
        let task: String = task.chars().map(|c| match c {
            '"' => '\'',
            '\r' | '\n' | '\t' => ' ',
            c => c,
        }).collect();
        std::env::set_var("CLAUDECAT_TASK", task.trim());
        // внешние кавычки cmd /k снимет сам
        let ok = spawn(&format!("cmd.exe /k \"{exe} \"%CLAUDECAT_TASK%\"\""), Some(dir), CREATE_NEW_CONSOLE);
        std::env::remove_var("CLAUDECAT_TASK");
        ok
    }

    fn relayout(&mut self) {
        self.layout = compute_layout(&self.cfg, self.grow, self.life.wander());
        self.last_hash = 0;
        self.render(Instant::now());
    }

    fn drag_start(&mut self) {
        // третий клик сразу после двойного — это тычки, а не меню терминалов
        if self.menu_pending {
            self.menu_pending = false;
            unsafe { KillTimer(self.hwnd, T_DBL) };
        }
        // котик отошёл погулять — его место теперь там, где он стоит
        let max = self.layout.map_or(i32::MAX, |l| l.max_off.max(0));
        self.cfg.offset = (self.cfg.offset + self.life.wander()).clamp(0, max);
        self.life.settle();
        self.life.poke(Instant::now());
        self.drag = Some(Drag { start_x: cursor().x, start_off: self.cfg.offset, moved: false, since: Instant::now(), petted: false });
        unsafe { SetCapture(self.hwnd) };
    }

    fn drag_move(&mut self) {
        let Some(l) = self.layout else { return };
        let Some(d) = self.drag.as_mut() else {
            // мышь водит над котиком — гладит
            let now = Instant::now();
            let c = cursor();
            self.mood.on_hover(c.x, c.y, art_size(l.h).1, now);
            if self.mood.current(now).is_some() {
                self.render(now);
            }
            return;
        };
        let dx = cursor().x - d.start_x;
        if dx.abs() > px(4, l.dpi) && !d.moved {
            d.moved = true;
            let now = Instant::now();
            self.mood.on_drag(now);
            self.render(now);
            return;
        }
        if d.moved {
            let off = (d.start_off - dx * 96 / l.dpi as i32).clamp(0, l.max_off.max(0));
            if off != self.cfg.offset {
                self.cfg.offset = off;
                self.relayout();
            }
        }
    }

    fn drag_end(&mut self) {
        if let Some(d) = self.drag.take() {
            if d.moved {
                self.mood.on_drop(Instant::now());
                self.cfg.save();
            } else if d.petted {
                // гладили — никуда не переключаемся
            } else {
                let now = Instant::now();
                // котик принёс газету — открываем её
                if self.mood.take_news(now) {
                    self.bubble_week = false;
                    unsafe { PostMessageW(self.hwnd, WM_APP_HOME, 12, 0) };
                    self.render(now);
                    return;
                }
                // Клик по котику — к окну Claude, которое ждёт тебя (или последнему).
                if let Some(h) = self.claude_window() {
                    focus_window(h);
                }
                if !self.mood.on_poke(now) {
                    self.state.meow(now);
                }
                self.render(now);
            }
        }
    }

    /// Окно самой важной живой сессии Claude Code.
    fn claude_window(&self) -> Option<HWND> {
        self.state
            .windows(Instant::now())
            .into_iter()
            .map(|h| h as HWND)
            .find(|&h| unsafe { IsWindow(h) != 0 })
    }

    fn menu_command(&mut self, cmd: usize) {
        match cmd {
            IDM_NOTIFY => {
                self.cfg.notify = !self.cfg.notify;
                self.cfg.save();
            }
            IDM_CAT_VOICE => {
                self.cfg.cat_voice = !self.cfg.cat_voice;
                self.cfg.save();
                if self.cfg.cat_voice {
                    crate::meow::play(crate::meow::Voice::Happy);
                }
            }
            IDM_AUTOSTART => set_autostart(!autostart_enabled()),
            IDM_CHATTY => {
                self.cfg.chatty = (self.cfg.chatty + 1) % 3;
                self.mood.chatty = self.cfg.chatty;
                self.cfg.save();
            }
            IDM_RESET => {
                self.cfg.offset = 0;
                self.life.settle();
                self.cfg.save();
                self.relayout();
            }
            IDM_DEMO => {
                self.demo = Some(Instant::now());
                self.render(Instant::now());
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------- WinAPI

unsafe fn show_menu(hwnd: HWND) {
    let Some(notify) = with_app(|a| a.cfg.notify) else {
        return;
    };
    let (place, dpi) = menu_place();
    let (eye_on, eye_key, eye, claude, dbl, toys) = with_app(|a| {
        (a.cfg.overlay.on, a.cfg.overlay.hotkey.clone(), a.cfg.toys.has(Toy::Eye), a.cfg.toys.has(Toy::Claude), a.cfg.dbl_term, a.cfg.toys.count())
    })
    .unwrap_or_default();
    let pinned = with_app(|a| pin_items(a)).unwrap_or_default();
    let shop_hint = if toys == 0 { String::new() } else { format!("включено {toys}") };
    let mut items = Vec::new();
    if let Some((p, clock)) = crate::remote::pending() {
        items.push(menu::Item::new(IDM_POWER_CANCEL, &format!("Отменить {}", p.noun())).hint(&clock).icon("x"));
        items.push(menu::Item::sep());
    }
    if crate::drop::busy() && !crate::drop::stopped() {
        let label = with_app(|a| a.drop_label.clone()).unwrap_or_default();
        items.push(menu::Item::new(IDM_DROP_CANCEL, "Отменить").hint(&label).icon("x"));
        items.push(menu::Item::sep());
    }
    items.push(menu::Item::new(IDM_HOME, "Кошкин дом").hint(if dbl { "" } else { "2× клик" }).icon("logo"));
    if eye {
        items.push(menu::Item::new(IDM_EYE, "Котоглаз").checked(eye_on).hint(&eye_key).icon("eye"));
    }
    items.push(menu::Item::new(IDM_SHOP, "Магазин игрушек").hint(&shop_hint).icon("shop"));
    if with_app(|a| a.cfg.toys.has(Toy::Fleas)).unwrap_or(false) {
        items.push(menu::Item::new(IDM_SLOW, "Почему тормозит?").icon("slow"));
    }
    if claude {
        items.push(menu::Item::new(IDM_OPEN, "Открыть терминал…").hint(if dbl { "2× клик" } else { "" }).icon("term"));
    }
    if !pinned.is_empty() {
        items.push(menu::Item::sep());
        items.extend(pinned);
    }
    items.extend([
        menu::Item::sep(),
        menu::Item::new(IDM_NOTIFY, "Без звука").checked(!notify).icon("mute"),
        menu::Item::new(IDM_RESET, "Вернуть на место").icon("reset"),
        menu::Item::sep(),
        menu::Item::new(IDM_EXIT, "Выход").icon("power"),
    ]);
    let Some(cmd) = menu::show(items, place, dpi) else { return };
    if cmd == IDM_EXIT {
        DestroyWindow(hwnd);
    } else if cmd == IDM_OPEN {
        show_terminals();
    } else if cmd == IDM_SHOP {
        home::open(Some(home::Page::Shop));
    } else if cmd == IDM_HOME {
        home::open(None);
    } else if cmd == IDM_EYE {
        change_overlay(|o| o.on = !o.on);
    } else if cmd == IDM_SLOW {
        why_slow(hwnd);
    } else if cmd == IDM_POWER_CANCEL {
        crate::remote::cancel_power("на компьютере");
    } else if cmd == IDM_DROP_CANCEL {
        cancel_drop();
    } else if let Some(pin) = cmd.checked_sub(IDM_PIN).and_then(|i| crate::pins::ALL.get(i)) {
        run_pin(hwnd, pin);
    } else {
        with_app(|a| a.menu_command(cmd));
    }
}

/// Самообновление продвинулось: обновить страницу, сказать о новой версии (один раз).
fn upgrade_changed(found: bool) {
    use crate::upgrade::Stage;
    home::upgrade_changed();
    match crate::upgrade::stage() {
        Stage::Avail(rel) if found => {
            with_app(|a| {
                if a.cfg.upd_seen == rel.version {
                    return;
                }
                a.cfg.upd_seen = rel.version.clone();
                a.cfg.save();
                a.bubble_claude = false;
                a.show_bubble_btn(&format!("Вышел новый котик {}", rel.version), &format!("У тебя {}", crate::upgrade::current()), Face::Happy, 60, Some("Обновить"));
                a.bubble_act = BubbleAct::Update;
            });
        }
        Stage::Installing => {
            with_app(|a| {
                a.bubble_claude = false;
                a.show_bubble("Обновляюсь…", "Вернусь через пару секунд", Face::Happy, 30);
            });
        }
        Stage::Failed(e) if with_app(|a| a.upd_asked).unwrap_or(false) => {
            with_app(|a| {
                a.upd_asked = false;
                a.show_bubble("Не обновился", &e, Face::Alert, 8);
            });
        }
        _ => {}
    }
}

/// Поставить новую версию (кнопка в облачке или на странице «Котик»).
fn start_update() {
    with_app(|a| {
        a.upd_asked = true;
        a.bubble_claude = false;
        a.show_bubble("Скачиваю новую версию…", "Это минута, не больше", Face::Happy, 60);
        crate::upgrade::install(a.hwnd as usize, WM_APP_UPGRADE);
    });
}

/// Для страницы «Котик»: проверить сейчас, поставить, включить или выключить проверку.
pub(crate) fn upgrade_cmd(i: u8) {
    match i {
        0 => {
            with_app(|a| crate::upgrade::check(a.hwnd as usize, WM_APP_UPGRADE));
        }
        1 => start_update(),
        2 => {
            with_app(|a| {
                a.cfg.upd_auto = !a.cfg.upd_auto;
                a.cfg.save();
            });
        }
        _ => crate::win::open_uri(crate::upgrade::PAGE),
    }
    home::upgrade_changed();
}

pub(crate) fn upgrade_auto() -> bool {
    with_app(|a| a.cfg.upd_auto).unwrap_or(true)
}

/// «Отмена» долгой работы «Перетащи на котика».
fn cancel_drop() {
    crate::drop::cancel();
    crate::mood::note("перетащи: отмена");
    with_app(|a| {
        a.bubble_claude = false;
        a.show_bubble("Отменяю…", "Убираю недоделанное", Face::Alert, 30);
    });
}

/// «Почему тормозит?»: котик ищет виновника в фоне, итог — облачко-меню.
unsafe fn why_slow(hwnd: HWND) {
    if with_app(|a| std::mem::replace(&mut a.slow_busy, true)).unwrap_or(true) {
        return;
    }
    with_app(|a| {
        a.bubble_claude = false;
        a.show_bubble("Смотрю, кто тормозит…", "Процессор, память, диск, видеокарта", Face::Happy, 8);
    });
    crate::slow::start(hwnd, WM_APP_SLOW);
}

/// Что нашёл «Почему тормозит?»: сообщение и кнопка, что сделать.
unsafe fn slow_found(hwnd: HWND, found: Vec<crate::slow::Finding>) {
    use crate::slow::Fix;
    with_app(|a| {
        a.slow_busy = false;
        a.hide_bubble();
    });
    let (place, dpi) = menu_place();
    let mut items = Vec::new();
    let mut fixes = Vec::new();
    for (i, f) in found.iter().enumerate() {
        if i > 0 {
            items.push(menu::Item::sep());
        }
        items.push(menu::Item::info(&f.title));
        if !f.sub.is_empty() {
            items.push(menu::Item::new(1, &f.sub).enabled(false));
        }
        match &f.fix {
            Fix::None => {}
            Fix::Close { name, .. } => {
                items.push(menu::Item::new(100 + i, &format!("Закрыть {name}")).hint("как крестиком"));
                fixes.push(i);
            }
            Fix::Balanced => {
                items.push(menu::Item::new(100 + i, "Включить обычный режим"));
                fixes.push(i);
            }
        }
    }
    items.push(menu::Item::sep());
    items.push(menu::Item::new(2, if fixes.is_empty() { "Понятно" } else { "Не надо" }));
    let Some(cmd) = menu::show(items, place, dpi) else { return };
    let Some(f) = cmd.checked_sub(100).and_then(|i| found.get(i)) else { return };
    match f.fix.clone() {
        Fix::Balanced => {
            let ok = crate::slow::set_balanced();
            with_app(|a| {
                a.bubble_claude = false;
                if ok {
                    a.show_bubble("Включил обычный режим", "Схема питания «Сбалансированная»", Face::Happy, 5);
                } else {
                    a.show_bubble("Не смог переключить", "Windows не дала поменять схему питания", Face::Alert, 5);
                }
            });
        }
        Fix::Close { name, pids } => {
            crate::mood::note(&format!("тормозит: закрываю {name}"));
            let main = hwnd as usize;
            std::thread::spawn(move || {
                let msg = match crate::slow::close(&pids) {
                    crate::slow::Closed::Yes => (format!("Закрыл {name}"), "Должно полегчать".to_string()),
                    crate::slow::Closed::Asking => (format!("{name} что-то спрашивает"), "Наверное, сохранить ли — ответь ей".to_string()),
                    crate::slow::Closed::No => (format!("Не смог закрыть {name}"), "Она запущена от администратора — закрой её сам".to_string()),
                };
                let b = Box::into_raw(Box::new(msg));
                if PostMessageW(main as HWND, WM_APP_BUBBLE, 0, b as isize) == 0 {
                    drop(Box::from_raw(b));
                }
            });
        }
        Fix::None => {}
    }
}

/// Закреплённые пункты для меню котика.
/// Значок закреплённого пункта в меню котика.
fn pin_icon(code: &str) -> &'static str {
    match code {
        "fleas" => "flea",
        "switch" => "keys",
        "weather" => "bright",
        "updates" => "upd",
        "tips" => "news",
        "week" => "cal",
        "ears" => "sound",
        c => ["meter", "alarm", "litter", "picker", "ocr", "keyboard", "health", "tg"].into_iter().find(|k| *k == c).unwrap_or("paw"),
    }
}

fn pin_items(a: &App) -> Vec<menu::Item> {
    use crate::pins::Act;
    crate::pins::visible(&a.cfg.pins, |t| a.cfg.toys.has(t))
        .into_iter()
        .map(|p| {
            let i = crate::pins::ALL.iter().position(|x| x.code == p.code).unwrap_or(0);
            let item = menu::Item::new(IDM_PIN + i, p.label).icon(pin_icon(p.code));
            match p.act {
                Act::Picker => item.hint(&combo_text(&a.cfg.pick_hotkey)),
                Act::Ocr => item.hint(&combo_text(&a.cfg.ocr_hotkey)),
                Act::Awake => item.checked(crate::awake::is_on()),
                Act::Switch => item.checked(a.cfg.sw_on),
                Act::Mute if crate::audio::system_muted() == Some(true) => item.hint("выключен"),
                Act::Clean => match crate::litter::latest().map(|r| r.junk()).filter(|&b| b > 0) {
                    Some(b) => item.hint(&crate::sensors::fmt_bytes(b)),
                    None => item,
                },
                _ => item,
            }
        })
        .collect()
}

/// Выполняет закреплённый пункт.
unsafe fn run_pin(hwnd: HWND, pin: &crate::pins::Pin) {
    use crate::pins::Act;
    crate::mood::note(&format!("меню: {}", pin.code));
    match pin.act {
        Act::Page(p) => home::open(Some(p)),
        Act::Picker => crate::pick::start(hwnd, WM_APP_PICK, crate::pick::Mode::Color),
        Act::Ocr => crate::pick::start(hwnd, WM_APP_PICK, crate::pick::Mode::Area),
        Act::Mute => crate::pins::press_mute(),
        Act::Switch => {
            let on = with_app(|a| !a.cfg.sw_on).unwrap_or(true);
            sw_set_on(on);
            with_app(|a| {
                a.bubble_claude = false;
                if on {
                    a.show_bubble("Мяу-свитчер включён", "Набрал не в той раскладке — Tab исправит", Face::Happy, 4);
                } else {
                    a.show_bubble("Мяу-свитчер выключен", "Раскладку не трогаю", Face::Happy, 3);
                }
            });
        }
        Act::Awake => {
            with_app(|a| a.set_awake(!crate::awake::is_on()));
        }
        Act::Clean => {
            crate::litter::clean_now();
            with_app(|a| {
                a.clean_asked = true;
                a.bubble_claude = false;
                a.show_bubble("Убираю лоток…", "Временные файлы, отчёты о сбоях, остатки установщиков", Face::Happy, 4);
            });
        }
        Act::Weather => {
            with_app(|a| {
                a.bubble_claude = false;
                let city = a.cfg.city.as_ref().map(|c| c.name.clone());
                match (a.weather.latest(), city) {
                    (Some(w), city) => {
                        let mut sub = format!("ветер {} км/ч", w.wind.round() as i32);
                        if let Some(c) = city {
                            sub = format!("{c} · {sub}");
                        }
                        if w.rain() && !w.storm() {
                            sub.push_str(" · возьми зонт");
                        }
                        a.show_bubble(&w.line(), &sub, Face::Happy, 6);
                    }
                    (None, None) => {
                        a.show_bubble("Где ты живёшь?", "Кликни — выберу город", Face::Happy, 8);
                        a.bubble_city = true;
                    }
                    (None, Some(_)) => a.show_bubble("Погода ещё не пришла", "Нет интернета или сайт молчит", Face::Alert, 4),
                }
            });
        }
    }
}

/// Вид «Кошкина дома»: тема, цвет, порядок разделов.
pub(crate) fn home_look() -> (u8, u8, Vec<String>) {
    with_app(|a| (a.cfg.home_theme, a.cfg.home_accent, a.cfg.home_order.clone())).unwrap_or_default()
}

pub(crate) fn set_home_look(theme: u8, accent: u8, order: Vec<String>) {
    with_app(|a| {
        a.cfg.home_theme = theme.min(2);
        a.cfg.home_accent = accent.min(4);
        a.cfg.home_order = order;
        a.cfg.save();
    });
}

/// Закреплённое в меню (для «Кошкина дома»).
pub(crate) fn pins() -> Vec<String> {
    with_app(|a| a.cfg.pins.clone()).unwrap_or_default()
}

/// Закрепить или открепить пункт. Ошибка — котик говорит её облачком.
pub(crate) fn toggle_pin(code: &str) -> Result<bool, String> {
    with_app(|a| {
        let toys = a.cfg.toys.clone();
        let r = crate::pins::toggle(&mut a.cfg.pins, code, |t| toys.has(t));
        match &r {
            Ok(_) => a.cfg.save(),
            Err(e) => {
                a.bubble_claude = false;
                a.show_bubble("Меню уже полное", e, Face::Alert, 5);
            }
        }
        r
    })
    .unwrap_or(Err("Котик не запущен".into()))
}

/// Проводник не может удалить файл — его держит программа. Котик говорит кто
/// и предлагает закрыть её как крестиком или показать её окно.
unsafe fn file_in_use(f: crate::inuse::Found) {
    let dialog = f.dialog as HWND;
    if IsWindow(dialog) == 0 {
        return;
    }
    let file = std::path::Path::new(&f.file).file_name().map_or(f.file.clone(), |n| n.to_string_lossy().into_owned());
    let names: Vec<&str> = f.holders.iter().map(|h| h.name.as_str()).collect();
    with_app(|a| {
        a.bubble_claude = false;
        a.show_bubble(&format!("Файл держит {}", names.join(", ")), &file, Face::Alert, 8);
        a.render(Instant::now());
    });
    // Проводник сам себя не закроет — его держатель только называем.
    let (shell, holders): (Vec<_>, Vec<_>) = f.holders.iter().cloned().partition(|h| crate::win::process_name(h.pid).eq_ignore_ascii_case("explorer.exe"));
    let mut items = vec![menu::Item::new(1, &format!("«{file}» держит {}", names.join(", "))).enabled(false), menu::Item::sep()];
    if !shell.is_empty() {
        items.push(menu::Item::new(1, "Его держит сам Проводник").hint("Alt+P — область просмотра").enabled(false));
    }
    if !holders.is_empty() {
        let who: Vec<&str> = holders.iter().map(|h| h.name.as_str()).collect();
        items.push(menu::Item::new(10, &format!("Закрыть {}", who.join(" и "))).hint("несохранённое пропадёт"));
    }
    items.push(menu::Item::sep());
    items.push(menu::Item::new(2, "Не надо"));
    let mut r: RECT = std::mem::zeroed();
    GetWindowRect(dialog, &mut r);
    let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(dialog).max(96);
    if menu::popup(items, r.right + px(8, dpi), r.top, dpi) != Some(10) {
        return;
    }
    let who = holders.iter().map(|h| h.name.as_str()).collect::<Vec<_>>().join(", ");
    crate::mood::note(&format!("файл занят: закрываю {who}"));
    let main = with_app(|a| a.hwnd as usize).unwrap_or(0);
    std::thread::spawn(move || {
        // сначала как крестиком; кто не закрылся за 4 с (спросил «Точно?»,
        // окно спрятано, окна нет вовсе) — закрываем, как в Блохах
        for h in &holders {
            crate::inuse::close_politely(h.pid);
        }
        for _ in 0..20 {
            if holders.iter().all(|h| !crate::inuse::alive(h.pid)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let left: Vec<u32> = holders.iter().filter(|h| crate::inuse::alive(h.pid)).map(|h| h.pid).collect();
        if !left.is_empty() {
            crate::fleas::kill(&left);
            std::thread::sleep(Duration::from_millis(500));
        }
        let stuck: Vec<&str> = holders.iter().filter(|h| crate::inuse::alive(h.pid)).map(|h| h.name.as_str()).collect();
        let msg = if stuck.is_empty() {
            (format!("Закрыл {who}"), "Теперь нажми «Повторить попытку»".to_string())
        } else {
            crate::mood::note(&format!("файл занят: не закрылся {}", stuck.join(", ")));
            (format!("Не смог закрыть {}", stuck.join(", ")), "Она запущена от администратора — закрой её сам".to_string())
        };
        let b = Box::into_raw(Box::new(msg));
        if PostMessageW(main as HWND, WM_APP_BUBBLE, 0, b as isize) == 0 {
            drop(Box::from_raw(b));
        }
    });
}

/// Крутанули колесо на `notches` щелчков: ставим яркость, что сказать котику.
fn brightness_say(v: &[crate::bright::Screen], notches: i32) -> (String, String) {
    let Some(cur) = crate::bright::average(v) else {
        return ("Яркость не меняется".into(), "Монитор не отвечает: включи DDC/CI в его меню".into());
    };
    let to = crate::bright::step(cur, notches);
    crate::bright::set_all(to);
    let sub = if v.len() == 1 { v[0].name.clone() } else { format!("Все экраны: {}", v.len()) };
    (format!("Яркость {to}%"), sub)
}

/// Меню котика — облачко-мысль над его головой, выше панели задач
/// (так оно не перекрывает котика). Если котик сейчас не на панели — у курсора.
fn menu_place() -> (menu::Place, u32) {
    let l = with_app(|a| a.layout).flatten();
    match l {
        Some(l) => {
            let cat_x = l.x + px(2, l.dpi) + art_size(l.h).1 / 2;
            let edge = if l.top_edge { l.tb_bottom } else { l.tb_top };
            (menu::Place::Thought { cat_x, edge, top_edge: l.top_edge }, l.dpi)
        }
        None => {
            let pt = cursor();
            (menu::Place::At(pt.x, pt.y), 96)
        }
    }
}

/// Меню двойного клика: обычный терминал или терминал одного из проектов.
unsafe fn show_terminals() {
    // список перечитываем с диска: его можно поправить в config.json, не перезапуская котика
    let projects = Config::load().projects;
    let Some(start_dir) = with_app(|a| {
        a.cfg.projects = projects.clone();
        a.cfg.start_dir.clone()
    }) else {
        return;
    };
    let home = if start_dir.is_empty() { "домашняя папка".to_string() } else { short_path(&start_dir, 34) };
    let mut items = vec![menu::Item::new(IDM_TERM_HOME, "Обычный терминал").hint(&home).icon("term")];
    if !projects.is_empty() {
        items.push(menu::Item::sep());
        for (i, p) in projects.iter().enumerate() {
            let exists = std::path::Path::new(&p.path).is_dir();
            let hint = if exists { short_path(&p.path, 34) } else { "папки нет".to_string() };
            items.push(menu::Item::new(IDM_PROJECT + i, &p.name).hint(&hint).enabled(exists).icon("folder"));
        }
    }
    items.push(menu::Item::sep());
    items.push(menu::Item::new(IDM_TERM_ADD, "Добавить проект…").icon("plus"));
    if !projects.is_empty() {
        items.push(menu::Item::new(IDM_TERM_REMOVE, "Убрать проект…").icon("minus"));
    }
    let (place, dpi) = menu_place();
    let Some(cmd) = menu::show(items, place, dpi) else { return };
    match cmd {
        IDM_TERM_HOME => {
            with_app(|a| a.open_claude(None));
        }
        IDM_TERM_ADD => add_project(projects.last().map(|p| p.path.as_str())),
        IDM_TERM_REMOVE => remove_project(&projects),
        c if c >= IDM_PROJECT => {
            if let Some(p) = projects.get(c - IDM_PROJECT) {
                with_app(|a| a.open_claude(Some(&p.path)));
            }
        }
        _ => {}
    }
}

/// Выбор папки → проект в списке → сразу открываем его терминал.
fn add_project(near: Option<&str>) {
    // диалог открываем рядом с последним проектом (обычно все проекты в одной папке)
    let parent = near.and_then(|p| std::path::Path::new(p).parent()).and_then(|p| p.to_str());
    // вне with_app: пока открыт диалог, котик продолжает жить
    let Some(path) = pick_folder("Папка проекта", "Добавить", parent) else { return };
    with_app(|a| {
        a.cfg.projects = Config::load().projects;
        if a.cfg.add_project(&path) {
            a.cfg.save();
        }
        a.open_claude(Some(&path));
    });
}

unsafe fn remove_project(projects: &[crate::config::Project]) {
    let mut items = vec![menu::Item::new(1, "Какой проект убрать из списка?").enabled(false), menu::Item::sep()];
    for (i, p) in projects.iter().enumerate() {
        items.push(menu::Item::new(IDM_PROJECT + i, &p.name).hint(&short_path(&p.path, 34)));
    }
    let (place, dpi) = menu_place();
    let Some(cmd) = menu::show(items, place, dpi) else { return };
    let Some(gone) = cmd.checked_sub(IDM_PROJECT).and_then(|i| projects.get(i)) else { return };
    // сама папка проекта не трогается, только запись в config.json
    with_app(|a| {
        a.cfg.projects = Config::load().projects;
        a.cfg.projects.retain(|p| !p.path.eq_ignore_ascii_case(&gone.path));
        a.cfg.save();
    });
}

/// Принимать брошенные файлы (игрушка «Перетащи на котика»).
fn accept_drops(hwnd: HWND, on: bool) {
    use windows_sys::Win32::UI::Shell::DragAcceptFiles;
    unsafe { DragAcceptFiles(hwnd, on as i32) };
}

/// Пути брошенных файлов.
unsafe fn dropped(h: windows_sys::Win32::UI::Shell::HDROP) -> Vec<std::path::PathBuf> {
    use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW};
    let n = DragQueryFileW(h, u32::MAX, null_mut(), 0);
    let mut out = Vec::new();
    for i in 0..n.min(200) {
        let len = DragQueryFileW(h, i, null_mut(), 0);
        let mut buf = vec![0u16; len as usize + 1];
        DragQueryFileW(h, i, buf.as_mut_ptr(), buf.len() as u32);
        out.push(std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])));
    }
    DragFinish(h);
    out
}

const IDM_DROP: usize = 300;

/// Бросили файлы на котика: меню того, что он сможет с ними сделать.
unsafe fn show_drop_menu(paths: Vec<std::path::PathBuf>) {
    if paths.is_empty() || !crate::toys::on(Toy::Drop) {
        return;
    }
    if crate::drop::busy() || DROP_SCAN.load(Ordering::Relaxed) {
        with_app(|a| a.show_bubble("Погоди, я ещё занят", "Доделываю прошлое", Face::Alert, 4));
        return;
    }
    let tg = crate::toys::on(Toy::Telegram) && crate::telegram::ready();
    // папку для Telegram надо измерить, а большая меряется минуту-другую: в фоне,
    // чтобы котик не замер
    if tg && paths.iter().any(|p| p.is_dir()) {
        DROP_SCAN.store(true, Ordering::Relaxed);
        let name = paths[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        with_app(|a| {
            a.bubble_claude = false;
            a.show_bubble("Смотрю, что в папке…", &short_path(&name, 30), Face::Happy, 120);
        });
        let main = MAIN.load(Ordering::Relaxed) as usize;
        std::thread::spawn(move || {
            let acts = crate::drop::actions(&paths, true);
            let msg = Box::into_raw(Box::new((paths, acts)));
            unsafe { PostMessageW(main as HWND, WM_APP_DROPREADY, 0, msg as isize) };
        });
        return;
    }
    let acts = crate::drop::actions(&paths, tg);
    drop_menu(paths, acts);
}

/// Папку для «Перетащи» сейчас меряют в фоне.
static DROP_SCAN: AtomicBool = AtomicBool::new(false);

type DropActs = Vec<(crate::drop::Act, String, String)>;

unsafe fn drop_menu(paths: Vec<std::path::PathBuf>, acts: DropActs) {
    let what = match paths.as_slice() {
        [one] => short_path(&one.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), 30),
        many => format!("{} шт.", many.len()),
    };
    if acts.is_empty() {
        let sub = if crate::toys::on(Toy::Telegram) { "Подключи Telegram — отправлю туда" } else { "С такими файлами пока ничего не умею" };
        with_app(|a| {
            a.bubble_claude = false;
            a.show_bubble(&format!("Не знаю, что делать с {what}"), sub, Face::Alert, 6);
        });
        return;
    }
    let mut items = vec![menu::Item::info(&what), menu::Item::sep()];
    for (i, (_, label, hint)) in acts.iter().enumerate() {
        let mut it = menu::Item::new(IDM_DROP + i, label);
        if !hint.is_empty() {
            it = it.hint(hint);
        }
        items.push(it);
    }
    let (place, dpi) = menu_place();
    let Some(cmd) = menu::show(items, place, dpi) else { return };
    let Some(&(act, ref label, _)) = cmd.checked_sub(IDM_DROP).and_then(|i| acts.get(i)) else { return };
    let busy = match act {
        crate::drop::Act::Telegram => "Отправляю в Telegram…",
        crate::drop::Act::VideoTelegram => "Сжимаю для Telegram…",
        crate::drop::Act::Media(_) => "Перекодирую, это не быстро…",
        _ => "Делаю…",
    };
    with_app(|a| {
        a.bubble_claude = false;
        a.drop_label = label.clone();
        a.show_bubble_btn(busy, label, Face::Happy, 3600, Some("Отмена"));
        a.bubble_act = BubbleAct::Cancel;
    });
    crate::drop::start(act, paths);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let main = MAIN.load(Ordering::Relaxed) as HWND;
    let is_bubble = hwnd != main;
    match msg {
        WM_TIMER => {
            match wp {
                T_FRAME => with_app(|a| a.on_frame()),
                T_BUBBLE => with_app(|a| a.on_bubble_tick()),
                T_SENSORS => {
                    sensors_tick();
                    None
                }
                T_VOICE => with_app(|a| a.voice_tick()),
                T_EYE_RETRY => {
                    if try_change_overlay(|o| o.on = !o.on) {
                        KillTimer(hwnd, T_EYE_RETRY);
                    }
                    None
                }
                T_DBL => {
                    KillTimer(hwnd, T_DBL);
                    if with_app(|a| std::mem::take(&mut a.menu_pending)).unwrap_or(false) {
                        if crate::toys::on(Toy::Claude) && dbl_term() {
                            show_terminals();
                        } else {
                            home::open(None);
                        }
                    }
                    None
                }
                _ => None,
            };
            return 0;
        }
        WM_COPYDATA => {
            let cds = &*(lp as *const COPYDATASTRUCT);
            if cds.dwData == COPYDATA_MAGIC && !cds.lpData.is_null() {
                let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                let s = String::from_utf8_lossy(bytes).into_owned();
                with_app(|a| a.on_event(&s));
            }
            return 1;
        }
        WM_APP_DROP => {
            let paths = *Box::from_raw(lp as *mut Vec<std::path::PathBuf>);
            show_drop_menu(paths);
            return 0;
        }
        WM_DROPFILES => {
            let paths = dropped(wp as _);
            show_drop_menu(paths);
            return 0;
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        // котик кричал про ошибку: щелчок по нему (или по этому облачку) — список вариантов
        WM_LBUTTONDOWN if crate::doubt::on_cat() && (!is_bubble || with_app(|a| a.bubble_doubt) == Some(true)) => {
            with_app(|a| {
                if a.bubble_doubt {
                    a.hide_bubble();
                }
            });
            crate::switcher::open_doubts();
            return 0;
        }
        WM_LBUTTONDOWN => {
            if is_bubble {
                // «Отмена» в облачке долгой работы
                let x = (lp & 0xFFFF) as i16 as i32;
                let act = with_app(|a| {
                    let on = a.bubble.as_ref().and_then(|b| b.btn_x).is_some_and(|bx| x >= bx);
                    if on { std::mem::take(&mut a.bubble_act) } else { BubbleAct::None }
                })
                .unwrap_or_default();
                match act {
                    BubbleAct::None => {}
                    BubbleAct::Cancel => {
                        if crate::drop::busy() {
                            cancel_drop();
                        }
                        return 0;
                    }
                    BubbleAct::Report(last) => {
                        with_app(|a| a.hide_bubble());
                        crate::crash::send_report(&last);
                        return 0;
                    }
                    BubbleAct::Update => {
                        with_app(|a| a.hide_bubble());
                        start_update();
                        return 0;
                    }
                }
                // клик по уведомлению — переходим к этому Claude
                if let Some(h) = with_app(|a| {
                    a.hide_bubble();
                    if a.bubble_week {
                        a.bubble_week = false;
                        a.mood.take_news(Instant::now());
                        PostMessageW(a.hwnd, WM_APP_HOME, 12, 0);
                        return None;
                    }
                    if std::mem::take(&mut a.bubble_city) {
                        PostMessageW(a.hwnd, WM_APP_HOME, 2, 0);
                        return None;
                    }
                    if a.bubble_claude { a.claude_window() } else { None }
                })
                .flatten()
                {
                    focus_window(h);
                }
            } else {
                with_app(|a| a.drag_start());
            }
            return 0;
        }
        WM_MOUSEMOVE => {
            with_app(|a| a.drag_move());
            return 0;
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            with_app(|a| a.drag_end());
            return 0;
        }
        WM_LBUTTONDBLCLK if !is_bubble => {
            // второй клик тоже тычок; меню — если третьего не будет
            with_app(|a| {
                let now = Instant::now();
                if a.mood.on_poke(now) {
                    a.render(now);
                } else {
                    a.menu_pending = true;
                    SetTimer(hwnd, T_DBL, GetDoubleClickTime(), None);
                }
            });
            return 0;
        }
        WM_MOUSEWHEEL if !is_bubble => {
            let delta = ((wp >> 16) & 0xFFFF) as i16 as i32;
            with_app(|a| a.wheel(delta));
            return 0;
        }
        WM_RBUTTONUP if !is_bubble => {
            show_menu(hwnd);
            return 0;
        }
        WM_APP_HOME => {
            home::open(match wp {
                1 => Some(home::Page::Ears),
                2 => Some(home::Page::Cat),
                3 => Some(home::Page::Fleas),
                4 => Some(home::Page::Litter),
                5 => Some(home::Page::Alarm),
                6 => Some(home::Page::Tg),
                7 => Some(home::Page::Switch),
                8 => Some(home::Page::Tips),
                9 => Some(home::Page::Updates),
                10 => Some(home::Page::Shop),
                11 => Some(home::Page::Health),
                12 => Some(home::Page::Week),
                13 => Some(home::Page::Tools),
                14 => Some(home::Page::Player),
                _ => None,
            });
            return 0;
        }
        // вставили или вынули флешку, подключили или отключили зарядку — смотрим сразу
        0x0219 /* WM_DEVICECHANGE */ if !is_bubble && (wp == 0x8000 || wp == 0x8004) => {
            with_app(|a| {
                if let Some(s) = a.sensors.as_mut() {
                    s.refresh_disks();
                }
                a.sense_tick = 4;
            });
            sensors_now();
            return 1;
        }
        0x0218 /* WM_POWERBROADCAST */ if !is_bubble && wp == 0x000A => {
            with_app(|a| a.sense_tick = 4);
            sensors_now();
            return 1;
        }
        WM_APP_SENSORS => {
            sensors_tick();
            return 0;
        }
        WM_HOTKEY if wp as i32 == HOTKEY_VOICE => {
            with_app(|a| a.voice_start());
            return 0;
        }
        WM_APP_SWITCH => {
            with_app(|a| {
                let now = Instant::now();
                if wp == crate::switcher::NOTE_DOUBT || wp == crate::switcher::NOTE_DONE {
                    // долгая работа с кнопкой «Отмена» важнее: число на котике всё равно видно
                    if a.bubble.as_ref().is_some_and(|b| b.btn_x.is_some()) {
                        return;
                    }
                    let t = crate::switcher::doubt_text();
                    a.bubble_claude = false;
                    a.bubble_week = false;
                    if wp == crate::switcher::NOTE_DONE {
                        a.show_bubble("Готово!", &t, Face::Happy, 3);
                    } else if crate::doubt::on_cat() {
                        a.show_bubble(&format!("Мяу! Тут ошибка: «{t}»"), "Не знаю, как поправить. Нажми на меня", Face::Alert, 7);
                        a.bubble_doubt = true;
                    }
                    a.render(now);
                    return;
                }
                if wp == crate::switcher::NOTE_PAW {
                    a.mood.fire("layout", "Tab — исправлю".into(), now);
                } else {
                    // опечатки — не на каждую правку: у «typofix» перерыв полторы минуты
                    a.mood.fire(if wp == crate::switcher::NOTE_TYPO { "typofix" } else { "layoutfix" }, String::new(), now);
                    if a.cfg.toys.has(Toy::Week) {
                        crate::week::bump_fix();
                    }
                }
                a.render(now);
            });
            return 0;
        }
        WM_APP_AWAKE => {
            with_app(|a| a.set_awake(wp == 1));
            return 0;
        }
        WM_APP_BUBBLE => {
            let m = Box::from_raw(lp as *mut (String, String));
            with_app(|a| {
                a.bubble_claude = false;
                a.show_bubble(&m.0, &m.1, Face::Happy, 6);
                a.render(Instant::now());
            });
            return 0;
        }
        WM_APP_INUSE => {
            let f = Box::from_raw(lp as *mut crate::inuse::Found);
            if crate::toys::on(Toy::InUse) {
                file_in_use(*f);
            }
            return 0;
        }
        WM_APP_TG => {
            let inc = Box::from_raw(lp as *mut crate::telegram::Incoming);
            tg_incoming(*inc);
            return 0;
        }
        WM_APP_DROPREADY => {
            let (paths, acts) = *Box::from_raw(lp as *mut (Vec<std::path::PathBuf>, DropActs));
            DROP_SCAN.store(false, Ordering::Relaxed);
            with_app(|a| a.hide_bubble());
            drop_menu(paths, acts);
            return 0;
        }
        WM_APP_TGASK => {
            tg_ask_owner();
            return 0;
        }
        WM_APP_UPGRADE => {
            upgrade_changed(wp == 1);
            return 0;
        }
        WM_APP_VOICE => {
            let r = Box::from_raw(lp as *mut Result<String, String>);
            with_app(|a| a.voice_done(*r));
            return 0;
        }
        WM_HOTKEY if wp as i32 == HOTKEY_PICK => {
            if crate::toys::on(Toy::Picker) {
                crate::pick::start(hwnd, WM_APP_PICK, crate::pick::Mode::Color);
            }
            return 0;
        }
        WM_HOTKEY if wp as i32 == HOTKEY_OCR => {
            if crate::toys::on(Toy::Ocr) {
                crate::pick::start(hwnd, WM_APP_PICK, crate::pick::Mode::Area);
            }
            return 0;
        }
        WM_APP_SLOW => {
            let found = Box::from_raw(lp as *mut Vec<crate::slow::Finding>);
            slow_found(hwnd, *found);
            return 0;
        }
        WM_APP_PICK => {
            if wp & crate::pick::PICKED != 0 {
                with_app(|a| a.picked((wp & 0xFF_FFFF) as u32));
            } else if wp & crate::pick::AREA != 0 {
                let r = Box::from_raw(lp as *mut Result<String, String>);
                with_app(|a| a.read_text(*r));
            }
            return 0;
        }
        WM_HOTKEY if wp as i32 == HOTKEY_EYE => {
            if !try_change_overlay(|o| o.on = !o.on) {
                SetTimer(hwnd, T_EYE_RETRY, 150, None);
            }
            return 0;
        }
        WM_APP_FG => {
            with_app(|a| {
                a.check_taskbar(Instant::now());
                if a.visible {
                    a.raise();
                    a.top_again = 2;
                }
            });
            return 0;
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            with_app(|a| a.last_house = Instant::now() - Duration::from_secs(5));
        }
        WM_DESTROY if !is_bubble => {
            crate::week::flush();
            PostQuitMessage(0);
            return 0;
        }
        m if m != 0 && m == TASKBAR_MSG.load(Ordering::Relaxed) => {
            // Проводник перезапустился — пересчитываем положение.
            with_app(|a| a.last_house = Instant::now() - Duration::from_secs(5));
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

unsafe extern "system" fn on_foreground(
    _h: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _obj: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let main = MAIN.load(Ordering::Relaxed) as HWND;
    if !main.is_null() {
        PostMessageW(main, WM_APP_FG, 0, 0);
    }
}

/// Раз в секунду: замер датчиков для «Кошкина дома» и Котоглаза.
/// Если ни то ни другое не нужно, датчики выключены и ничего не меряется.
fn sensors_tick() {
    let open = home::is_open();
    let got = with_app(|a| {
        let now = Instant::now();
        a.sense_tick = a.sense_tick.wrapping_add(1);
        let slow = a.sense_tick % 5 == 0;
        let live = open || a.cfg.overlay.on;
        // часы и «ты здесь?» — каждую секунду, это почти бесплатно
        let (clock, idle, online) = (Clock::now(), mood::idle_secs(), mood::online());
        a.alarm_tick();
        a.tg_tick();
        // новая версия котика: через 2 минуты после запуска, потом раз в сутки
        if now >= a.upd_next {
            a.upd_next = now + Duration::from_secs(24 * 3600);
            if a.cfg.upd_auto && crate::upgrade::installed() {
                crate::upgrade::check(a.hwnd as usize, WM_APP_UPGRADE);
            }
        }
        // в игре и в кино на весь экран лапка не нужна
        crate::switcher::set_game(a.mood.dnd() && !a.mood.in_call());
        // модель докачалась — занимаем клавишу
        a.sync_voice_key();
        let mut alerts = vec![a.mood.on_clock(clock, idle, now), a.mood.on_net(online, now)];
        // «Кошачья неделя»: счётчики раз в секунду; перехват клавиш и мыши нужен ей и без свитчера
        let week = a.cfg.toys.has(Toy::Week);
        crate::switcher::set_counting(week);
        if week {
            crate::week::tick(idle);
        }
        // «Перетащи на котика»: ход долгой работы и итог
        if let Some(p) = crate::drop::take_progress() {
            a.bubble_claude = false;
            a.bubble_week = false;
            let label = a.drop_label.clone();
            let stage = crate::drop::stage();
            let stage = if stage.is_empty() { "Делаю".to_string() } else { stage };
            if !crate::drop::stopped() {
                a.show_bubble_btn(&format!("{stage}… {p}%"), &label, Face::Happy, 3600, Some("Отмена"));
                a.bubble_act = BubbleAct::Cancel;
            }
        }
        if let Some(d) = crate::drop::take_done() {
            if let Some(t) = &d.copy {
                crate::switcher::clipboard_set(t);
            }
            if let Some(p) = &d.reveal {
                crate::fleas::reveal(&p.to_string_lossy());
            }
            a.bubble_claude = false;
            a.bubble_week = false;
            a.show_bubble(&d.text, &d.sub, if d.ok { Face::Happy } else { Face::Sad }, if d.ok { 6 } else { 10 });
        }
        // лоток: итог уборки — в счётчик и «Чистота!»
        if let Some(d) = crate::litter::take_news() {
            a.cfg.litter_total += d.bytes;
            if d.auto {
                a.cfg.litter_auto_got = d.bytes;
            }
            a.cfg.save();
            if week {
                crate::week::bump_cleaned(d.bytes);
            }
            if d.auto {
                a.litter_auto_done(&d);
            } else if d.bytes > 0 {
                alerts.push(a.mood.fire("cleaned", crate::sensors::fmt_bytes(d.bytes), now));
            } else if a.clean_asked {
                a.bubble_claude = false;
                a.show_bubble("Лоток и так чистый", "Убирать нечего", Face::Happy, 4);
            }
            a.clean_asked = false;
        }
        // погода: спрашиваем раз в полчаса в фоне, смотрим на неё раз в 5 секунд
        if slow {
            let city = a.cfg.city.as_ref().filter(|_| a.cfg.toys.has(Toy::Weather));
            a.weather.tick(city, online);
            if let (Some(w), Some(c)) = (a.weather.latest(), city) {
                alerts.push(a.mood.on_weather(&w, &c.name, clock, idle, now));
            }
            // «блохи»: фоновый осмотр раз в минуту
            if let Some(r) = crate::fleas::latest() {
                if week {
                    crate::week::on_fleas(&r);
                }
                if a.cfg.toys.has(Toy::Fleas) {
                    let sus: Vec<(String, String)> = r.progs.iter().filter(|p| p.suspicious).map(|p| (p.path.clone(), p.name.clone())).collect();
                    alerts.push(a.mood.on_fleas(&sus, now));
                }
            }
            // «Кошачья неделя»: вечером факт, в выбранный день — газета. Только когда ты здесь.
            if week && idle < 60 && !a.mood.dnd() && a.bubble.is_none() {
                if crate::week::take_news(clock.weekday) {
                    a.mood.fire("news", "Кликни — открою".into(), now);
                    a.bubble_claude = false;
                    a.show_bubble("Кошачья неделя готова", "Кликни — открою газету", Face::Happy, 12);
                    a.bubble_week = true;
                } else if let Some(f) = crate::week::take_fact() {
                    a.bubble_claude = false;
                    a.show_bubble(&f, "Факт дня · кликни — вся неделя", Face::Happy, 14);
                    a.bubble_week = true;
                }
            }
            // «Здоровье ПК»: проверка раз в 6 часов, о новой беде — один раз
            if a.cfg.toys.has(Toy::Health) {
                crate::health::scan_if_old();
                let new = crate::health::take_new();
                if let Some(first) = new.first() {
                    let more = if new.len() > 1 { format!(" и ещё {}", new.len() - 1) } else { String::new() };
                    alerts.push(a.mood.fire("health", format!("{}{more}", first.title), now));
                }
            }
            // «Лоток переполнен!»: от 1 ГБ — раз в неделю, от 5 ГБ — раз в день; только когда ты здесь
            if let Some(r) = crate::litter::latest().filter(|_| a.cfg.toys.has(Toy::Litter)) {
                let junk = r.junk();
                let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                // по расписанию: первый подсчёт уже был (через 2 мин после запуска), не в игре
                let every = a.cfg.litter_auto as u64 * 86400;
                if every > 0 && unix.saturating_sub(a.cfg.litter_auto_at) >= every && !a.mood.dnd() && !crate::litter::busy() {
                    a.cfg.litter_auto_at = unix;
                    a.cfg.save();
                    crate::litter::auto_now(a.cfg.litter_old_dl);
                }
                if crate::litter::nag_due(junk, unix.saturating_sub(a.cfg.litter_nag)) && idle < 60 && !a.mood.dnd() && !home::is_open() {
                    a.cfg.litter_nag = unix;
                    a.cfg.save();
                    alerts.push(a.mood.fire("litter", format!("{} мусора", crate::sensors::fmt_bytes(junk)), now));
                }
            }
        }
        a.hello_tick(idle, now);
        // игра, звонок, зависание, установка, кино — раз в 2 секунды
        if a.sense_tick % 2 == 0 {
            let world = a.watcher.look();
            alerts.push(a.mood.on_world(&world, now));
        }
        let mut out = None;
        if live || slow {
            let s = a.sensors.get_or_insert_with(Sensors::new);
            s.sample();
            if slow {
                let snap = s.snap.clone();
                if week {
                    crate::week::on_snapshot(&snap, idle < 60);
                }
                alerts.push(a.mood.on_snapshot(&snap, now));
                alerts.push(a.mood.on_download(mood::newest_download(), now));
            }
            let s = a.sensors.as_ref().unwrap();
            out = Some((s.snap.clone(), s.history.clone(), a.cfg.overlay.clone(), live));
        }
        if let Some(al) = alerts.into_iter().flatten().next() {
            let claude_bubble = a.bubble.is_some() && a.bubble_claude;
            if a.cfg.notify && !claude_bubble {
                a.bubble_claude = false;
                let face = if al.sad { Face::Sad } else { Face::Alert };
                if !a.mood.dnd() {
                    if a.cfg.cat_voice {
                        let birthday = al.title.contains("рожден") || al.title.contains("Праздник") || al.title.contains("Ура");
                        crate::meow::play(if birthday {
                            crate::meow::Voice::Happy
                        } else if al.sad {
                            crate::meow::Voice::Sad
                        } else {
                            crate::meow::Voice::Alert
                        });
                    } else {
                        play_sound("Windows Notify Messaging.wav");
                    }
                }
                a.show_bubble(&al.title, &al.sub, face, 8);
            }
        }
        if a.mood.current(now).is_some() {
            a.render(now);
        }
        out
    })
    .flatten();
    match got {
        Some((snap, hist, eye, true)) => {
            overlay::update(&eye, &snap);
            if open {
                home::update(&snap, &hist);
            }
        }
        Some((_, _, eye, false)) if !eye.on => overlay::hide(),
        _ => {}
    }
}

/// Ответ на звонок: «Сделал» или «Отложить на 10 минут».
pub(crate) fn alarm_answer(id: u64, ans: crate::ring::Answer) {
    with_app(|a| {
        let now = crate::alarm::local_now();
        if let Some(i) = a.cfg.alarms.iter().position(|x| x.id == id) {
            let it = a.cfg.alarms[i].clone();
            match (ans, it.every > 0) {
                (crate::ring::Answer::Done, false) => {
                    a.cfg.alarms.remove(i);
                }
                (crate::ring::Answer::Done, true) => {}
                // разовое — просто позже; повтор — отдельной разовой копией
                (crate::ring::Answer::Snooze, false) => {
                    a.cfg.alarms[i].at = now + 600;
                    a.cfg.alarms[i].span = 600;
                }
                (crate::ring::Answer::Snooze, true) => {
                    let id = next_alarm_id(&a.cfg.alarms);
                    a.cfg.alarms.push(crate::alarm::Item { id, kind: it.kind, label: it.label, at: now + 600, every: 0, span: 600 });
                }
            }
            a.cfg.save();
        }
        if a.tg_ring.is_some_and(|r| r.0 == id) {
            a.tg_ring = None;
            let note = match ans {
                crate::ring::Answer::Done => "✅ Сделал".to_string(),
                crate::ring::Answer::Snooze => format!("💤 Отложил до {}", crate::alarm::hm(now + 600)),
            };
            crate::telegram::close(id, &note);
        }
        crate::mood::note(&format!("будильник: ответ {ans:?}"));
        a.render(Instant::now());
    });
    home::alarms_changed();
}

fn next_alarm_id(list: &[crate::alarm::Item]) -> u64 {
    list.iter().map(|x| x.id).max().unwrap_or(0) + 1
}

/// Будильники и звенеть ли со звуком (для страницы «Будильник»).
pub(crate) fn alarm_state() -> Option<(Vec<crate::alarm::Item>, bool)> {
    with_app(|a| (a.cfg.alarms.clone(), a.cfg.alarm_sound))
}

/// Добавить по фразе. Возвращает, что получилось, или почему не понял.
pub(crate) fn add_alarm(text: &str) -> Result<crate::alarm::Item, String> {
    with_app(|a| add_alarm_here(a, text)).unwrap_or_else(|| Err("Котик не запущен".to_string()))
}

fn add_alarm_here(a: &mut App, text: &str) -> Result<crate::alarm::Item, String> {
    let p = crate::alarm::parse(text, crate::alarm::local_now())?;
    let item = crate::alarm::Item { id: next_alarm_id(&a.cfg.alarms), kind: p.kind, label: p.label, at: p.at, every: p.every, span: p.span };
    a.cfg.alarms.push(item.clone());
    a.cfg.save();
    crate::mood::note(&format!("будильник: добавлен «{text}» → {:?}", item.kind));
    Ok(item)
}

/// Голос для страницы «Будильник»: включён ли и удалось ли занять клавишу.
pub(crate) fn voice_state() -> Option<(bool, Option<bool>, crate::keys::Combo)> {
    with_app(|a| (a.cfg.voice_on, a.voice_key, a.voice_combo()))
}

/// Страница меняет сочетание: пока ждём новое, своё отпускаем (иначе нажатие запустит запись).
pub(crate) fn voice_capture(on: bool) {
    with_app(|a| {
        a.voice_capture = on;
        a.sync_voice_key();
    });
}

/// Новое сочетание для голоса. Проверяем, что Windows даст его занять;
/// не дала — остаётся старое.
pub(crate) fn set_voice_hotkey(c: crate::keys::Combo) -> Result<(), String> {
    with_app(|a| {
        // это сочетание котик и так уже держит
        let mine = a.voice_want == Some(c) && a.voice_key == Some(true);
        let ok = mine || unsafe {
            if RegisterHotKey(a.hwnd, HOTKEY_PROBE, c.mods | MOD_NOREPEAT, c.vk) != 0 {
                UnregisterHotKey(a.hwnd, HOTKEY_PROBE);
                true
            } else {
                false
            }
        };
        if !ok {
            return Err(format!("{} уже занято другой программой — выбери другое", c.text()));
        }
        a.cfg.voice_hotkey = c.code();
        a.cfg.save();
        // отпустить старое и занять новое (если голос включён)
        if a.voice_key == Some(true) {
            unsafe { UnregisterHotKey(a.hwnd, HOTKEY_VOICE) };
        }
        a.voice_key = None;
        a.voice_want = None;
        a.sync_voice_key();
        crate::mood::note(&format!("голос: новое сочетание {}", c.text()));
        Ok(())
    })
    .unwrap_or_else(|| Err("Котик не запущен".into()))
}

/// Сочетание Котоглаза — чтобы голос его не занял.
pub(crate) fn eye_combo() -> Option<crate::keys::Combo> {
    with_app(|a| crate::keys::Combo::parse(&a.cfg.overlay.hotkey)).flatten()
}

/// Включить или выключить голос. Включили, а модели нет — качаем.
pub(crate) fn set_voice(on: bool) {
    with_app(|a| {
        a.cfg.voice_on = on;
        a.cfg.save();
        if on {
            crate::voice::download();
        }
        a.sync_voice_key();
    });
}

pub(crate) fn remove_alarm(id: u64) {
    with_app(|a| {
        a.cfg.alarms.retain(|x| x.id != id);
        a.cfg.save();
        if crate::ring::status().is_some_and(|s| s.0 == id) {
            crate::ring::stop();
            a.render(Instant::now());
        }
    });
}

/// Отложить на `secs` секунд. У таймера растёт и длительность — кольцо не переполняется.
pub(crate) fn postpone_alarm(id: u64, secs: i64) {
    with_app(|a| {
        if let Some(x) = a.cfg.alarms.iter_mut().find(|x| x.id == id) {
            x.at += secs;
            if x.kind == crate::alarm::Kind::Timer {
                x.span += secs;
            }
            a.cfg.save();
        }
    });
}

pub(crate) fn set_alarm_sound(on: bool) {
    with_app(|a| {
        a.cfg.alarm_sound = on;
        a.cfg.save();
    });
}

/// «Проба»: позвонить прямо сейчас, ничего не добавляя в список.
pub(crate) fn test_ring(kind: crate::alarm::Kind) {
    with_app(|a| {
        let now = crate::alarm::local_now();
        let (label, span, every) = match kind {
            crate::alarm::Kind::Timer => ("Чай заварился", 300, 0),
            crate::alarm::Kind::Alarm => ("Созвон", 0, 0),
            crate::alarm::Kind::Remind => ("Попить воды", 0, 3600),
        };
        // id 0 — пробный, ответ на него ничего не меняет
        a.ring(&crate::alarm::Item { id: 0, kind, label: label.into(), at: now, every, span });
    });
}

// ---------------------------------------------------------------- Telegram

const TG_HELLO: &str = "Мяу! Я котик с твоего компьютера.\n\nКогда зазвонит таймер, будильник или напоминание, напишу сюда и буду повторять, пока не нажмёшь «Сделал».\n\nМожно написать мне фразу — поставлю на компьютере:\n• через 20 мин чай\n• в 18:00 созвон\n• каждый час вода\n• завтра в 9 позвонить\n\nНапиши «погода» — расскажу, что на улице сегодня; утром пришлю сам (время: «погода в 7:30»).\n\n🐾 Пульт (кнопка внизу или /menu) — скриншот, звук, буфер обмена, ссылка на компьютере, «Почему тормозит?», выключить.\nПришлёшь ссылку — открою её на компьютере.\n\n/list — что стоит.\n/claude <проект> <задача> — Claude Code возьмётся за задачу на компьютере.\n\nНапишешь задачу обычными словами — спрошу «Отправить Claude?» и открою его на компьютере.\nВопросы Claude приходят с кнопками: ответить можно прямо отсюда.";

/// Кнопки под сообщением Claude: «Да / Нет» на разрешение, «Одобрить» план,
/// варианты вопроса — цифрой; «Ответить» — в общем чате. `no` — номер вопроса:
/// кнопка сработает, только пока Claude ждёт ответа именно на него.
fn claude_kb(need: &str, ask: &str, reply: bool, no: u64) -> crate::telegram::Kb {
    let b = |t: &str, d: &str| (t.to_string(), format!("{d}:{no}"));
    let mut rows: Vec<Vec<(String, String)>> = Vec::new();
    match need {
        "Нужно разрешение" => rows.push(vec![b("✅ Да", "c:1"), b("❌ Нет", "c:e")]),
        "Ждёт одобрения плана" => rows.push(vec![b("✅ Одобрить", "c:1"), b("✏️ Доработать", "c:e")]),
        "Задал тебе вопрос" => {
            for (n, label) in question_options(ask) {
                let t: String = format!("{n}. {label}").chars().take(48).collect();
                rows.push(vec![(t, format!("c:{n}:{no}"))]);
            }
        }
        _ => {}
    }
    if reply {
        rows.push(vec![("✍️ Ответить".into(), "r".into())]);
    }
    if rows.is_empty() {
        crate::telegram::Kb::None
    } else {
        crate::telegram::Kb::Rows(rows)
    }
}

/// Варианты одного вопроса («1. SQLite»). Вопросов несколько — кнопок нет:
/// цифра выберет ответ только в первом.
fn question_options(ask: &str) -> Vec<(u32, String)> {
    let mut opts = Vec::new();
    let mut questions = 0;
    for l in ask.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match l.split_once(". ").and_then(|(n, t)| Some((n.parse::<u32>().ok()?, t))) {
            Some((n, t)) if (1..=9).contains(&n) && n as usize == opts.len() + 1 => opts.push((n, t.to_string())),
            _ => questions += 1,
        }
    }
    if questions == 1 { opts } else { Vec::new() }
}

/// Кто написал боту /start и ждёт «Да, это я» на компьютере: чат, имя.
static TG_PENDING: std::sync::Mutex<Option<(i64, String)>> = std::sync::Mutex::new(None);

fn lock_pending() -> std::sync::MutexGuard<'static, Option<(i64, String)>> {
    TG_PENDING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Спросить у человека за компьютером: этот чат — его?
unsafe fn tg_ask_owner() {
    use crate::telegram::{self as tg, Kb};
    let Some((chat, name)) = lock_pending().take() else { return };
    if with_app(|a| a.cfg.tg_chat != 0).unwrap_or(true) {
        return;
    }
    crate::meow::play(crate::meow::Voice::Alert);
    let who = if name.is_empty() { "без имени".to_string() } else { format!("«{name}»") };
    let items = vec![
        menu::Item::info("Telegram: это ты?"),
        menu::Item::info(&format!("Боту написал {who}")),
        menu::Item::sep(),
        menu::Item::new(1, "Да, это я").hint("котик будет слушаться этот чат"),
        menu::Item::new(2, "Нет, не я").hint("не подключать"),
    ];
    let (place, dpi) = menu_place();
    match menu::show(items, place, dpi) {
        Some(1) => {
            tg::set_chat(chat);
            with_app(|a| {
                a.cfg.tg_chat = chat;
                a.cfg.tg_name = name.clone();
                a.cfg.save();
                a.show_bubble("Telegram подключён", &format!("Буду писать: {name}"), Face::Happy, 6);
                a.render(Instant::now());
            });
            crate::mood::note("telegram: чат подтверждён и запомнен");
            home::alarms_changed();
            tg::send(TG_HELLO, Kb::Pult);
        }
        Some(_) => {
            crate::mood::note("telegram: /start отклонён на компьютере");
            tg::send_to(chat, "На компьютере сказали «не я» — не подключаюсь.", Kb::None);
        }
        None => tg::send_to(chat, "Котика на компьютере не подтвердили. Напиши /start ещё раз, когда будешь рядом с ним.", Kb::None),
    }
}

/// Пришло из Telegram. Слушаем только свой чат; /start запоминает чат, если он ещё не выбран.
fn tg_incoming(inc: crate::telegram::Incoming) {
    let thread = match &inc {
        crate::telegram::Incoming::Text { thread, .. } | crate::telegram::Incoming::Button { thread, .. } => *thread,
        _ => 0,
    };
    // отвечаем в ту же ветку, откуда написали
    crate::telegram::reply_in(thread);
    tg_incoming_here(inc);
    crate::telegram::reply_in(0);
}

fn tg_incoming_here(inc: crate::telegram::Incoming) {
    use crate::telegram::{self as tg, Incoming, Kb};
    let Some(mine) = with_app(|a| a.cfg.tg_chat) else { return };
    match inc {
        // чат ещё не выбран: подключаем, только если человек у компьютера скажет «Да, это я» —
        // иначе пульт достался бы первому, кто найдёт бота по имени
        Incoming::Start { chat, name } if mine == 0 => {
            *lock_pending() = Some((chat, name));
            tg::send_to(chat, "Подтверди на компьютере: котик спрашивает «Это ты?» — нажми «Да, это я».", Kb::None);
            crate::mood::note("telegram: /start, жду подтверждения на компьютере");
            let main = MAIN.load(Ordering::Relaxed) as HWND;
            unsafe { PostMessageW(main, WM_APP_TGASK, 0, 0) };
        }
        Incoming::Start { chat, .. } if chat == mine => tg::send(TG_HELLO, Kb::Pult),
        Incoming::Text { chat, text, reply, .. } if chat == mine && reply != 0 && tg::tag_of(reply).is_some() => {
            let tag = tg::tag_of(reply).unwrap_or_default();
            if tag.starts_with("p:") {
                if tg_remote_ok() {
                    crate::remote::on_reply(&tag, &text);
                }
                return;
            }
            if let Some(path) = tag.strip_prefix("img:") {
                tg_pic_task(&text, path);
                return;
            }
            tg_to_claude(&tag, &text);
        }
        // ветка проекта: всё, кроме команд и пульта, — в терминал этого Claude
        Incoming::Text { chat, text, thread, .. }
            if chat == mine && !text.starts_with('/') && !crate::remote::is_menu(&text) && tg::project_of(thread).is_some() =>
        {
            let (project, dir) = tg::project_of(thread).unwrap_or_default();
            tg_topic_text(&project, &dir, &text);
        }
        Incoming::Text { chat, text, thread, .. } if chat == mine && tg::project_of(thread).is_some() && claude_cmd(&text) => {
            // /claude в ветке — новая задача в этом же проекте
            let (project, dir) = tg::project_of(thread).unwrap_or_default();
            let task = text.split_once(char::is_whitespace).map_or("", |r| r.1).trim().to_string();
            if task.is_empty() {
                tg::send(&format!("Напиши: /claude <что сделать> — открою новый Claude в «{project}»."), Kb::None);
            } else {
                let (text, kb) = tg_launch(&project, &dir, &task);
                tg::send(&text, kb);
            }
        }
        Incoming::Text { chat, text, .. } if chat == mine => {
            if crate::remote::is_menu(&text) || crate::remote::only_url(&text).is_some() {
                if tg_remote_ok() {
                    crate::remote::on_text(&text);
                }
                return;
            }
            let cmd = text.split_whitespace().next().unwrap_or("").split('@').next().unwrap_or("").to_lowercase();
            let reply = match cmd.as_str() {
                "/claude" | "/c" => {
                    let (reply, kb) = tg_claude_task(text.split_once(char::is_whitespace).map_or("", |r| r.1));
                    tg::send(&reply, kb);
                    return;
                }
                "/list" | "список" | "/список" => tg_list(),
                "/weather" | "погода" | "/погода" if text.split_whitespace().count() == 1 => {
                    tg_weather_now();
                    return;
                }
                "/weather" | "погода" if crate::tgweather::parse_at(&text).is_some() => {
                    let at = crate::tgweather::parse_at(&text).unwrap_or(8 * 60);
                    with_app(|a| {
                        a.cfg.tg_wx_at = at;
                        a.cfg.tg_wx_morning = true;
                        a.cfg.save();
                    });
                    home::alarms_changed();
                    format!("☀️ Буду присылать погоду каждое утро в {}", crate::tgweather::fmt_at(at))
                }
                "/help" | "помощь" => {
                    tg::send(TG_HELLO, Kb::Pult);
                    return;
                }
                _ => match with_app(|a| add_alarm_here(a, &text)) {
                    Some(Ok(it)) => {
                        home::alarms_changed();
                        format!("✅ {} «{}» — {}", it.kind.title(), it.label, it.when(crate::alarm::local_now()))
                    }
                    // не напоминание — похоже на задачу: спросить, отдать ли Claude
                    Some(Err(e)) => match tg_task_kb(&text) {
                        Some(kb) => {
                            tg::send(&format!("Отправить Claude?\n\n«{text}»\n\nВыбери проект:"), kb);
                            return;
                        }
                        None if e.to_lowercase().contains("например") => format!("🤔 {e}"),
                        None => format!("🤔 {e}\n\nНапример: {}", crate::alarm::EXAMPLES),
                    },
                    None => return,
                },
            };
            tg::send(&reply, Kb::None);
        }
        Incoming::File { chat, id, name, size, caption, reply } if chat == mine => {
            // картинка с подписью-задачей или ответом на сообщение Claude — отдать Claude
            let claude_ok = with_app(|a| a.cfg.tg_reply() && a.cfg.toys.has(Toy::Claude)).unwrap_or(false);
            let to_claude = reply != 0 && tg::tag_of(reply).is_some_and(|t| claude_tag(&t));
            let drop_on = crate::toys::on(Toy::Drop);
            if is_picture(&name) && claude_ok && (to_claude || !caption.is_empty() || !drop_on) {
                if size > tg::GET_LIMIT {
                    tg::send(&format!("Картинка {} — боты скачивают только до 20 МБ. Пришли её сжатой (как фото).", crate::sensors::fmt_bytes(size)), Kb::None);
                    return;
                }
                std::thread::spawn(move || match tg::get_file(&id).and_then(|b| save_tg_picture(&name, &b)) {
                    Ok(path) => {
                        let inc = Box::new(Incoming::Pic { chat, path: path.to_string_lossy().into_owned(), caption, reply });
                        let main = MAIN.load(Ordering::Relaxed) as HWND;
                        unsafe { PostMessageW(main, WM_APP_TG, 0, Box::into_raw(inc) as isize) };
                    }
                    Err(e) => tg::send(&format!("Не получилось скачать картинку: {e}"), Kb::None),
                });
                return;
            }
            if !crate::toys::on(Toy::Drop) {
                tg::send("Файлы с телефона котик сохраняет, когда включена игрушка «Перетащи на котика».", Kb::None);
                return;
            }
            if size > tg::GET_LIMIT {
                tg::send(&format!("Файл {} — боты скачивают только до 20 МБ. Отправь его частями или через облако.", crate::sensors::fmt_bytes(size)), Kb::None);
                return;
            }
            let hint = if is_picture(&name) && claude_ok { "\n\nЧтобы отдать картинку Claude, пришли её с подписью — что сделать." } else { "" };
            std::thread::spawn(move || {
                let reply = match tg::get_file(&id).and_then(|b| crate::drop::save_download(&name, &b)) {
                    Ok(p) => {
                        crate::mood::note(&format!("telegram: файл сохранён {}", p.display()));
                        format!("📥 Сохранил в «Загрузки»: {}{hint}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(name))
                    }
                    Err(e) => format!("Не получилось сохранить: {e}"),
                };
                tg::send(&reply, Kb::None);
            });
        }
        Incoming::Pic { chat, path, caption, reply } if chat == mine => {
            let cap = caption.split_whitespace().collect::<Vec<_>>().join(" ");
            // ответ на сообщение Claude — прямо ему в терминал
            if let Some(tag) = (reply != 0).then(|| tg::tag_of(reply)).flatten().filter(|t| claude_tag(t)) {
                tg_to_claude(&tag, &pic_task(&cap, &path));
                return;
            }
            if cap.is_empty() {
                tg::send_tagged(
                    "🖼 Картинку получил. Что с ней сделать? Напиши ответом на это сообщение — отдам Claude.",
                    Kb::Force("Например: почини эту ошибку"),
                    &format!("img:{path}"),
                );
                return;
            }
            tg_pic_task(&cap, &path);
        }
        Incoming::Other { chat } if chat == mine => {
            tg::send("Голосовые и стикеры не разбираю. Нажми микрофон на клавиатуре телефона и надиктуй — придёт текстом, и я пойму: «через 20 мин чай» или задачу для Claude.", Kb::None);
        }
        Incoming::Button { chat, query, data, msg, .. } if chat == mine => {
            if let Some(key) = data.strip_prefix("c:") {
                tg_claude_key(&query, key, msg);
                return;
            }
            if let Some(id) = data.strip_prefix("cx:") {
                tg_stop_new(&query, id.parse().unwrap_or(0), msg);
                return;
            }
            if let Some(key) = data.strip_prefix("t:") {
                tg::answer(&query, "");
                let (text, kb) = tg_task_pick(key);
                tg::edit_kb(msg, &text, kb);
                return;
            }
            if data == "cn" {
                tg::answer(&query, "");
                tg::strip(msg);
                match tg::tag_of(msg).and_then(|t| t.strip_prefix("n:").map(String::from)) {
                    Some(t) => {
                        let mut it = t.splitn(3, '\u{1f}');
                        let (project, dir, task) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().unwrap_or(""));
                        let (text, kb) = tg_launch(project, dir, task);
                        tg::send(&text, kb);
                    }
                    None => tg::send("Не помню, что запускать (котик перезапускался). Напиши задачу ещё раз.", Kb::None),
                }
                return;
            }
            if let Some(d) = data.strip_prefix("p:") {
                if with_app(|a| a.cfg.tg_remote()).unwrap_or(false) {
                    crate::remote::on_button(&query, d, msg);
                } else {
                    tg::answer(&query, "Пульт выключен — включи его на странице «Telegram»");
                }
                return;
            }
            if data == "r" {
                tg::answer(&query, "");
                match tg::tag_of(msg) {
                    Some(tag) => {
                        let project = tag.split_once('|').map_or("", |t| t.1).to_string();
                        tg::send_tagged(&format!("✍️ Что сделать дальше в «{project}»? Напиши ответом на это сообщение."), Kb::Force("Например: теперь добавь тесты"), &tag);
                    }
                    None => tg::send("Не помню, из какого терминала было это сообщение (котик перезапускался). Ответь на свежее.", Kb::None),
                }
                return;
            }
            if data == "t" {
                tg::answer(&query, "Работает!");
                tg::edit(msg, "✅ Связь есть: кнопки работают. Когда зазвонит, нажимай «Сделал» прямо здесь.");
                return;
            }
            let ans = match data.split_once(':') {
                Some(("d", _)) => crate::ring::Answer::Done,
                Some(("s", _)) => crate::ring::Answer::Snooze,
                _ => return,
            };
            let id: u64 = data[2..].parse().unwrap_or(0);
            if id != 0 && crate::ring::status().is_some_and(|s| s.0 == id) {
                crate::ring::stop();
                alarm_answer(id, ans);
                tg::answer(&query, if ans == crate::ring::Answer::Done { "Молодец!" } else { "Напомню через 10 минут" });
            } else {
                tg::answer(&query, "Уже не звенит");
                tg::strip(msg);
            }
        }
        // чужие чаты — молчим
        _ => {}
    }
}

/// Погода на сегодня — в Telegram (в своём потоке).
pub(crate) fn tg_weather_now() {
    let Some(city) = with_app(|a| a.cfg.city.clone()) else { return };
    match city {
        None => crate::telegram::send("Не знаю, где ты живёшь. На компьютере: Кошкин дом → «Котик» → город.", crate::telegram::Kb::None),
        Some(c) => {
            std::thread::spawn(move || {
                let text = crate::tgweather::today(&c, false).unwrap_or_else(|e| format!("Не узнал погоду: {e}"));
                crate::telegram::send(&text, crate::telegram::Kb::None);
            });
        }
    }
}

/// Для страницы: во сколько утренняя погода и выбран ли город.
pub(crate) fn tg_wx_state() -> Option<(u32, bool)> {
    with_app(|a| (a.cfg.tg_wx_at, a.cfg.city.is_some()))
}

/// Пульт включён; нет — котик так и отвечает.
fn tg_remote_ok() -> bool {
    let on = with_app(|a| a.cfg.tg_remote()).unwrap_or(false);
    if !on {
        crate::telegram::send("Пульт выключен — включи «Пульт» на странице «Telegram» в Кошкином доме.", crate::telegram::Kb::None);
    }
    on
}

/// Фраза с телефона: облачко над котиком на 20 секунд, с мяу.
pub(crate) fn say_bubble(title: &str, sub: &str) {
    with_app(|a| {
        a.bubble_claude = false;
        a.bubble_week = false;
        a.show_bubble(title, sub, Face::Happy, 20);
        if a.cfg.cat_voice && !a.mood.dnd() {
            crate::meow::play(crate::meow::Voice::Alert);
        }
        a.render(Instant::now());
    });
}

/// Напечатать ответ из Telegram в терминал Claude (метка «pid|проект»).
fn tg_to_claude(tag: &str, text: &str) {
    use crate::telegram::{self as tg, Kb};
    let on = with_app(|a| a.cfg.tg_reply()).unwrap_or(false);
    if !on {
        tg::send("Ответы для Claude выключены — включи на странице «Telegram» в Кошкином доме.", Kb::None);
        return;
    }
    let (pid, project) = tag.split_once('|').map_or((0, ""), |(p, n)| (p.parse::<u32>().unwrap_or(0), n));
    let project = project.to_string();
    tg_mark(pid, "");
    // процесс с этим номером должен быть всё ещё Claude: иначе текст уйдёт в обычную командную строку
    if pid == 0 || !crate::win::is_claude_exe(&crate::win::process_name(pid)) {
        tg::send(&format!("Claude в «{project}» уже закрыт — некуда отправить."), Kb::None);
        return;
    }
    // Claude ждёт ответа на вопрос: текст попал бы в меню вопроса, а цифра в начале выбрала бы вариант
    if with_app(|a| a.state.live(pid)).flatten().is_some_and(|l| l.need.is_some()) {
        tg::send(
            &format!("Claude в «{project}» сейчас ждёт ответа на вопрос — ответь кнопкой под вопросом, потом пиши."),
            Kb::None,
        );
        return;
    }
    let text = text.to_string();
    crate::mood::note(&format!("telegram: ответ для Claude ({project})"));
    // ответ пришлём, даже если Claude управится быстрее 10 секунд
    with_app(|a| a.state.expect_reply(pid));
    let tag = tag.to_string();
    // «Остановить» сработает, только пока Claude занят этой задачей, а не следующей
    let prompts = with_app(|a| a.state.live(pid)).flatten().map_or(0, |l| l.prompts);
    std::thread::spawn(move || match crate::win::type_into_console(pid, &text) {
        Ok(()) => tg::send_project(
            &project,
            "",
            &format!("📨 Отправил в «{project}». Напишу, когда Claude закончит."),
            Kb::Rows(vec![vec![("⏹ Остановить".into(), format!("c:s:{prompts}"))]]),
            Some(&tag),
        ),
        Err(e) => tg::send_project(&project, "", &format!("Не получилось отправить в «{project}»: {e}"), Kb::None, None),
    });
}

/// `/claude` или `/c` (можно с @бот).
fn claude_cmd(text: &str) -> bool {
    let cmd = text.split_whitespace().next().unwrap_or("").split('@').next().unwrap_or("").to_lowercase();
    cmd == "/claude" || cmd == "/c"
}

/// Написали в ветку проекта: в терминал Claude, что последним работал в нём.
/// Его нет — предложить открыть новый с этой задачей.
fn tg_topic_text(project: &str, dir: &str, text: &str) {
    use crate::telegram::{self as tg, Kb};
    if !with_app(|a| a.cfg.tg_reply()).unwrap_or(false) {
        tg::send("Ответы для Claude выключены — включи «Claude из Telegram» на странице «Telegram» в Кошкином доме.", Kb::None);
        return;
    }
    let pid = with_app(|a| a.state.pid_of(project)).flatten().filter(|p| crate::win::is_claude_exe(&crate::win::process_name(*p)));
    if let Some(pid) = pid {
        tg_to_claude(&format!("{pid}|{project}"), text);
        return;
    }
    let dir = project_dir(project, dir);
    if dir.is_empty() {
        tg::send(&format!("Claude в «{project}» сейчас не запущен, и я не знаю папку проекта. Добавь её в проекты котика (двойной клик → «Добавить проект…»)."), Kb::None);
        return;
    }
    let tag = format!("n:{project}\u{1f}{dir}\u{1f}{text}");
    tg::send_tagged(
        &format!("Claude в «{project}» сейчас не запущен. Открыть новый с этой задачей?\n\n{text}"),
        Kb::Rows(vec![vec![("🚀 Запустить".into(), "cn".into())]]),
        &tag,
    );
}

/// Папка проекта: из ветки, иначе из списка проектов котика по имени.
fn project_dir(project: &str, dir: &str) -> String {
    if !dir.is_empty() && std::path::Path::new(dir).is_dir() {
        return dir.to_string();
    }
    Config::load().projects.into_iter().find(|p| p.name.eq_ignore_ascii_case(project) && std::path::Path::new(&p.path).is_dir()).map(|p| p.path).unwrap_or_default()
}

/// Claude, которым писали из Telegram: номера процессов и папки новых задач (с часом запуска).
static TG_ASKED: std::sync::Mutex<(Vec<u32>, Vec<(String, Instant)>)> = std::sync::Mutex::new((Vec::new(), Vec::new()));

/// Запомнить: этому Claude писали из Telegram.
fn tg_mark(pid: u32, dir: &str) {
    let mut g = TG_ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if pid != 0 && !g.0.contains(&pid) {
        g.0.push(pid);
    }
    if !dir.is_empty() {
        g.1.retain(|(d, t)| !d.eq_ignore_ascii_case(dir) && t.elapsed() < Duration::from_secs(12 * 3600));
        g.1.push((dir.to_string(), Instant::now()));
    }
}

/// Этому Claude писали из Telegram? Новую задачу узнаём по папке и привязываем к процессу.
fn tg_asked(pid: u32, dir: &str) -> bool {
    let mut g = TG_ASKED.lock().unwrap_or_else(|e| e.into_inner());
    if pid != 0 && g.0.contains(&pid) {
        return true;
    }
    let norm = |d: &str| d.trim_end_matches(['\\', '/']).to_lowercase();
    if let Some(i) = g.1.iter().position(|(d, t)| norm(d) == norm(dir) && t.elapsed() < Duration::from_secs(12 * 3600)) {
        g.1.remove(i);
        if pid != 0 {
            g.0.push(pid);
        }
        return true;
    }
    false
}

/// «Только когда тебя нет»: столько секунд без мыши и клавиатуры — значит, ушёл.
const TG_AWAY_SECS: u64 = 15 * 60;

/// Задача из чата ждёт, в какой проект её отдать.
static TG_TASK: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Картинка ли это (по имени файла).
fn is_picture(name: &str) -> bool {
    let ext = std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
}

/// Метка сообщения от Claude («pid|проект»), а не пульта, запуска или картинки.
fn claude_tag(tag: &str) -> bool {
    !tag.starts_with("p:") && !tag.starts_with("n:") && !tag.starts_with("img:") && tag.contains('|')
}

/// Задача для Claude с картинкой: одной строкой (в терминал Enter уходит в конце).
fn pic_task(text: &str, path: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        format!("Посмотри картинку: {path}")
    } else {
        format!("{text} (картинка: {path})")
    }
}

/// Картинка с телефона — в папку котика (старше недели убираем), имя латиницей.
fn save_tg_picture(name: &str, data: &[u8]) -> Result<std::path::PathBuf, String> {
    let dir = crate::config::data_dir().join("telegram-pics");
    std::fs::create_dir_all(&dir).map_err(|e| format!("не создать папку: {e}"))?;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for f in rd.flatten() {
            let old = f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(7 * 86400));
            if old {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
    let ext = std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "jpg".into());
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let out = dir.join(format!("tg-{ms}.{ext}"));
    std::fs::write(&out, data).map_err(|e| format!("не записать файл: {e}"))?;
    Ok(out)
}

/// Задача с картинкой: спросить, в какой проект отдать Claude.
fn tg_pic_task(text: &str, path: &str) {
    use crate::telegram::{self as tg, Kb};
    let cap = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match tg_task_kb(&pic_task(&cap, path)) {
        Some(kb) => tg::send(&format!("Отправить Claude?\n\n«{cap}» + 🖼 картинка\n\nВыбери проект:"), kb),
        None => tg::send("Задачи для Claude из Telegram выключены — включи «Claude из Telegram» на странице «Telegram».", Kb::None),
    }
}

/// Кнопки «в какой проект отдать задачу» (None — Claude из Telegram выключен).
fn tg_task_kb(text: &str) -> Option<crate::telegram::Kb> {
    if !with_app(|a| a.cfg.tg_reply() && a.cfg.toys.has(Toy::Claude)).unwrap_or(false) {
        return None;
    }
    *TG_TASK.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.trim().to_string());
    let projects = Config::load().projects;
    let mut rows: Vec<Vec<(String, String)>> = Vec::new();
    for (i, p) in projects.iter().enumerate().filter(|(_, p)| std::path::Path::new(&p.path).is_dir()).take(8) {
        rows.push(vec![(format!("📁 {}", p.name), format!("t:{i}"))]);
    }
    rows.push(vec![("🏠 Обычная папка".into(), "t:h".into()), ("✖️ Не надо".into(), "t:n".into())]);
    Some(crate::telegram::Kb::Rows(rows))
}

/// Нажали проект под «Отправить Claude?»: открыть Claude с задачей.
fn tg_task_pick(key: &str) -> (String, crate::telegram::Kb) {
    use crate::telegram::Kb;
    let Some(task) = TG_TASK.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return ("Эта задача уже ушла или устарела — напиши её ещё раз.".into(), Kb::None);
    };
    match key {
        "n" => (format!("Ладно, не отправляю: «{task}»"), Kb::None),
        "h" => {
            let dir = with_app(|a| a.cfg.start_dir.clone()).unwrap_or_default();
            let dir = if dir.is_empty() { std::env::var("USERPROFILE").unwrap_or_default() } else { dir };
            tg_launch("обычной папке", &dir, &task)
        }
        i => match i.parse::<usize>().ok().and_then(|i| Config::load().projects.get(i).cloned()) {
            Some(p) => tg_launch(&p.name, &p.path, &task),
            None => ("Такого проекта больше нет.".into(), Kb::None),
        },
    }
}

/// Открыть Claude Code с задачей в папке проекта; ответ — что вышло.
fn tg_launch(project: &str, dir: &str, task: &str) -> (String, crate::telegram::Kb) {
    use crate::telegram::Kb;
    if !with_app(|a| a.cfg.tg_reply()).unwrap_or(false) {
        return ("Задачи для Claude из Telegram выключены — включи «Claude из Telegram» на странице «Telegram».".into(), Kb::None);
    }
    let dir = project_dir(project, dir);
    if dir.is_empty() {
        return (format!("Папки проекта «{project}» больше нет."), Kb::None);
    }
    let at = Instant::now();
    let ok = with_app(|a| a.open_claude_task(&dir, task)).unwrap_or(false);
    crate::mood::note(&format!("telegram: задача для Claude в «{project}»"));
    if ok {
        tg_mark(0, &dir);
        (format!("🚀 Claude в «{project}» взялся: {task}\nНапишу сюда, когда закончит."), stop_kb(project, &dir, at))
    } else {
        ("Не получилось открыть терминал с Claude.".into(), Kb::None)
    }
}

/// Новые задачи из Telegram: номер кнопки «Остановить» → (папка, проект, когда запустили).
static TG_LAUNCHED: std::sync::Mutex<Vec<(u32, String, String, Instant)>> = std::sync::Mutex::new(Vec::new());

/// Кнопка «Остановить» под «Claude взялся»: номер процесса узнаем, когда Claude начнёт работу.
fn stop_kb(project: &str, dir: &str, at: Instant) -> crate::telegram::Kb {
    let mut g = TG_LAUNCHED.lock().unwrap_or_else(|e| e.into_inner());
    let id = g.last().map_or(1, |l| l.0 + 1);
    g.retain(|l| l.3.elapsed() < Duration::from_secs(12 * 3600));
    g.push((id, dir.to_string(), project.to_string(), at));
    crate::telegram::Kb::Rows(vec![vec![("⏹ Остановить".into(), format!("cx:{id}"))]])
}

/// Нажали «Остановить» под новой задачей: найти этого Claude и нажать ему Esc.
fn tg_stop_new(query: &str, id: u32, msg: i64) {
    use crate::telegram as tg;
    let found = TG_LAUNCHED.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|l| l.0 == id).cloned();
    let Some((_, dir, project, at)) = found else {
        tg::answer(query, "Котик перезапускался — останови в терминале");
        tg::strip(msg);
        return;
    };
    let pid = with_app(|a| a.state.pid_in_dir(&dir, at)).flatten();
    let Some(pid) = pid.filter(|p| crate::win::is_claude_exe(&crate::win::process_name(*p))) else {
        if at.elapsed() < Duration::from_secs(60) {
            tg::answer(query, "Claude ещё запускается — нажми через пару секунд");
        } else {
            tg::answer(query, &format!("Claude в «{project}» уже закрыт"));
            tg::strip(msg);
        }
        return;
    };
    let live = with_app(|a| a.state.live(pid)).flatten();
    if !live.is_some_and(|l| l.working || l.need.is_some()) {
        tg::answer(query, "Уже не актуально: эта задача закончилась");
        tg::strip(msg);
        return;
    }
    tg::strip(msg);
    stop_claude(query, pid, &project);
}

/// Нажать Claude Esc (прервать работу) и написать, что остановили; ответом можно дать новую задачу.
fn stop_claude(query: &str, pid: u32, project: &str) {
    use crate::telegram::{self as tg, Kb};
    crate::mood::note(&format!("telegram: остановить Claude ({project})"));
    with_app(|a| a.state.stopped(pid));
    let (query, project) = (query.to_string(), project.to_string());
    std::thread::spawn(move || match crate::win::esc_into_console(pid) {
        Ok(()) => {
            tg::answer(&query, "Остановил");
            tg::send_tagged(
                &format!("⏹ Остановил Claude в «{project}». Что сделать вместо этого? Напиши ответом на это сообщение."),
                Kb::Force("Например: сделай иначе — …"),
                &format!("{pid}|{project}"),
            );
        }
        Err(e) => tg::answer(&query, &format!("Не вышло: {e}")),
    });
}

/// Кнопка под сообщением Claude: цифра варианта (с Enter) или Esc.
fn tg_claude_key(query: &str, key: &str, msg: i64) {
    use crate::telegram as tg;
    let Some(tag) = tg::tag_of(msg) else {
        tg::answer(query, "Не помню, из какого терминала это сообщение");
        tg::strip(msg);
        return;
    };
    let (pid, project) = tag.split_once('|').map_or((0, ""), |(p, n)| (p.parse::<u32>().unwrap_or(0), n));
    tg_mark(pid, "");
    if pid == 0 || !crate::win::is_claude_exe(&crate::win::process_name(pid)) {
        tg::answer(query, &format!("Claude в «{project}» уже закрыт"));
        tg::strip(msg);
        return;
    }
    // старая кнопка: нажимаем, только если Claude ждёт ровно этого (иначе «Да»
    // одобрил бы другой, новый вопрос, а Esc прервал бы чужую работу)
    let live = with_app(|a| a.state.live(pid)).flatten();
    if let Some(why) = stale_key(key, live) {
        tg::answer(query, why);
        tg::strip(msg);
        return;
    }
    let key = key.split(':').next().unwrap_or("").to_string();
    if key == "s" {
        tg::strip(msg);
        stop_claude(query, pid, project);
        return;
    }
    let (query, project) = (query.to_string(), project.to_string());
    crate::mood::note(&format!("telegram: кнопка «{key}» для Claude ({project})"));
    if key != "e" && key != "s" {
        with_app(|a| a.state.expect_reply(pid));
    }
    tg::strip(msg);
    std::thread::spawn(move || {
        let esc = key == "e" || key == "s";
        let r = if esc { crate::win::esc_into_console(pid) } else { crate::win::type_into_console(pid, &key) };
        match r {
            Ok(()) => tg::answer(&query, if esc { "Нажал Esc" } else { "Отправил" }),
            Err(e) => tg::answer(&query, &format!("Не вышло: {e}")),
        }
    });
}

/// Кнопка Claude устарела? `key` — «1», «e», «2:17» (ответ на вопрос №17), «s:3»
/// (остановить задачу после третьей). Причина — для всплывающей подсказки.
fn stale_key(key: &str, live: Option<crate::state::Live>) -> Option<&'static str> {
    let Some(l) = live else { return Some("Котик перезапускался — ответь в терминале") };
    let (k, no) = key.split_once(':').map_or((key, None), |(k, n)| (k, n.parse::<u64>().ok()));
    if k == "s" {
        // задачу из Telegram Claude ещё не взял (no) или делает её (no + 1)
        return match no {
            Some(n) if l.working && l.prompts <= n + 1 => None,
            _ => Some("Уже не актуально: эта задача закончилась"),
        };
    }
    match (l.need, no) {
        (None, _) => Some("Уже не актуально: на это уже ответили"),
        (Some(cur), Some(n)) if cur != n => Some("Уже не актуально: Claude спрашивает другое — смотри свежее сообщение"),
        // кнопки без номера — из прошлой версии котика
        (Some(_), None) => Some("Уже не актуально — смотри свежее сообщение"),
        _ => None,
    }
}

/// `/claude <проект> <задача>`: открыть Claude Code в папке проекта с задачей.
/// Проект — из списка проектов котика (двойной клик → «Добавить проект»).
/// Ответ Claude придёт сюда же, как обычное «Claude закончил».
fn tg_claude_task(args: &str) -> (String, crate::telegram::Kb) {
    use crate::telegram::Kb;
    let Some((on, done, projects)) = with_app(|a| (a.cfg.tg_reply(), a.cfg.tg_done(), Config::load().projects)) else { return (String::new(), Kb::None) };
    if !on {
        return ("Задачи для Claude из Telegram выключены — включи «Claude из Telegram» на странице «Telegram» в Кошкином доме.".into(), Kb::None);
    }
    if projects.is_empty() {
        return ("Проектов пока нет. На компьютере: двойной клик по котику → «Добавить проект…».".into(), Kb::None);
    }
    let names: Vec<String> = projects.iter().map(|p| format!("• {}", p.name)).collect();
    let usage = format!("Напиши: /claude <проект> <что сделать>\nНапример: /claude {} добавь тесты\n\nПроекты:\n{}", projects[0].name, names.join("\n"));
    let args = args.trim();
    if args.is_empty() {
        return (usage, Kb::None);
    }
    let low = args.to_lowercase();
    // самое длинное имя проекта, с которого начинается текст (имена бывают из нескольких слов)
    let found = projects
        .iter()
        .filter(|p| {
            let n = p.name.to_lowercase();
            low.starts_with(&n) && low.get(n.len()..).is_some_and(|r| r.chars().next().is_none_or(char::is_whitespace))
        })
        .max_by_key(|p| p.name.len());
    let (project, task) = match found {
        Some(p) => (p.clone(), args.get(p.name.len()..).unwrap_or("").trim().to_string()),
        None if projects.len() == 1 => (projects[0].clone(), args.to_string()),
        None => return (format!("🤔 Не нашёл такой проект.\n\n{usage}"), Kb::None),
    };
    if task.is_empty() {
        return (format!("Что сделать в «{}»? Например: /claude {} добавь тесты", project.name, project.name), Kb::None);
    }
    if !std::path::Path::new(&project.path).is_dir() {
        return (format!("Папки проекта «{}» больше нет: {}", project.name, project.path), Kb::None);
    }
    let at = Instant::now();
    let ok = with_app(|a| a.open_claude_task(&project.path, &task)).unwrap_or(false);
    if ok {
        tg_mark(0, &project.path);
    }
    crate::mood::note(&format!("telegram: задача для Claude в «{}»", project.name));
    if !ok {
        return ("Не получилось открыть терминал с Claude.".into(), Kb::None);
    }
    let tail = if done { "Напишу, когда закончит, — ответом можно дать следующую задачу." } else { "Включи «Claude закончил» на странице «Telegram», чтобы узнать, когда он закончит." };
    (format!("🚀 Claude в «{}» взялся: {task}\n{tail}", project.name), stop_kb(&project.name, &project.path, at))
}

/// Что стоит — для /list.
fn tg_list() -> String {
    let now = crate::alarm::local_now();
    let mut list = with_app(|a| a.cfg.alarms.clone()).unwrap_or_default();
    if list.is_empty() {
        return "Пока ничего. Котик свободен.".into();
    }
    list.sort_by_key(|x| x.at);
    let lines: Vec<String> = list.iter().map(|x| format!("• {} — {}", x.label, x.when(now))).collect();
    format!("Скоро:\n{}", lines.join("\n"))
}

/// Для страницы: (токен есть, чат, чьё имя, писать ли, только когда нет).
/// Для страницы: (токен есть, чат, чьё имя, переключатели — см. `tg_set`).
pub(crate) fn tg_state() -> Option<(bool, i64, String, [bool; 12])> {
    with_app(|a| {
        let c = &a.cfg;
        (!c.tg_token.is_empty(), c.tg_chat, c.tg_name.clone(), [c.tg_on, c.tg_done, c.tg_need, c.tg_pc, c.tg_reply, c.tg_away, c.tg_remote, c.tg_wx_morning, c.tg_wx_rain, c.tg_topics, c.tg_easy, c.tg_power])
    })
}

/// Вставили токен (пустой — отключить Telegram).
pub(crate) fn tg_connect(token: &str) {
    with_app(|a| {
        a.cfg.tg_token = token.to_string();
        a.cfg.tg_chat = 0;
        a.cfg.tg_name.clear();
        a.cfg.tg_on = true;
        a.cfg.save();
        a.tg_ring = None;
    });
    crate::telegram::connect(token, 0);
    crate::mood::note(if token.is_empty() { "telegram: отключён" } else { "telegram: новый токен" });
}

/// Переключатель: 0 — будильник, 1 — Claude закончил, 2 — Claude ждёт, 3 — важное о ПК,
/// 4 — ответы в терминал, 5 — только когда тебя нет, 6 — пульт, 7 — погода утром, 8 — скоро дождь,
/// 9 — Claude по веткам.
pub(crate) fn tg_set(i: usize, v: bool) {
    with_app(|a| {
        let c = &mut a.cfg;
        *[&mut c.tg_on, &mut c.tg_done, &mut c.tg_need, &mut c.tg_pc, &mut c.tg_reply, &mut c.tg_away, &mut c.tg_remote, &mut c.tg_wx_morning, &mut c.tg_wx_rain, &mut c.tg_topics, &mut c.tg_easy, &mut c.tg_power][i.min(11)] = v;
        a.cfg.save();
        crate::telegram::want_topics(a.cfg.tg_topics());
    });
}

/// «Проверить»: сообщение с кнопкой.
pub(crate) fn tg_test() {
    crate::telegram::send("Мяу! Проверка связи с компьютера. Нажми кнопку — котик узнает, что кнопки доходят.", crate::telegram::Kb::Test);
}

// ---------------------------------------------------------------- Мяу-свитчер

/// Для страницы: включён ли, исключения, сочетание для выделенного.
pub(crate) fn sw_state() -> Option<(bool, Vec<String>, crate::keys::Combo)> {
    with_app(|a| {
        let combo = crate::keys::Combo::parse(&a.cfg.sw_hotkey)
            .or_else(|| crate::keys::Combo::parse(crate::config::DEFAULT_SWITCH_KEY))
            .expect("сочетание по умолчанию разбирается");
        (a.cfg.sw_on, a.cfg.sw_skip.clone(), combo)
    })
}

/// Для страницы: (опечатки, мелочи, раскладка сама, спрашивать).
pub(crate) fn sw_opts() -> Option<(bool, bool, bool, bool)> {
    with_app(|a| (a.cfg.sw_typos, a.cfg.sw_auto, a.cfg.sw_layout_auto, a.cfg.sw_ask))
}

/// Включить или выключить: 0 — опечатки, 1 — мелочи, 2 — раскладку без Tab, 3 — спрашивать.
pub(crate) fn sw_set_opt(which: u8, on: bool) {
    with_app(|a| {
        match which {
            0 => a.cfg.sw_typos = on,
            1 => a.cfg.sw_auto = on,
            3 => a.cfg.sw_ask = on,
            _ => a.cfg.sw_layout_auto = on,
        }
        a.cfg.save();
        a.sync_switcher();
    });
}

/// Сочетание «исправить выделенное».
pub(crate) fn sw_fix_combo() -> Option<crate::keys::Combo> {
    with_app(|a| crate::keys::Combo::parse(&a.cfg.sw_fix_hotkey)).flatten()
}

/// Новое сочетание «исправить выделенное». Занятое другой программой не ставим.
pub(crate) fn set_fix_hotkey(c: crate::keys::Combo) -> Result<(), String> {
    with_app(|a| {
        let mine = crate::keys::Combo::parse(&a.cfg.sw_fix_hotkey) == Some(c) && crate::switcher::fix_hotkey_ok() == Some(true);
        let ok = mine || unsafe {
            if RegisterHotKey(a.hwnd, HOTKEY_PROBE, c.mods | MOD_NOREPEAT, c.vk) != 0 {
                UnregisterHotKey(a.hwnd, HOTKEY_PROBE);
                true
            } else {
                false
            }
        };
        if !ok {
            return Err(format!("{} уже занято другой программой — выбери другое", c.text()));
        }
        a.cfg.sw_fix_hotkey = c.code();
        a.cfg.save();
        a.sync_switcher();
        Ok(())
    })
    .unwrap_or_else(|| Err("Котик не запущен".into()))
}

pub(crate) fn sw_set_on(on: bool) {
    with_app(|a| {
        a.cfg.sw_on = on;
        a.cfg.save();
        a.sync_switcher();
    });
}

/// Исключить программу или вернуть её.
pub(crate) fn sw_toggle_skip(exe: &str) {
    with_app(|a| {
        let exe = exe.to_lowercase();
        if a.cfg.sw_skip.contains(&exe) {
            a.cfg.sw_skip.retain(|s| *s != exe);
        } else {
            a.cfg.sw_skip.push(exe);
        }
        a.cfg.save();
        a.sync_switcher();
    });
}

/// Новое сочетание для выделенного текста. Занятое другой программой не ставим.
pub(crate) fn set_switch_hotkey(c: crate::keys::Combo) -> Result<(), String> {
    with_app(|a| {
        let mine = crate::keys::Combo::parse(&a.cfg.sw_hotkey) == Some(c) && crate::switcher::hotkey_ok() == Some(true);
        let ok = mine || unsafe {
            if RegisterHotKey(a.hwnd, HOTKEY_PROBE, c.mods | MOD_NOREPEAT, c.vk) != 0 {
                UnregisterHotKey(a.hwnd, HOTKEY_PROBE);
                true
            } else {
                false
            }
        };
        if !ok {
            return Err(format!("{} уже занято другой программой — выбери другое", c.text()));
        }
        a.cfg.sw_hotkey = c.code();
        a.cfg.save();
        a.sync_switcher();
        Ok(())
    })
    .unwrap_or_else(|| Err("Котик не запущен".into()))
}

/// Сколько котик убрал за всё время (для страницы «Лоток»).
pub(crate) fn litter_total() -> Option<u64> {
    with_app(|a| a.cfg.litter_total)
}

/// Лоток по расписанию для страницы: (как часто, «Загрузки» в Корзину,
/// итог в Telegram, когда убирал, сколько убрал, Telegram подключён).
pub(crate) fn litter_sched() -> Option<(u8, bool, bool, u64, u64, bool)> {
    with_app(|a| {
        let c = &a.cfg;
        (c.litter_auto, c.litter_old_dl, c.litter_tg, c.litter_auto_at, c.litter_auto_got, c.toys.has(Toy::Telegram) && !c.tg_token.is_empty())
    })
}

/// Как часто убирать: 0, 1 или 7 дней. Включили — первая уборка через минуту-другую.
pub(crate) fn litter_every(days: u8) {
    with_app(|a| {
        if a.cfg.litter_auto != days {
            a.cfg.litter_auto = days;
            a.cfg.litter_auto_at = 0;
            a.cfg.save();
        }
    });
}

/// 0 — «Загрузки» в Корзину, 1 — итог в Telegram.
pub(crate) fn litter_pref(i: u8, v: bool) {
    with_app(|a| {
        if i == 0 {
            a.cfg.litter_old_dl = v;
        } else {
            a.cfg.litter_tg = v;
        }
        a.cfg.save();
    });
}

/// Попросить котика снять показания, не дожидаясь таймера.
pub(crate) fn sensors_now() {
    let main = MAIN.load(Ordering::Relaxed) as HWND;
    if !main.is_null() {
        unsafe { PostMessageW(main, WM_APP_SENSORS, 0, 0) };
    }
}

/// Для страницы «Котик»: настройки и погода сейчас.
#[derive(Clone, Default)]
pub struct CatState {
    pub city: Option<crate::config::City>,
    pub weather: Option<crate::weather::Weather>,
    pub birthday: Option<(u8, u8)>,
    pub born: u32,
    pub chatty: u8,
}

pub fn cat_state() -> Option<CatState> {
    with_app(|a| CatState {
        city: a.cfg.city.clone(),
        weather: a.weather.latest(),
        birthday: a.cfg.birthday,
        born: a.cfg.born,
        chatty: a.cfg.chatty,
    })
}

/// Меняет настройки котика со страницы «Котик» и сохраняет их.
pub(crate) fn change_cat(f: impl FnOnce(&mut Config)) {
    with_app(|a| {
        f(&mut a.cfg);
        a.cfg.save();
        a.mood.chatty = a.cfg.chatty;
        a.mood.set_birthday(a.cfg.birthday, Instant::now());
        a.weather.tick(a.cfg.city.as_ref().filter(|_| a.cfg.toys.has(Toy::Weather)), true);
    });
}

/// Включает или выключает игрушку из магазина.
pub(crate) fn set_toy(t: Toy, on: bool) {
    with_app(|a| {
        a.cfg.toys.set(t, on);
        a.cfg.save();
        crate::toys::publish(&a.cfg.toys);
        // раздел «Инструменты» включает и выключает сразу все отмеченные в нём мелочи
        let touched: Vec<Toy> = if t == Toy::Tools { crate::toys::TOOLS.to_vec() } else { vec![t] };
        for x in touched {
            let on = a.cfg.toys.has(x);
            a.toy_changed(x, on);
        }
        crate::mood::note(&format!("магазин: {} {}", t.code(), if on { "включена" } else { "выключена" }));
        a.render(Instant::now());
    });
    if t == Toy::Eye && !on {
        crate::fps::ensure(false);
        home::eye_changed();
        sensors_now();
    }
}

impl App {
    /// Игрушка включилась или выключилась: запустить или остановить, что ей нужно.
    fn toy_changed(&mut self, t: Toy, on: bool) {
        let a = self;
        match t {
            Toy::Telegram => crate::telegram::connect(if on { &a.cfg.tg_token } else { "" }, a.cfg.tg_chat),
            Toy::Holidays => a.mood.holidays = on,
            Toy::Weather => a.weather.tick(a.cfg.city.as_ref().filter(|_| on), true),
            Toy::Claude if !on => a.state = State::new(),
            Toy::Switch => a.sync_switcher(),
            Toy::Eye => {
                if !on {
                    a.cfg.overlay.on = false;
                    a.cfg.save();
                }
                a.try_hotkey();
            }
            Toy::Fleas | Toy::Week if on => crate::fleas::start(),
            Toy::Litter if on => crate::litter::start(),
            Toy::Drop => accept_drops(a.hwnd, on),
            Toy::Player if on => crate::player::start(),
            Toy::Player => {
                crate::plate::close();
                crate::player::stop();
            }
            Toy::Keyboard => {
                crate::awake::listen(a.hwnd, WM_APP_AWAKE, on);
                if !on && crate::awake::is_on() {
                    crate::awake::keep_awake(false);
                }
            }
            _ => {}
        }
    }
}

fn combo_text(code: &str) -> String {
    crate::keys::Combo::parse(code).map_or_else(|| code.to_string(), |c| c.text())
}

/// Отмечена ли игрушка сама по себе (выключатели на странице «Инструменты»).
pub(crate) fn toy_picked(t: Toy) -> bool {
    with_app(|a| a.cfg.toys.picked(t)).unwrap_or(false)
}

/// Для страницы «Инструменты»: сочетания пипетки и «Текста с экрана».
pub(crate) fn tool_keys() -> Option<(crate::keys::Combo, crate::keys::Combo)> {
    with_app(|a| {
        let p = crate::keys::Combo::parse(&a.cfg.pick_hotkey).or_else(|| crate::keys::Combo::parse(crate::config::DEFAULT_PICK_KEY))?;
        let o = crate::keys::Combo::parse(&a.cfg.ocr_hotkey).or_else(|| crate::keys::Combo::parse(crate::config::DEFAULT_OCR_KEY))?;
        Some((p, o))
    })
    .flatten()
}

/// Новое сочетание пипетки (`ocr` = false) или «Текста с экрана». Занятое другой программой не ставим.
pub(crate) fn set_tool_hotkey(ocr: bool, c: crate::keys::Combo) -> Result<(), String> {
    with_app(|a| {
        let held = if ocr { &a.ocr_key } else { &a.pick_key };
        let mine = held.as_deref().and_then(crate::keys::Combo::parse) == Some(c);
        let ok = mine || unsafe {
            if RegisterHotKey(a.hwnd, HOTKEY_PROBE, c.mods | MOD_NOREPEAT, c.vk) != 0 {
                UnregisterHotKey(a.hwnd, HOTKEY_PROBE);
                true
            } else {
                false
            }
        };
        if !ok {
            return Err(format!("{} уже занято другой программой — выбери другое", c.text()));
        }
        if ocr {
            a.cfg.ocr_hotkey = c.code();
        } else {
            a.cfg.pick_hotkey = c.code();
        }
        a.cfg.save();
        a.sync_pick_key();
        Ok(())
    })
    .unwrap_or_else(|| Err("Котик не запущен".into()))
}

/// Двойной клик по котику открывает терминал (а не Кошкин дом).
pub(crate) fn dbl_term() -> bool {
    with_app(|a| a.cfg.dbl_term).unwrap_or(false)
}

pub(crate) fn set_dbl_term(on: bool) {
    with_app(|a| {
        a.cfg.dbl_term = on;
        a.cfg.save();
    });
}

/// Настройки страницы «Котик»: звук, голос, болтливость, автозапуск.
pub(crate) fn cat_prefs() -> Option<(bool, bool, bool)> {
    with_app(|a| (a.cfg.notify, a.cfg.cat_voice, autostart_enabled()))
}

/// Пункт настроек котика: 0 — звук, 1 — голос, 2 — автозапуск, 3 — показать анимации.
pub(crate) fn cat_pref(i: u8) {
    let cmd = [IDM_NOTIFY, IDM_CAT_VOICE, IDM_AUTOSTART, IDM_DEMO][i.min(3) as usize];
    with_app(|a| a.menu_command(cmd));
}

/// Настройки плеера на панели задач.
pub(crate) fn player_cfg() -> Option<crate::config::Player> {
    with_app(|a| a.cfg.player.clone())
}

/// Меняет настройки плеера, сохраняет и сразу перерисовывает плашку.
pub(crate) fn change_player(f: impl FnOnce(&mut crate::config::Player)) {
    let c = with_app(|a| {
        f(&mut a.cfg.player);
        a.cfg.save();
        a.cfg.player.clone()
    });
    if let Some(c) = c {
        crate::plate::set_cfg(&c);
        home::player_changed();
    }
}

/// Настройки Котоглаза и удалось ли занять его горячую клавишу.
pub(crate) fn overlay_state() -> Option<(crate::config::Overlay, bool)> {
    with_app(|a| (a.cfg.overlay.clone(), a.hotkey_ok))
}

/// Меняет настройки Котоглаза, сохраняет их и сразу перерисовывает плашку.
pub(crate) fn change_overlay(f: impl FnOnce(&mut crate::config::Overlay)) {
    try_change_overlay(f);
}

/// То же; false — котик был занят и ничего не поменялось.
fn try_change_overlay(f: impl FnOnce(&mut crate::config::Overlay)) -> bool {
    let fps = with_app(|a| {
        f(&mut a.cfg.overlay);
        a.cfg.save();
        a.try_hotkey();
        a.cfg.overlay.on && a.cfg.overlay.has("fps")
    });
    let Some(fps) = fps else { return false };
    crate::fps::ensure(fps);
    home::eye_changed();
    sensors_now();
    true
}

unsafe fn register(class: &str, hinst: HINSTANCE) {
    let name = wide(class);
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(wndproc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: null_mut(),
        hCursor: LoadCursorW(null_mut(), IDC_HAND),
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: name.as_ptr(),
    };
    RegisterClassW(&wc);
}

/// `claudecat.exe home ears` или `home cat` — открыть сразу нужную страницу.
fn page_arg() -> String {
    std::env::args().nth(2).unwrap_or_default()
}

fn page_code(p: &str) -> usize {
    match p {
        "ears" => 1,
        "cat" => 2,
        "fleas" => 3,
        "litter" => 4,
        "alarm" => 5,
        "tg" | "telegram" => 6,
        "switch" => 7,
        "tips" => 8,
        "updates" => 9,
        "shop" => 10,
        "health" => 11,
        "week" => 12,
        "tools" => 13,
        "player" => 14,
        _ => 0,
    }
}

pub fn run(demo: bool) {
    run_with(demo, false);
}

/// `open_home` — сразу открыть «Кошкин дом» (если котик уже запущен, попросить его).
pub fn run_with(demo: bool, open_home: bool) {
    // До создания потоков: чистим служебные переменные Claude Code.
    crate::win::scrub_claude_env();
    crate::crash::install();
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // Тестовый котик со своей папкой настроек не мешает настоящему.
        let test = std::env::var_os("CLAUDECAT_DATA_DIR").is_some();
        let mutex_name = wide(if test { "Local\\ClaudeCat.Widget.Test" } else { "Local\\ClaudeCat.Widget" });
        let mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if demo || open_home {
                let h = hook::find_widget();
                if !h.is_null() {
                    let msg = if demo {
                        r#"{"e":"__demo"}"#
                    } else {
                        &format!(r#"{{"e":"__home","p":"{}"}}"#, page_arg())
                    };
                    hook::send(h, msg);
                }
            }
            return;
        }
        let hinst = GetModuleHandleW(null());
        register(WIDGET_CLASS, hinst);
        register(BUBBLE_CLASS, hinst);
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        let (wc, bc, title) = (wide(WIDGET_CLASS), wide(BUBBLE_CLASS), wide("Nortex Cat"));
        let hwnd = CreateWindowExW(
            ex, wc.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hinst, null(),
        );
        if hwnd.is_null() {
            return;
        }
        let bubble = CreateWindowExW(
            ex, bc.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 1, 1, hwnd, null_mut(), hinst, null(),
        );
        MAIN.store(hwnd as *mut c_void, Ordering::Relaxed);
        let tb = wide("TaskbarCreated");
        TASKBAR_MSG.store(RegisterWindowMessageW(tb.as_ptr()), Ordering::Relaxed);

        let mut cfg = Config::load();
        let fresh = cfg.born == 0;
        // день, когда котик поселился у тебя, — его день рождения
        if cfg.born == 0 {
            cfg.born = Clock::now().date();
            cfg.save();
        }
        let (birthday, cat_born) = (cfg.birthday, cfg.born);
        let chatty = cfg.chatty;
        let mut state = State::new();
        state.notify_min_secs = cfg.notify_min_secs;
        let now = Instant::now();
        let app = App {
            hwnd,
            bubble_hwnd: bubble,
            state,
            cfg,
            layout: None,
            grow: 0,
            fit_w: (String::new(), 0, 0),
            tg_ring: None,
            tg_wx: Default::default(),
            tg_pc_sent: (false, Vec::new()),
            life: crate::life::Life::new(Instant::now()),
            flip: false,
            clean_asked: false,
            slow_busy: false,
            visible: false,
            light: false,
            fonts: None,
            cache: TextCache::default(),
            anim: Anim::Sleep,
            anim_since: now,
            tick: 0,
            interval: 0,
            surface: None,
            last_hash: 0,
            last_house: now - Duration::from_secs(5),
            last_top: now,
            top_again: 0,
            drag: None,
            bubble: None,
            bubble_surface: None,
            demo: demo.then_some(now),
            trimmed: false,
            covered: 0,
            hidden_since: now,
            pid: std::process::id(),
            sprites: None,
            sensors: None,
            watcher: crate::watch::Watcher::new(),
            weather: crate::weather::Service::default(),
            hotkey: String::new(),
            hotkey_ok: false,
            pick_key: None,
            ocr_key: None,
            wheel_at: None,
            wheel_acc: 0,
            rec: None,
            voice: VoicePhase::Idle,
            voice_key: None,
            voice_want: None,
            voice_capture: false,
            mood: Mood::new(chatty, now),
            menu_pending: false,
            sense_tick: 0,
            bubble_claude: true,
            bubble_week: false,
            drop_label: String::new(),
            bubble_city: false,
            bubble_doubt: false,
            bubble_act: BubbleAct::None,
            hello: if fresh || std::env::var_os("CLAUDECAT_HELLO").is_some() { 1 } else { 0 },
            hello_at: now + Duration::from_secs(4),
            upd_next: now + Duration::from_secs(120),
            upd_asked: false,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        with_app(|a| {
            a.mood.birthday = birthday;
            a.mood.cat_born = cat_born;
            a.try_hotkey();
            crate::fps::ensure(a.cfg.overlay.on && a.cfg.overlay.has("fps"));
            a.set_interval(125);
            a.on_frame();
            // перезапустился после падения — сказать честно, а не исчезнуть молча
            if let Some(last) = crate::crash::take_last() {
                a.bubble_claude = false;
                let sub = if last.what.is_empty() { "Уже всё хорошо".to_string() } else { format!("Не справился с {} — попробуй другой файл", last.what) };
                a.show_bubble_btn("Ой, я споткнулся", &sub, Face::Sad, 60, Some("Сообщить"));
                a.bubble_act = BubbleAct::Report(last);
            }
        });
        SetTimer(hwnd, T_SENSORS, 1000, None);
        with_app(|a| {
            if a.cfg.toys.has(Toy::Fleas) || a.cfg.toys.has(Toy::Week) {
                crate::fleas::start();
            }
            accept_drops(a.hwnd, a.cfg.toys.has(Toy::Drop));
            if a.cfg.toys.has(Toy::Litter) {
                crate::litter::start();
            }
            crate::toys::publish(&a.cfg.toys);
            crate::plate::set_cfg(&a.cfg.player);
            if a.cfg.toys.has(Toy::Player) {
                crate::player::start();
            }
            a.mood.holidays = a.cfg.toys.has(Toy::Holidays);
            let token = if a.cfg.toys.has(Toy::Telegram) { a.cfg.tg_token.clone() } else { String::new() };
            crate::telegram::want_topics(a.cfg.tg_topics());
            crate::telegram::start(hwnd as usize, WM_APP_TG, &token, a.cfg.tg_chat);
            crate::remote::init(hwnd as usize, WM_APP_BUBBLE);
            crate::awake::listen(hwnd, WM_APP_AWAKE, a.cfg.toys.has(Toy::Keyboard));
        });
        with_app(|a| a.sync_switcher());
        crate::switcher::start(hwnd as usize, WM_APP_SWITCH);
        crate::inuse::start(hwnd as usize, WM_APP_INUSE);
        sensors_now();
        if open_home {
            PostMessageW(hwnd, WM_APP_HOME, page_code(&page_arg()), 0);
        }
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !hook.is_null() {
            UnhookWinEvent(hook);
        }
        APP.with(|a| a.borrow_mut().take());
        CloseHandle(mutex);
    }
}

/// Критичное для Telegram: (заряд, если батарея ≤ 7% и не на зарядке;
/// диски, где меньше 2 ГБ или меньше 2% свободно).
fn pc_critical(s: &crate::sensors::Snapshot) -> (Option<u8>, Vec<(String, u64)>) {
    let low = s.battery.as_ref().filter(|b| !b.on_ac && b.percent <= 7).map(|b| b.percent);
    let full = s
        .disks
        .iter()
        .filter(|d| !d.removable && d.total > 0 && (d.free < 2 << 30 || d.free * 50 < d.total))
        .map(|d| (d.root.clone(), d.free))
        .collect();
    (low, full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picture_task_for_claude() {
        assert!(is_picture("фото 1.jpg") && is_picture("Скрин.PNG") && !is_picture("отчёт.pdf") && !is_picture("видео.mp4"));
        assert!(claude_tag("1234|ClaudeCat") && !claude_tag("p:menu") && !claude_tag("n:Сайт\u{1f}C:\\x\u{1f}y") && !claude_tag("img:C:\\a|b.jpg"));
        assert_eq!(pic_task(" почини\n эту  ошибку ", r"C:\pics\tg-1.jpg"), r"почини эту ошибку (картинка: C:\pics\tg-1.jpg)");
        assert_eq!(pic_task("", "x.png"), "Посмотри картинку: x.png");
    }

    #[test]
    fn question_buttons() {
        assert_eq!(question_options("Какую базу взять?\n1. SQLite\n2. Postgres"), vec![(1, "SQLite".to_string()), (2, "Postgres".to_string())]);
        // два вопроса — цифра сработает только в первом, кнопок нет
        assert!(question_options("Какую базу?\n1. A\n2. B\nКакой язык?\n1. Rust\n2. Go").is_empty());
        assert!(question_options("Bash: rm -rf build").is_empty());
        let rows = |kb: crate::telegram::Kb| match kb {
            crate::telegram::Kb::Rows(r) => r.into_iter().flatten().map(|b| b.1).collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        assert_eq!(rows(claude_kb("Нужно разрешение", "Bash: ls", false, 7)), ["c:1:7", "c:e:7"]);
        assert_eq!(rows(claude_kb("Задал тебе вопрос", "Что?\n1. Да\n2. Нет", true, 8)), ["c:1:8", "c:2:8", "r"]);
        assert!(rows(claude_kb("", "", false, 0)).is_empty());
        // старые кнопки
        use crate::state::Live;
        let need = |n| Some(Live { need: Some(n), working: false, prompts: 2 });
        assert_eq!(stale_key("1:7", need(7)), None, "ждёт этого вопроса");
        assert!(stale_key("1:7", need(8)).is_some(), "уже другой вопрос");
        assert!(stale_key("e:7", Some(Live { need: None, working: true, prompts: 2 })).is_some(), "ответили на компьютере");
        assert!(stale_key("1", need(7)).is_some(), "кнопка без номера");
        assert!(stale_key("1:7", None).is_some(), "котик перезапускался");
        let work = |p| Some(Live { need: None, working: true, prompts: p });
        assert_eq!(stale_key("s:2", work(3)), None, "делает задачу из Telegram");
        assert_eq!(stale_key("s:2", work(2)), None, "ещё не взял");
        assert!(stale_key("s:2", work(4)).is_some(), "уже следующая задача");
        assert!(stale_key("s:2", Some(Live { need: None, working: false, prompts: 3 })).is_some(), "закончил");
    }
}
