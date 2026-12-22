//! Сомнения Мяу-свитчера: слово похоже на опечатку, но котик не уверен, как его исправить.
//! На котике появляется жёлтая цифра — сколько таких слов; щелчок по ней открывает
//! список с вариантами. Сам котик ничего не выкрикивает и поверх текста не лезет.
//!
//! Здесь только список, цифра и рисование. Что исправить и как — `switcher.rs`.

use crate::canvas::Canvas;
use crate::scene::px;
use crate::text::{font_face, render};
use crate::win::{ensure_surface, wide, Surface};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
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

/// Сомнительное слово: что набрано и варианты.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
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

type Rc = (i32, i32, i32, i32);

fn inside(r: &Rc, x: i32, y: i32) -> bool {
    x >= r.0 && y >= r.1 && x < r.2 && y < r.3
}

// ---------------------------------------------------------------- цифра на котике

/// Сколько слов ждут ответа.
static COUNT: AtomicUsize = AtomicUsize::new(0);
/// Где цифра и сам котик на экране; котика не видно — пусто.
static BADGE: Mutex<Option<(Rc, Rc)>> = Mutex::new(None);
static LIST: Mutex<Option<Rc>> = Mutex::new(None);
static LIST_OPEN: AtomicBool = AtomicBool::new(false);

/// Нарисовать цифру на котике. `right` — правый край котика в его окне. Отвечает,
/// где по ней можно нажать: чуть шире самой цифры, чтобы не целиться.
pub fn draw_badge(c: &mut Canvas, right: i32, dpi: u32) -> Option<Rc> {
    let n = COUNT.load(Ordering::Relaxed);
    if n == 0 {
        return None;
    }
    let d = px(18, dpi);
    let r = d as f32 / 2.0;
    let (x, y) = ((right - d + px(2, dpi)).max(0), px(1, dpi));
    let (cx, cy) = (x as f32 + r, y as f32 + r);
    c.ellipse(cx, cy, r, r, INK);
    c.ellipse(cx, cy, r - 1.5, r - 1.5, YELLOW);
    let f = font_face("Segoe UI", px(12, dpi), 800, false);
    let m = render(&n.to_string(), f, d);
    unsafe { DeleteObject(f as _) };
    c.mask(&m, x + (d - m.w) / 2, y + (d - m.h) / 2, INK);
    let g = px(5, dpi);
    Some(((x - g).max(0), 0, (x + d + g).min(c.w), (y + d + g).min(c.h)))
}

/// Котик сообщает, где на экране цифра и он сам. Котика спрятали — `None`.
pub fn set_badge(at: Option<(Rc, Rc)>) {
    *BADGE.lock().unwrap_or_else(|e| e.into_inner()) = at;
}

fn badge() -> Option<(Rc, Rc)> {
    BADGE.try_lock().ok().and_then(|g| *g)
}

/// Точка на цифре: щелчок откроет список.
pub fn on_badge(x: i32, y: i32) -> bool {
    badge().is_some_and(|b| inside(&b.0, x, y))
}

pub fn list_open() -> bool {
    LIST_OPEN.load(Ordering::Relaxed)
}

/// Точка на цифре или в списке (зовёт перехват мыши — быстро и без ожидания):
/// такой щелчок не сбрасывает набранное.
pub fn owns(x: i32, y: i32) -> bool {
    on_badge(x, y) || LIST.try_lock().is_ok_and(|r| r.is_some_and(|r| inside(&r, x, y)))
}

// ---------------------------------------------------------------- окна

struct Win {
    h: HWND,
    s: Option<Surface>,
    at: Option<(i32, i32, i32, i32)>,
}

impl Win {
    fn new(title: &str) -> Win {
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
            let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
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

struct Open {
    /// Сколько было набрано: печатает дальше — список закрывается.
    len: usize,
    /// Середина по x, куда ставить сверху вниз и (если не влезает) снизу вверх.
    at: (i32, i32, i32),
    hover: Option<Hit>,
    hits: Vec<(i32, i32, i32, i32, Hit)>,
    drawn: Option<(Vec<Item>, Option<Hit>)>,
}

#[derive(Default)]
pub struct Ui {
    list: Option<Win>,
    open: Option<Open>,
    len: usize,
}

impl Ui {
    pub fn close(&mut self) {
        self.open = None;
        if let Some(w) = &mut self.list {
            w.hide();
        }
        self.publish();
    }

    /// Слово исправили из списка: набранное теперь такой длины, список остаётся.
    pub fn changed(&mut self, len: usize) {
        if let Some(o) = &mut self.open {
            o.len = len;
        }
        self.len = len;
    }

    /// Показать, что есть. `len` — сколько набрано. Отвечает, изменилась ли цифра на котике.
    pub fn tick(&mut self, fg: HWND, len: usize, items: &[Item]) -> bool {
        self.len = len;
        if self.open.as_ref().is_some_and(|o| items.is_empty() || o.len != len) {
            self.close();
        }
        if self.open.is_some() {
            self.draw_list(fg, items);
            self.publish();
        }
        COUNT.swap(items.len(), Ordering::Relaxed) != items.len()
    }

    /// Щёлкнули по цифре: открыть список или закрыть.
    pub fn toggle(&mut self) {
        if self.open.is_some() {
            self.close();
        } else if let Some((_, r)) = badge() {
            let g = (r.3 - r.1) / 5;
            self.open = Some(Open { len: self.len, at: ((r.0 + r.2) / 2, r.3 + g, r.1 - g), hover: None, hits: Vec::new(), drawn: None });
        }
    }

    fn draw_list(&mut self, fg: HWND, items: &[Item]) {
        let Some(o) = &mut self.open else { return };
        let key = (items.to_vec(), o.hover);
        if o.drawn.as_ref() == Some(&key) {
            return;
        }
        // котик может быть не на том экране, где печатают
        let (wa, dpi) = monitor(o.at, fg);
        let (c, hits) = list(items, o.hover, dpi);
        o.hits = hits;
        o.drawn = Some(key);
        let g = px(6, dpi);
        let x = (o.at.0 - c.w / 2).min(wa.right - c.w - g).max(wa.left + g);
        let y = if o.at.1 + c.h <= wa.bottom - g { o.at.1 } else { (o.at.2 - c.h).max(wa.top + g) };
        self.list.get_or_insert_with(|| Win::new("Котик сомневается: список")).show(&c, x, y);
    }

    fn publish(&self) {
        LIST_OPEN.store(self.open.is_some(), Ordering::Relaxed);
        *LIST.lock().unwrap_or_else(|e| e.into_inner()) = self.list.as_ref().and_then(|w| w.at);
    }

    /// Мышь над списком: подсветить. Отвечает, надо ли перерисовать.
    pub fn mouse(&mut self, at: Option<(i32, i32)>) -> bool {
        let Some(o) = &mut self.open else { return false };
        let hit = at.and_then(|p| hit(&o.hits, p));
        std::mem::replace(&mut o.hover, hit) != hit
    }

    /// Щелчок по списку: на что попали.
    pub fn click(&self, p: (i32, i32)) -> Option<Hit> {
        self.open.as_ref().and_then(|o| hit(&o.hits, p))
    }
}

fn hit(v: &[(i32, i32, i32, i32, Hit)], p: (i32, i32)) -> Option<Hit> {
    v.iter().find(|r| p.0 >= r.0 && p.1 >= r.1 && p.0 < r.2 && p.1 < r.3).map(|r| r.4)
}

/// Рабочая часть экрана с котиком и её масштаб.
fn monitor(at: (i32, i32, i32), fg: HWND) -> (RECT, u32) {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mut m = MonitorFromPoint(POINT { x: at.0, y: (at.1 + at.2) / 2 }, MONITOR_DEFAULTTONULL);
        if m.is_null() {
            m = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        }
        let mut i: MONITORINFO = std::mem::zeroed();
        i.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(m, &mut i);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (i.rcWork, dx.max(96))
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
    let at = ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => {
            crate::switcher::doubt_click(at);
            0
        }
        WM_MOUSEMOVE => {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
            TrackMouseEvent(&mut t);
            crate::switcher::doubt_mouse(Some(at));
            0
        }
        0x02A3 /* WM_MOUSELEAVE */ => {
            crate::switcher::doubt_mouse(None);
            0
        }
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

// ---------------------------------------------------------------- рисунок

/// Список: слово, варианты, крестик.
fn list(items: &[Item], hover: Option<Hit>, dpi: u32) -> (Canvas, Vec<(i32, i32, i32, i32, Hit)>) {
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
        c.mask(&words[i], pad + p(9), y + (rh - words[i].h) / 2, DIM);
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
    fn list_hits_do_not_overlap() {
        let it = |id, w: &str, o: &[&str]| Item { id, word: w.into(), opts: o.iter().map(|s| s.to_string()).collect() };
        let items = [it(1, "етеб", &["тебе", "тебя", "себе"]), it(2, "мониторо", &["монитор"])];
        for dpi in [96, 120, 192] {
            let (c, h) = list(&items, None, dpi);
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

    #[test]
    fn badge_is_shown_only_with_doubts() {
        COUNT.store(0, Ordering::Relaxed);
        let mut c = Canvas::new(60, 40, CATCH);
        assert!(draw_badge(&mut c, 44, 96).is_none());
        COUNT.store(3, Ordering::Relaxed);
        for dpi in [96, 120, 192] {
            let k = dpi as i32;
            let mut c = Canvas::new(60 * k / 96, 40 * k / 96, CATCH);
            let r = draw_badge(&mut c, 44 * k / 96, dpi).unwrap();
            assert!(r.0 >= 0 && r.1 >= 0 && r.2 <= c.w && r.3 <= c.h && r.2 - r.0 >= 20 * k / 96);
        }
        COUNT.store(0, Ordering::Relaxed);
        set_badge(Some(((10, 0, 30, 20), (0, 0, 40, 40))));
        assert!(on_badge(12, 5) && owns(12, 5) && !on_badge(5, 5) && !owns(5, 30));
        set_badge(None);
        assert!(!on_badge(12, 5));
    }
}
