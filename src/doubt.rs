//! Сомнения Мяу-свитчера: слово похоже на опечатку, но котик не уверен, как его исправить.
//! Над словом садится мордочка с «?»; щелчок открывает список всех таких слов с вариантами.
//! Где программа не говорит, где слово на экране, — котик с табличкой в углу экрана,
//! а если угол занят самой программой — число на котике на панели задач.
//!
//! Здесь только окна и рисование. Что исправить и как — `switcher.rs`.

use crate::canvas::Canvas;
use crate::scene::px;
use crate::text::{font_face, render};
use crate::win::{ensure_surface, wide, Surface};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const YELLOW: u32 = 0xFFFF_DF4A;
const INK: u32 = 0xFF17_150A;
const PANEL: u32 = 0xFF15_161B;
const TEXT: u32 = 0xFFF2_F3F5;
const DIM: u32 = 0xFFA3_A6B0;
/// Почти прозрачная подложка: щелчок по скруглённому углу не проваливается в программу
/// (иначе перехват считает щелчок нашим, а курсор в поле уходит).
const CATCH: u32 = 0x0100_0000;

/// Программа молчит столько времени — место слова неизвестно.
const BLIND_AFTER: Duration = Duration::from_millis(700);
/// Слово пропало из виду (прокрутили, допечатывает) — столько ещё держим мордочку.
const KEEP: Duration = Duration::from_millis(700);
const POP_MS: f32 = 220.0;
const PEEK_MS: f32 = 420.0;
const DONE_FOR: Duration = Duration::from_millis(1800);

/// Сомнительное слово: сколько букв от курсора до его начала и конца, что набрано, варианты.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub from: usize,
    pub to: usize,
    pub word: String,
    pub opts: Vec<String>,
}

/// Куда нажали в списке.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// Вариант `1` у слова `0`.
    Pick(u64, usize),
    /// «Это не ошибка».
    Cross(u64),
}

/// Что сделать рабочему потоку после щелчка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    None,
    Open,
    Do(Hit),
}

// ---------------------------------------------------------------- для перехвата мыши

/// Где сейчас наши окна: щелчок по ним не сбрасывает набранное.
static OWN: Mutex<Vec<(i32, i32, i32, i32)>> = Mutex::new(Vec::new());
/// Сомнения ждут на котике на панели задач.
static ON_CAT: AtomicBool = AtomicBool::new(false);
static LIST_OPEN: AtomicBool = AtomicBool::new(false);
/// Окна котика и его облачка.
static CAT: AtomicUsize = AtomicUsize::new(0);
static BUBBLE: AtomicUsize = AtomicUsize::new(0);
static CAT_VISIBLE: AtomicBool = AtomicBool::new(false);
/// Сам котик в своём окне занимает столько слева (дальше — подпись).
static CAT_W: AtomicUsize = AtomicUsize::new(0);

/// Котик сообщает свои окна, виден ли он и сколько места в окне занимает он сам.
pub fn set_cat(cat: usize, bubble: usize, visible: bool, w: i32) {
    CAT_W.store(w.max(0) as usize, Ordering::Relaxed);
    CAT.store(cat, Ordering::Relaxed);
    BUBBLE.store(bubble, Ordering::Relaxed);
    CAT_VISIBLE.store(visible, Ordering::Relaxed);
}

/// Щелчок по котику должен открыть список.
pub fn on_cat() -> bool {
    ON_CAT.load(Ordering::Relaxed)
}

pub fn list_open() -> bool {
    LIST_OPEN.load(Ordering::Relaxed)
}

fn rect_of(h: usize) -> Option<RECT> {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    (h != 0 && unsafe { IsWindowVisible(h as HWND) != 0 && GetWindowRect(h as HWND, &mut r) != 0 }).then_some(r)
}

/// Сам котик на панели задач, без подписи рядом.
fn cat_rect() -> Option<RECT> {
    let r = rect_of(CAT.load(Ordering::Relaxed))?;
    let w = CAT_W.load(Ordering::Relaxed) as i32;
    Some(RECT { right: if w > 0 { (r.left + w).min(r.right) } else { r.right }, ..r })
}

/// Точка на наших окнах (зовёт перехват мыши — быстро и без ожидания).
pub fn owns(x: i32, y: i32) -> bool {
    if OWN.try_lock().is_ok_and(|v| v.iter().any(|r| x >= r.0 && y >= r.1 && x < r.2 && y < r.3)) {
        return true;
    }
    on_cat() && [&CAT, &BUBBLE].iter().any(|h| rect_of(h.load(Ordering::Relaxed)).is_some_and(|r| x >= r.left && y >= r.top && x < r.right && y < r.bottom))
}

// ---------------------------------------------------------------- окна

struct Win {
    h: HWND,
    s: Option<Surface>,
    at: Option<(i32, i32, i32, i32)>,
}

impl Win {
    /// `through` — щелчки проходят насквозь.
    fn new(title: &str, through: bool) -> Win {
        unsafe {
            let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
            let cls = wide("NortexCatDoubt");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinst,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_HAND),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: cls.as_ptr(),
            };
            RegisterClassW(&wc); // второй раз просто не получится — класс уже есть
            let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | if through { WS_EX_TRANSPARENT } else { 0 };
            let t = wide(title);
            let h = CreateWindowExW(ex, cls.as_ptr(), t.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hinst, null());
            Win { h, s: None, at: None }
        }
    }

    fn show(&mut self, c: &Canvas, x: i32, y: i32) {
        if let Some(s) = ensure_surface(&mut self.s, c.w, c.h) {
            s.load(c);
            s.present(self.h, x, y, 255);
        }
        if self.at.is_none() {
            unsafe {
                SetWindowPos(self.h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                ShowWindow(self.h, SW_SHOWNOACTIVATE);
            }
        }
        self.at = Some((x, y, x + c.w, y + c.h));
    }

    fn hide(&mut self) {
        if self.at.take().is_some() {
            unsafe { ShowWindow(self.h, SW_HIDE) };
        }
    }
}

impl Drop for Win {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.h) };
    }
}

struct Mark {
    id: u64,
    face: Win,
    under: Win,
    /// Рамка слова на экране.
    place: Option<(i32, i32, i32, i32)>,
    seen: Instant,
    born: Instant,
    /// Что нарисовано: (место, размер) — чтобы не рисовать одно и то же.
    drawn: Option<((i32, i32, i32, i32), i32)>,
}

struct Open {
    /// Сколько было набрано: печатает дальше — список закрывается.
    len: usize,
    /// Слово, по которому щёлкнули.
    id: u64,
    /// Середина по x, куда ставить сверху вниз и (если не влезает) снизу вверх.
    at: (i32, i32, i32),
    hover: Option<Hit>,
    hits: Vec<(i32, i32, i32, i32, Hit)>,
    drawn: Option<(Vec<Item>, Option<Hit>, u64)>,
}

#[derive(Default)]
pub struct Ui {
    marks: Vec<Mark>,
    list: Option<Win>,
    corner: Option<Win>,
    badge: Option<Win>,
    open: Option<Open>,
    hover: Option<u64>,
    /// Программа хоть раз показала место слова в этом поле.
    sighted: bool,
    blind_since: Option<Instant>,
    blind: bool,
    len: usize,
    /// Табличка в углу: для какого слова выглянула и когда.
    peek: Option<(u64, Instant)>,
    corner_key: Option<(String, i32)>,
    badge_key: Option<(usize, i32, i32)>,
    /// Последнее слово, про которое котик кричал.
    told: Option<u64>,
    /// «Готово»: что на что поменяли и до какого времени показывать.
    done: Option<(String, Instant)>,
}

/// Что сказать котику на панели задач.
pub enum Shout {
    Nothing,
    /// Новое сомнительное слово.
    Doubt(String),
}

pub struct Tick {
    /// Через сколько миллисекунд посмотреть снова.
    pub next: Option<u32>,
    pub shout: Shout,
}

impl Ui {
    fn clear(&mut self) {
        self.marks.clear();
        self.close();
        self.hide_blind();
        self.hover = None;
    }

    fn hide_blind(&mut self) {
        for w in [&mut self.corner, &mut self.badge].into_iter().flatten() {
            w.hide();
        }
        self.corner_key = None;
        self.badge_key = None;
        ON_CAT.store(false, Ordering::Relaxed);
    }

    pub fn close(&mut self) {
        self.open = None;
        if let Some(w) = &mut self.list {
            w.hide();
        }
        LIST_OPEN.store(false, Ordering::Relaxed);
    }

    /// Слово исправили из списка: набранное теперь такой длины, список остаётся.
    pub fn changed(&mut self, len: usize, was: &str, now: &str) {
        if let Some(o) = &mut self.open {
            o.len = len;
        }
        self.len = len;
        if self.blind {
            self.done = Some((format!("{was} → {now}"), Instant::now() + DONE_FOR));
        }
    }

    /// Показать, что есть. `len` — сколько набрано, `locate` — где слова на экране.
    pub fn tick(&mut self, fg: HWND, len: usize, items: &[Item], locate: impl FnOnce() -> Vec<Option<(i32, i32, i32, i32)>>) -> Tick {
        let now = Instant::now();
        let dpi = monitor(fg).1;
        if items.is_empty() {
            let (blind, on_cat) = (self.blind, on_cat());
            self.clear();
            self.sighted = false;
            self.blind_since = None;
            self.told = None;
            self.peek = None;
            // всё разобрали: «Готово» на табличке (у котика на панели — облачко, его показывает он сам)
            let next = match &self.done {
                Some((t, until)) if blind && !on_cat && now < *until => {
                    let t = t.clone();
                    self.show_corner(fg, dpi, "Готово!", &t, "", true, 1.0);
                    Some(200)
                }
                _ => {
                    self.done = None;
                    self.blind = false;
                    None
                }
            };
            self.publish();
            return Tick { next, shout: Shout::Nothing };
        }
        if self.open.as_ref().is_some_and(|o| o.len != len) {
            self.close();
        }
        let typed = std::mem::replace(&mut self.len, len) != len;
        let t = Instant::now();
        let places = locate();
        let cost = t.elapsed().as_millis() as u32;
        if places.iter().any(Option::is_some) {
            self.sighted = true;
        }
        let mut shout = Shout::Nothing;
        let mut moving = false;
        if self.sighted {
            self.blind = false;
            self.blind_since = None;
            self.hide_blind();
            moving = self.show_marks(items, &places, dpi);
        } else {
            self.marks.clear();
            if typed || self.blind_since.is_none() {
                self.blind_since = self.blind_since.filter(|_| self.blind).or(Some(now));
            }
            self.blind = self.blind || self.blind_since.is_some_and(|t| t.elapsed() >= BLIND_AFTER);
            if self.blind {
                (moving, shout) = self.show_blind(fg, dpi, items);
            }
        }
        if self.open.is_some() {
            self.draw_list(fg, dpi, items);
        }
        self.publish();
        let next = if moving { 30 } else { (cost * 8).clamp(300, 1500) };
        Tick { next: Some(next), shout }
    }

    /// Мордочки над словами. Отвечает, двигается ли что-нибудь.
    fn show_marks(&mut self, items: &[Item], places: &[Option<(i32, i32, i32, i32)>], dpi: u32) -> bool {
        self.marks.retain(|m| items.iter().any(|i| i.id == m.id));
        let mut moving = false;
        for (it, place) in items.iter().zip(places) {
            let k = match self.marks.iter().position(|m| m.id == it.id) {
                Some(k) => k,
                None if place.is_some() => {
                    let t = Instant::now();
                    self.marks.push(Mark { id: it.id, face: Win::new("Котик сомневается", false), under: Win::new("Котик сомневается: черта", true), place: None, seen: t, born: t, drawn: None });
                    self.marks.len() - 1
                }
                None => continue,
            };
            let hot = self.hover == Some(it.id);
            let m = &mut self.marks[k];
            if place.is_some() {
                m.place = *place;
                m.seen = Instant::now();
            } else if m.seen.elapsed() > KEEP {
                m.place = None;
            }
            let Some(r) = m.place else {
                m.face.hide();
                m.under.hide();
                m.drawn = None;
                continue;
            };
            let full = face_size(r.3 - r.1, dpi);
            let age = m.born.elapsed().as_millis() as f32 / POP_MS;
            moving |= age < 1.0;
            let s = ((if hot { full * 1.25 } else { full }) * pop(age)).round().max(2.0) as i32;
            if m.drawn == Some((r, s)) {
                continue;
            }
            m.drawn = Some((r, s));
            // окно постоянного размера вокруг середины мордочки: растёт, не прыгая
            let w = (full * 1.5).ceil() as i32 + 2;
            let mut c = Canvas::new(w, w, CATCH);
            face(&mut c, w as f32 / 2.0, w as f32 / 2.0, s as f32);
            let cy = r.1 as f32 + full * 0.12 - full / 2.0;
            m.face.show(&c, (r.0 + r.2) / 2 - w / 2, cy.round() as i32 - w / 2);
            // точки под словом
            let d = px(2, dpi).max(2);
            let mut u = Canvas::new((r.2 - r.0).max(1), d + 1, 0);
            let mut x = d as f32 / 2.0;
            while x < u.w as f32 {
                u.ellipse(x, d as f32 / 2.0, d as f32 / 2.0, d as f32 / 2.0, 0xFFD9_A400);
                x += d as f32 * 2.0;
            }
            m.under.show(&u, r.0, r.3 - d);
        }
        moving
    }

    /// Место слова неизвестно: табличка в углу или число на котике.
    fn show_blind(&mut self, fg: HWND, dpi: u32, items: &[Item]) -> (bool, Shout) {
        let last = &items[items.len() - 1];
        if !corner_free(fg, dpi) {
            if let Some(w) = &mut self.corner {
                w.hide();
                self.corner_key = None;
            }
            // угол занят программой: кричит котик на панели задач; не виден и он — молчим
            let cat = cat_rect().filter(|_| CAT_VISIBLE.load(Ordering::Relaxed));
            ON_CAT.store(cat.is_some(), Ordering::Relaxed);
            let Some(r) = cat else {
                if let Some(w) = &mut self.badge {
                    w.hide();
                }
                return (false, Shout::Nothing);
            };
            let key = (items.len(), r.right, r.top);
            if self.badge_key != Some(key) {
                self.badge_key = Some(key);
                let c = badge(items.len(), dpi);
                let (x, y) = (r.right - c.w, r.top);
                self.badge.get_or_insert_with(|| Win::new("Котик сомневается: сколько слов", false)).show(&c, x, y);
            }
            if self.open.is_some() {
                self.told = Some(last.id);
            }
            let new = self.told != Some(last.id) && self.open.is_none();
            if new {
                self.told = Some(last.id);
                return (false, Shout::Doubt(last.word.clone()));
            }
            return (false, Shout::Nothing);
        }
        ON_CAT.store(false, Ordering::Relaxed);
        if let Some(w) = &mut self.badge {
            w.hide();
            self.badge_key = None;
        }
        if self.open.is_some() {
            if let Some(w) = &mut self.corner {
                w.hide();
                self.corner_key = None;
            }
            return (false, Shout::Nothing);
        }
        // новое слово — котик выглядывает снова
        if self.peek.is_none_or(|p| p.0 < last.id) {
            self.peek = Some((last.id, Instant::now()));
        }
        let age = self.peek.map_or(1.0, |p| p.1.elapsed().as_millis() as f32 / PEEK_MS);
        let more = if items.len() > 1 { format!(" и ещё {}", items.len() - 1) } else { String::new() };
        self.show_corner(fg, dpi, "Тут ошибка?", &last.word, &more, false, pop(age));
        (age < 1.0, Shout::Nothing)
    }

    #[allow(clippy::too_many_arguments)]
    fn show_corner(&mut self, fg: HWND, dpi: u32, title: &str, word: &str, more: &str, ok: bool, up: f32) {
        let key = (format!("{title}{word}{more}"), (up * 100.0) as i32);
        if self.corner_key.as_ref() == Some(&key) {
            return;
        }
        self.corner_key = Some(key);
        let c = sign(title, word, more, ok, up, dpi);
        let wa = monitor(fg).0;
        let g = px(12, dpi);
        self.corner.get_or_insert_with(|| Win::new("Котик сомневается: табличка", false)).show(&c, wa.right - c.w - g, wa.bottom - c.h - g);
    }

    /// Открыть список у слова `id` (или всех, если место неизвестно).
    fn open_at(&mut self, id: u64, at: (i32, i32, i32)) {
        self.open = Some(Open { len: self.len, id, at, hover: None, hits: Vec::new(), drawn: None });
        LIST_OPEN.store(true, Ordering::Relaxed);
    }

    /// Щёлкнули по котику на панели задач.
    pub fn open_from_cat(&mut self) {
        if self.open.is_some() {
            self.close();
            return;
        }
        if let (Some(r), true) = (cat_rect(), on_cat()) {
            let g = (r.bottom - r.top) / 5;
            self.open_at(0, ((r.left + r.right) / 2, r.bottom + g, r.top - g));
        }
    }

    fn draw_list(&mut self, fg: HWND, dpi: u32, items: &[Item]) {
        let Some(o) = &mut self.open else { return };
        let key = (items.to_vec(), o.hover, o.id);
        if o.drawn.as_ref() == Some(&key) {
            return;
        }
        let (c, hits) = list(items, o.id, o.hover, dpi);
        o.hits = hits;
        o.drawn = Some(key);
        let wa = monitor(fg).0;
        let g = px(6, dpi);
        let x = (o.at.0 - c.w / 2).min(wa.right - c.w - g).max(wa.left + g);
        let y = if o.at.1 + c.h <= wa.bottom - g { o.at.1 } else { (o.at.2 - c.h).max(wa.top + g) };
        self.list.get_or_insert_with(|| Win::new("Котик сомневается: список", false)).show(&c, x, y);
    }

    fn publish(&self) {
        let mut v: Vec<(i32, i32, i32, i32)> = self.marks.iter().filter_map(|m| m.face.at).collect();
        v.extend([&self.list, &self.corner, &self.badge].into_iter().flatten().filter_map(|w| w.at));
        *OWN.lock().unwrap_or_else(|e| e.into_inner()) = v;
    }

    /// Мышь над окном: подсветить. Отвечает, надо ли перерисовать.
    pub fn mouse(&mut self, h: HWND, at: Option<(i32, i32)>) -> bool {
        let is = |w: &Option<Win>| w.as_ref().is_some_and(|w| w.h == h);
        if is(&self.list) {
            let Some(o) = &mut self.open else { return false };
            let hit = at.and_then(|p| hit(&o.hits, p));
            return std::mem::replace(&mut o.hover, hit) != hit;
        }
        let id = self.marks.iter().find(|m| m.face.h == h).map(|m| m.id).filter(|_| at.is_some());
        std::mem::replace(&mut self.hover, id) != id
    }

    /// Щелчок по нашему окну. `caret` — низ строки с курсором: там кончается набранное.
    pub fn click(&mut self, h: HWND, p: (i32, i32), caret: impl FnOnce() -> Option<i32>) -> Act {
        let is = |w: &Option<Win>| w.as_ref().is_some_and(|w| w.h == h);
        if is(&self.list) {
            return self.open.as_ref().and_then(|o| hit(&o.hits, p)).map_or(Act::None, Act::Do);
        }
        if is(&self.badge) {
            self.open_from_cat();
            return Act::Open;
        }
        if is(&self.corner) {
            if self.done.is_some() && self.peek.is_none() {
                return Act::None;
            }
            if let Some(r) = self.corner.as_ref().and_then(|w| w.at) {
                self.open_at(0, ((r.0 + r.2) / 2, i32::MAX / 2, r.3));
            }
            return Act::Open;
        }
        let Some(m) = self.marks.iter().find(|m| m.face.h == h) else { return Act::None };
        let (id, Some(r)) = (m.id, m.place) else { return Act::None };
        if self.open.as_ref().is_some_and(|o| o.id == id) {
            self.close();
            return Act::Open;
        }
        // под всем набранным, чтобы не закрывать слова; не влезло — над верхней мордочкой
        let low = self.marks.iter().filter_map(|m| m.place).map(|p| p.3).chain(caret()).max().unwrap_or(r.3);
        let top = self.marks.iter().filter_map(|m| m.face.at).map(|p| p.1).min().unwrap_or(r.1);
        let g = (r.3 - r.1) / 3;
        self.open_at(id, ((r.0 + r.2) / 2, low + g, top - g / 2));
        Act::Open
    }
}

fn hit(v: &[(i32, i32, i32, i32, Hit)], p: (i32, i32)) -> Option<Hit> {
    v.iter().find(|r| p.0 >= r.0 && p.1 >= r.1 && p.0 < r.2 && p.1 < r.3).map(|r| r.4)
}

/// Рабочая часть экрана, где окно, и её масштаб.
fn monitor(fg: HWND) -> (RECT, u32) {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let m = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut i: MONITORINFO = std::mem::zeroed();
        i.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut i);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (i.rcWork, dx.max(96))
    }
}

/// В углу экрана нет окна, где печатают: табличка не закроет «Отправить».
fn corner_free(fg: HWND, dpi: u32) -> bool {
    let wa = monitor(fg).0;
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetWindowRect(fg, &mut r) };
    r.right <= wa.right - px(SIGN_W + 12, dpi) || r.bottom <= wa.bottom - px(130, dpi) || r.left >= wa.right || r.top >= wa.bottom
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
    let at = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => {
            crate::switcher::doubt_click(h, at);
            0
        }
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
            crate::switcher::doubt_mouse(h, Some(at));
            0
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            crate::switcher::doubt_mouse(h, None);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

// ---------------------------------------------------------------- рисунки

/// Выскакивает и чуть перелетает: 0 → 1.
fn pop(t: f32) -> f32 {
    if t >= 1.0 {
        return 1.0;
    }
    let u = t.max(0.0) - 1.0;
    1.0 + 2.2 * u * u * u + 1.2 * u * u
}

/// Размер мордочки по высоте строки: мелкий текст — не меньше видимого, крупный — не больше.
fn face_size(line: i32, dpi: u32) -> f32 {
    (line as f32 * 0.68).clamp(px(13, dpi) as f32, px(22, dpi) as f32)
}

/// Мордочка с «?»; (cx, cy) — середина, `s` — ширина.
fn face(c: &mut Canvas, cx: f32, cy: f32, s: f32) {
    let shape = |k: f32| -> Vec<(f32, f32)> {
        let u = s / 20.0 * k;
        let mut v: Vec<(f32, f32)> = [(-9.0, 0.0), (-9.0, -10.0), (-3.2, -6.2), (3.2, -6.2), (9.0, -10.0), (9.0, 0.0)].iter().map(|p| (cx + p.0 * u, cy + p.1 * u)).collect();
        v.extend((1..16).map(|i| (i as f32 / 16.0 * std::f32::consts::PI).sin_cos()).map(|(sn, cs)| (cx + 9.0 * cs * u, cy + 9.5 * sn * u)));
        v
    };
    c.poly(&shape(1.14), INK);
    c.poly(&shape(1.0), YELLOW);
    let f = font_face("Segoe UI", (s * 0.74).round() as i32, 800, false);
    let m = render("?", f, 200);
    unsafe { DeleteObject(f as _) };
    c.mask(&m, (cx - m.w as f32 / 2.0).round() as i32, (cy + s * 0.02 - m.h as f32 / 2.0).round() as i32, INK);
}

const SIGN_W: i32 = 190;

/// Котик выглядывает над табличкой. `up` — насколько вылез.
fn sign(title: &str, word: &str, more: &str, ok: bool, up: f32, dpi: u32) -> Canvas {
    let p = |v: i32| px(v, dpi);
    let k = dpi as f32 / 96.0;
    let font = |size: i32, w: i32| font_face("Segoe UI Variable Text", p(size), w, false);
    let fonts = [font(16, 700), font(14, 600), font(14, 400)];
    let (w, head, inner) = (p(SIGN_W), p(46), p(SIGN_W - 28));
    let (t, rest) = (render(title, fonts[0], inner), (!more.is_empty()).then(|| render(more, fonts[2], inner)));
    let wd = render(word, fonts[1], inner - rest.as_ref().map_or(0, |m| m.w));
    for f in fonts {
        unsafe { DeleteObject(f as _) };
    }
    let bh = p(9) + t.h + wd.h + p(11);
    let mut c = Canvas::new(w, head + bh, CATCH);
    // голова: выше таблички, снизу её закрывает табличка
    let (ox, oy) = (w as f32 / 2.0 - 42.0 * k, (1.0 - up) * 46.0 * k);
    let q = |v: &[(f32, f32)]| -> Vec<(f32, f32)> { v.iter().map(|a| (ox + a.0 * k, oy + a.1 * k)).collect() };
    c.poly(&q(&[(16.0, 60.0), (16.0, 27.0), (18.0, 4.0), (34.0, 15.0), (50.0, 15.0), (66.0, 4.0), (68.0, 27.0), (68.0, 60.0)]), YELLOW);
    c.poly(&q(&[(22.0, 11.0), (23.0, 21.0), (30.0, 16.0)]), 0xFFE7_9A5B);
    c.poly(&q(&[(62.0, 11.0), (61.0, 21.0), (54.0, 16.0)]), 0xFFE7_9A5B);
    for x in [31.0, 53.0] {
        if ok {
            // довольно жмурится
            c.poly(&q(&[(x - 5.0, 31.0), (x, 25.0), (x + 5.0, 31.0), (x + 3.5, 32.5), (x, 28.5), (x - 3.5, 32.5)]), INK);
        } else {
            c.ellipse(ox + x * k, oy + 29.0 * k, 5.0 * k, 6.0 * k, INK);
            c.ellipse(ox + (x + 1.5) * k, oy + 31.5 * k, 1.8 * k, 1.8 * k, 0xFFFF_FFFF);
        }
    }
    c.poly(&q(&[(39.0, 36.0), (45.0, 36.0), (42.0, 39.5)]), INK);
    c.round_rect(0, head, w, bh, p(12) as f32, PANEL);
    c.round_stroke(0, head, w, bh, p(12) as f32, 2.0 * k, YELLOW);
    // лапы на краю
    for x in [8.0, 58.0] {
        let (lx, ly, lw, lh) = ((ox + x * k) as i32, head - p(7), p(18), p(12));
        c.round_rect(lx - 1, ly - 1, lw + 2, lh + 2, p(7) as f32, INK);
        c.round_rect(lx, ly, lw, lh, p(6) as f32, YELLOW);
        for d in [6, 12] {
            c.fill_rect(lx + p(d), ly + p(6), p(1).max(1), p(5), INK);
        }
    }
    c.mask(&t, p(14), head + p(9), YELLOW);
    let y = head + p(9) + t.h;
    c.mask(&wd, p(14), y, TEXT);
    if let Some(m) = rest {
        c.mask(&m, p(14) + wd.w, y, DIM);
    }
    c
}

/// Число на котике.
fn badge(n: usize, dpi: u32) -> Canvas {
    let d = px(18, dpi);
    let mut c = Canvas::new(d, d, CATCH);
    let r = d as f32 / 2.0;
    c.ellipse(r, r, r, r, INK);
    c.ellipse(r, r, r - 1.5, r - 1.5, YELLOW);
    let f = font_face("Segoe UI", px(12, dpi), 800, false);
    let m = render(&n.to_string(), f, d);
    unsafe { DeleteObject(f as _) };
    c.mask(&m, (d - m.w) / 2, (d - m.h) / 2, INK);
    c
}

/// Список: слово, варианты, крестик.
fn list(items: &[Item], cur: u64, hover: Option<Hit>, dpi: u32) -> (Canvas, Vec<(i32, i32, i32, i32, Hit)>) {
    let p = |v: i32| px(v, dpi);
    let f = font_face("Segoe UI Variable Text", p(14), 400, false);
    let fb = font_face("Segoe UI Variable Text", p(14), 600, false);
    let words: Vec<_> = items.iter().map(|i| render(&i.word, f, p(150))).collect();
    let opts: Vec<Vec<_>> = items.iter().map(|i| i.opts.iter().map(|o| render(o, fb, p(170))).collect()).collect();
    let x = render("✕", f, p(40));
    unsafe {
        DeleteObject(f as _);
        DeleteObject(fb as _);
    }
    let (pad, rh, bx) = (p(6), p(36), p(34));
    let ww = words.iter().map(|m| m.w).max().unwrap_or(0) + p(20);
    let ow = opts.iter().map(|v| v.iter().map(|m| m.w + p(18)).sum::<i32>()).max().unwrap_or(0);
    let (w, h) = (pad * 2 + ww + ow + p(8) + bx, pad * 2 + rh * items.len() as i32);
    let mut c = Canvas::new(w, h, CATCH);
    c.round_rect(0, 0, w, h, p(14) as f32, PANEL);
    c.round_stroke(0, 0, w, h, p(14) as f32, 1.0, 0xFF8A_7A32);
    let mut hits = Vec::new();
    let mut cell = |c: &mut Canvas, x0: i32, y0: i32, cw: i32, m: &crate::canvas::Mask, hit: Hit, col: u32| {
        let on = hover == Some(hit);
        if on {
            c.round_rect(x0, y0 + p(4), cw, rh - p(8), p(8) as f32, 0x30FF_DF4A);
        }
        c.mask(m, x0 + (cw - m.w) / 2, y0 + (rh - m.h) / 2, if on { YELLOW } else { col });
        hits.push((x0, y0, x0 + cw, y0 + rh, hit));
    };
    for (i, it) in items.iter().enumerate() {
        let y = pad + i as i32 * rh;
        if i > 0 {
            c.fill_rect(pad, y, w - pad * 2, 1, 0xFF2A_2C34);
        }
        c.mask(&words[i], pad + p(9), y + (rh - words[i].h) / 2, if it.id == cur { YELLOW } else { DIM });
        let mut ox = pad + ww;
        for (j, m) in opts[i].iter().enumerate() {
            let cw = m.w + p(18);
            cell(&mut c, ox, y, cw, m, Hit::Pick(it.id, j), TEXT);
            ox += cw;
        }
        cell(&mut c, w - pad - bx, y, bx, &x, Hit::Cross(it.id), DIM);
    }
    (c, hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_follows_the_line() {
        // мелкий текст — мордочка видна, крупный заголовок — не на пол-экрана
        assert_eq!(face_size(10, 96), 13.0);
        assert_eq!(face_size(25, 96), 17.0);
        assert_eq!(face_size(90, 96), 22.0);
        assert_eq!(face_size(90, 192), 44.0);
        assert!(pop(0.0).abs() < 0.01 && pop(1.0) == 1.0 && pop(0.75) > 1.0);
    }

    #[test]
    fn list_hits_do_not_overlap() {
        let it = |id, w: &str, o: &[&str]| Item { id, from: 9, to: 1, word: w.into(), opts: o.iter().map(|s| s.to_string()).collect() };
        let items = [it(1, "етеб", &["тебе", "тебя", "себе"]), it(2, "мониторо", &["монитор"])];
        for dpi in [96, 120, 192] {
            let (c, h) = list(&items, 1, None, dpi);
            assert_eq!(h.len(), 6);
            for (i, a) in h.iter().enumerate() {
                assert!(a.0 >= 0 && a.1 >= 0 && a.2 <= c.w && a.3 <= c.h);
                assert_eq!(hit(&h, ((a.0 + a.2) / 2, (a.1 + a.3) / 2)), Some(a.4));
                for b in &h[i + 1..] {
                    assert!(a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1);
                }
            }
        }
    }
}
