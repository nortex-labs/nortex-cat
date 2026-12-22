//! Мяу-свитчер: котик замечает текст в неправильной раскладке
//! («ghbdtn» вместо «привет»), у курсора появляется лапка с «Tab».
//! Tab, пока видна лапка, стирает неправильные слова, печатает правильные
//! и переключает раскладку. В остальное время Tab работает как обычно.
//! Выделенный текст переводится в другую раскладку своим сочетанием клавиш.
//!
//! Опечатки котик исправляет сам, пока печатаешь: слова нет в словаре — ставит
//! самый правдоподобный вариант из словаря Windows. По желанию — мелочи
//! (пробел после запятой, заглавная после точки, «i» → «I», тире) и раскладка
//! без Tab. Не то исправил — Backspace сразу после: вернёт как было и запомнит.
//! Выделенный текст целиком исправляется своим сочетанием клавиш.
//!
//! Как узнаём: каждое законченное слово проверяем словарями проверки
//! орфографии Windows. В своей раскладке не слово, а в другой — слово:
//! значит, раскладка не та.
//!
//! Что помним: только нажатия в текущем поле — в памяти, до клика мышью,
//! Enter, стрелок или смены окна. На диск — только слова из списка
//! «Не исправлять» (вписал сам или 3 раза вернул). Никуда не отправляем.
//! В полях паролей, играх и программах-исключениях лапка не появляется.
//!
//! Всё живёт в своём потоке: перехват клавиатуры не должен ждать котика,
//! пока тот рисует или считает.

use crate::canvas::Canvas;
use crate::scene::px;
use crate::text::{font_face, render};
use crate::win::{ensure_surface, wide, Surface};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- раскладки

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Ru,
}

impl Lang {
    pub fn other(self) -> Lang {
        match self {
            Lang::En => Lang::Ru,
            Lang::Ru => Lang::En,
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Lang::En => "en-US",
            Lang::Ru => "ru-RU",
        }
    }

    fn primary(self) -> usize {
        match self {
            Lang::En => 0x09,
            Lang::Ru => 0x19,
        }
    }

    fn from_hkl(hkl: usize) -> Option<Lang> {
        match hkl & 0x3FF {
            0x09 => Some(Lang::En),
            0x19 => Some(Lang::Ru),
            _ => None,
        }
    }
}

/// Клавиша → (английская, английская с Shift, русская, русская с Shift).
/// Стандартные раскладки «США» и «Русская» (ЙЦУКЕН).
const KEYS: &[(u8, char, char, char, char)] = &[
    (b'Q', 'q', 'Q', 'й', 'Й'),
    (b'W', 'w', 'W', 'ц', 'Ц'),
    (b'E', 'e', 'E', 'у', 'У'),
    (b'R', 'r', 'R', 'к', 'К'),
    (b'T', 't', 'T', 'е', 'Е'),
    (b'Y', 'y', 'Y', 'н', 'Н'),
    (b'U', 'u', 'U', 'г', 'Г'),
    (b'I', 'i', 'I', 'ш', 'Ш'),
    (b'O', 'o', 'O', 'щ', 'Щ'),
    (b'P', 'p', 'P', 'з', 'З'),
    (b'A', 'a', 'A', 'ф', 'Ф'),
    (b'S', 's', 'S', 'ы', 'Ы'),
    (b'D', 'd', 'D', 'в', 'В'),
    (b'F', 'f', 'F', 'а', 'А'),
    (b'G', 'g', 'G', 'п', 'П'),
    (b'H', 'h', 'H', 'р', 'Р'),
    (b'J', 'j', 'J', 'о', 'О'),
    (b'K', 'k', 'K', 'л', 'Л'),
    (b'L', 'l', 'L', 'д', 'Д'),
    (b'Z', 'z', 'Z', 'я', 'Я'),
    (b'X', 'x', 'X', 'ч', 'Ч'),
    (b'C', 'c', 'C', 'с', 'С'),
    (b'V', 'v', 'V', 'м', 'М'),
    (b'B', 'b', 'B', 'и', 'И'),
    (b'N', 'n', 'N', 'т', 'Т'),
    (b'M', 'm', 'M', 'ь', 'Ь'),
    (0xBA, ';', ':', 'ж', 'Ж'),
    (0xDE, '\'', '"', 'э', 'Э'),
    (0xDB, '[', '{', 'х', 'Х'),
    (0xDD, ']', '}', 'ъ', 'Ъ'),
    (0xBC, ',', '<', 'б', 'Б'),
    (0xBE, '.', '>', 'ю', 'Ю'),
    (0xC0, '`', '~', 'ё', 'Ё'),
    (0xBF, '/', '?', '.', ','),
    (0xDC, '\\', '|', '\\', '/'),
    (0xBD, '-', '_', '-', '_'),
    (0xBB, '=', '+', '=', '+'),
    (b'1', '1', '!', '1', '!'),
    (b'2', '2', '@', '2', '"'),
    (b'3', '3', '#', '3', '№'),
    (b'4', '4', '$', '4', ';'),
    (b'5', '5', '%', '5', '%'),
    (b'6', '6', '^', '6', ':'),
    (b'7', '7', '&', '7', '?'),
    (b'8', '8', '*', '8', '*'),
    (b'9', '9', '(', '9', '('),
    (b'0', '0', ')', '0', ')'),
    (b' ', ' ', ' ', ' ', ' '),
];

/// Что печатает клавиша в раскладке.
pub fn key_char(vk: u8, shift: bool, lang: Lang) -> Option<char> {
    let k = KEYS.iter().find(|k| k.0 == vk)?;
    Some(match (lang, shift) {
        (Lang::En, false) => k.1,
        (Lang::En, true) => k.2,
        (Lang::Ru, false) => k.3,
        (Lang::Ru, true) => k.4,
    })
}

/// Тот же знак, набранный в другой раскладке: «g» → «п».
pub fn convert_char(c: char, from: Lang) -> char {
    for k in KEYS {
        let (lo, hi, to_lo, to_hi) = match from {
            Lang::En => (k.1, k.2, k.3, k.4),
            Lang::Ru => (k.3, k.4, k.1, k.2),
        };
        if c == lo {
            return to_lo;
        }
        if c == hi {
            return to_hi;
        }
    }
    c
}

pub fn convert(s: &str, from: Lang) -> String {
    s.chars().map(|c| convert_char(c, from)).collect()
}

/// В какой раскладке набран текст: кириллицы больше латиницы — русская.
pub fn guess_lang(s: &str) -> Lang {
    let ru = s.chars().filter(|c| ('а'..='я').contains(&c.to_lowercase().next().unwrap_or(*c)) || *c == 'ё' || *c == 'Ё').count();
    let en = s.chars().filter(|c| c.is_ascii_alphabetic()).count();
    if ru > en {
        Lang::Ru
    } else {
        Lang::En
    }
}

/// Слово без знаков по краям («привет,» → «привет»).
fn trim_word(s: &str) -> &str {
    s.trim_matches(|c: char| !c.is_alphanumeric())
}

/// Годится для проверки: буквы (и дефис или апостроф внутри), без цифр.
fn wordlike(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphabetic() || c == '-' || c == '\'') && s.chars().any(|c| c.is_alphabetic())
}

// ---------------------------------------------------------------- словари Windows

type Release = unsafe extern "system" fn(*mut c_void) -> u32;
type IsSupported = unsafe extern "system" fn(*mut c_void, *const u16, *mut i32) -> i32;
type CreateChecker = unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> i32;
type Check = unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> i32;
type Next = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
type Suggest = unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> i32;
type EnumNext = unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16, *mut u32) -> i32;

/// Строка от COM: прочитать и освободить.
unsafe fn take_wstr(p: *mut u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
    windows_sys::Win32::System::Com::CoTaskMemFree(p as _);
    s
}

unsafe fn method<T: Copy>(obj: *mut c_void, slot: usize) -> T {
    let vtbl = *(obj as *const *const usize);
    std::mem::transmute_copy(&*vtbl.add(slot))
}

unsafe fn release(obj: *mut c_void) {
    if !obj.is_null() {
        method::<Release>(obj, 2)(obj);
    }
}

/// Проверка орфографии Windows (ISpellChecker), русский и английский.
struct Speller {
    ru: *mut c_void,
    en: *mut c_void,
    used: Instant,
}

const CLSID_SPELL_FACTORY: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x7AB36653_1796_484B_BDFA_E74F1DB7C1DC);
const IID_SPELL_FACTORY: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x8E018A9D_2415_4677_BF08_794EA61F94BB);

impl Speller {
    fn new() -> Option<Speller> {
        use windows_sys::Win32::System::Com::*;
        unsafe {
            let mut f: *mut c_void = null_mut();
            if CoCreateInstance(&CLSID_SPELL_FACTORY, null_mut(), CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER, &IID_SPELL_FACTORY, &mut f) < 0 || f.is_null() {
                return None;
            }
            let make = |lang: Lang| -> *mut c_void {
                let tag = wide(lang.tag());
                let mut ok = 0i32;
                if method::<IsSupported>(f, 4)(f, tag.as_ptr(), &mut ok) < 0 || ok == 0 {
                    return null_mut();
                }
                let mut c: *mut c_void = null_mut();
                if method::<CreateChecker>(f, 5)(f, tag.as_ptr(), &mut c) < 0 {
                    return null_mut();
                }
                c
            };
            let (ru, en) = (make(Lang::Ru), make(Lang::En));
            release(f);
            if ru.is_null() || en.is_null() {
                release(ru);
                release(en);
                return None;
            }
            Some(Speller { ru, en, used: Instant::now() })
        }
    }

    fn checker(&mut self, lang: Lang) -> *mut c_void {
        self.used = Instant::now();
        match lang {
            Lang::Ru => self.ru,
            Lang::En => self.en,
        }
    }

    /// Варианты исправления от Windows (до пяти).
    fn suggest(&mut self, lang: Lang, word: &str) -> Vec<String> {
        let c = self.checker(lang);
        let w = wide(word);
        let mut out = Vec::new();
        unsafe {
            let mut e: *mut c_void = null_mut();
            if method::<Suggest>(c, 5)(c, w.as_ptr(), &mut e) < 0 || e.is_null() {
                return out;
            }
            while out.len() < 5 {
                let (mut s, mut got) = (null_mut(), 0u32);
                if method::<EnumNext>(e, 3)(e, 1, &mut s, &mut got) != 0 || got == 0 {
                    break;
                }
                out.push(take_wstr(s));
            }
            release(e);
        }
        out
    }

    /// Слово правильное в этом языке.
    fn ok(&mut self, lang: Lang, word: &str) -> bool {
        let c = self.checker(lang);
        let w = wide(word);
        unsafe {
            let mut errs: *mut c_void = null_mut();
            if method::<Check>(c, 4)(c, w.as_ptr(), &mut errs) < 0 || errs.is_null() {
                return false;
            }
            let mut e: *mut c_void = null_mut();
            let hr = method::<Next>(errs, 3)(errs, &mut e);
            release(e);
            release(errs);
            hr == 1 // S_FALSE — ошибок нет
        }
    }
}

impl crate::typo::Dict for Speller {
    fn keep(&self, word: &str) -> bool {
        kept(word)
    }
    fn ok(&mut self, lang: Lang, word: &str) -> bool {
        Speller::ok(self, lang, word)
    }
    fn suggest(&mut self, lang: Lang, word: &str) -> Vec<String> {
        Speller::suggest(self, lang, word)
    }
}

impl Drop for Speller {
    fn drop(&mut self) {
        unsafe {
            release(self.ru);
            release(self.en);
        }
    }
}

/// Словари Windows для тестов других модулей.
#[cfg(test)]
pub(crate) fn test_speller() -> impl crate::typo::Dict {
    Speller::new().expect("словари Windows")
}

/// Есть ли словари (для страницы). Проверяется один раз.
pub fn dictionaries() -> Option<bool> {
    match DICTS.load(Ordering::Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

static DICTS: AtomicU32 = AtomicU32::new(0);

// ---------------------------------------------------------------- оценка слова

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Слово в своей раскладке — всё хорошо.
    Right,
    /// В своей раскладке не слово, а в другой — слово.
    Wrong(Lang),
    /// Одна буква, цифры или знаки: не решает, но и не мешает.
    Short,
    /// В своей раскладке не слово, в другой похоже на слово, но словарь его
    /// не знает (опечатка, сленг, имя). Цепочку не рвёт.
    Odd,
    /// Непонятно (код, цифры вперемешку с буквами).
    Unknown,
}

/// Слово, набранное в `lang`. `ok(язык, слово)` — проверка словарём.
pub fn judge(typed: &str, lang: Lang, mut ok: impl FnMut(Lang, &str) -> bool) -> Verdict {
    let orig = trim_word(typed);
    let conv_full = convert(typed, lang);
    let conv = trim_word(&conv_full);
    if !wordlike(conv) {
        // в другой раскладке это не похоже на слово (цифры, знаки)
        if wordlike(orig) && ok(lang, orig) {
            return Verdict::Right;
        }
        return if orig.chars().any(|c| c.is_alphabetic()) { Verdict::Unknown } else { Verdict::Short };
    }
    let conv_n = conv.chars().count();
    if conv_n < 2 {
        return Verdict::Short;
    }
    let own_word = wordlike(orig);
    // Знаки по краям, которые в другой раскладке — буквы («[p» → «хз»): обрезанное
    // «p» словарь считает словом, поэтому сначала проверяем другую раскладку.
    if orig.chars().count() < conv_n {
        if ok(lang.other(), conv) {
            return Verdict::Wrong(lang.other());
        }
        return if own_word && ok(lang, orig) { Verdict::Right } else { Verdict::Odd };
    }
    if own_word && ok(lang, orig) {
        return Verdict::Right;
    }
    // «ютуб» в английской — «.ne,»: без знаков остаётся «ne», а это уже не то слово
    if conv_n < orig.chars().count() && crate::words::rank(lang, orig).is_some() {
        return Verdict::Right;
    }
    if ok(lang.other(), conv) {
        Verdict::Wrong(lang.other())
    } else {
        Verdict::Odd
    }
}

// ---------------------------------------------------------------- снаружи

static ON: AtomicBool = AtomicBool::new(false);
/// Опечатки — сами, пока печатаешь.
static TYPOS: AtomicBool = AtomicBool::new(false);
/// Не уверен, как исправить, — спросить: мордочка над словом и список вариантов.
static ASK: AtomicBool = AtomicBool::new(false);
/// На вопрос не ответили — решает нейросеть (`brain.rs`).
static NET: AtomicBool = AtomicBool::new(false);
/// Мелочи — сами.
static AUTO: AtomicBool = AtomicBool::new(false);
/// Раскладка — сама, без Tab.
static LAYOUT_AUTO: AtomicBool = AtomicBool::new(false);
/// Сочетание «исправить выделенное» и удалось ли его занять.
static FIX_HOTKEY: Mutex<Option<crate::keys::Combo>> = Mutex::new(None);
static FIX_OK: AtomicU32 = AtomicU32::new(0);
/// «Кошачья неделя» считает нажатия, клики и путь мыши — перехват нужен и без свитчера.
static COUNT: AtomicBool = AtomicBool::new(false);
static KEYS_N: AtomicU64 = AtomicU64::new(0);
static CLICKS: AtomicU64 = AtomicU64::new(0);
/// Путь мыши в пикселях.
static MOUSE_PX: AtomicU64 = AtomicU64::new(0);
static MOUSE_AT: AtomicU64 = AtomicU64::new(u64::MAX);
/// Какие клавиши сейчас зажаты: автоповтор не считаем.
static KEY_HELD: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
static PAW: AtomicBool = AtomicBool::new(false);
static TAB_EATEN: AtomicBool = AtomicBool::new(false);
static GAME: AtomicUsize = AtomicUsize::new(0);
static TEST: AtomicBool = AtomicBool::new(false);
/// Поток перехвата (только слушает клавиши) и рабочий поток (словари, лапка, исправление).
static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
/// Номер поколения потока перехвата: завис старый — запускаем новый, старый уходит.
static HOOK_GEN: AtomicU32 = AtomicU32::new(0);
/// Когда перехват последний раз что-то видел (GetTickCount) — клавишу или мышь, любую.
static HOOK_SEEN: AtomicU32 = AtomicU32::new(0);
/// Когда поток перехвата последний раз ответил сторожу.
static HOOK_PONG: AtomicU32 = AtomicU32::new(0);
/// Перехват не дождался буфера и пропустил нажатие: буфер больше не верен.
static BUF_LOST: AtomicBool = AtomicBool::new(false);
static WORK_THREAD: AtomicU32 = AtomicU32::new(0);
static MAIN: AtomicUsize = AtomicUsize::new(0);
static MAIN_MSG: AtomicU32 = AtomicU32::new(0);
static SKIP: Mutex<Vec<String>> = Mutex::new(Vec::new());
static HOTKEY: Mutex<Option<crate::keys::Combo>> = Mutex::new(None);
static HOTKEY_OK: AtomicU32 = AtomicU32::new(0);
/// Где появлялась лапка: (exe, сколько раз).
static SEEN: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());
/// Нажатия в текущем поле.
static BUF: Mutex<Buf> = Mutex::new(Buf { keys: Vec::new(), fg: 0, caps: false, chain: Chain::NEW, undo: None, undo_now: None, no_layout: false, fixed: None, doubts: Vec::new(), returned: Vec::new(), gen: 0 });

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

const M_WORD: u32 = WM_APP + 40;
const M_FIX: u32 = WM_APP + 41;
const M_CONFIG: u32 = WM_APP + 42;
const M_HIDE: u32 = WM_APP + 43;
const M_REHOOK: u32 = WM_APP + 44;
/// Backspace сразу после исправления — вернуть как было.
const M_UNDO: u32 = WM_APP + 45;
/// Сомнения изменились или исчезли.
const M_DOUBT: u32 = WM_APP + 46;
/// Щёлкнули по котику на панели задач: открыть список.
const M_OPEN: u32 = WM_APP + 47;
/// Esc при открытом списке.
const M_CLOSE: u32 = WM_APP + 48;
/// Запомнить слова из `TO_LEARN`.
const M_LEARN: u32 = WM_APP + 49;
const T_HIDE: usize = 1;
const T_IDLE: usize = 2;
const T_WATCH: usize = 3;
const T_FX: usize = 4;
const T_DOUBT: usize = 5;
const HOTKEY_ID: i32 = 7;
const FIX_HOTKEY_ID: i32 = 8;
/// Лапка висит столько, если не нажать Tab.
const PAW_FOR: u32 = 12000;
/// Словари выгружаются, если долго не нужны.
const SPELLER_IDLE: Duration = Duration::from_secs(180);

/// Что сообщить котику: 1 — лапка появилась, 2 — исправил.
pub const NOTE_PAW: usize = 1;
pub const NOTE_FIXED: usize = 2;
/// Исправил опечатку или склеил слово.
pub const NOTE_TYPO: usize = 3;
/// Цифра на котике (сколько слов под вопросом) изменилась.
pub const NOTE_DOUBT: usize = 4;

/// Запуск при старте котика.
pub fn start(main: usize, msg: u32) {
    MAIN.store(main, Ordering::Relaxed);
    MAIN_MSG.store(msg, Ordering::Relaxed);
    TEST.store(std::env::var_os("CLAUDECAT_DATA_DIR").is_some(), Ordering::Relaxed);
    load_learned();
    std::thread::spawn(work_main);
    spawn_hook();
}

/// Новый поток перехвата (при старте и когда старый завис).
fn spawn_hook() {
    let gen = HOOK_GEN.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || hook_main(gen));
}

fn tick() -> u32 {
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount() }
}

/// Когда Windows последний раз получила ввод от человека или программы.
fn last_input() -> Option<u32> {
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    (unsafe { GetLastInputInfo(&mut li) } != 0).then_some(li.dwTime)
}

/// `a` позже `b` больше чем на `ms` (с учётом перехода счётчика через ноль).
fn later(a: u32, b: u32, ms: u32) -> bool {
    (a.wrapping_sub(b) as i32) > ms as i32
}

/// Настройки: включён ли, программы-исключения, сочетание для выделенного.
/// Что делать самому: опечатки, мелочи, раскладка.
#[derive(Clone, Copy, Debug, Default)]
pub struct Auto {
    pub typos: bool,
    pub tidy: bool,
    pub layout: bool,
    /// Спрашивать, когда не уверен.
    pub ask: bool,
    /// Не отвечают — решает нейросеть.
    pub net: bool,
}

pub fn configure(on: bool, auto: Auto, skip: &[String], hotkey: Option<crate::keys::Combo>, fix_hotkey: Option<crate::keys::Combo>) {
    ON.store(on, Ordering::Relaxed);
    TYPOS.store(auto.typos, Ordering::Relaxed);
    ASK.store(auto.typos && auto.ask, Ordering::Relaxed);
    NET.store(auto.typos && auto.net, Ordering::Relaxed);
    AUTO.store(auto.tidy, Ordering::Relaxed);
    LAYOUT_AUTO.store(auto.layout, Ordering::Relaxed);
    *lock(&FIX_HOTKEY) = fix_hotkey;
    *lock(&SKIP) = skip.iter().map(|s| s.to_lowercase()).collect();
    *lock(&HOTKEY) = hotkey;
    post(&HOOK_THREAD, M_CONFIG);
    post(&WORK_THREAD, M_CONFIG);
}

/// Считать ли нажатия, клики и путь мыши (только числа, без самих клавиш).
pub fn set_counting(on: bool) {
    if COUNT.swap(on, Ordering::Relaxed) != on {
        post(&HOOK_THREAD, M_CONFIG);
        post(&WORK_THREAD, M_CONFIG);
    }
}

/// Сколько набежало с прошлого раза: (нажатия, клики, путь мыши в пикселях).
pub fn take_counts() -> (u64, u64, u64) {
    (KEYS_N.swap(0, Ordering::Relaxed), CLICKS.swap(0, Ordering::Relaxed), MOUSE_PX.swap(0, Ordering::Relaxed))
}

fn hooked() -> bool {
    ON.load(Ordering::Relaxed) || COUNT.load(Ordering::Relaxed)
}

/// Окно игры или видео во весь экран (0 — нет) — там не мешаем. Именно окно: смотрим на него
/// раз в несколько секунд, а перейти в другое и печатать могут сразу.
pub fn set_game(hwnd: usize) {
    GAME.store(hwnd, Ordering::Relaxed);
}

fn in_game(fg: HWND) -> bool {
    !fg.is_null() && GAME.load(Ordering::Relaxed) == fg as usize
}

/// Где появлялась лапка (для страницы).
pub fn seen() -> Vec<(String, u32)> {
    lock(&SEEN).clone()
}

/// Удалось ли занять сочетание «исправить выделенное».
pub fn fix_hotkey_ok() -> Option<bool> {
    match FIX_OK.load(Ordering::Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// Удалось ли занять сочетание для выделенного: None — ещё не пробовали.
pub fn hotkey_ok() -> Option<bool> {
    match HOTKEY_OK.load(Ordering::Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

fn post(thread: &AtomicU32, m: u32) {
    let t = thread.load(Ordering::Relaxed);
    if t != 0 {
        unsafe { PostThreadMessageW(t, m, 0, 0) };
    }
}

fn note_main(what: usize) {
    let h = MAIN.load(Ordering::Relaxed);
    if h != 0 {
        unsafe { PostMessageW(h as HWND, MAIN_MSG.load(Ordering::Relaxed), what, 0) };
    }
}

// ---------------------------------------------------------------- нажатия

#[derive(Clone, Copy, Debug)]
struct Key {
    vk: u8,
    shift: bool,
    lang: Option<Lang>,
}

impl Key {
    fn ch(&self) -> char {
        key_char(self.vk, self.shift, self.lang.unwrap_or(Lang::En)).unwrap_or(' ')
    }
}

/// Цепочка слов в неправильной раскладке: откуда, в какую раскладку надо, сколько букв, самое длинное слово.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Run {
    start: usize,
    to: Lang,
    letters: usize,
    longest: usize,
}

impl Run {
    /// Хватит, чтобы показать лапку: не одно короткое слово.
    fn ready(&self) -> bool {
        self.letters >= 4 && self.longest >= 3
    }
}

/// Однобуквенное слово: в другой раскладке оно слово («b» → «и», «z» → «я»)
/// или нет («a» → «ф»). Знаки и цифры — ни то ни другое.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ShortKind {
    Word,
    NotWord,
    Sign,
}

/// Однобуквенные слова, которые часто пишут перед словом в неправильной раскладке.
pub(crate) fn short_kind(typed: &str, lang: Lang) -> ShortKind {
    let conv = convert(typed, lang);
    let conv = trim_word(&conv).to_lowercase();
    if !conv.chars().any(|c| c.is_alphabetic()) {
        return ShortKind::Sign;
    }
    let words: &[&str] = match lang.other() {
        Lang::Ru => &["а", "в", "и", "к", "о", "с", "у", "я", "ж"],
        Lang::En => &["a", "i"],
    };
    if words.contains(&conv.as_str()) {
        ShortKind::Word
    } else {
        ShortKind::NotWord
    }
}

/// Что накопилось из слов в текущем поле.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chain {
    /// Цепочка слов в неправильной раскладке.
    run: Option<Run>,
    /// Начало непонятных слов (опечаток) перед цепочкой: войдут в исправление,
    /// если следом пойдут слова в неправильной раскладке.
    odd: Option<usize>,
    /// Начало однобуквенных слов перед цепочкой («Steam b gjbuhfq» — «b» это «и»):
    /// сами по себе ничего не решают, но исправляются вместе с цепочкой.
    short: Option<usize>,
}

impl Chain {
    const NEW: Chain = Chain { run: None, odd: None, short: None };

    fn clear(&mut self) {
        *self = Chain::NEW;
    }

    /// Стёрли буквы до `len`: всё, что начиналось дальше, забыть.
    fn cut(&mut self, len: usize) {
        if self.run.is_some_and(|r| r.start > len) {
            self.run = None;
        }
        if self.odd.is_some_and(|s| s > len) {
            self.odd = None;
        }
        if self.short.is_some_and(|s| s > len) {
            self.short = None;
        }
    }

    /// Ещё одно законченное слово (с `start`, `letters` букв).
    fn step(&mut self, v: Verdict, start: usize, letters: usize, short: ShortKind) {
        match v {
            Verdict::Wrong(to) => {
                let r = match self.run {
                    Some(r) if r.to == to => r,
                    _ => {
                        let from = [self.odd, self.short].into_iter().flatten().min().unwrap_or(start);
                        Run { start: from, to, letters: 0, longest: 0 }
                    }
                };
                self.run = Some(Run { letters: r.letters + letters, longest: r.longest.max(letters), ..r });
                self.odd = None;
                self.short = None;
            }
            // опечатка или сленг посреди неправильной раскладки — цепочка продолжается
            Verdict::Odd => {
                if self.run.is_none() && self.odd.is_none() {
                    self.odd = Some(start);
                }
            }
            Verdict::Short => match short {
                ShortKind::Word => {
                    if self.run.is_none() && self.short.is_none() {
                        self.short = Some(start);
                    }
                }
                // «a», «I» — слово в своей раскладке: что было до него, не трогаем
                ShortKind::NotWord => {
                    if self.run.is_none() {
                        self.short = None;
                    }
                }
                ShortKind::Sign => {}
            },
            Verdict::Right | Verdict::Unknown => self.clear(),
        }
    }
}

/// Исправленное котиком: было `was`, стало `now` (оба без пробела после),
/// раскладку вернуть на `layout`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Undo {
    was: String,
    now: String,
    layout: Option<Lang>,
    /// Пробел после исправленного уже стёрли: ещё один Backspace — вернуть.
    armed: bool,
}

/// Замена в поле: `len` нажатий с `start` (там набрано `was`) — на `text`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Swap {
    start: usize,
    len: usize,
    was: String,
    text: String,
}

/// Слово, которое котик не решился исправить сам.
#[derive(Clone, Debug, PartialEq)]
struct Doubt {
    id: u64,
    /// Где начинается (в нажатиях) и что набрано — без знаков по краям.
    start: usize,
    word: String,
    opts: Vec<String>,
    /// Больше вариантов, с ценами, — для нейросети.
    wide: Vec<crate::brain::Opt>,
    /// Нейросеть уже спросили.
    asked: bool,
    /// Она уверена в первом варианте: исправить, как только перестанут печатать.
    fix: bool,
    born: Instant,
    /// Следующее слово уже набрано: сам котик его больше не исправит — можно спрашивать.
    ripe: bool,
    /// Нажали крестик.
    off: bool,
}

impl Doubt {
    fn end(&self) -> usize {
        self.start + self.word.chars().count()
    }
}

/// Больше вопросов разом не держим: самые старые забываются.
const DOUBTS_MAX: usize = 8;
/// Последнее слово: ждём, не станет ли понятно по следующему, и только потом спрашиваем.
const DOUBT_WAIT: Duration = Duration::from_millis(900);
/// На цифру не реагируют столько — спросить нейросеть.
const NET_WAIT: Duration = Duration::from_secs(5);
/// Нейросеть правит в паузе: столько миллисекунд не нажимали клавиш.
const NET_PAUSE: u32 = 450;
/// Когда нажали последнюю клавишу.
static LAST_KEY: AtomicU32 = AtomicU32::new(0);
/// Ответы нейросети, которые рабочий поток ещё не забрал.
static NET_SAID: Mutex<Vec<crate::brain::Answer>> = Mutex::new(Vec::new());
/// Что нейросеть уже исправляла сама. Набрали то же слово снова — значит, оно было верным
/// или она ошиблась: второй раз не правит, только подсказывает.
static NET_DID: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn net_said(a: crate::brain::Answer) {
    lock(&NET_SAID).push(a);
    post(&WORK_THREAD, M_DOUBT);
}

struct Buf {
    keys: Vec<Key>,
    /// Активное окно (как число — чтобы жить в static).
    fg: usize,
    caps: bool,
    chain: Chain,
    /// Что котик только что исправил сам: Backspace следующим нажатием вернёт.
    undo: Option<Undo>,
    /// Backspace нажат — рабочий поток возвращает это.
    undo_now: Option<Undo>,
    /// Раскладку здесь уже возвращали — до конца поля сами не трогаем.
    no_layout: bool,
    /// Слово, которое котик только что исправил: (начало, как набрали, как стало).
    /// Нужно, чтобы склеить его со следующим: «Приве» → «Привет», потом «т».
    fixed: Option<(usize, String, String)>,
    /// Слова, о которых надо спросить, — по порядку в тексте.
    doubts: Vec<Doubt>,
    /// Вернули как было — и ждём, оставят ли (пробел, точка, Enter): только тогда слово
    /// запоминаем. Стирают дальше или дописывают — это была просто опечатка.
    returned: Vec<String>,
    /// Растёт при каждом сбросе: рабочий поток так видит, что его слово устарело.
    gen: u64,
}

impl Buf {
    /// Текст с `start` длиной `len` заменили на `new` букв: сдвинуть вопросы после него.
    fn doubts_moved(&mut self, start: usize, len: usize, new: usize) {
        self.doubts.retain(|d| d.end() <= start || d.start >= start + len);
        for d in self.doubts.iter_mut().filter(|d| d.start >= start + len) {
            d.start = d.start + new - len;
        }
    }

    /// Вопросы больше не про это место.
    fn forget_doubts(&mut self) {
        if !self.doubts.is_empty() {
            self.doubts.clear();
            post(&WORK_THREAD, M_DOUBT);
        }
    }

    /// Вопрос о слове с `start`: новый или обновить варианты старого. Нет вариантов — убрать.
    fn doubt(&mut self, start: usize, word: &str, opts: Vec<String>, wide: Vec<crate::brain::Opt>, ripe: bool) {
        if let Some(i) = self.doubts.iter().position(|d| d.start == start && d.word == word) {
            if opts.is_empty() {
                self.doubts.remove(i);
            } else {
                if !self.doubts[i].asked {
                    self.doubts[i].opts = opts;
                    self.doubts[i].wide = wide;
                }
                self.doubts[i].ripe |= ripe;
            }
            return;
        }
        if opts.is_empty() {
            return;
        }
        static ID: AtomicU64 = AtomicU64::new(1);
        let d = Doubt { id: ID.fetch_add(1, Ordering::Relaxed), start, word: word.to_string(), opts, wide, asked: false, fix: false, born: Instant::now(), ripe, off: false };
        self.doubts.retain(|o| o.end() <= d.start || o.start >= d.end());
        let at = self.doubts.iter().position(|o| o.start > start).unwrap_or(self.doubts.len());
        self.doubts.insert(at, d);
        if self.doubts.len() > DOUBTS_MAX {
            self.doubts.remove(0);
        }
    }

    fn reset(&mut self) {
        self.keys.clear();
        self.forget_doubts();
        self.chain.clear();
        self.undo = None;
        self.returned.clear();
        self.no_layout = false;
        self.fixed = None;
        self.gen += 1;
        if PAW.load(Ordering::Relaxed) {
            post(&WORK_THREAD, M_HIDE);
        }
    }

    /// Нажатие (из перехвата — быстро, без словарей).
    fn key(&mut self, vk: u32) -> bool {
        let fg = unsafe { GetForegroundWindow() };
        if fg as usize != self.fg || BUF_LOST.swap(false, Ordering::Relaxed) {
            self.fg = fg as usize;
            self.reset();
        }
        if vk == VK_CAPITAL as u32 {
            self.caps = !self.caps;
            return false;
        }
        // одни модификаторы ничего не меняют
        if matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return false;
        }
        let down = |k: u16| unsafe { GetAsyncKeyState(k as i32) } < 0;
        if down(VK_CONTROL) || down(VK_MENU) || down(VK_LWIN) || down(VK_RWIN) {
            self.reset();
            return false;
        }
        // вернули как было и на этом закончили слово — оно и правда такое
        if !self.returned.is_empty() {
            let words = std::mem::take(&mut self.returned);
            let end = vk == b' ' as u32 || vk == VK_RETURN as u32 || (vk <= 0xFF && Lang::from_hkl(unsafe { GetKeyboardLayout(GetWindowThreadProcessId(fg, null_mut())) } as usize).and_then(|l| key_char(vk as u8, down(VK_SHIFT), l)).is_some_and(|c| !c.is_alphanumeric()));
            if end {
                lock(&TO_LEARN).extend(words);
                post(&WORK_THREAD, M_LEARN);
            }
        }
        if vk == VK_BACK as u32 {
            // после исправления первый Backspace просто стирает пробел, второй подряд —
            // возвращает как было; его забираем себе, иначе он может дойти до программы
            // уже после возвращённого слова и съесть его последнюю букву.
            // Раньше возвращал первый: убираешь пробел перед запятой — и опечатка снова на месте
            if let Some(u) = self.undo.as_mut().filter(|u| !u.armed) {
                u.armed = true;
                if self.keys.pop().is_some() {
                    self.chain.cut(self.keys.len());
                }
                return false;
            }
            if let Some(u) = self.undo.take() {
                self.undo_now = Some(u);
                self.keys.clear();
                self.forget_doubts();
                self.chain.clear();
                self.fixed = None;
                self.gen += 1;
                post(&WORK_THREAD, M_UNDO);
                return true;
            }
            if self.keys.is_empty() {
                return false;
            }
            self.keys.pop();
            self.chain.cut(self.keys.len());
            // слово правят руками — вопрос снят
            let n = self.keys.len();
            if self.doubts.last().is_some_and(|d| d.end() >= n) {
                self.doubts.retain(|d| d.end() < n);
                post(&WORK_THREAD, M_DOUBT);
            }
            return false;
        }
        self.undo = None;
        let vk8 = vk as u8;
        if vk > 0xFF || key_char(vk8, false, Lang::En).is_none() {
            // Enter, стрелки, Home, Esc, F-клавиши… — текст закончился или курсор ушёл
            self.reset();
            return false;
        }
        let lang = unsafe {
            let tid = GetWindowThreadProcessId(fg, null_mut());
            Lang::from_hkl(GetKeyboardLayout(tid) as usize)
        };
        let letter = vk8.is_ascii_uppercase();
        let shift = down(VK_SHIFT) ^ (letter && self.caps);
        if self.keys.len() >= 300 {
            self.keys.drain(..100);
            self.doubts.retain(|d| d.start >= 100);
            for d in &mut self.doubts {
                d.start -= 100;
            }
            self.chain.clear();
        }
        self.keys.push(Key { vk: vk8, shift, lang });
        if vk8 == b' ' {
            post(&WORK_THREAD, M_WORD);
        }
        false
    }

    /// Слово перед словом с `start` (через один пробел): (начало, текст).
    fn word_before(&self, start: usize, lang: Lang) -> Option<(usize, String)> {
        if start < 2 || self.keys[start - 1].vk != b' ' || self.keys[start - 2].vk == b' ' {
            return None;
        }
        let end = start - 1;
        let from = self.keys[..end].iter().rposition(|k| k.vk == b' ').map_or(0, |i| i + 1);
        let w = &self.keys[from..end];
        if w.iter().any(|k| k.lang != Some(lang)) {
            return None;
        }
        Some((from, w.iter().map(|k| k.ch()).collect()))
    }

    /// Последнее законченное слово (перед пробелом в конце): (начало, текст, раскладка).
    fn last_word(&self) -> Option<(usize, String, Lang)> {
        let n = self.keys.len();
        if n < 2 || self.keys[n - 1].vk != b' ' {
            return None;
        }
        let end = n - 1;
        let start = self.keys[..end].iter().rposition(|k| k.vk == b' ').map_or(0, |i| i + 1);
        let word = &self.keys[start..end];
        let lang = word.first()?.lang?;
        if word.iter().any(|k| k.lang != Some(lang)) {
            return None;
        }
        Some((start, word.iter().map(|k| k.ch()).collect(), lang))
    }
}

// ---------------------------------------------------------------- что котик запомнил

/// Столько раз вернуть одну правку — и котик запомнит слово навсегда.
const LEARN_AFTER: u32 = 3;
/// Слово вписали сами на странице: столько «возвратов» набрать нельзя.
/// Старые версии прочтут это как «вернули много раз» — тоже не тронут.
const MANUAL: u32 = 1000;
/// Слова, которые котик не исправляет (или уже возвращали 1–2 раза): слово → сколько раз.
static WORDS: Mutex<std::collections::BTreeMap<String, u32>> = Mutex::new(std::collections::BTreeMap::new());
/// Слова, которые вернули и так и оставили, — рабочий поток их запомнит.
static TO_LEARN: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Поле, где котик молчит: туда вписывают слова, которые не исправлять.
static QUIET: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn learned_path() -> std::path::PathBuf {
    crate::config::data_dir().join("switcher-learned.txt")
}

/// Первая строка файла: возвраты посчитаны по-новому. До 1.5.2 Backspace, которым просто
/// убирали пробел, тоже считался возвратом — такие начатые счета выкидываем.
const LEARN_V2: &str = "#2";

/// Строки «3<Tab>слово».
fn parse_learned(text: &str) -> std::collections::BTreeMap<String, u32> {
    let old = text.lines().next() != Some(LEARN_V2);
    text.lines()
        .filter_map(|l| {
            let (n, w) = l.split_once('\t')?;
            let w = w.trim().to_lowercase();
            let n: u32 = n.trim().parse().ok()?;
            (!w.is_empty() && (n >= LEARN_AFTER || !old)).then_some((w, n))
        })
        .collect()
}

fn load_learned() {
    *lock(&WORDS) = parse_learned(&std::fs::read_to_string(learned_path()).unwrap_or_default());
}

fn save_learned(m: &std::collections::BTreeMap<String, u32>) {
    let text: String = m.iter().map(|(w, n)| format!("{n}\t{w}\n")).collect();
    let _ = std::fs::create_dir_all(crate::config::data_dir());
    if text.is_empty() {
        let _ = std::fs::remove_file(learned_path());
    } else {
        let _ = std::fs::write(learned_path(), format!("{LEARN_V2}\n{text}"));
    }
}

/// Слова, которые котик не исправляет: (слово, вписали сами). Сначала свои.
pub fn kept_words() -> Vec<(String, bool)> {
    let m = lock(&WORDS);
    let mut v: Vec<_> = m.iter().filter(|(_, n)| **n >= LEARN_AFTER).map(|(w, n)| (w.clone(), *n >= MANUAL)).collect();
    v.sort_by_key(|x| !x.1);
    v
}

/// Вписать слова (через пробел или запятую). Возвращает, сколько слов поняли.
pub fn keep_add(text: &str) -> usize {
    let mut m = lock(&WORDS);
    let mut n = 0;
    for w in words_in(text) {
        m.insert(w, MANUAL);
        n += 1;
    }
    if n > 0 {
        save_learned(&m);
    }
    n
}

fn words_in(text: &str) -> Vec<String> {
    text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .map(|w| crate::typo::split(w).1.to_lowercase())
        .filter(|w| w.chars().any(char::is_alphabetic))
        .collect()
}

/// Убрать слово из списка — котик снова его исправляет.
pub fn keep_remove(word: &str) {
    let mut m = lock(&WORDS);
    if m.remove(word).is_some() {
        save_learned(&m);
    }
}

/// Забыть всё, что запомнил сам. Вписанные руками слова остаются.
pub fn forget() {
    let mut m = lock(&WORDS);
    m.retain(|_, n| *n >= MANUAL);
    save_learned(&m);
}

/// В этом поле (окно) котик ничего не исправляет.
pub fn set_quiet(hwnd: usize) {
    QUIET.store(hwnd, Ordering::Relaxed);
}

/// Это слово не исправлять: оно в списке — само или, если вписано руками, в другом падеже.
pub fn kept(word: &str) -> bool {
    let w = word.to_lowercase();
    let core = crate::typo::split(&w).1;
    let m = lock(&WORDS);
    kept_in(&m, &w) || (core != w && kept_in(&m, core))
}

fn kept_in(m: &std::collections::BTreeMap<String, u32>, w: &str) -> bool {
    if w.is_empty() {
        return false;
    }
    m.get(w).is_some_and(|n| *n >= LEARN_AFTER) || m.iter().any(|(k, n)| *n >= MANUAL && same_word(k, w))
}

/// «ютуб» и «ютуба», «ютубом» — одно слово (только русские, от 4 букв).
fn same_word(base: &str, w: &str) -> bool {
    const ENDS: &[&str] = &[
        "", "а", "я", "о", "е", "и", "ы", "у", "ю", "й", "ь", "ом", "ем", "ой", "ей", "ов", "ев", "ам", "ям", "ах", "ях", "ами", "ями",
    ];
    if base.chars().count() < 4 || !base.chars().all(|c| ('а'..='я').contains(&c) || c == 'ё') {
        return false;
    }
    let stem = base.strip_suffix(['а', 'я', 'о', 'е', 'й', 'ь']).unwrap_or(base);
    w.strip_prefix(stem).is_some_and(|end| ENDS.contains(&end))
}

/// Правку вернули Backspace'ом. Три раза — запомнить навсегда (`switcher-learned.txt`).
fn learn(word: String) {
    if word.is_empty() {
        return;
    }
    let mut m = lock(&WORDS);
    let n = m.entry(word).or_insert(0);
    if *n < MANUAL - 1 {
        *n += 1;
        save_learned(&m);
    }
}

// ---------------------------------------------------------------- что исправил

/// Кто исправил.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Typo,
    Layout,
    Net,
    /// Выбрали сами в списке.
    You,
}

/// Одна правка: как набрали и как стало.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fixed {
    pub was: String,
    pub now: String,
    pub how: How,
}

/// Столько последних правок помним — только в памяти, на диск они не пишутся.
const FIXES_MAX: usize = 40;
static FIXES: Mutex<Vec<Fixed>> = Mutex::new(Vec::new());

fn note_fix(was: &str, now: &str, how: How) {
    let mut v = lock(&FIXES);
    if v.len() == FIXES_MAX {
        v.remove(0);
    }
    v.push(Fixed { was: was.trim().to_string(), now: now.trim().to_string(), how });
}

/// Правку вернули — в списке ей не место.
fn drop_fix(was: &str, now: &str) {
    let mut v = lock(&FIXES);
    if let Some(i) = v.iter().rposition(|f| f.was == was.trim() && f.now == now.trim()) {
        v.remove(i);
    }
}

/// Последние правки, новые — первыми.
pub fn fixes() -> Vec<Fixed> {
    lock(&FIXES).iter().rev().cloned().collect()
}

/// Можно ли по этой правке вписать слово в «Не исправлять»: одно слово, не раскладка.
pub fn can_keep(f: &Fixed) -> bool {
    f.how != How::Layout && !f.was.contains(' ') && !kept(crate::typo::split(&f.was).1)
}

/// Какие слова вернули: при замене слово на слово — только те, что котик менял.
fn undone(was: &str, now: &str) -> Vec<String> {
    let core = |w: &str| crate::typo::split(w).1.to_lowercase();
    let (a, b): (Vec<&str>, Vec<&str>) = (was.split(' ').collect(), now.split(' ').collect());
    if a.len() == b.len() {
        let v: Vec<String> = a.iter().zip(&b).map(|(x, y)| (core(x), core(y))).filter(|(x, y)| x != y && !x.is_empty()).map(|x| x.0).collect();
        if !v.is_empty() {
            return v;
        }
    }
    vec![core(was)]
}

// ---------------------------------------------------------------- рабочий поток

struct Work {
    speller: Option<Speller>,
    paw: HWND,
    surface: Option<Surface>,
    hotkey: Option<crate::keys::Combo>,
    /// Сторож перехвата: когда попросили поставить заново (ждём ответа потока).
    ping: Option<u32>,
    /// Когда последний раз ставили заново — не чаще раза в 30 с.
    rehooked: Option<Instant>,
    /// Когда последний раз писали в журнал: [пропал, завис].
    logged: [Option<Instant>; 2],
    fix_hotkey: Option<crate::keys::Combo>,
    /// Искорки над исправленным словом.
    fx: HWND,
    fx_surface: Option<Surface>,
    fx_anim: Option<Fx>,
    /// Мордочки над словами, табличка и список вариантов.
    doubt: crate::doubt::Ui,
}

/// Эффект над исправленным словом: где (как поняли по курсору) и когда начался.
struct Fx {
    fg: HWND,
    /// Исправленное слово: искорки — только если программа показывает ровно его.
    text: String,
    /// Букв в исправленном и после него (до курсора).
    word: usize,
    after: usize,
    /// Окно эффекта на экране: (x, y, w, h, dpi) — считается на первом кадре.
    place: Option<(i32, i32, i32, i32, u32)>,
    /// Курсор на прошлом кадре: место берём, когда он перестал двигаться
    /// (программа ещё допечатывает исправленное).
    caret: Option<(i32, i32, i32, u32)>,
    /// Когда котик исправил слово; `t0` — когда началась анимация.
    born: Instant,
    t0: Instant,
}

/// Сколько длится эффект.
const FX_MS: u128 = 750;

thread_local! {
    static WORK: RefCell<Option<Work>> = const { RefCell::new(None) };
}

fn with_work<R>(f: impl FnOnce(&mut Work) -> R) -> Option<R> {
    WORK.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

impl Work {
    /// Слово закончено — проверить словарём (без блокировки нажатий).
    fn on_word(&mut self) {
        let (gen, fg, word, prev, before) = {
            let b = lock(&BUF);
            let w = b.last_word();
            let prev: String = w.as_ref().map(|w| b.keys[..w.0].iter().map(|k| k.ch()).collect()).unwrap_or_default();
            // прошлое слово; если котик его уже исправил — склеиваем с тем, что набрали
            let before = w.as_ref().and_then(|w| b.word_before(w.0, w.2)).map(|(s, t)| match &b.fixed {
                Some((fs, was, now)) if *fs == s && *now == t => (s, t, was.clone()),
                _ => (s, t.clone(), t),
            });
            (b.gen, b.fg as HWND, w, prev, before)
        };
        let Some((start, word, lang)) = word else { return };
        if self.speller.is_none() {
            self.speller = Speller::new();
            DICTS.store(if self.speller.is_some() { 1 } else { 2 }, Ordering::Relaxed);
        }
        let Some(sp) = self.speller.as_mut() else { return };
        let mut v = judge(&word, lang, |l, w| sp.ok(l, w));
        // слово, исправление которого возвращали, — для котика правильное
        let keep = kept(&word);
        if keep {
            v = Verdict::Right;
        }
        let letters = trim_word(&word).chars().count();
        let short = short_kind(&word, lang);
        let run = {
            let mut b = lock(&BUF);
            if b.gen != gen {
                return; // пока проверяли, поле сменилось
            }
            b.chain.step(v, start, letters, short);
            b.chain.run
        };
        let len = word.chars().count();
        let swap = |back: usize, text: String| -> Swap {
            let was: String = prev.chars().skip(start - back).chain(word.chars()).collect();
            Swap { start: start - back, len: len + back, was, text }
        };
        // опечатки и мелочи — только когда с раскладкой всё в порядке
        if run.is_none() {
            let (pre, core, post) = crate::typo::split(&word);
            let mut fix = None;
            // о чём спросить: (начало в нажатиях, слово, варианты, уже пора)
            let mut doubts: Vec<(usize, String, crate::typo::Guess, bool)> = Vec::new();
            // слово разорвали пробелом: «Приве т», «ес ли»
            if TYPOS.load(Ordering::Relaxed) {
                if let Some((ps, shown, typed)) = &before {
                    let pair = format!("{} {}", crate::typo::split(shown).1, core).to_lowercase();
                    if !keep && !kept(&pair) && !kept(shown) {
                        if let Some(j) = crate::typo::join(typed, &word, lang, sp) {
                            fix = Some(swap(start - ps, j));
                        }
                    }
                }
            }
            if fix.is_none() && !keep && AUTO.load(Ordering::Relaxed) {
                fix = crate::typo::tidy(&prev, &word, lang, |l, w| sp.ok(l, w)).map(|(back, t)| swap(back, t));
            }
            // не слово; «сабака» — Unknown: в другой раскладке там знаки («cf,frf»)
            let typo_like = matches!(v, Verdict::Odd | Verdict::Unknown);
            // слово с заглавной посреди предложения — скорее имя: не трогаем
            let name = core.chars().next().is_some_and(char::is_uppercase) && !crate::typo::sentence_start(&prev);
            if fix.is_none()
                && TYPOS.load(Ordering::Relaxed)
                && typo_like
                && !name
                && crate::typo::candidate(core, lang)
                && !keep
            {
                // свой подбор по частоте и прошлому слову + варианты Windows
                let left = prev.split_whitespace().last();
                let options = sp.suggest(lang, core);
                let ctx = crate::typo::Ctx { prev: left, next: None };
                let mut g = crate::typo::weigh(core, lang, &options, ctx);
                fix = g.sure.take().map(|r| swap(0, format!("{pre}{r}{post}")));
                doubts.push((start + pre.chars().count(), core.to_string(), g, false));
            }
            // прошлое слово было непонятным — теперь видно следующее: «как етеб» → ждём, «как етеб дела» → «тебе»
            if fix.is_none() && TYPOS.load(Ordering::Relaxed) {
                if let Some((ps, shown, typed)) = &before {
                    if shown == typed {
                        let (ppre, pcore, ppost) = crate::typo::split(shown);
                        let head: String = prev.chars().take(*ps).collect();
                        let pname = pcore.chars().next().is_some_and(char::is_uppercase) && !crate::typo::sentence_start(&head);
                        if ppost.is_empty()
                            && !pname
                            && crate::typo::candidate(pcore, lang)
                            && !kept(pcore)
                            && !sp.ok(lang, pcore)
                        {
                            let options = sp.suggest(lang, pcore);
                            let ctx = crate::typo::Ctx { prev: head.split_whitespace().last(), next: Some(core) };
                            let mut g = crate::typo::weigh(pcore, lang, &options, ctx);
                            if let Some(r) = g.sure.take() {
                                fix = Some(swap(start - ps, format!("{ppre}{r} {word}")));
                            }
                            doubts.push((ps + ppre.chars().count(), pcore.to_string(), g, true));
                        }
                    }
                }
            }
            if let Some(f) = fix {
                if may_show(fg) {
                    self.replace(gen, f);
                }
                return;
            }
            let any = doubts.iter().any(|d| !d.2.ask.is_empty()) || !lock(&BUF).doubts.is_empty();
            if any && (ASK.load(Ordering::Relaxed) || NET.load(Ordering::Relaxed)) && may_show(fg) {
                let mut b = lock(&BUF);
                if b.gen == gen {
                    for d in b.doubts.iter_mut().filter(|d| d.end() < start) {
                        d.ripe = true;
                    }
                    for (at, w, g, ripe) in doubts {
                        b.doubt(at, &w, g.ask, g.wide, ripe);
                    }
                }
                drop(b);
                self.doubt_soon(30);
            }
        }
        match run {
            Some(r) if r.ready() => {
                let auto = LAYOUT_AUTO.load(Ordering::Relaxed) && !lock(&BUF).no_layout;
                if may_show(fg) {
                    if auto {
                        self.fix_layout(true);
                    } else {
                        self.show(fg, "Tab", PAW_FOR);
                    }
                }
            }
            None if PAW.load(Ordering::Relaxed) => self.hide(),
            _ => {}
        }
    }

    /// Заменить набранное: стереть от начала замены до курсора, напечатать новое
    /// и то, что успели набрать после. Набранное за это время не потеряется:
    /// нажатия пользователя перехват видит раньше, чем наши.
    fn replace(&mut self, gen: u64, sw: Swap) {
        self.hide();
        let mut g = Guard::new();
        let mut b = lock(&BUF);
        if b.gen != gen || b.keys.len() < sw.start + sw.len {
            return;
        }
        let cur: String = b.keys[sw.start..sw.start + sw.len].iter().map(|k| k.ch()).collect();
        if cur != sw.was {
            return; // слово успели поправить
        }
        let rest: String = b.keys[sw.start + sw.len..].iter().map(|k| k.ch()).collect();
        let erase = b.keys.len() - sw.start;
        // помнить предложение дальше: исправленное — теми же клавишами, как будто так и набрали
        let lang = b.keys[sw.start].lang;
        match lang.and_then(|l| keys_for(&sw.text, l)) {
            Some(nk) => {
                let new = nk.len();
                b.keys.splice(sw.start..sw.start + sw.len, nk);
                b.doubts_moved(sw.start, sw.len, new);
                let typed = match &b.fixed {
                    // «Приве» → «Привет» → (+«т») «Привет»: набрано было «Приве т»
                    Some((fs, was, _)) if *fs == sw.start => format!("{was}{}", sw.was.chars().skip_while(|c| *c != ' ').collect::<String>()),
                    _ => sw.was.clone(),
                };
                b.fixed = Some((sw.start, typed, sw.text.clone()));
            }
            None => {
                b.keys.clear();
                b.forget_doubts();
                b.fixed = None;
            }
        }
        b.chain.clear();
        b.gen += 1;
        // вернуть можно, пока после исправленного только пробел
        b.undo = (rest == " ").then(|| Undo { was: sw.was.clone(), now: sw.text.clone(), layout: None, armed: false });
        let fg = b.fg as HWND;
        let mut inputs: Vec<INPUT> = Vec::new();
        for _ in 0..erase {
            inputs.push(vk_input(VK_BACK, false));
            inputs.push(vk_input(VK_BACK, true));
        }
        push_text(&mut inputs, &format!("{}{rest}", sw.text));
        g.send(&mut inputs);
        drop(b);
        drop(g);
        note_fix(&sw.was, &sw.text, How::Typo);
        self.fx_start(fg, &sw.text, rest.chars().count());
        note_main(NOTE_TYPO);
    }

    /// Искорки над словом, которое котик только что исправил. Курсор ввода
    /// окно двигает не сразу — место берём на первом кадре, через 50 мс.
    fn fx_start(&mut self, fg: HWND, text: &str, after: usize) {
        let word = text.chars().count();
        self.fx_anim = Some(Fx { fg, text: text.to_string(), word, after, place: None, caret: None, born: Instant::now(), t0: Instant::now() });
        unsafe { SetTimer(self.fx, T_FX, 40, None) };
    }

    fn fx_stop(&mut self) {
        self.fx_anim = None;
        unsafe {
            KillTimer(self.fx, T_FX);
            ShowWindow(self.fx, SW_HIDE);
        }
    }

    fn fx_tick(&mut self) {
        let Some(a) = self.fx_anim.as_mut() else {
            self.fx_stop();
            return;
        };
        let el = a.t0.elapsed().as_millis();
        if el > FX_MS + 50 || unsafe { GetForegroundWindow() } != a.fg {
            self.fx_stop();
            return;
        }
        if a.place.is_none() {
            // нет курсора ввода (часть браузеров) — эффект негде показать
            let Some(now) = caret_rect(a.fg) else {
                self.fx_stop();
                return;
            };
            if a.caret != Some(now) && a.born.elapsed() < Duration::from_millis(400) {
                a.caret = Some(now);
                return;
            }
            a.t0 = Instant::now(); // анимация — с этого кадра
            let dpi = now.3;
            let pad = px(10, dpi);
            // рамка самого слова — у программ с UI Automation (браузеры, чаты, WPF, Блокнот).
            // Программа не показала ровно это слово — не угадываем место, искорок нет
            let found = uia_box(a.fg, a.word + a.after, a.after, &a.text).or_else(|| edit_box(a.fg, a.word, a.after, &a.text));
            let Some((left, top, right, bottom)) = found.filter(|b| b.2 > b.0 && b.3 > b.1) else {
                self.fx_stop();
                return;
            };
            let lh = (bottom - top).max(px(14, dpi));
            a.place = Some((left - pad, top - px(16, dpi), right - left + 2 * pad, lh + px(24, dpi), dpi));
            unsafe {
                SetTimer(self.fx, T_FX, 33, None);
                // поверх и окон «поверх всех» (чаты, мессенджеры), без фокуса
                SetWindowPos(self.fx, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        let (x, y, w, h, dpi) = a.place.unwrap_or_default();
        let t = (el as f32 / FX_MS as f32).clamp(0.0, 1.0);
        let c = fx_frame(w, h, dpi, t);
        if let Some(s) = ensure_surface(&mut self.fx_surface, w, h) {
            s.load(&c);
            s.present(self.fx, x, y, 255);
        }
        unsafe { ShowWindow(self.fx, SW_SHOWNOACTIVATE) };
    }

    /// Обновить вопросы через `ms`.
    fn doubt_soon(&mut self, ms: u32) {
        unsafe { SetTimer(self.paw, T_DOUBT, ms, None) };
    }

    /// Обновить цифру на котике и список; кому пора — спросить нейросеть.
    fn doubt_tick(&mut self) {
        unsafe { KillTimer(self.paw, T_DOUBT) };
        self.net_answers();
        let front = |fg: HWND| !in_game(fg) && unsafe { GetForegroundWindow() } == fg;
        let fix = {
            let b = lock(&BUF);
            let quiet = later(tick(), LAST_KEY.load(Ordering::Relaxed), NET_PAUSE);
            let d = b.doubts.iter().find(|d| d.fix && !d.off);
            d.filter(|_| quiet && !crate::doubt::list_open() && front(b.fg as HWND)).map(|d| (d.id, d.word.clone(), d.opts[0].clone()))
        };
        if let Some((id, word, text)) = fix {
            if self.doubt_put(id, &text, How::Net) {
                let mut did = lock(&NET_DID);
                did.push(word.to_lowercase());
                if did.len() > 64 {
                    did.remove(0);
                }
                note_main(NOTE_TYPO);
            } else if let Some(d) = lock(&BUF).doubts.iter_mut().find(|d| d.id == id) {
                d.fix = false; // текст уже не тот — только подсказка
            }
        }
        let (fg, len, all) = {
            let b = lock(&BUF);
            let v: Vec<Doubt> = b.doubts.iter().filter(|d| !d.off).cloned().collect();
            (b.fg as HWND, b.keys.len(), v)
        };
        let active = front(fg);
        let ask = ASK.load(Ordering::Relaxed);
        let net = NET.load(Ordering::Relaxed) && active && crate::brain::ready();
        let ready = |d: &Doubt| d.end() < len && (d.ripe || d.born.elapsed() >= DOUBT_WAIT);
        if net && !crate::doubt::list_open() {
            for d in all.iter().filter(|d| !d.asked && ready(d) && d.born.elapsed() >= NET_WAIT) {
                self.net_ask(d.id);
            }
        }
        let items: Vec<crate::doubt::Item> =
            all.iter().filter(|d| ask && active && ready(d)).map(|d| crate::doubt::Item { id: d.id, word: d.word.clone(), opts: d.opts.clone() }).collect();
        if self.doubt.tick(fg, len, &items) {
            note_main(NOTE_DOUBT);
        }
        // есть чего ждать: слову ещё не пора, нейросеть, пауза в наборе, окно ушло или вернулось
        if !all.is_empty() {
            let soon = active && (items.len() < all.len() || (net && all.iter().any(|d| !d.asked || d.fix)));
            self.doubt_soon(if soon { 200 } else { 500 });
        }
    }

    /// Спросить нейросеть про слово: ей — то, что набрано вокруг него.
    fn net_ask(&self, id: u64) {
        let mut b = lock(&BUF);
        let Some(i) = b.doubts.iter().position(|d| d.id == id) else { return };
        b.doubts[i].asked = true;
        let d = b.doubts[i].clone();
        let text = |k: &[Key]| k.iter().map(|k| k.ch()).collect::<String>();
        // пробелы — по одному, как в обычном тексте
        let one = |s: String| -> String {
            let mut v = String::with_capacity(s.len());
            for c in s.chars() {
                if c != ' ' || !v.ends_with(' ') {
                    v.push(c);
                }
            }
            v
        };
        // модель русская
        if b.keys.get(d.start).is_none_or(|k| k.lang != Some(Lang::Ru)) || text(&b.keys[d.start..d.end()]) != d.word {
            return;
        }
        let (left, right) = (one(text(&b.keys[..d.start])), one(text(&b.keys[d.end()..])));
        drop(b);
        crate::brain::ask(crate::brain::Ask { id, left, right: right.trim_end().to_string(), word: d.word, opts: d.wide }, net_said);
    }

    /// Разобрать ответы нейросети: лучшие варианты — вперёд; уверена — исправить.
    fn net_answers(&mut self) {
        let said = std::mem::take(&mut *lock(&NET_SAID));
        if said.is_empty() || crate::doubt::list_open() {
            return; // список открыт — выбирают сами, варианты под мышкой не переставляем
        }
        let mut b = lock(&BUF);
        for a in said {
            let Some(d) = b.doubts.iter_mut().find(|d| d.id == a.id) else { continue };
            d.fix = a.sure && !lock(&NET_DID).contains(&d.word.to_lowercase());
            d.opts = a.best.into_iter().take(crate::typo::ASK).collect();
        }
    }

    fn doubt_do(&mut self, hit: crate::doubt::Hit) {
        match hit {
            crate::doubt::Hit::Pick(id, j) => {
                let text = lock(&BUF).doubts.iter().find(|d| d.id == id).and_then(|d| d.opts.get(j).cloned());
                if let Some(t) = text {
                    self.doubt_put(id, &t, How::You);
                }
            }
            crate::doubt::Hit::Cross(id) => {
                let word = lock(&BUF).doubts.iter().find(|d| d.id == id).map(|d| d.word.to_lowercase());
                if let Some(w) = word {
                    learn(w); // третий раз — запомнить навсегда
                }
                let mut b = lock(&BUF);
                for d in &mut b.doubts {
                    d.off |= d.id == id || kept(&d.word);
                }
            }
        }
        self.doubt_tick();
    }

    /// Поставить `text` вместо сомнительного слова: курсором дойти до него, заменить
    /// и вернуться. Соседний текст не перепечатываем: в нём может быть оформление,
    /// да и заметно это.
    fn doubt_put(&mut self, id: u64, text: &str, how: How) -> bool {
        let mut g = Guard::new();
        let mut b = lock(&BUF);
        let Some(d) = b.doubts.iter().find(|d| d.id == id && !d.off).cloned() else { return false };
        let len = d.end() - d.start;
        let fg = b.fg as HWND;
        let now: String = b.keys.get(d.start..d.end()).map(|k| k.iter().map(|k| k.ch()).collect()).unwrap_or_default();
        if now != d.word || unsafe { GetForegroundWindow() } != fg {
            return false;
        }
        let rest = b.keys.len() - d.end();
        let keys = b.keys[d.start].lang.and_then(|l| keys_for(text, l));
        let tap = |vk: u16, n: usize, inputs: &mut Vec<INPUT>| {
            for _ in 0..n {
                for up in [false, true] {
                    let mut i = vk_input(vk, up);
                    if vk != VK_BACK {
                        unsafe { i.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY };
                    }
                    inputs.push(i);
                }
            }
        };
        let mut inputs: Vec<INPUT> = Vec::new();
        tap(VK_LEFT, rest, &mut inputs);
        tap(VK_BACK, len, &mut inputs);
        push_text(&mut inputs, text);
        tap(VK_RIGHT, rest, &mut inputs);
        match keys {
            Some(nk) => {
                let new = nk.len();
                b.keys.splice(d.start..d.end(), nk);
                b.doubts_moved(d.start, len, new);
            }
            None => {
                b.keys.clear();
                b.forget_doubts();
            }
        }
        b.chain.clear();
        b.fixed = None;
        b.undo = None;
        b.gen += 1;
        let n = b.keys.len();
        g.send(&mut inputs);
        drop(b);
        drop(g);
        note_fix(&d.word, text, how);
        self.doubt.changed(n);
        self.fx_start(fg, text, rest);
        true
    }

    fn show(&mut self, fg: HWND, label: &str, ms: u32) {
        let was = PAW.swap(true, Ordering::Relaxed);
        if !was {
            let exe = fg_exe(fg);
            let mut seen = lock(&SEEN);
            match seen.iter_mut().find(|s| s.0 == exe) {
                Some(s) => s.1 += 1,
                None => seen.push((exe, 1)),
            }
            drop(seen);
            note_main(NOTE_PAW);
        }
        self.draw_paw(fg, label);
        unsafe { SetTimer(self.paw, T_HIDE, ms, None) };
    }

    fn hide(&mut self) {
        PAW.store(false, Ordering::Relaxed);
        unsafe {
            KillTimer(self.paw, T_HIDE);
            ShowWindow(self.paw, SW_HIDE);
        }
    }

    /// Tab при лапке: стереть неправильные слова, напечатать правильные, сменить раскладку.
    fn fix(&mut self) {
        self.fix_layout(false);
    }

    /// Неправильная раскладка: стереть, напечатать правильно, сменить раскладку.
    /// Сам (`auto`) — с возможностью вернуть Backspace'ом.
    fn fix_layout(&mut self, auto: bool) {
        self.hide();
        let mut g = Guard::new();
        let mut b = lock(&BUF);
        let Some(r) = b.chain.run else { return };
        b.chain.clear();
        let seg: Vec<Key> = b.keys.get(r.start..).map(|s| s.to_vec()).unwrap_or_default();
        let fg = b.fg as HWND;
        b.keys.clear();
        b.forget_doubts();
        b.gen += 1;
        if seg.is_empty() {
            return;
        }
        let to = r.to;
        let was: String = seg.iter().map(|k| k.ch()).collect();
        let text = fixed_text(&seg, to);
        b.undo = (auto && was.ends_with(' ') && text.ends_with(' ')).then(|| Undo {
            was: was.trim_end_matches(' ').to_string(),
            now: text.trim_end_matches(' ').to_string(),
            layout: Some(to.other()),
            armed: false,
        });
        let mut inputs: Vec<INPUT> = Vec::new();
        for _ in 0..seg.len() {
            inputs.push(vk_input(VK_BACK, false));
            inputs.push(vk_input(VK_BACK, true));
        }
        push_text(&mut inputs, &text);
        g.send(&mut inputs);
        drop(b);
        // раскладку — до того, как допечатаем придержанное: оно уже в нужной
        switch_layout(fg, to);
        drop(g);
        note_fix(&was, &text, How::Layout);
        note_main(NOTE_FIXED);
    }

    /// Второй Backspace сразу после исправления: пробел стёр первый, этот до программы
    /// не дошёл (`Buf::key`), — стираем слово целиком и возвращаем как было.
    fn undo(&mut self) {
        self.fx_stop();
        let mut g = Guard::new();
        let (u, fg) = {
            let mut b = lock(&BUF);
            let Some(u) = b.undo_now.take() else { return };
            if u.layout.is_some() {
                b.no_layout = true;
            }
            (u, b.fg as HWND)
        };
        drop_fix(&u.was, &u.now);
        let mut inputs: Vec<INPUT> = Vec::new();
        for _ in 0..u.now.chars().count() {
            inputs.push(vk_input(VK_BACK, false));
            inputs.push(vk_input(VK_BACK, true));
        }
        push_text(&mut inputs, &u.was);
        g.send(&mut inputs);
        if let Some(l) = u.layout {
            switch_layout(fg, l);
            drop(g);
            // раскладку здесь возвращают в третий раз — это твои слова, не трогать
            lock(&BUF).returned = u.was.split(' ').map(|w| crate::typo::split(w).1.to_lowercase()).filter(|w| !w.is_empty()).collect();
        } else {
            // вернул в третий раз — слово твоё, больше не трогаем (случайное не запоминаем)
            lock(&BUF).returned = undone(&u.was, &u.now);
        }
    }

    /// Исправить выделенный текст целиком: раскладку, опечатки, мелочи.
    fn fix_selection(&mut self) {
        if self.speller.is_none() {
            self.speller = Speller::new();
        }
        let Some(sp) = self.speller.as_mut() else { return };
        with_selection(|text| {
            let out = crate::typo::fix_text(text, sp);
            (out != text).then_some((out, None))
        });
    }

    fn draw_paw(&mut self, fg: HWND, label: &str) {
        let (x, y, dpi) = caret_pos(fg);
        let p = |v: i32| px(v, dpi);
        let f = font_face("Segoe UI Variable Text", p(13), 700, false);
        let m = render(label, f, 1000);
        unsafe { DeleteObject(f as _) };
        let (w, h) = (p(64).max(p(26) + m.w + p(12)), p(26));
        let mut c = Canvas::new(w, h, 0);
        c.round_rect(0, 0, w, h, (h / 2) as f32, 0xEE2B_2420);
        c.paw(p(14) as f32, (h / 2 + p(1)) as f32, p(15) as f32, 0xFFF0_8A4B);
        c.mask(&m, p(26), (h - m.h) / 2, 0xFFFF_FFFF);
        if let Some(s) = ensure_surface(&mut self.surface, w, h) {
            s.load(&c);
            s.present(self.paw, x, y, 255);
        }
        unsafe { ShowWindow(self.paw, SW_SHOWNOACTIVATE) };
    }

    /// Сторож (раз в 3 с). Windows молча снимает перехват, если поток перехвата
    /// не ответил вовремя (под нагрузкой, после сна), и никак об этом не сообщает.
    /// Замечаем так: Windows получала ввод, а перехват его не видел.
    fn watch(&mut self) {
        if !hooked() {
            self.ping = None;
            return;
        }
        let now = tick();
        if let Some(sent) = self.ping {
            if !later(sent, HOOK_PONG.load(Ordering::Relaxed), 0) {
                self.ping = None; // поток ответил и поставил перехват заново
            } else if later(now, sent, 3000) {
                // поток перехвата не отвечает — запускаем новый, старый уйдёт сам, если очнётся
                self.ping = None;
                self.log(1, "свитчер: поток перехвата завис — запустил новый");
                spawn_hook();
            }
            return;
        }
        let Some(input) = last_input() else { return };
        if !later(input, HOOK_SEEN.load(Ordering::Relaxed), 1500) {
            return; // перехват видит ввод — всё хорошо
        }
        // ввод был, а перехват молчит. Бывает и честно (окно администратора, экран
        // блокировки) — поэтому ставим заново не чаще раза в 30 с.
        if self.rehooked.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
            return;
        }
        self.rehooked = Some(Instant::now());
        self.log(0, "свитчер: перехват клавиатуры пропал — ставлю заново");
        self.ping = Some(now);
        post(&HOOK_THREAD, M_REHOOK);
    }

    /// В журнал — не чаще раза в 10 минут.
    fn log(&mut self, kind: usize, msg: &str) {
        if self.logged[kind].is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
            self.logged[kind] = Some(Instant::now());
            crate::mood::note(msg);
        }
    }

    /// Выключили — всё забыть; сочетание для выделенного занять или отпустить.
    fn sync(&mut self) {
        let on = ON.load(Ordering::Relaxed);
        if !ASK.load(Ordering::Relaxed) && !NET.load(Ordering::Relaxed) {
            lock(&BUF).forget_doubts();
        }
        if !on {
            self.hide();
            self.speller = None;
            lock(&BUF).reset();
        }
        let want = if on { *lock(&HOTKEY) } else { None };
        if want != self.hotkey {
            unsafe {
                if self.hotkey.is_some() {
                    UnregisterHotKey(null_mut(), HOTKEY_ID);
                }
                self.hotkey = None;
                HOTKEY_OK.store(0, Ordering::Relaxed);
                if let Some(c) = want {
                    let ok = RegisterHotKey(null_mut(), HOTKEY_ID, c.mods | MOD_NOREPEAT, c.vk) != 0;
                    HOTKEY_OK.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
                    if ok {
                        self.hotkey = Some(c);
                    }
                }
            }
        }
        let want = if on { *lock(&FIX_HOTKEY) } else { None };
        if want != self.fix_hotkey {
            unsafe {
                if self.fix_hotkey.is_some() {
                    UnregisterHotKey(null_mut(), FIX_HOTKEY_ID);
                }
                self.fix_hotkey = None;
                FIX_OK.store(0, Ordering::Relaxed);
                if let Some(c) = want {
                    let ok = RegisterHotKey(null_mut(), FIX_HOTKEY_ID, c.mods | MOD_NOREPEAT, c.vk) != 0;
                    FIX_OK.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
                    if ok {
                        self.fix_hotkey = Some(c);
                    }
                }
            }
        }
    }
}

/// Щёлкнули по цифре на котике: открыть (или закрыть) список.
pub fn open_doubts() {
    post(&WORK_THREAD, M_OPEN);
}

/// Щелчок по списку (зовёт его оконная процедура, в рабочем потоке).
pub(crate) fn doubt_click(at: (i32, i32)) {
    with_work(|w| {
        if let Some(hit) = w.doubt.click(at) {
            w.doubt_do(hit);
        }
    });
}

pub(crate) fn doubt_mouse(at: Option<(i32, i32)>) {
    with_work(|w| {
        if w.doubt.mouse(at) {
            w.doubt_tick();
        }
    });
}

/// Что напечатать вместо неправильного: клавиши из «чужой» раскладки — в нужную.
fn fixed_text(seg: &[Key], to: Lang) -> String {
    let from = to.other();
    seg.iter()
        .map(|k| match k.lang {
            Some(l) if l == from => key_char(k.vk, k.shift, to).unwrap_or(' '),
            _ => k.ch(),
        })
        .collect()
}

/// Здесь можно показывать лапку: не пароль, не игра, не исключение.
fn may_show(fg: HWND) -> bool {
    if in_game(fg) {
        return false;
    }
    let quiet = QUIET.load(Ordering::Relaxed);
    if quiet != 0 && focused(fg) as usize == quiet {
        return false;
    }
    let exe = fg_exe(fg);
    if lock(&SKIP).iter().any(|s| *s == exe) {
        return false;
    }
    !focused_password(fg)
}

// ---------------------------------------------------------------- ввод

/// Метка своих нажатий: их перехват пропускает.
const OWN: usize = 0xC1A7_5317;
/// Последнее из своих нажатий исправления: дошло до перехвата — исправление напечатано.
const OWN_END: usize = 0xC1A7_5318;
/// Придержанные нажатия пользователя, которые котик допечатывает после исправления.
const REPLAY: usize = 0xC1A7_5319;

/// Идёт исправление: новые нажатия придерживаем, иначе при быстром наборе
/// буква вклинится в середину («апривет»).
static INFLIGHT: AtomicBool = AtomicBool::new(false);
static END_SEEN: AtomicBool = AtomicBool::new(false);
/// Придержанное: (клавиша, Shift).
static HELD: Mutex<Vec<(u16, bool)>> = Mutex::new(Vec::new());

/// Пока жив — нажатия пользователя придерживаются; умирая, ждёт, пока своё
/// напечатается, и допечатывает придержанное в том же порядке.
struct Guard {
    sent: bool,
}

impl Guard {
    fn new() -> Guard {
        lock(&HELD).clear();
        END_SEEN.store(false, Ordering::Relaxed);
        INFLIGHT.store(true, Ordering::Relaxed);
        Guard { sent: false }
    }

    /// Отправить свои нажатия; последнее помечено, чтобы знать, когда они прошли.
    fn send(&mut self, inputs: &mut [INPUT]) {
        if let Some(last) = inputs.last_mut() {
            last.Anonymous.ki.dwExtraInfo = OWN_END;
            self.sent = true;
        }
        send(inputs);
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if self.sent {
            let t = Instant::now();
            while !END_SEEN.load(Ordering::Relaxed) && t.elapsed() < Duration::from_millis(400) {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        // допечатать придержанное; пока допечатываем, новое тоже придерживается
        loop {
            let held: Vec<(u16, bool)> = std::mem::take(&mut *lock(&HELD));
            if held.is_empty() {
                INFLIGHT.store(false, Ordering::Relaxed);
                // успело прийти между «пусто» и «выключили» — допечатать без очереди
                let late: Vec<(u16, bool)> = std::mem::take(&mut *lock(&HELD));
                replay(&late);
                break;
            }
            replay(&held);
        }
    }
}

/// Нажать придержанные клавиши как пользователь (перехват запишет их в слово).
fn replay(keys: &[(u16, bool)]) {
    let shift_now = unsafe { GetAsyncKeyState(VK_SHIFT as i32) } < 0;
    let mut inputs = Vec::new();
    for &(vk, shift) in keys {
        let mut push = |vk: u16, up: bool| {
            let mut i = vk_input(vk, up);
            i.Anonymous.ki.dwExtraInfo = REPLAY;
            inputs.push(i);
        };
        let wrap = shift && !shift_now;
        if wrap {
            push(VK_SHIFT, false);
        }
        push(vk, false);
        push(vk, true);
        if wrap {
            push(VK_SHIFT, true);
        }
    }
    send(&inputs);
}

fn vk_input(vk: u16, up: bool) -> INPUT {
    let mut i: INPUT = unsafe { std::mem::zeroed() };
    i.r#type = INPUT_KEYBOARD;
    i.Anonymous.ki.dwExtraInfo = OWN;
    i.Anonymous.ki.wVk = vk;
    i.Anonymous.ki.dwFlags = if up { KEYEVENTF_KEYUP } else { 0 };
    i
}

/// Клавиши, которыми этот текст набирается в раскладке `lang` (нет такой буквы — None).
fn keys_for(text: &str, lang: Lang) -> Option<Vec<Key>> {
    text.chars()
        .map(|c| {
            (0u8..=0xFE).find_map(|vk| {
                [false, true].into_iter().find(|&sh| key_char(vk, sh, lang) == Some(c)).map(|shift| Key { vk, shift, lang: Some(lang) })
            })
        })
        .collect()
}

/// Текст «как есть», независимо от раскладки.
fn push_text(out: &mut Vec<INPUT>, text: &str) {
    for u in text.encode_utf16() {
        for up in [false, true] {
            let mut i: INPUT = unsafe { std::mem::zeroed() };
            i.r#type = INPUT_KEYBOARD;
            i.Anonymous.ki.dwExtraInfo = OWN;
            i.Anonymous.ki.wScan = u;
            i.Anonymous.ki.dwFlags = KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 };
            out.push(i);
        }
    }
}

fn send(inputs: &[INPUT]) {
    if !inputs.is_empty() {
        unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    }
}

/// Переключить раскладку окна на нужный язык (если такая раскладка установлена).
fn switch_layout(fg: HWND, to: Lang) {
    unsafe {
        let mut list = [null_mut(); 16];
        let n = GetKeyboardLayoutList(list.len() as i32, list.as_mut_ptr()).max(0) as usize;
        if let Some(hkl) = list[..n].iter().find(|h| (**h as usize) & 0x3FF == to.primary()) {
            let mut info: GUITHREADINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
            let tid = GetWindowThreadProcessId(fg, null_mut());
            let target = if GetGUIThreadInfo(tid, &mut info) != 0 && !info.hwndFocus.is_null() { info.hwndFocus } else { fg };
            PostMessageW(target, WM_INPUTLANGCHANGEREQUEST, 0, *hkl as isize);
        }
    }
}

/// Кадр эффекта: подчёркивание пробегает под словом, над ним взлетают искорки,
/// в конце лапка; к концу всё гаснет. `t` — от 0 до 1.
fn fx_frame(w: i32, h: i32, dpi: u32, t: f32) -> Canvas {
    let p = |v: i32| px(v, dpi) as f32;
    let mut c = Canvas::new(w, h, 0);
    let fade = if t < 0.6 { 1.0 } else { 1.0 - (t - 0.6) / 0.4 };
    let col = |a: f32| (((a * fade).clamp(0.0, 1.0) * 255.0) as u32) << 24 | 0x00F0_8A4B;
    let (x0, x1) = (p(10), w as f32 - p(10));
    // подчёркивание: волной пробегает слева направо
    let run = (t / 0.35).min(1.0);
    let ux = x0 + (x1 - x0) * run;
    let uy = h as f32 - p(5);
    let mut x = x0;
    while x < ux {
        let y = uy + (x / p(3)).sin() * p(1);
        c.ellipse(x, y, p(1) * 1.2, p(1) * 1.2, col(0.95));
        x += 1.0;
    }
    // искорки: четыре звёздочки взлетают над словом
    for i in 0..4 {
        let st = 0.1 + i as f32 * 0.08;
        if t < st {
            continue;
        }
        let k = ((t - st) / 0.6).min(1.0);
        let sx = x0 + (x1 - x0) * (0.15 + 0.23 * i as f32);
        let sy = p(16) + p(4) - k * p(12) + if i % 2 == 0 { 0.0 } else { p(3) };
        let r = p(4) * (1.0 - (k - 0.4).abs()) + p(1);
        star(&mut c, sx, sy, r, col(1.0 - k * 0.5));
    }
    // лапка в конце слова
    if t > 0.3 {
        c.paw(x1 - p(1), p(9), p(11), col(0.9));
    }
    c
}

/// Четырёхлучевая звёздочка.
fn star(c: &mut Canvas, x: f32, y: f32, r: f32, col: u32) {
    let q = r * 0.3;
    let pts = [(x, y - r), (x + q, y - q), (x + r, y), (x + q, y + q), (x, y + r), (x - q, y + q), (x - r, y), (x - q, y - q)];
    c.poly(&pts, col);
}

/// Курсор ввода на экране: (x, верх, низ, DPI экрана). Нет каретки — None.
/// Старые программы без поддержки масштаба (Windows растягивает их сама)
/// отдают курсор в своих точках — переводим в настоящие точки экрана.
fn caret_rect(fg: HWND) -> Option<(i32, i32, i32, u32)> {
    // чаты, браузеры, VS Code, терминал: системного курсора нет — спросим UI Automation
    sys_caret(fg).or_else(|| uia_caret(fg))
}

/// Системный курсор ввода Windows (если программа его ставит): (x, верх, низ, DPI экрана).
fn sys_caret(fg: HWND) -> Option<(i32, i32, i32, u32)> {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let tid = GetWindowThreadProcessId(fg, null_mut());
        if GetGUIThreadInfo(tid, &mut info) == 0 || info.hwndCaret.is_null() {
            return None;
        }
        let hw = info.hwndCaret;
        let r = info.rcCaret;
        if r.left == 0 && r.top == 0 && r.bottom == 0 {
            return None;
        }
        // начало поля — в настоящих точках экрана, а сдвиг курсора у старой
        // программы — в её точках: растягиваем, как растягивает Windows
        let mut o = POINT { x: 0, y: 0 };
        ClientToScreen(hw, &mut o);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let dx = dx.max(96);
        let own = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hw).max(96);
        let k = |v: i32| (v as i64 * dx as i64 / own as i64) as i32;
        let a = POINT { x: o.x + k(r.left), y: o.y + k(r.top) };
        let b = POINT { x: a.x, y: o.y + k(r.bottom) };
        Some((a.x, a.y, b.y, dx))
    }
}

/// Рамки текста рядом с курсором через UI Automation (программы без системного
/// курсора: Chromium, Electron, VS Code, Windows Terminal, WPF): от `from` букв
/// до курсора до `to` букв до курсора. Рамки — (x, y, ширина, высота), по строкам.
fn uia_rects(_fg: HWND, from: usize, to: usize) -> Option<(Vec<(f64, f64, f64, f64)>, String)> {
    range_rects(&uia_caret_range()?, from, to)
}

/// Курсор ввода у поля, где сейчас печатают (пустой отрезок текста).
fn uia_caret_range() -> Option<windows::Win32::UI::Accessibility::IUIAutomationTextRange> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        let ua: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let el = ua.GetFocusedElement().ok()?;
        let caret = match el.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id) {
            Ok(tp) => {
                let mut active = windows::core::BOOL(0);
                tp.GetCaretRange(&mut active).ok()?
            }
            Err(_) => {
                let tp = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?;
                let sel = tp.GetSelection().ok()?;
                if sel.Length().ok()? < 1 {
                    return None;
                }
                let r = sel.GetElement(0).ok()?;
                // выделение — к его концу
                let _ = r.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &r, TextPatternRangeEndpoint_End);
                r
            }
        };
        Some(caret)
    }
}

/// Рамки и текст от `from` букв до курсора до `to` букв до курсора.
fn range_rects(caret: &windows::Win32::UI::Accessibility::IUIAutomationTextRange, from: usize, to: usize) -> Option<(Vec<(f64, f64, f64, f64)>, String)> {
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        let r = caret.Clone().ok()?;
        let _ = r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -(from as i32));
        if to > 0 {
            let _ = r.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, -(to as i32));
        }
        let text = r.GetText(200).map(|t| t.to_string()).unwrap_or_default();
        let sa = r.GetBoundingRectangles().ok()?;
        if sa.is_null() {
            return None;
        }
        let n = (*sa).rgsabound[0].cElements as usize;
        let data = (*sa).pvData as *const f64;
        let mut out = Vec::new();
        if !data.is_null() {
            for i in 0..n / 4 {
                let k = i * 4;
                out.push((*data.add(k), *data.add(k + 1), *data.add(k + 2), *data.add(k + 3)));
            }
        }
        let _ = windows::Win32::System::Ole::SafeArrayDestroy(sa);
        out.retain(|r| r.3 >= 2.0);
        (!out.is_empty()).then_some((out, text))
    }
}

fn monitor_dpi(fg: HWND) -> u32 {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut dx, mut dy) = (96u32, 96u32);
    unsafe { GetDpiForMonitor(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
    dx.max(96)
}

/// Курсор через UI Automation: (x, верх, низ, DPI экрана) — по букве перед курсором.
fn uia_caret(fg: HWND) -> Option<(i32, i32, i32, u32)> {
    let (x, y, w, h) = *uia_rects(fg, 1, 0)?.0.last()?;
    Some(((x + w).round() as i32, y.round() as i32, (y + h).round() as i32, monitor_dpi(fg)))
}

/// Рамка исправленного слова на экране: (лево, верх, право, низ). Слово на строке
/// с курсором (перенос — берём последнюю строку).
/// `want` — какое слово там должно быть. Любое сомнение (не тот текст, рамки не похожи на
/// буквы, далеко от курсора) — `None`: лучше без искорок, чем искорки не там.
fn uia_box(fg: HWND, from: usize, to: usize, want: &str) -> Option<(i32, i32, i32, i32)> {
    let (_, text) = uia_rects(fg, from, to)?;
    if text.trim().to_lowercase() != want.trim().to_lowercase() || from <= to {
        return None;
    }
    // первая и последняя буква слова и буква перед курсором — по отдельности
    let (f, l, c) = (*uia_rects(fg, from, from - 1)?.0.first()?, *uia_rects(fg, to + 1, to)?.0.last()?, *uia_rects(fg, 1, 0)?.0.last()?);
    let h = f.3.max(l.3);
    let n = want.chars().count() as f64;
    let width = l.0 + l.2 - f.0;
    if !(6.0..=300.0).contains(&h)
        || (f.1 - l.1).abs() > h / 2.0 // слово на двух строках
        || (c.1 - l.1).abs() > h / 2.0 // курсор на другой строке
        || c.0 + c.2 < l.0 + l.2 - 1.0 // курсор левее слова
        || c.0 + c.2 - (l.0 + l.2) > h * (to as f64 + 1.0) * 1.5 // курсор далеко
        || width < h * 0.2 * n
        || width > h * 1.5 * n
    // рамки не похожи на буквы (поле целиком и т.п.)
    {
        return None;
    }
    let (mut f, mut l) = (f, l);
    // есть настоящий курсор Windows — сверяем. Курсор не там, где говорит UI Automation:
    // программа отдаёт рамки в своих точках (WPF без поддержки масштаба на 125 %) —
    // пересчитываем от курсора; масштаб непонятный — не рисуем
    if let Some((cx, ctop, cbot, dpi)) = sys_caret(fg) {
        let end = c.0 + c.2;
        if (end - cx as f64).abs() > (h / 2.0).max(6.0) || ((cbot as f64) - (c.1 + c.3)).abs() > (h / 2.0).max(6.0) {
            let k = (cbot - ctop) as f64 / c.3.max(1.0);
            let s = [1.0, dpi as f64 / 96.0].into_iter().find(|v| (k - v).abs() < 0.15)?;
            let map = |r: (f64, f64, f64, f64)| (cx as f64 - (end - r.0) * s, cbot as f64 - (c.1 + c.3 - r.1) * s, r.2 * s, r.3 * s);
            f = map(f);
            l = map(l);
        }
    }
    let (top, bottom) = (f.1.min(l.1), (f.1 + f.3).max(l.1 + l.3));
    Some((f.0.round() as i32, top.round() as i32, (l.0 + l.2).round() as i32, bottom.round() as i32))
}

/// Рамка слова в обычном поле Windows (Edit, поле WinForms): места букв спрашиваем у
/// самого поля (EM_POSFROMCHAR) и сверяем текст. Не поле или текст не тот — `None`.
fn edit_box(fg: HWND, word: usize, after: usize, want: &str) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    const EM_GETSEL: u32 = 0x00B0;
    const EM_POSFROMCHAR: u32 = 0x00D6;
    unsafe {
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let tid = GetWindowThreadProcessId(fg, null_mut());
        if GetGUIThreadInfo(tid, &mut info) == 0 || info.hwndFocus.is_null() || info.hwndCaret != info.hwndFocus {
            return None;
        }
        let h = info.hwndFocus;
        let mut cls = [0u16; 64];
        let n = GetClassNameW(h, cls.as_mut_ptr(), 64);
        let name = String::from_utf16_lossy(&cls[..n.max(0) as usize]).to_lowercase();
        // RichEdit отвечает на EM_POSFROMCHAR по-другому (через память программы) — не трогаем
        if !name.contains("edit") || name.contains("rich") {
            return None;
        }
        let mut res: usize = 0;
        let t = |m: u32, w: usize, res: &mut usize| SendMessageTimeoutW(h, m, w, 0, SMTO_ABORTIFHUNG, 200, res) != 0;
        if !t(EM_GETSEL, 0, &mut res) {
            return None;
        }
        let caret = (res >> 16) & 0xFFFF;
        let end = caret.checked_sub(after)?;
        let start = end.checked_sub(word)?;
        // текст поля: на месте ли слово
        let len = SendMessageW(h, WM_GETTEXTLENGTH, 0, 0) as usize;
        if len == 0 || len > 100_000 || end >= len {
            return None;
        }
        let mut buf = vec![0u16; len + 1];
        let got = SendMessageW(h, WM_GETTEXT, len + 1, buf.as_mut_ptr() as isize) as usize;
        let text: Vec<u16> = buf[..got.min(len)].to_vec();
        if text.get(start..end).map(String::from_utf16_lossy).is_none_or(|s| s.to_lowercase() != want.to_lowercase()) {
            return None;
        }
        let pos = |i: usize| -> Option<(i32, i32)> {
            let mut r: usize = 0;
            if !t(EM_POSFROMCHAR, i, &mut r) || r as isize == -1 {
                return None;
            }
            Some(((r & 0xFFFF) as i16 as i32, ((r >> 16) & 0xFFFF) as i16 as i32))
        };
        let (a, b) = (pos(start)?, pos(end)?);
        if a.1 != b.1 || b.0 <= a.0 {
            return None; // слово на двух строках — не рисуем
        }
        let lh = info.rcCaret.bottom - info.rcCaret.top;
        // в точки экрана, как курсор в caret_rect
        let mut o = POINT { x: 0, y: 0 };
        ClientToScreen(h, &mut o);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let own = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(h).max(96);
        let k = |v: i32| (v as i64 * dx.max(96) as i64 / own as i64) as i32;
        Some((o.x + k(a.0), o.y + k(a.1), o.x + k(b.0), o.y + k(a.1 + lh.max(1))))
    }
}

/// Где курсор ввода (экран) и DPI. Нет каретки — рядом с мышью.
fn caret_pos(fg: HWND) -> (i32, i32, u32) {
    if let Some((x, _, bottom, dpi)) = caret_rect(fg) {
        return (x, bottom + px(4, dpi), dpi);
    }
    unsafe {
        let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(fg).max(96);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        (pt.x + px(14, dpi), pt.y + px(18, dpi), dpi)
    }
}

/// Имя exe активного окна (маленькими буквами).
fn fg_exe(fg: HWND) -> String {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(fg, &mut pid) };
    if pid == std::process::id() {
        return String::new();
    }
    crate::win::process_name(pid).to_lowercase()
}

const CLSID_CUIAUTOMATION: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0xff48dba4_60ef_4201_aa87_54103eef594e);
const IID_IUIAUTOMATION: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x30cbe57d_d9d0_452a_ab13_7ac5ac4825ee);

/// Сейчас в фокусе поле пароля: обычное поле Windows со звёздочками или
/// (браузеры и прочие) по UI Automation.
/// Поле с фокусом в этом окне.
fn focused(fg: HWND) -> HWND {
    unsafe {
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let tid = GetWindowThreadProcessId(fg, null_mut());
        if GetGUIThreadInfo(tid, &mut info) != 0 { info.hwndFocus } else { null_mut() }
    }
}

fn focused_password(fg: HWND) -> bool {
    use windows_sys::Win32::System::Com::*;
    unsafe {
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        let tid = GetWindowThreadProcessId(fg, null_mut());
        if GetGUIThreadInfo(tid, &mut info) != 0 && !info.hwndFocus.is_null() {
            let style = GetWindowLongW(info.hwndFocus, GWL_STYLE) as u32;
            let mut cls = [0u16; 32];
            let n = GetClassNameW(info.hwndFocus, cls.as_mut_ptr(), 32);
            let name = String::from_utf16_lossy(&cls[..n.max(0) as usize]).to_lowercase();
            if name.contains("edit") && style & 0x20 /* ES_PASSWORD */ != 0 {
                return true;
            }
        }
        let mut ua: *mut c_void = null_mut();
        if CoCreateInstance(&CLSID_CUIAUTOMATION, null_mut(), CLSCTX_INPROC_SERVER, &IID_IUIAUTOMATION, &mut ua) < 0 || ua.is_null() {
            return false;
        }
        type GetFocused = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
        type GetProp = unsafe extern "system" fn(*mut c_void, i32, *mut [u64; 3]) -> i32;
        let mut el: *mut c_void = null_mut();
        let mut pass = false;
        if method::<GetFocused>(ua, 8)(ua, &mut el) >= 0 && !el.is_null() {
            let mut var = [0u64; 3];
            // UIA_IsPasswordPropertyId; VARIANT: тип VT_BOOL (11), значение — на 8-м байте
            if method::<GetProp>(el, 10)(el, 30019, &mut var) >= 0 {
                let vt = (var[0] & 0xFFFF) as u16;
                pass = vt == 11 && (var[1] & 0xFFFF) != 0;
            }
            release(el);
        }
        release(ua);
        pass
    }
}

// ---------------------------------------------------------------- выделенный текст

fn clipboard_get() -> Option<String> {
    crate::telegram::clipboard_text()
}

pub(crate) fn clipboard_set(text: &str) {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if !h.is_null() {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(h);
                SetClipboardData(13 /* CF_UNICODETEXT */, h as _);
            }
        }
        CloseClipboard();
    }
}

/// Сочетание для выделенного: копируем выделение, переводим, печатаем вместо него.
fn convert_selection() {
    with_selection(|text| {
        let from = guess_lang(text);
        Some((convert(text, from), Some(from.other())))
    });
}

/// Взять выделенный текст (через буфер обмена), заменить тем, что вернёт `f`
/// (и сменить раскладку, если просит), буфер обмена вернуть как был.
fn with_selection(f: impl FnOnce(&str) -> Option<(String, Option<Lang>)>) {
    use windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber;
    let fg = unsafe { GetForegroundWindow() };
    if in_game(fg) || focused_password(fg) {
        return;
    }
    let saved = clipboard_get();
    let seq = unsafe { GetClipboardSequenceNumber() };
    // отпустить то, что держит пользователь (иначе Ctrl+C станет Ctrl+Shift+C)
    let mut inputs = Vec::new();
    for vk in [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN] {
        if unsafe { GetAsyncKeyState(vk as i32) } < 0 {
            inputs.push(vk_input(vk, true));
        }
    }
    inputs.push(vk_input(VK_CONTROL, false));
    inputs.push(vk_input(b'C' as u16, false));
    inputs.push(vk_input(b'C' as u16, true));
    inputs.push(vk_input(VK_CONTROL, true));
    send(&inputs);
    let until = Instant::now() + Duration::from_millis(500);
    while unsafe { GetClipboardSequenceNumber() } == seq && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    if unsafe { GetClipboardSequenceNumber() } == seq {
        return; // ничего не выделено
    }
    let text = clipboard_get().unwrap_or_default();
    if !text.trim().is_empty() && text.chars().count() <= 5000 {
        if let Some((out, layout)) = f(&text) {
            let mut inputs = Vec::new();
            push_text(&mut inputs, &out);
            send(&inputs);
            if let Some(l) = layout {
                switch_layout(fg, l);
            }
            lock(&BUF).reset();
            note_main(NOTE_FIXED);
        }
    }
    // буфер обмена — как было
    std::thread::sleep(Duration::from_millis(150));
    match saved {
        Some(t) => clipboard_set(&t),
        None => unsafe {
            use windows_sys::Win32::System::DataExchange::*;
            if OpenClipboard(null_mut()) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
        },
    }
}

// ---------------------------------------------------------------- перехват

/// Буфер для перехвата: ждать нельзя (Windows снимет перехват), поэтому
/// если буфер занят — нажатие пропускаем, а буфер потом сбрасываем.
fn buf_now() -> Option<std::sync::MutexGuard<'static, Buf>> {
    match BUF.try_lock() {
        Ok(g) => Some(g),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => {
            BUF_LOST.store(true, Ordering::Relaxed);
            None
        }
    }
}

/// Перехват этого потока — нынешний (не старый, который завис и очнулся).
fn current_hook() -> bool {
    HOOK_THREAD.load(Ordering::Relaxed) == unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
}

unsafe extern "system" fn kb_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && current_hook() {
        HOOK_SEEN.store(tick(), Ordering::Relaxed);
        let k = &*(lp as *const KBDLLHOOKSTRUCT);
        // искусственные нажатия (свои, программ-автонаборщиков) не считаем;
        // тестовому котику (своя папка настроек) чужие можно — так его проверяют
        let extra = k.dwExtraInfo;
        let injected = k.flags & LLKHF_INJECTED != 0 && extra != REPLAY && (extra == OWN || extra == OWN_END || !TEST.load(Ordering::Relaxed));
        let down = wp as u32 == WM_KEYDOWN || wp as u32 == WM_SYSKEYDOWN;
        if extra == OWN_END {
            END_SEEN.store(true, Ordering::Relaxed);
        }
        // котик исправляет слово — нажатие придержим и допечатаем следом
        if !injected && extra != REPLAY && INFLIGHT.load(Ordering::Relaxed) {
            let modifier = matches!(k.vkCode, 0x10 | 0x11 | 0x12 | 0x14 | 0x5B | 0x5C | 0xA0..=0xA5);
            let chord = [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|v| GetAsyncKeyState(*v as i32) < 0);
            if !modifier && !chord {
                if down {
                    if let Ok(mut q) = HELD.try_lock() {
                        q.push((k.vkCode as u16, GetAsyncKeyState(VK_SHIFT as i32) < 0));
                    }
                }
                return 1;
            }
        }
        if !injected && COUNT.load(Ordering::Relaxed) {
            let (slot, bit) = ((k.vkCode as usize / 64) & 3, 1u64 << (k.vkCode % 64));
            let was = if down { KEY_HELD[slot].fetch_or(bit, Ordering::Relaxed) } else { KEY_HELD[slot].fetch_and(!bit, Ordering::Relaxed) };
            if down && was & bit == 0 {
                KEYS_N.fetch_add(1, Ordering::Relaxed);
            }
        }
        if !injected && ON.load(Ordering::Relaxed) {
            if k.vkCode == VK_TAB as u32 {
                let mods = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|v| GetAsyncKeyState(*v as i32) < 0);
                if down && !mods && PAW.load(Ordering::Relaxed) {
                    TAB_EATEN.store(true, Ordering::Relaxed);
                    post(&WORK_THREAD, M_FIX);
                    return 1;
                }
                if !down && TAB_EATEN.swap(false, Ordering::Relaxed) {
                    return 1;
                }
            }
            // Esc закрывает список вариантов, а не окно программы
            static ESC_EATEN: AtomicBool = AtomicBool::new(false);
            if k.vkCode == VK_ESCAPE as u32 {
                if down && crate::doubt::list_open() {
                    ESC_EATEN.store(true, Ordering::Relaxed);
                    post(&WORK_THREAD, M_CLOSE);
                    return 1;
                }
                if !down && ESC_EATEN.swap(false, Ordering::Relaxed) {
                    return 1;
                }
            }
            if down {
                LAST_KEY.store(tick(), Ordering::Relaxed);
                if let Some(mut b) = buf_now() {
                    if b.key(k.vkCode) {
                        return 1;
                    }
                }
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && current_hook() {
        HOOK_SEEN.store(tick(), Ordering::Relaxed);
        let m = &*(lp as *const MSLLHOOKSTRUCT);
        if COUNT.load(Ordering::Relaxed) && m.flags & LLMHF_INJECTED == 0 {
            match wp as u32 {
                WM_MOUSEMOVE => {
                    let at = ((m.pt.x as u32 as u64) << 32) | m.pt.y as u32 as u64;
                    let prev = MOUSE_AT.swap(at, Ordering::Relaxed);
                    if prev != u64::MAX {
                        let (dx, dy) = ((prev >> 32) as u32 as i32 - m.pt.x, prev as u32 as i32 - m.pt.y);
                        let d = ((dx as f32).powi(2) + (dy as f32).powi(2)).sqrt();
                        // прыжок через экраны (телепорт курсора) не считаем
                        if d < 2000.0 {
                            MOUSE_PX.fetch_add(d as u64, Ordering::Relaxed);
                        }
                    }
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                    CLICKS.fetch_add(1, Ordering::Relaxed);
                }
                _ => {}
            }
        }
        if ON.load(Ordering::Relaxed) && matches!(wp as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) && !crate::doubt::owns(m.pt.x, m.pt.y) {
            // клик переносит курсор ввода — прошлые нажатия уже не про это место
            match buf_now() {
                Some(mut b) => b.reset(),
                None => BUF_LOST.store(true, Ordering::Relaxed),
            }
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

/// Поток перехвата: только ставит перехват и крутит очередь сообщений —
/// Windows снимает перехват, если поток долго не отвечает. Поэтому приоритет
/// высокий, а блокировок в перехвате нет. Сторож в рабочем потоке замечает,
/// что перехват пропал, и просит поставить заново (или запускает новый поток).
fn hook_main(gen: u32) {
    use windows_sys::Win32::System::Threading::*;
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        // очередь сообщений — до того, как другие узнают номер потока
        let mut pm: MSG = std::mem::zeroed();
        PeekMessageW(&mut pm, null_mut(), 0, 0, PM_NOREMOVE);
        HOOK_THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
        let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
        let (mut kb, mut mouse): (HHOOK, HHOOK) = (null_mut(), null_mut());
        let unhook = |kb: &mut HHOOK, mouse: &mut HHOOK| {
            if !kb.is_null() {
                UnhookWindowsHookEx(*kb);
            }
            if !mouse.is_null() {
                UnhookWindowsHookEx(*mouse);
            }
            *kb = null_mut();
            *mouse = null_mut();
        };
        let sync = |kb: &mut HHOOK, mouse: &mut HHOOK, again: bool| {
            let on = hooked();
            if !on || again {
                unhook(kb, mouse);
            }
            if on && (kb.is_null() || mouse.is_null()) {
                unhook(kb, mouse);
                HOOK_SEEN.store(tick(), Ordering::Relaxed);
                *kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), hinst, 0);
                *mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), hinst, 0);
                if let Some(mut b) = buf_now() {
                    b.caps = GetKeyState(VK_CAPITAL as i32) & 1 != 0;
                }
            }
            HOOK_PONG.store(tick(), Ordering::Relaxed);
        };
        sync(&mut kb, &mut mouse, false);
        // раз в 10 минут ставим перехват заново — на всякий случай, сторож замечает быстрее
        let timer = SetTimer(null_mut(), 0, 600_000, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if HOOK_GEN.load(Ordering::Relaxed) != gen {
                break; // этот поток зависал, вместо него уже новый
            }
            match m.message {
                M_CONFIG => sync(&mut kb, &mut mouse, false),
                M_REHOOK => sync(&mut kb, &mut mouse, true),
                WM_TIMER if m.wParam == timer => sync(&mut kb, &mut mouse, true),
                _ => {
                    DispatchMessageW(&m);
                }
            }
        }
        unhook(&mut kb, &mut mouse);
    }
}

unsafe extern "system" fn paw_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_TIMER {
        if wp == T_HIDE {
            with_work(|w| w.hide());
        } else if wp == T_WATCH {
            with_work(|w| w.watch());
        } else if wp == T_FX {
            with_work(|w| w.fx_tick());
        } else if wp == T_DOUBT {
            with_work(|w| w.doubt_tick());
        } else if wp == T_IDLE {
            with_work(|w| {
                if w.speller.as_ref().is_some_and(|sp| sp.used.elapsed() > SPELLER_IDLE) {
                    w.speller = None;
                }
            });
        }
        return 0;
    }
    if msg == WM_MOUSEACTIVATE {
        return MA_NOACTIVATE as LRESULT;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Рабочий поток: словари, лапка, исправление, выделенный текст.
fn work_main() {
    unsafe {
        use windows_sys::Win32::System::Com::*;
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        // очередь сообщений — до того, как другие узнают номер потока
        let mut pm: MSG = std::mem::zeroed();
        PeekMessageW(&mut pm, null_mut(), 0, 0, PM_NOREMOVE);
        WORK_THREAD.store(windows_sys::Win32::System::Threading::GetCurrentThreadId(), Ordering::Relaxed);
        let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
        let cls = wide("ClaudeCatPaw");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(paw_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls.as_ptr(),
        };
        RegisterClassW(&wc);
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        let title = wide("Лапка котика");
        let paw = CreateWindowExW(ex, cls.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hinst, null());
        let fx_title = wide("Искорки котика");
        let fx = CreateWindowExW(ex, cls.as_ptr(), fx_title.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hinst, null());
        SetTimer(paw, T_IDLE, 30_000, None);
        SetTimer(paw, T_WATCH, 3000, None);
        WORK.with(|s| *s.borrow_mut() = Some(Work { speller: None, paw, surface: None, hotkey: None, ping: None, rehooked: None, logged: [None; 2], fix_hotkey: None, fx, fx_surface: None, fx_anim: None, doubt: Default::default() }));
        with_work(|w| w.sync());
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if m.hwnd.is_null() {
                match m.message {
                    M_WORD => {
                        with_work(|w| w.on_word());
                    }
                    M_FIX => {
                        with_work(|w| w.fix());
                    }
                    M_HIDE => {
                        with_work(|w| w.hide());
                    }
                    M_CONFIG => {
                        with_work(|w| w.sync());
                    }
                    M_DOUBT => {
                        with_work(|w| w.doubt_tick());
                    }
                    M_OPEN => {
                        with_work(|w| {
                            w.doubt.toggle();
                            w.doubt_tick();
                        });
                    }
                    M_LEARN => {
                        let words = std::mem::take(&mut *lock(&TO_LEARN));
                        words.into_iter().for_each(learn);
                    }
                    M_CLOSE => {
                        with_work(|w| {
                            w.doubt.close();
                            w.doubt_tick();
                        });
                    }
                    WM_HOTKEY if m.wParam as i32 == HOTKEY_ID => convert_selection(),
                    WM_HOTKEY if m.wParam as i32 == FIX_HOTKEY_ID => {
                        with_work(|w| w.fix_selection());
                    }
                    M_UNDO => {
                        with_work(|w| w.undo());
                    }
                    _ => {}
                }
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_layouts() {
        assert_eq!(convert("ghbdtn", Lang::En), "привет");
        assert_eq!(convert("Ghbdtn, rfr ltkf?", Lang::En), "Привет, как дела?".replace(',', "б").replace('?', ","));
        assert_eq!(convert("руддщ", Lang::Ru), "hello");
        assert_eq!(convert("Ш дшлу ыщгз", Lang::Ru), "I like soup");
        assert_eq!(convert("ytn", Lang::En), "нет");
        assert_eq!(guess_lang("ghbdtn"), Lang::En);
        assert_eq!(guess_lang("руддщ"), Lang::Ru);
        assert_eq!(key_char(0xBC, false, Lang::Ru), Some('б'));
        assert_eq!(key_char(b'2', true, Lang::Ru), Some('"'));
    }

    #[test]
    fn keeps_words() {
        let m = parse_learned("1000\tютуб\n3\tприве\n2\tкотек\n1000\tабв\n");
        for w in ["ютуб", "ютуба", "ютубом", "ютубе", "приве", "абв"] {
            assert!(kept_in(&m, w), "{w}");
        }
        // запомненное сам — только точно; вернули 2 раза — ещё исправляем; короткое — без падежей
        for w in ["ютубер", "приветы", "привеа", "котек", "абва", "ют", ""] {
            assert!(!kept_in(&m, w), "{w}");
        }
        assert!(same_word("телега", "телегой") && !same_word("телега", "телевизор"));
        assert_eq!(words_in(" Ютуб, мурчалка; 12 — GitHub!"), ["ютуб", "мурчалка", "github"]);
        // по следующему слову: запомнить то, что меняли, а не пару
        assert_eq!(undone("етеб дела", "тебе дела"), ["етеб"]);
        assert_eq!(undone("приве т", "привет"), ["приве т"]);
        assert_eq!(undone("ютуба", "клуба"), ["ютуба"]);
    }

    #[test]
    fn remembers_last_fixes() {
        lock(&FIXES).clear();
        note_fix("вопрсо", "вопрос", How::Typo);
        note_fix("ghbdtn ", "привет ", How::Layout);
        assert_eq!(fixes().iter().map(|f| f.was.as_str()).collect::<Vec<_>>(), ["ghbdtn", "вопрсо"]);
        assert!(can_keep(&fixes()[1]) && !can_keep(&fixes()[0]));
        drop_fix("ghbdtn", "привет"); // вернули
        assert_eq!(fixes().len(), 1);
        for i in 0..100 {
            note_fix(&format!("а{i}"), "б", How::Net);
        }
        assert!(fixes().len() == FIXES_MAX && fixes()[0].was == "а99");
        lock(&FIXES).clear();
    }

    #[test]
    fn doubts_follow_the_text() {
        let keys = |t: &str| keys_for(t, Lang::Ru).unwrap();
        let mut b = Buf { keys: keys("скинул етеб фото экраан там "), fg: 0, caps: false, chain: Chain::NEW, undo: None, undo_now: None, no_layout: false, fixed: None, doubts: Vec::new(), returned: Vec::new(), gen: 0 };
        let o = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        b.doubt(17, "экраан", o(&["экран"]), Vec::new(), false);
        b.doubt(7, "етеб", o(&["тебе", "тебя"]), Vec::new(), true);
        b.doubt(0, "скинул", Vec::new(), Vec::new(), true); // вариантов нет — не спрашиваем
        assert_eq!(b.doubts.iter().map(|d| (d.start, d.word.as_str())).collect::<Vec<_>>(), [(7, "етеб"), (17, "экраан")]);
        // то же слово ещё раз — не второй вопрос, а новые варианты
        let id = b.doubts[1].id;
        b.doubt(17, "экраан", o(&["экрана", "экран"]), Vec::new(), true);
        assert!(b.doubts.len() == 2 && b.doubts[1].id == id && b.doubts[1].ripe && b.doubts[1].opts[0] == "экрана");
        // «скинул» → «скинули»: вопросы после него сдвинулись; сами слова на месте
        b.keys.splice(0..6, keys("скинули"));
        b.doubts_moved(0, 6, 7);
        for d in &b.doubts {
            assert_eq!(b.keys[d.start..d.end()].iter().map(|k| k.ch()).collect::<String>(), d.word);
        }
        // заменили само слово — вопроса о нём больше нет
        b.doubts_moved(8, 4, 4);
        assert_eq!(b.doubts.len(), 1);
        // варианты пропали (стало понятно по соседу) — тоже
        b.doubt(18, "экраан", Vec::new(), Vec::new(), true);
        assert!(b.doubts.is_empty());
        for i in 0..12 {
            b.doubt(i * 5, "етеб", o(&["тебе"]), Vec::new(), true);
        }
        assert!(b.doubts.len() == DOUBTS_MAX && b.doubts[0].start == 20);
        b.reset();
        assert!(b.doubts.is_empty());
    }

    /// Вопросы котика: не пристаёт ли к сленгу и есть ли в вариантах нужное слово.
    /// `SW_CLEAN` — файл с фразами без ошибок.
    #[test]
    #[ignore]
    fn live_ask() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        let slang = "докер гитхаб пулл реквест коммит коммитить деплой деплоить фронтенд бэкенд апишка юзер юзать кринж кринжово рофл рофлить токен промпт \
            нейронка релиз баг фича фичу скрин скриншот линк чекнуть пушнуть мерж мерджить логи дебаг дебажить геймплей стрим стримить донат скин лут \
            катка катку тиммейт агрится нерф нерфанули апнуть рандом изи хайп кек лол пруф пруфы оффтоп оффлайн онлайн гуглить загуглить \
            ютуб ютубе телега телеге дискорд дискорде вайб вайбово чатик нормис зашквар хейтер краш лайк лайкать репост сторис рилс \
            котик котика котейка мурчит мяукает питон джава раст растик скрипт скриптик прога проги софт софтина винда винде линукс \
            сабж имба имбовый ачивка ачивку квест квесты босс боссы данж данжи крафт крафтить фармить фарм гринд гриндить";
        let mut asked = Vec::new();
        let total = slang.split_whitespace().count();
        for w in slang.split_whitespace() {
            if sp.ok(Lang::Ru, w) { continue; }
            let m = crate::typo::weigh(w, Lang::Ru, &sp.suggest(Lang::Ru, w), Default::default()).ask;
            if !m.is_empty() { asked.push(format!("{w} → {}", m.join("/"))); }
        }
        println!("сленг: спросил зря {} из {total}: {asked:?}", asked.len());
        let Ok(path) = std::env::var("SW_CLEAN") else { return };
        let text = std::fs::read_to_string(path).unwrap();
        let mut seed = 777u64;
        let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed as usize };
        let (mut n, mut auto_ok, mut auto_bad, mut silent, mut at) = (0, 0, 0, 0, [0; 4]);
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().map(|w| crate::typo::split(w).1).collect();
            for (i, w) in words.iter().enumerate() {
                let c: Vec<char> = w.chars().collect();
                if c.len() < 4 || c[0].is_uppercase() { continue; }
                for kind in 0..3 {
                    let (mut t, p) = (c.clone(), rnd() % (c.len() - 1));
                    match kind {
                        0 => t.swap(p, p + 1),
                        1 => { t.remove(p); }
                        _ => t.insert(p, c[p]),
                    }
                    let t: String = t.iter().collect();
                    if t == *w || t.chars().count() < 4 || sp.ok(Lang::Ru, &t) { continue; }
                    n += 1;
                    let ctx = crate::typo::Ctx { prev: i.checked_sub(1).map(|j| words[j]), next: words.get(i + 1).copied() };
                    let crate::typo::Guess { sure, ask: m, .. } = crate::typo::weigh(&t, Lang::Ru, &sp.suggest(Lang::Ru, &t), ctx);
                    match sure {
                        Some(r) if r == *w => auto_ok += 1,
                        Some(_) => auto_bad += 1,
                        None if m.is_empty() => { silent += 1; println!("промолчал: {t} (надо {w})"); }
                        None => {
                            let k = m.iter().position(|x| x == w);
                            at[k.unwrap_or(3)] += 1;
                            println!("спросил: {t} → {} (надо {w}){}", m.join("/"), if k.is_none() { " НЕТ" } else { "" });
                        }
                    }
                }
            }
        }
        println!("ошибок {n}: сам верно {auto_ok}, сам неверно {auto_bad}, промолчал {silent}, спросил — нужное 1-е {}, 2-е {}, 3-е {}, нет среди вариантов {}", at[0], at[1], at[2], at[3]);
    }

    /// Вопросы котика — в файл `SW_OUT`: предложение, набранное, варианты с ценами и нужное слово.
    /// По нему подбирают нейросеть и пороги (`brain.rs`). `SW_CLEAN` — строка на предложение.
    #[test]
    #[ignore]
    fn dump_ask() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        let text = std::fs::read_to_string(std::env::var("SW_CLEAN").unwrap()).unwrap();
        const ROWS: [&str; 3] = ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"];
        let near = |c: char, r: usize| -> char {
            for row in ROWS {
                let v: Vec<char> = row.chars().collect();
                if let Some(i) = v.iter().position(|&x| x == c) {
                    return if (r % 2 == 0 && i > 0) || i + 1 == v.len() { v[i - 1] } else { v[i + 1] };
                }
            }
            c
        };
        let mut seed = 4242u64;
        let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed >> 8) as usize };
        let (mut out, mut n, mut ok, mut bad, mut silent, mut asked, mut fresh, mut broke) = (String::new(), 0, 0, 0, 0, 0, 0, 0);
        for line in text.lines() {
            let words: Vec<&str> = line.split_whitespace().collect();
            let core = |i: usize| crate::typo::split(words[i]).1;
            let mut row = |i: usize, typed: &str, want: &str, m: &[String], costs: &[(String, u32, i32)]| {
                let kind = if m.is_empty() { "silent" } else { "ask" };
                let j = serde_json::json!({"s": words, "i": i, "typed": typed, "want": want, "kind": kind, "opts": costs.iter().map(|c| &c.0).collect::<Vec<_>>(), "costs": costs.iter().map(|c| (c.1, c.2)).collect::<Vec<_>>()});
                out.push_str(&format!("{j}\n"));
            };
            for i in 0..words.len() {
                let w = core(i);
                if !crate::typo::candidate(w, Lang::Ru) || w.chars().count() < 4 { continue; }
                let ctx = crate::typo::Ctx { prev: i.checked_sub(1).map(core), next: (i + 1 < words.len()).then(|| core(i + 1)) };
                if !sp.ok(Lang::Ru, w) {
                    // настоящее слово, которого Windows не знает: трогать нельзя
                    let sug = sp.suggest(Lang::Ru, w);
                    let crate::typo::Guess { sure, ask: m, .. } = crate::typo::weigh(w, Lang::Ru, &sug, ctx);
                    if let Some(s) = sure {
                        broke += 1;
                        println!("испортил: {w} → {s}");
                    }
                    if !m.is_empty() { fresh += 1; }
                    row(i, w, w, &m, &crate::typo::costs(w, Lang::Ru, &sug, ctx));
                    continue;
                }
                if rnd() % 4 != 0 || w.chars().any(char::is_uppercase) { continue; }
                let mut c: Vec<char> = w.chars().collect();
                for _ in 0..if c.len() >= 7 && rnd() % 3 == 0 { 2 } else { 1 } {
                    let p = rnd() % c.len();
                    match rnd() % 5 {
                        0 => c[p] = near(c[p], rnd()),
                        1 => { c.remove(p); }
                        2 => { let x = near(c[p], rnd()); c.insert(p, x); }
                        3 => { let q = p.min(c.len() - 2); c.swap(q, q + 1); }
                        _ => { let l = c.len(); c.truncate(l - 1 - usize::from(l > 6 && rnd() % 2 == 0)); }
                    }
                }
                let t: String = c.iter().collect();
                if t == w || t.chars().count() < 4 || sp.ok(Lang::Ru, &t) { continue; }
                n += 1;
                let sug = sp.suggest(Lang::Ru, &t);
                let g = crate::typo::weigh(&t, Lang::Ru, &sug, ctx);
                match (g.sure, g.ask) {
                    (Some(r), _) => if r == w { ok += 1 } else { bad += 1 },
                    (None, m) => {
                        if m.is_empty() { silent += 1 } else { asked += 1 }
                        row(i, &t, w, &m, &crate::typo::costs(&t, Lang::Ru, &sug, ctx));
                    }
                }
            }
        }
        std::fs::write(std::env::var("SW_OUT").unwrap(), out).unwrap();
        println!("ошибок {n}: сам верно {ok}, неверно {bad}, промолчал {silent}, спросил {asked}; спросил про нормальное слово {fresh}, испортил нормальных {broke}");
    }

    #[test]
    fn known_word_is_not_layout() {
        let dict = |l: Lang, w: &str| l == Lang::En && w.eq_ignore_ascii_case("ne");
        assert_eq!(judge("ютуб", Lang::Ru, dict), Verdict::Right);
    }

    #[test]
    fn judges_words() {
        let dict = |l: Lang, w: &str| match l {
            Lang::Ru => ["привет", "не", "вот", "как", "дела", "ты"].contains(&w.to_lowercase().as_str()),
            Lang::En => ["hello", "the", "know", "i"].contains(&w.to_lowercase().as_str()),
        };
        assert_eq!(judge("ghbdtn", Lang::En, dict), Verdict::Wrong(Lang::Ru));
        assert_eq!(judge("руддщ", Lang::Ru, dict), Verdict::Wrong(Lang::En));
        assert_eq!(judge("hello", Lang::En, dict), Verdict::Right);
        assert_eq!(judge("привет", Lang::Ru, dict), Verdict::Right);
        assert_eq!(judge("qwzx", Lang::En, dict), Verdict::Odd);
        assert_eq!(judge("z", Lang::En, dict), Verdict::Short);
        assert_eq!(judge("123", Lang::En, dict), Verdict::Short);
        assert_eq!(judge("a1b2", Lang::En, dict), Verdict::Unknown);
        // «[p» → «хз»: обрезанное «p» — английское слово, но целиком это «хз»
        let dict2 = |l: Lang, w: &str| match l {
            Lang::Ru => w == "хз",
            Lang::En => ["p", "hello"].contains(&w),
        };
        assert_eq!(judge("[p", Lang::En, dict2), Verdict::Wrong(Lang::Ru));
        // «hello,» — запятая в русской это «б», но «руддщб» не слово: остаётся правильным
        assert_eq!(judge("hello,", Lang::En, dict2), Verdict::Right);
        // «дела?» набрано в английской: «ltkf,» → «делаб»? нет: «,» — это «б». Знак на краю не мешает:
        assert_eq!(judge("rfr", Lang::En, dict), Verdict::Wrong(Lang::Ru));
    }

    #[test]
    #[ignore]
    fn live_windows_dictionaries() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        assert!(sp.ok(Lang::Ru, "привет"));
        assert!(!sp.ok(Lang::Ru, "ghbdtn"));
        assert!(sp.ok(Lang::En, "hello"));
        assert!(!sp.ok(Lang::En, "ghbdtn"));
        assert_eq!(judge("ghbdtn", Lang::En, |l, w| sp.ok(l, w)), Verdict::Wrong(Lang::Ru));
        assert_eq!(judge("yt", Lang::En, |l, w| sp.ok(l, w)), Verdict::Wrong(Lang::Ru));
    }

    #[test]
    #[ignore]
    fn live_phrase_never_breaks() {
        // фраза, на которой лапка пропадала: «продумтаь работу я хз вот к»
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        for w in "ghjlevnfm hf,jne z [p djn r ytn yf[th rjgbhjdfnm ckjdj gjkmpjdfntkm".split(' ') {
            let v = judge(w, Lang::En, |l, x| sp.ok(l, x));
            assert!(!matches!(v, Verdict::Right | Verdict::Unknown), "{w}: {v:?}");
        }
        for w in "hello, world don't (test) it's am".split(' ') {
            assert_eq!(judge(w, Lang::En, |l, x| sp.ok(l, x)), Verdict::Right, "{w}");
        }
    }
}

#[cfg(test)]
mod chain_tests {
    use super::*;

    /// Набрать фразу в раскладке `lang` и посмотреть, что напечатает лапка (None — лапки нет).
    fn type_phrase(phrase: &str, lang: Lang, ok: &mut impl FnMut(Lang, &str) -> bool) -> Option<String> {
        let mut text = String::new();
        let mut ch = Chain::NEW;
        for w in phrase.split(' ') {
            let start = text.chars().count();
            text.push_str(w);
            text.push(' ');
            let v = judge(w, lang, &mut *ok);
            ch.step(v, start, trim_word(w).chars().count(), short_kind(w, lang));
        }
        let r = ch.run.filter(|r| r.ready())?;
        let head: String = text.chars().take(r.start).collect();
        let tail: String = text.chars().skip(r.start).collect();
        Some(format!("{head}{}", convert(&tail, lang)).trim_end().to_string())
    }

    #[test]
    fn short_words_join_the_run() {
        let mut dict = |l: Lang, w: &str| match l {
            Lang::Ru => ["поиграй", "привет", "пойду", "сделай", "как", "дела"].contains(&w.to_lowercase().as_str()),
            Lang::En => ["steam", "claude", "a", "i", "open"].contains(&w.to_lowercase().as_str()),
        };
        assert_eq!(type_phrase("Steam b gjbuhfq", Lang::En, &mut dict).as_deref(), Some("Steam и поиграй"));
        assert_eq!(type_phrase("Claude z gjqle", Lang::En, &mut dict).as_deref(), Some("Claude я пойду"));
        assert_eq!(type_phrase("Claude ghbdtn", Lang::En, &mut dict).as_deref(), Some("Claude привет"));
        // «a» — английское слово: не трогаем
        assert_eq!(type_phrase("open a ghbdtn", Lang::En, &mut dict).as_deref(), Some("open a привет"));
        assert_eq!(type_phrase("b", Lang::En, &mut dict), None);
    }

    #[test]
    #[ignore]
    fn live_typos() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        for (lang, w) in [(Lang::Ru, "приет"), (Lang::Ru, "зделать"), (Lang::Ru, "Првиет"), (Lang::Ru, "сабака"), (Lang::Ru, "пожалуста"),
            (Lang::En, "alot"), (Lang::En, "teh"), (Lang::En, "recieve"), (Lang::En, "definately"), (Lang::Ru, "кек"), (Lang::En, "ghjlevnfm")] {
            let v = judge(w, lang, |l, x| sp.ok(l, x));
            let sug = sp.suggest(lang, w);
            println!("{w:12} {v:?} sure={:?} pick={:?} all={sug:?}", crate::typo::sure(w, &sug), crate::typo::pick(w, &sug));
            let want = match w {
                "приет" | "Првиет" => Some("привет"),
                "зделать" => Some("сделать"),
                "сабака" => Some("собака"),
                "alot" => Some("a lot"),
                "teh" => Some("the"),
                "recieve" => Some("receive"),
                "ghjlevnfm" => None,
                _ => continue,
            };
            assert_eq!(crate::typo::pick(w, &sug).map(|x| x.to_lowercase()).as_deref(), want, "{w}");
            assert!(matches!(v, Verdict::Odd | Verdict::Unknown), "{w}");
        }
    }

    /// (язык, набрано, что должно стать; то же слово — не трогать)
    const BENCH: &[(Lang, &str, &str)] = &[
        // недописанные
        (Lang::Ru, "здравству", "здравствуйте"), (Lang::Ru, "спасиб", "спасибо"), (Lang::Ru, "сегодн", "сегодня"),
        (Lang::Ru, "компьют", "компьютер"), (Lang::Ru, "наверн", "наверное"), (Lang::Ru, "конечн", "конечно"),
        (Lang::Ru, "приве", "привет"), (Lang::Ru, "сейча", "сейчас"), (Lang::Ru, "интересн", "интересно"),
        (Lang::Ru, "вообщ", "вообще"), (Lang::Ru, "кстат", "кстати"), (Lang::Ru, "пожалуйс", "пожалуйста"),
        (Lang::Ru, "нормальн", "нормально"), (Lang::Ru, "давн", "давно"), (Lang::Ru, "работае", "работает"),
        (Lang::Ru, "посмотре", "посмотреть"), (Lang::Ru, "клавиату", "клавиатура"), (Lang::Ru, "обязател", "обязательно"),
        (Lang::Ru, "здраствуй", "здравствуй"), (Lang::Ru, "сообщени", "сообщение"),
        (Lang::En, "becau", "because"), (Lang::En, "tomorr", "tomorrow"), (Lang::En, "probabl", "probably"),
        (Lang::En, "everyth", "everything"), (Lang::En, "somethi", "something"), (Lang::En, "differen", "different"),
        // ошибка в начале
        (Lang::Ru, "ривет", "привет"), (Lang::Ru, "рпивет", "привет"), (Lang::Ru, "оманда", "команда"),
        (Lang::Ru, "ткрыть", "открыть"), (Lang::Ru, "кмопьютер", "компьютер"), (Lang::Ru, "лавиатура", "клавиатура"),
        (Lang::Ru, "мпасибо", "спасибо"), (Lang::Ru, "ыпасибо", "спасибо"), (Lang::Ru, "аботает", "работает"),
        (Lang::Ru, "кработает", "работает"), (Lang::Ru, "оирвет", "привет"), (Lang::Ru, "нгормально", "нормально"),
        (Lang::Ru, "сеогдня", "сегодня"), (Lang::Ru, "ачем", "зачем"), (Lang::Ru, "ничего", "ничего"),
        (Lang::Ru, "вчера", "вчера"), (Lang::Ru, "епреь", "теперь"), (Lang::Ru, "мсообщение", "сообщение"),
        (Lang::En, "ello", "hello"), (Lang::En, "omputer", "computer"), (Lang::En, "lease", "lease"),
        (Lang::En, "hink", "think"), (Lang::En, "ecause", "because"), (Lang::En, "nderstand", "understand"),
        (Lang::En, "rpogram", "program"), (Lang::En, "smoething", "something"),
        // в середине и в конце (как раньше)
        (Lang::Ru, "приет", "привет"), (Lang::Ru, "зделать", "сделать"), (Lang::Ru, "сабака", "собака"),
        (Lang::Ru, "пожалуста", "пожалуйста"), (Lang::Ru, "щас", "щас"), (Lang::En, "recieve", "receive"), (Lang::En, "definately", "definitely"),
        // сленг и имена — не трогать
        (Lang::Ru, "ваще", "ваще"), (Lang::Ru, "имхо", "имхо"), (Lang::Ru, "кекв", "кекв"), (Lang::Ru, "норм", "норм"),
        (Lang::Ru, "крч", "крч"), (Lang::Ru, "спс", "спс"), (Lang::Ru, "пасиб", "пасиб"), (Lang::Ru, "гошан", "гошан"),
        (Lang::En, "kubectl", "kubectl"), (Lang::En, "lol", "lol"), (Lang::En, "btw", "btw"), (Lang::En, "github", "github"),
    ];

    /// Фраза по словам, как при наборе: слово — с прошлым словом; непонятное — ещё раз,
    /// когда набрано следующее. `ctx` = false — без соседних слов (для сравнения).
    fn run_words(sp: &mut Speller, words: &[String], ctx_on: bool, log: bool) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut open: Option<usize> = None;
        for w in words {
            let w = w.as_str();
            let lang = guess_lang(w);
            let v = judge(w, lang, |l, x| sp.ok(l, x));
            let (pre, core, post) = crate::typo::split(w);
            let left = if ctx_on { out.last().cloned() } else { None };
            let head = out.join(" ");
            let name = core.chars().next().is_some_and(char::is_uppercase) && !crate::typo::sentence_start(&head);
            let odd = matches!(v, Verdict::Odd | Verdict::Unknown) && crate::typo::candidate(core, lang) && !name;
            let sug = if odd { sp.suggest(lang, core) } else { Vec::new() };
            let fixed = if odd {
                let ctx = crate::typo::Ctx { prev: left.as_deref(), next: None };
                crate::typo::best_in(core, lang, &sug, ctx).map(|r| format!("{pre}{r}{post}"))
            } else {
                None
            };
            if odd && log {
                println!("{w:14} {v:?} → {}", fixed.clone().unwrap_or("(пока не тронул)".into()));
                if std::env::var("BENCH_V").is_ok() {
                    crate::typo::debug(core, lang, &sug, crate::typo::Ctx { prev: left.as_deref(), next: None });
                }
            }
            if fixed.is_none() && ctx_on {
                if let Some(i) = open {
                    let pw = out[i].clone();
                    let (ppre, pcore, ppost) = crate::typo::split(&pw);
                    if ppost.is_empty() {
                        let pl = guess_lang(pcore);
                        let ctx = crate::typo::Ctx { prev: i.checked_sub(1).map(|j| out[j].as_str()), next: Some(core) };
                        if log && std::env::var("BENCH_V").is_ok() {
                            println!("  ещё раз «{pcore}» перед «{core}»:");
                            crate::typo::debug(pcore, pl, &sp.suggest(pl, pcore), ctx);
                        }
                        if let Some(r) = crate::typo::best_in(pcore, pl, &sp.suggest(pl, pcore), ctx) {
                            if log {
                                println!("  {pw} → {r} (по следующему «{core}»)");
                            }
                            out[i] = format!("{ppre}{r}{ppost}");
                        }
                    }
                }
            }
            open = (odd && fixed.is_none()).then_some(out.len());
            out.push(fixed.unwrap_or(w.to_string()));
        }
        out
    }

    /// Замер на чистом тексте (`SW_CLEAN`, строка — предложение) со случайными ошибками
    /// пальцев: соседняя клавиша, пропуск, лишняя, перестановка, недописал.
    #[test]
    #[ignore]
    fn live_noise() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        let text = std::fs::read_to_string(std::env::var("SW_CLEAN").unwrap()).unwrap();
        const ROWS: [&str; 3] = ["йцукенгшщзхъ", "фывапролджэ", "ячсмитьбю"];
        let neighbor = |c: char, r: u64| -> char {
            for (ri, row) in ROWS.iter().enumerate() {
                let v: Vec<char> = row.chars().collect();
                if let Some(i) = v.iter().position(|&x| x == c) {
                    let mut opts = Vec::new();
                    if i > 0 { opts.push(v[i - 1]); }
                    if i + 1 < v.len() { opts.push(v[i + 1]); }
                    for rr in [ri.wrapping_sub(1), ri + 1] {
                        if let Some(o) = ROWS.get(rr) {
                            let o: Vec<char> = o.chars().collect();
                            for j in [i.saturating_sub(1), i] { if let Some(&x) = o.get(j) { opts.push(x); } }
                        }
                    }
                    return opts[(r as usize) % opts.len()];
                }
            }
            c
        };
        let env = |k: &str, d: u64| std::env::var(k).ok().and_then(|x| x.parse().ok()).unwrap_or(d);
        let (noise, double) = (env("SW_NOISE", 30), env("SW_DOUBLE", 0));
        let mut seed: u64 = env("SW_SEED", 12345);
        let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed };
        let (mut errs, mut fixed_ok) = ([0u32; 3], [0u32; 3]); // по видам: опечатка, недописал, всего
        let mut res = [[0u32; 4]; 3]; // [как было до 15.12, без соседей, с соседями]: верно, неверно, пропустил, испортил чистое
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let clean: Vec<String> = line.split_whitespace().map(|w| w.to_string()).collect();
            let mut noisy = clean.clone();
            let mut kinds = vec![None; clean.len()];
            for (i, w) in clean.iter().enumerate() {
                let (pre, core, post) = crate::typo::split(w);
                let c: Vec<char> = core.chars().collect();
                if c.len() < 4 || rnd() % 100 >= noise || c.iter().any(|x| x.is_uppercase()) {
                    continue;
                }
                let mut c2 = c.clone();
                let mut kind = 0;
                let times = if rnd() % 100 < double && c.len() >= 6 { 2 } else { 1 };
                for t in 0..times {
                    // ошибка где угодно, и в первой букве тоже
                    let p = (rnd() as usize) % c2.len().max(2).min(c2.len());
                    let p = if t == 0 && rnd() % 4 == 0 { 0 } else { p.max(1).min(c2.len() - 1) };
                    kind = rnd() % 5;
                    match kind {
                        0 => { let r = rnd(); c2[p] = neighbor(c2[p], r); }
                        1 => { c2.remove(p); }
                        2 => { let r = rnd(); let x = neighbor(c2[p], r); c2.insert(p, x); }
                        3 => { if p + 1 < c2.len() { c2.swap(p, p + 1); } else { c2.swap(p - 1, p); } }
                        _ => { if c2.len() >= 6 && t == times - 1 { let cut = 1 + (rnd() as usize) % 2; c2.truncate(c2.len() - cut); } else { c2.remove(p); } }
                    }
                }
                let nw: String = c2.iter().collect();
                if nw == core || sp.ok(Lang::Ru, &nw) {
                    continue; // ошибка дала настоящее слово — без смысла фразы не поймать
                }
                noisy[i] = format!("{pre}{nw}{post}");
                kinds[i] = Some(if kind == 4 && c2.len() + 3 > c.len() && c2.iter().zip(&c).all(|(x, y)| x == y) { 1 } else { 0 });
            }
            for k in 0..3 {
                let on = k == 2;
                let got = if k == 0 {
                    // как было до 15.12: только варианты Windows
                    noisy
                        .iter()
                        .map(|w| {
                            let lang = guess_lang(w);
                            let (pre, core, post) = crate::typo::split(w);
                            let v = judge(w, lang, |l, x| sp.ok(l, x));
                            if matches!(v, Verdict::Odd | Verdict::Unknown) && crate::typo::candidate(core, lang) {
                                if let Some(r) = crate::typo::auto_pick(core, &sp.suggest(lang, core)) {
                                    return format!("{pre}{r}{post}");
                                }
                            }
                            w.clone()
                        })
                        .collect()
                } else {
                    run_words(&mut sp, &noisy, on, false)
                };
                for i in 0..clean.len() {
                    let ok = got[i].to_lowercase() == clean[i].to_lowercase();
                    match kinds[i] {
                        Some(kd) => {
                            if on { errs[kd] += 1; errs[2] += 1; }
                            if ok { res[k][0] += 1; if on { fixed_ok[kd] += 1; fixed_ok[2] += 1; } }
                            else if got[i] != noisy[i] { res[k][1] += 1; if on { println!("НЕВЕРНО: {} → {} (надо {})", noisy[i], got[i], clean[i]); } }
                            else { res[k][2] += 1; if on && std::env::var("BENCH_V").is_ok() { println!("пропустил: {} (надо {})", noisy[i], clean[i]); } }
                        }
                        None => if !ok { res[k][3] += 1; if on { println!("ИСПОРТИЛ: {} → {}", clean[i], got[i]); } },
                    }
                }
            }
        }
        for (k, name) in ["как было до 15.12", "новое без соседей", "новое с соседями"].iter().enumerate() {
            let r = res[k];
            println!("{name}: ошибок {}, исправил верно {}, неверно {}, пропустил {}, испортил чистых {}", errs[2], r[0], r[1], r[2], r[3]);
        }
        println!("с контекстом по видам: опечатки {}/{}, недописанные {}/{}", fixed_ok[0], errs[0], fixed_ok[1], errs[1]);
    }

    /// Фраза из файла `SW_PHRASE`: что котик сделал бы с каждым словом.
    #[test]
    #[ignore]
    fn live_phrase() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        let text = std::fs::read_to_string(std::env::var("SW_PHRASE").unwrap()).unwrap();
        let words: Vec<String> = text.split_whitespace().map(|w| w.to_string()).collect();
        let out = run_words(&mut sp, &words, std::env::var("NO_CTX").is_err(), true);
        println!("ИТОГ: {}", out.join(" "));
    }

    /// Жаргон и сленг: что котик тронул бы (старый и новый подбор).
    #[test]
    #[ignore]
    fn live_slang() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        let words = "докер гитхаб пулл реквест коммит коммитить деплой деплоить фронтенд бэкенд апишка юзер юзать кринж кринжово рофл рофлить токен промпт \
            нейронка релиз баг фича фичу скрин скриншот линк чекнуть пушнуть мерж мерджить логи дебаг дебажить геймплей стрим стримить донат скин лут \
            катка катку тиммейт агрится нерф нерфанули апнуть рандом изи хайп кек лол пруф пруфы оффтоп оффлайн онлайн гуглить загуглить \
            ютуб ютубе телега телеге дискорд дискорде вайб вайбово чатик нормис зашквар хейтер краш лайк лайкать репост сторис рилс \
            котик котика котейка мурчит мяукает питон джава раст растик скрипт скриптик прога проги софт софтина винда винде линукс \
            сабж имба имбовый ачивка ачивку квест квесты босс боссы данж данжи крафт крафтить фармить фарм гринд гриндить";
        let (mut old, mut new) = (0, 0);
        for w in words.split_whitespace() {
            if sp.ok(Lang::Ru, w) { continue; }
            let sug = sp.suggest(Lang::Ru, w);
            let o = crate::typo::auto_pick(w, &sug);
            let n = crate::typo::best(w, Lang::Ru, &sug);
            if o.is_some() { old += 1; }
            if n.is_some() { new += 1; }
            if o.is_some() || n.is_some() {
                println!("{w:12} было {:12} стало {}", o.unwrap_or_default(), n.unwrap_or_default());
            }
        }
        println!("тронул бы: было {old}, стало {new}");
    }

    /// Замер: недописанные слова и ошибки в начале. `cargo test live_bench -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_bench() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        let cases: &[(Lang, &str, &str)] = BENCH;
        let (mut good, mut wrong, mut none) = (0, 0, 0);
        let t = Instant::now();
        for &(lang, typed, want) in cases {
            let got = if sp.ok(lang, typed) { None } else { crate::typo::best(typed, lang, &sp.suggest(lang, typed)) };
            let got = got.map(|g| g.to_lowercase());
            let mark = match got.as_deref() {
                None if want == typed => { good += 1; "ok " }
                Some(g) if g == want => { good += 1; "ok " }
                Some(_) => { wrong += 1; "BAD" }
                None => { none += 1; " - " }
            };
            println!("{mark} {typed:14} → {:14} (надо {want})", got.unwrap_or_default());
            if std::env::var("BENCH_V").is_ok() { crate::typo::debug(typed, lang, &sp.suggest(lang, typed), Default::default()); }
        }
        println!("итого {} слов: верно {good}, неверно {wrong}, не тронул {none}; {:?}", cases.len(), t.elapsed());
    }

    #[test]
    #[ignore]
    fn live_english_word_before() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(null(), 2) };
        let mut sp = Speller::new().expect("словари Windows");
        let mut ok = |l: Lang, w: &str| sp.ok(l, w);
        for (typed, want) in [
            ("Steam b gjbuhfq", "Steam и поиграй"),
            ("Claude ghbdtn rfr ltkf", "Claude привет как дела"),
            ("YouTube z gjcvjnh. dbltj", "YouTube я посмотрю видео"),
            ("Windows c yjdjq dthcbtq", "Windows с новой версией"),
            ("GitHub r ntkt", "GitHub к теле"),
            ("Discord yt hf,jnftn", "Discord не работает"),
        ] {
            let got = type_phrase(typed, Lang::En, &mut ok);
            assert_eq!(got.as_deref(), Some(want), "{typed}");
        }
    }
}
