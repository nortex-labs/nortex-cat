//! Плашка «Плеера» на панели задач: обложка, название, исполнитель, ← ⏯ →.
//!
//! Стоит слева на панели (правее виджетов, левее значков), а если там тесно
//! (значки слева, Windows 10) — правее значков. Котика не закрывает.
//! Колесо над плашкой — громкость той программы, что играет.
//! Ничего не играет — плашка остаётся (можно снова включить музыку),
//! а через 15 минут без музыки и любых звуков прячется до следующей песни.

use crate::canvas::Canvas;
use crate::player::{self, Cmd, Track};
use crate::scene::px;
use crate::sprites::Img;
use crate::text::{font_face, render};
use crate::win::{wide, Surface};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::DeleteObject;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "NortexCatPlayer";
const T_MSG: usize = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Сколько ждать в тишине, прежде чем спрятаться.
const QUIET: Duration = Duration::from_secs(15 * 60);
const WANT_W: i32 = 300;
const MIN_W: i32 = 190;

/// Где панель и котик (физические пиксели).
#[derive(Clone, Copy)]
pub struct Spot {
    pub tb: RECT,
    pub dpi: u32,
    /// Котик: левый край и ширина.
    pub cat: (i32, i32),
    pub light: bool,
}

/// Что есть на панели: края значков, «Пуска» и области уведомлений.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bar {
    pub left: i32,
    pub right: i32,
    /// Значки: (левый край, правый край, правый край кнопок левее значков).
    pub icons: Option<(i32, i32, Option<i32>)>,
    pub start_left: Option<i32>,
    pub tray_left: i32,
}

/// Куда встать: (x, ширина). None — места нет.
pub fn spot_x(b: &Bar, cat: (i32, i32), want: i32, min: i32, pad: i32) -> Option<(i32, i32)> {
    let mut zones = Vec::new();
    match b.icons {
        Some((lo, hi, left_end)) => {
            zones.push((left_end.unwrap_or(b.left) + pad, lo - pad));
            zones.push((hi + pad, b.tray_left - pad));
        }
        None => {
            if let Some(s) = b.start_left {
                zones.push((b.left + pad, s - pad));
            }
        }
    }
    let (cx, cw) = cat;
    for (lo, hi) in zones {
        // котик в зоне — берём бо́льшую часть рядом с ним
        let (lo, hi) = if cw > 0 && cx < hi && cx + cw > lo {
            let a = (lo, cx - pad);
            let c = (cx + cw + pad, hi);
            if a.1 - a.0 >= c.1 - c.0 {
                a
            } else {
                c
            }
        } else {
            (lo, hi)
        };
        if hi - lo >= min {
            return Some((lo, want.min(hi - lo)));
        }
    }
    None
}

/// Куда попала мышь.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Body,
    Prev,
    Toggle,
    Next,
}

struct Geo {
    m: i32,
    cs: i32,
    cx: i32,
    cy: i32,
    bw: i32,
    b0: i32,
}

fn geo(w: i32, h: i32, dpi: u32) -> Geo {
    let p = |v| px(v, dpi);
    let m = p(4);
    let ph = h - 2 * m;
    let cs = (ph - p(8)).max(p(16));
    let bw = p(28);
    Geo { m, cs, cx: p(4), cy: (h - cs) / 2, bw, b0: w - p(4) - 3 * bw }
}

pub fn hit(x: i32, w: i32, h: i32, dpi: u32) -> Hit {
    let g = geo(w, h, dpi);
    if x < g.b0 {
        return Hit::Body;
    }
    match (x - g.b0) / g.bw.max(1) {
        0 => Hit::Prev,
        1 => Hit::Toggle,
        _ => Hit::Next,
    }
}

struct Colors {
    panel: u32,
    hover: u32,
    text: u32,
    sub: u32,
    off: u32,
}

fn colors(light: bool) -> Colors {
    if light {
        Colors { panel: 0x16000000, hover: 0x18000000, text: 0xFF1B1B1B, sub: 0xFF5F5F5F, off: 0x50000000 }
    } else {
        Colors { panel: 0x22FFFFFF, hover: 0x22FFFFFF, text: 0xFFFFFFFF, sub: 0xFFBDB6B0, off: 0x60FFFFFF }
    }
}

/// Обложка нужного размера со скруглёнными углами.
pub fn fit_cover(img: &Img, size: i32, r: f32) -> Img {
    let size = size.max(1);
    let mut px = Vec::with_capacity((size * size) as usize);
    let k = img.w as f32 / size as f32;
    for y in 0..size {
        for x in 0..size {
            // среднее по квадратику исходника (уменьшаем без «лесенки»)
            let (x0, y0) = ((x as f32 * k) as i32, (y as f32 * k) as i32);
            let (x1, y1) = ((((x + 1) as f32 * k) as i32).max(x0 + 1).min(img.w), (((y + 1) as f32 * k) as i32).max(y0 + 1).min(img.h));
            let mut acc = [0u32; 4];
            let mut n = 0;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let s = img.px[(yy * img.w + xx) as usize];
                    for (i, a) in acc.iter_mut().enumerate() {
                        *a += (s >> (i * 8)) & 0xFF;
                    }
                    n += 1;
                }
            }
            let n = n.max(1);
            // скругление: доля пикселя внутри угла
            let cov = corner_cov(x as f32 + 0.5, y as f32 + 0.5, size as f32, r);
            let c = |i: usize| ((acc[i] / n) as f32 * cov).round() as u32;
            px.push(c(0) | c(1) << 8 | c(2) << 16 | c(3) << 24);
        }
    }
    Img { w: size, h: size, px, ox: 0, oy: 0 }
}

fn corner_cov(x: f32, y: f32, s: f32, r: f32) -> f32 {
    let dx = if x < r { r - x } else if x > s - r { x - (s - r) } else { 0.0 };
    let dy = if y < r { r - y } else if y > s - r { y - (s - r) } else { 0.0 };
    if dx == 0.0 || dy == 0.0 {
        return 1.0;
    }
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

/// Рисует плашку.
pub fn paint(t: &Track, w: i32, h: i32, dpi: u32, light: bool, hover: Option<Hit>, msg: Option<&str>, cover: Option<&Img>) -> Canvas {
    let p = |v| px(v, dpi);
    let g = geo(w, h, dpi);
    let col = colors(light);
    let mut c = Canvas::new(w, h, 0);
    c.round_rect(0, g.m, w, h - 2 * g.m, p(6) as f32, col.panel);
    // обложка или нота
    match cover {
        Some(img) => c.image(img, g.cx, g.cy),
        None => {
            c.round_rect(g.cx, g.cy, g.cs, g.cs, p(4) as f32, 0xFF7C5CC4);
            let f = font_face("Segoe UI Symbol", g.cs * 3 / 5, 400, false);
            let n = render("♪", f, g.cs);
            unsafe { DeleteObject(f as _) };
            c.mask(&n, g.cx + (g.cs - n.w) / 2, g.cy + (g.cs - n.h) / 2, 0xFFFFFFFF);
        }
    }
    // кнопки
    let bh = h - 2 * g.m - p(8);
    let by = g.m + p(4);
    for (i, hb) in [Hit::Prev, Hit::Toggle, Hit::Next].into_iter().enumerate() {
        let x = g.b0 + i as i32 * g.bw;
        let on = match hb {
            Hit::Prev => t.can_prev,
            Hit::Next => t.can_next,
            _ => t.can_toggle,
        };
        if hover == Some(hb) && on {
            c.round_rect(x, by, g.bw, bh, p(4) as f32, col.hover);
        }
        let ic = if on { col.text } else { col.off };
        let (cx, cy, s) = (x as f32 + g.bw as f32 / 2.0, h as f32 / 2.0, p(12) as f32);
        match hb {
            Hit::Toggle if t.playing => {
                let (bw, bh2) = (s * 0.26, s * 0.42);
                c.round_rect((cx - s * 0.34) as i32, (cy - bh2) as i32, bw.round() as i32, (bh2 * 2.0) as i32, 1.0, ic);
                c.round_rect((cx + s * 0.08) as i32, (cy - bh2) as i32, bw.round() as i32, (bh2 * 2.0) as i32, 1.0, ic);
            }
            Hit::Toggle => c.poly(&[(cx - s * 0.3, cy - s * 0.45), (cx - s * 0.3, cy + s * 0.45), (cx + s * 0.45, cy)], ic),
            Hit::Next | Hit::Prev => {
                let d = if hb == Hit::Next { 1.0 } else { -1.0 };
                c.poly(&[(cx - d * s * 0.4, cy - s * 0.38), (cx - d * s * 0.4, cy + s * 0.38), (cx + d * s * 0.2, cy)], ic);
                let bx = if d > 0.0 { cx + s * 0.22 } else { cx - s * 0.22 - s * 0.16 };
                c.round_rect(bx as i32, (cy - s * 0.38) as i32, (s * 0.16).round().max(1.0) as i32, (s * 0.76) as i32, 1.0, ic);
            }
            Hit::Body => {}
        }
    }
    // надписи
    let tx = g.cx + g.cs + p(8);
    let tw = g.b0 - p(4) - tx;
    if tw > p(10) {
        let title = if t.title.is_empty() { player::app_name(&t.app) } else { t.title.clone() };
        let sub = match msg {
            Some(m) => m.to_string(),
            None if !t.artist.is_empty() => t.artist.clone(),
            None => t.album.clone(),
        };
        let tf = font_face("Segoe UI Variable Text", p(12), 600, false);
        let sf = font_face("Segoe UI Variable Text", p(11), 400, false);
        let a = render(&title, tf, tw);
        let b = (!sub.is_empty()).then(|| render(&sub, sf, tw));
        unsafe {
            DeleteObject(tf as _);
            DeleteObject(sf as _);
        }
        let title_c = if t.playing || light { col.text } else { col.sub };
        match b {
            Some(b) => {
                let total = a.h + b.h - p(2);
                let y = (h - total) / 2;
                c.mask(&a, tx, y, title_c);
                c.mask(&b, tx, y + a.h - p(2), col.sub);
            }
            None => c.mask(&a, tx, (h - a.h) / 2, title_c),
        }
    }
    c
}

// ---------------------------------------------------------------- окно

struct Plate {
    hwnd: HWND,
    surface: Option<Surface>,
    /// Где стоит сейчас: (x, y, w, h); None — спрятана.
    at: Option<(i32, i32, i32, i32)>,
    spot: Option<Spot>,
    track: Option<Track>,
    hover: Option<Hit>,
    msg: Option<String>,
    key: u64,
    /// Обложка под размер: (откуда, размер, картинка).
    cover: Option<(usize, i32, Img)>,
    /// Когда последний раз была музыка или любой звук.
    sound_at: Instant,
    sound_check: Instant,
    /// Ушла в тишину: вернётся, когда заиграет музыка.
    asleep: bool,
    wheel_acc: i32,
}

thread_local! {
    static PLATE: RefCell<Option<Plate>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Plate) -> R) -> Option<R> {
    PLATE.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn child(parent: HWND, class: &str) -> Option<RECT> {
    let c = wide(class);
    let h = unsafe { FindWindowExW(parent, null_mut(), c.as_ptr(), null()) };
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    (!h.is_null() && unsafe { GetWindowRect(h, &mut r) } != 0 && r.right > r.left).then_some(r)
}

fn bar(s: &Spot) -> Bar {
    let cls = wide("Shell_TrayWnd");
    let tb = unsafe { FindWindowW(cls.as_ptr(), null()) };
    Bar {
        left: s.tb.left,
        right: s.tb.right,
        icons: crate::taskbar::icons(tb).map(|i| (i.lo, i.hi, i.left_end)),
        start_left: child(tb, "Start").map(|r| r.left),
        tray_left: child(tb, "TrayNotifyWnd").map(|r| r.left).filter(|&l| l > s.tb.left).unwrap_or(s.tb.right),
    }
}

/// Каждый кадр котика: `spot` — где панель (None — игрушка выключена или
/// панели не видно: игра, кино на весь экран, автоскрытие).
pub fn frame(spot: Option<Spot>) {
    let now = Instant::now();
    let fresh = PLATE.with(|p| p.try_borrow().map(|g| g.is_none()).unwrap_or(false));
    if spot.is_none() && fresh {
        return;
    }
    if fresh {
        let hwnd = create();
        if hwnd.is_null() {
            return;
        }
        player::set_wake(hwnd as isize);
        PLATE.with(|p| {
            *p.borrow_mut() = Some(Plate {
                hwnd,
                surface: None,
                at: None,
                spot: None,
                track: None,
                hover: None,
                msg: None,
                key: 0,
                cover: None,
                sound_at: now,
                sound_check: now,
                asleep: false,
                wheel_acc: 0,
            })
        });
    }
    with(|pl| pl.update(spot, now));
}

impl Plate {
    fn update(&mut self, spot: Option<Spot>, now: Instant) {
        self.spot = spot;
        let track = player::track();
        // тишина: музыка или любой звук продлевают жизнь плашки
        match &track {
            Some(t) if t.playing => {
                self.sound_at = now;
                self.asleep = false;
            }
            _ if !self.asleep && now.duration_since(self.sound_check) >= Duration::from_secs(5) => {
                self.sound_check = now;
                if !crate::audio::active_pids(false).is_empty() {
                    self.sound_at = now;
                }
            }
            _ => {}
        }
        if now.duration_since(self.sound_at) >= QUIET {
            self.asleep = true;
        }
        let place = match (&spot, &track) {
            (Some(s), Some(_)) if !self.asleep => {
                let p = |v| px(v, s.dpi);
                spot_x(&bar(s), s.cat, p(WANT_W), p(MIN_W), p(8)).map(|(x, w)| (x, s.tb.top, w, s.tb.bottom - s.tb.top))
            }
            _ => None,
        };
        self.track = track;
        let Some((x, y, w, h)) = place else {
            if self.at.take().is_some() {
                unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                self.hover = None;
                self.key = 0;
            }
            return;
        };
        let (Some(s), Some(t)) = (spot, self.track.as_ref()) else { return };
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hs = std::collections::hash_map::DefaultHasher::new();
            (t.key(), x, y, w, h, s.dpi, s.light, self.hover.map(|h| h as u8), &self.msg).hash(&mut hs);
            hs.finish()
        };
        let moved = self.at != Some((x, y, w, h));
        if key == self.key && !moved {
            return;
        }
        self.key = key;
        let g = geo(w, h, s.dpi);
        let cover = t.cover.as_ref().map(|c| {
            let id = Arc::as_ptr(c) as usize;
            if self.cover.as_ref().is_none_or(|(i, sz, _)| *i != id || *sz != g.cs) {
                self.cover = Some((id, g.cs, fit_cover(c, g.cs, px(4, s.dpi) as f32)));
            }
            &self.cover.as_ref().unwrap().2
        });
        let c = paint(t, w, h, s.dpi, s.light, self.hover, self.msg.as_deref(), cover);
        if let Some(sf) = crate::win::ensure_surface(&mut self.surface, w, h) {
            sf.load(&c);
            sf.present(self.hwnd, x, y, 255);
        }
        if self.at.is_none() {
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            raise_hwnd(self.hwnd);
        }
        self.at = Some((x, y, w, h));
    }

    fn redraw(&mut self) {
        self.key = 0;
        self.update(self.spot, Instant::now());
    }
}

fn raise_hwnd(h: HWND) {
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, flags);
    }
}

/// Поднять над панелью задач (вместе с котиком).
pub fn raise() {
    with(|p| {
        if p.at.is_some() {
            raise_hwnd(p.hwnd);
        }
    });
}

/// Игрушку выключили: окно убрать.
pub fn close() {
    player::set_wake(0);
    if let Some(p) = PLATE.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        unsafe { DestroyWindow(p.hwnd) };
    }
}

/// Перерисовать сейчас (пришли новые данные).
pub fn refresh() {
    with(|p| p.redraw());
}

fn media_key(vk: u16) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: KEYEVENTF_EXTENDEDKEY | if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } },
    };
    let inputs = [key(false), key(true)];
    unsafe { SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}

fn click(x: i32) {
    let Some((h, web, sources)) = with(|p| {
        let (_, _, w, hh) = p.at?;
        let t = p.track.as_ref()?;
        Some((hit(x, w, hh, p.spot?.dpi), t.web, t.sources))
    })
    .flatten() else {
        return;
    };
    // данные только со страницы — кнопками музыки на клавиатуре
    let cmd = match h {
        Hit::Prev => Cmd::Prev,
        Hit::Toggle => Cmd::Toggle,
        Hit::Next => Cmd::Next,
        Hit::Body if sources > 1 => Cmd::Switch,
        Hit::Body => return,
    };
    if web && cmd != Cmd::Switch {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK};
        media_key(match cmd {
            Cmd::Prev => VK_MEDIA_PREV_TRACK,
            Cmd::Next => VK_MEDIA_NEXT_TRACK,
            _ => VK_MEDIA_PLAY_PAUSE,
        });
    } else {
        player::send(cmd);
    }
}

fn wheel(delta: i32) {
    let Some((app, hwnd, notches)) = with(|p| {
        p.wheel_acc += delta;
        let notches = p.wheel_acc / 120;
        if notches == 0 {
            return None;
        }
        p.wheel_acc -= notches * 120;
        Some((p.track.as_ref()?.app.clone(), p.hwnd, notches))
    })
    .flatten() else {
        return;
    };
    let msg = match crate::audio::app_volume(&player::exes(&app), notches as f32 * 0.05) {
        Some(v) => format!("Громкость {}%", (v * 100.0).round()),
        None => "Звука этой программы не вижу".to_string(),
    };
    with(|p| {
        p.msg = Some(msg);
        p.redraw();
    });
    unsafe { SetTimer(hwnd, T_MSG, 1500, None) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xFFFF) as i16 as i32;
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        m if m == player::WM_PLAYER => {
            refresh();
            return 0;
        }
        WM_MOUSEMOVE => {
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            with(|p| {
                let (Some((_, _, w, h)), Some(s)) = (p.at, p.spot) else { return };
                let hv = Some(hit(x, w, h, s.dpi)).filter(|h| *h != Hit::Body);
                if hv != p.hover {
                    p.hover = hv;
                    p.redraw();
                }
            });
            return 0;
        }
        WM_MOUSELEAVE => {
            with(|p| {
                if p.hover.take().is_some() {
                    p.redraw();
                }
            });
            return 0;
        }
        WM_LBUTTONUP => {
            click(x);
            return 0;
        }
        WM_MOUSEWHEEL => {
            wheel(((wp >> 16) & 0xFFFF) as i16 as i32);
            return 0;
        }
        WM_TIMER if wp == T_MSG => {
            KillTimer(hwnd, T_MSG);
            with(|p| {
                p.msg = None;
                p.redraw();
            });
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn create() -> HWND {
    unsafe {
        let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
        let cls = wide(CLASS);
        let wc = WNDCLASSW {
            style: 0,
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
        let title = wide("Плеер");
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_of_icons_then_right() {
        // Windows 11: виджеты 0–180, значки 700–1100, область уведомлений с 1700
        let b = Bar { left: 0, right: 1920, icons: Some((700, 1100, Some(180))), start_left: None, tray_left: 1700 };
        assert_eq!(spot_x(&b, (1500, 120), 300, 190, 8), Some((188, 300)));
        // котик слева — встаём правее него
        assert_eq!(spot_x(&b, (190, 120), 300, 190, 8), Some((318, 300)));
        // значки слева (Windows 10) — правее значков, но не на котике
        let b = Bar { left: 0, right: 1920, icons: Some((0, 600, None)), start_left: Some(0), tray_left: 1700 };
        assert_eq!(spot_x(&b, (1500, 120), 300, 190, 8), Some((608, 300)));
        // тесно — не показываемся
        let b = Bar { left: 0, right: 900, icons: Some((0, 600, None)), start_left: Some(0), tray_left: 800 };
        assert_eq!(spot_x(&b, (650, 120), 300, 190, 8), None);
    }

    #[test]
    fn buttons_on_the_right() {
        let (w, h) = (300, 48);
        assert_eq!(hit(10, w, h, 96), Hit::Body);
        assert_eq!(hit(w - 5, w, h, 96), Hit::Next);
        assert_eq!(hit(w - 4 - 28 - 14, w, h, 96), Hit::Toggle);
        assert_eq!(hit(w - 4 - 3 * 28 + 2, w, h, 96), Hit::Prev);
    }

    #[test]
    fn cover_is_rounded() {
        let img = Img { w: 4, h: 4, px: vec![0xFFFF0000; 16], ox: 0, oy: 0 };
        let c = fit_cover(&img, 32, 6.0);
        assert_eq!(c.px[16 * 32 + 16], 0xFFFF0000);
        assert_eq!(c.px[0] >> 24, 0, "угол прозрачный");
    }
}
