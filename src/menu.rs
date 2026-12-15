//! Всплывающее меню котика (вместо стандартного меню Windows).
//!
//! Два вида:
//! - у курсора — скруглённая карточка;
//! - облачко-мысль над котиком — тёмная карточка с «мыслями» к его голове
//!   (меню котика и терминалов). Облако всегда выше панели задач, поэтому
//!   не перекрывает котика и клик по пункту не уходит коту.
//!
//! Окно слоистое (UpdateLayeredWindow): прозрачные края, своя мягкая тень,
//! короткое появление. `popup` работает как TrackPopupMenu с TPM_RETURNCMD:
//! крутит свой цикл сообщений, пока меню открыто, и возвращает выбранный пункт.

use crate::canvas::{Canvas, Mask};
use crate::scene::px;
use crate::text::{font_face, render};
use crate::win::{light_taskbar, wide, Surface};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Цвета меню: те же, что в «Кошкином доме».
pub struct Palette {
    pub bg: u32,
    pub border: u32,
    pub text: u32,
    pub sub: u32,
    pub track: u32,
    pub light: bool,
}

pub fn palette(light: bool) -> Palette {
    if light {
        Palette { bg: 0xFFFFFFFF, border: 0xFFD9DDE3, text: 0xFF0D0E11, sub: 0xFF555A64, track: 0xFFE6E9EE, light }
    } else {
        Palette { bg: 0xFF121418, border: 0xFF262A31, text: 0xFFE9EAEE, sub: 0xFF8A8E98, track: 0xFF1D2026, light }
    }
}

/// Неон значка: в светлой теме темнее на треть, чтобы читался на белом.
fn neon(c: u32, light: bool) -> u32 {
    if !light {
        return c;
    }
    let k = |v: u32| (v as f32 * 0.68).round() as u32;
    0xFF00_0000 | (k((c >> 16) & 0xFF) << 16) | (k((c >> 8) & 0xFF) << 8) | k(c & 0xFF)
}

/// Подсказка-клавиша («Ctrl+Shift+E», «2× клик») — в рамке моноширинным.
fn keylike(h: &str) -> bool {
    h.chars().count() <= 18 && (h.contains('+') || h.contains('×'))
}

const CLASS: &str = "ClaudeCatMenu";
const T_FADE: usize = 1;
/// Сколько длится появление, мс.
const FADE_MS: f32 = 150.0;
const WM_MOUSELEAVE: u32 = 0x02A3;

/// Пункт меню. `id == 0` — разделитель.
pub struct Item {
    pub id: usize,
    pub label: String,
    pub hint: String,
    pub checked: bool,
    pub enabled: bool,
    /// Строка-сообщение: обычным цветом, не нажимается.
    pub info: bool,
    /// Контурный значок (ключ из `icons`), пустой — без значка.
    pub icon: &'static str,
    /// Пункт — выключатель: справа маленький переключатель, `checked` — включён.
    pub toggle: bool,
}

impl Item {
    pub fn new(id: usize, label: &str) -> Item {
        Item { id, label: label.into(), hint: String::new(), checked: false, enabled: true, info: false, icon: "", toggle: false }
    }
    /// Строка-сообщение: читается как текст, не нажимается.
    pub fn info(label: &str) -> Item {
        Item { id: 1, label: label.into(), hint: String::new(), checked: false, enabled: false, info: true, icon: "", toggle: false }
    }
    pub fn hint(mut self, h: &str) -> Item {
        self.hint = h.into();
        self
    }
    pub fn checked(mut self, c: bool) -> Item {
        self.checked = c;
        self.toggle = true;
        self
    }
    pub fn icon(mut self, key: &'static str) -> Item {
        self.icon = key;
        self
    }
    pub fn enabled(mut self, e: bool) -> Item {
        self.enabled = e;
        self
    }
    pub fn sep() -> Item {
        Item::new(0, "")
    }
}

/// Где показать меню.
#[derive(Clone, Copy)]
pub enum Place {
    /// Углом у точки экрана (обычно у курсора).
    At(i32, i32),
    /// Облачко-мысль над котиком. `cat_x` — середина кота по горизонтали,
    /// `edge` — край панели задач со стороны экрана (верх панели, если она внизу).
    Thought { cat_x: i32, edge: i32, top_edge: bool },
}

/// Деталь силуэта меню.
#[derive(Clone, Copy)]
enum Prim {
    /// x, y, ширина, высота, радиус скругления
    Rect(f32, f32, f32, f32, f32),
    /// центр x, центр y, радиус
    Circle(f32, f32, f32),
}

/// Маска покрытия силуэта (объединение деталей), раздутого на `grow` пикселей.
fn shape_mask(prims: &[Prim], grow: f32, w: i32, h: i32) -> Mask {
    let mut cov = vec![0u8; (w.max(1) * h.max(1)) as usize];
    let mut put = |x: i32, y: i32, c: f32| {
        let v = (c.clamp(0.0, 1.0) * 255.0) as u8;
        let i = (y * w + x) as usize;
        if v > cov[i] {
            cov[i] = v;
        }
    };
    let span = |a: f32, b: f32, n: i32| ((a.floor() as i32 - 1).max(0), ((b.ceil() as i32) + 1).min(n));
    for p in prims {
        match *p {
            Prim::Circle(cx, cy, r) => {
                let r = r + grow;
                let (x0, x1) = span(cx - r, cx + r, w);
                let (y0, y1) = span(cy - r, cy + r, h);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let d = (x as f32 + 0.5 - cx).hypot(y as f32 + 0.5 - cy);
                        put(x, y, r - d + 0.5);
                    }
                }
            }
            Prim::Rect(rx, ry, rw, rh, r) => {
                let (rx, ry, rw, rh) = (rx - grow, ry - grow, rw + 2.0 * grow, rh + 2.0 * grow);
                let r = (r + grow).min(rw / 2.0).min(rh / 2.0);
                let (x0, x1) = span(rx, rx + rw, w);
                let (y0, y1) = span(ry, ry + rh, h);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let dx = (rx + r - px).max(px - (rx + rw - r)).max(0.0);
                        let dy = (ry + r - py).max(py - (ry + rh - r)).max(0.0);
                        put(x, y, r - dx.hypot(dy) + 0.5);
                    }
                }
            }
        }
    }
    Mask { w, h, cov }
}

/// Готовая геометрия меню.
struct Geo {
    w: i32,
    h: i32,
    /// Левый верхний угол окна на экране.
    x: i32,
    y: i32,
    /// (y, высота) каждого пункта в координатах окна.
    rows: Vec<(i32, i32)>,
    /// Границы подсветки пункта по горизонтали.
    row_x: (i32, i32),
    text_x: i32,
    text_r: i32,
    prims: Vec<Prim>,
    /// Насколько окно смещено в начале появления (уезжает к своему месту).
    rise: i32,
}

struct Menu {
    items: Vec<Item>,
    geo: Geo,
    dpi: u32,
    pal: Palette,
    fonts: Fonts,
    hover: Option<usize>,
    done: Option<Option<usize>>,
    /// Силуэт с тенью — рисуется один раз, пункты поверх него.
    bg: Canvas,
    canvas: Canvas,
    surface: Option<Surface>,
    hwnd: HWND,
    started: Instant,
    tracking: bool,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

fn with_menu<R>(f: impl FnOnce(&mut Menu) -> R) -> Option<R> {
    MENU.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn monitor_rect(x: i32, y: i32) -> RECT {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if !mon.is_null() && GetMonitorInfoW(mon, &mut mi) != 0 {
            return mi.rcMonitor;
        }
        RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) }
    }
}

/// Высота строки пункта и разделителя.
fn row_h(it: &Item, dpi: u32) -> i32 {
    px(if it.id == 0 { 11 } else { 34 }, dpi)
}

/// Раскладка: размеры пунктов, силуэт и место на экране.
fn layout(items: &[Item], place: Place, dpi: u32, font: HFONT, small: HFONT, mono: HFONT) -> Geo {
    let p = |v: i32| px(v, dpi);
    let pf = |v: f32| v * dpi as f32 / 96.0;
    let icons = items.iter().any(|i| !i.icon.is_empty());
    let lead = if icons { p(42) } else { p(16) };
    let sw = if items.iter().any(|i| i.toggle) { p(26) + p(12) } else { 0 };
    // ширина тела меню
    let mut content = 0;
    for it in items.iter().filter(|i| i.id != 0) {
        let lw = render(&it.label, font, 2000).w;
        let hw = if it.hint.is_empty() {
            0
        } else if keylike(&it.hint) {
            render(&it.hint, mono, 2000).w + p(16) + p(18)
        } else {
            render(&it.hint, small, 2000).w + p(22)
        };
        content = content.max(lw + hw + if it.toggle { sw } else { 0 });
    }
    let bw = (lead + content + p(16)).max(p(200));
    let pad = p(7);
    let rows_h: i32 = items.iter().map(|i| row_h(i, dpi)).sum();
    let bh = pad * 2 + rows_h;
    // поля окна: тень и «мысли» к голове котика
    let m = p(16);
    let tail = p(26);
    let (w, h, bx, by, x, y, rise);
    match place {
        Place::At(cx, cy) => {
            let mon = monitor_rect(cx, cy);
            w = bw + 2 * m;
            h = bh + 2 * m;
            bx = m;
            by = m;
            let left = if cx + bw > mon.right { cx - bw } else { cx };
            let top = if cy + bh > mon.bottom { cy - bh } else { cy };
            x = left.max(mon.left) - m;
            y = top.max(mon.top) - m;
            rise = 0;
        }
        Place::Thought { cat_x, edge, top_edge } => {
            let mon = monitor_rect(cat_x, edge);
            w = bw + 2 * m;
            h = m + bh + tail + p(4);
            bx = m;
            by = if top_edge { p(4) + tail } else { m };
            x = (cat_x - w / 2).clamp(mon.left - m + p(6), (mon.right - w + m - p(6)).max(mon.left - m));
            y = if top_edge { edge } else { edge - h };
            rise = if top_edge { -p(8) } else { p(8) };
        }
    }
    // пункты
    let mut rows = Vec::with_capacity(items.len());
    let mut ry = by + pad;
    for it in items {
        let rh = row_h(it, dpi);
        rows.push((ry, rh));
        ry += rh;
    }
    // силуэт: карточка, у облачка — две «мысли» к голове котика
    let (fx, fy, fw, fh) = (bx as f32, by as f32, bw as f32, bh as f32);
    let mut prims = vec![Prim::Rect(fx, fy, fw, fh, pf(14.0))];
    if let Place::Thought { cat_x, top_edge, .. } = place {
        let cx1 = ((cat_x - x) as f32).clamp(fx + pf(20.0), fx + fw - pf(20.0));
        let centre = fx + fw / 2.0;
        let cx2 = cx1 + (centre - cx1).signum() * ((centre - cx1).abs() * 0.3).min(pf(8.0));
        let (y1, y2) = if top_edge { (fy - pf(21.0), fy - pf(10.0)) } else { (fy + fh + pf(21.0), fy + fh + pf(10.0)) };
        prims.push(Prim::Circle(cx2, y2, pf(5.0)));
        prims.push(Prim::Circle(cx1, y1, pf(3.0)));
    }
    Geo {
        w,
        h,
        x,
        y,
        rows,
        row_x: (bx + pad, bx + bw - pad),
        text_x: bx + lead,
        text_r: bx + bw - p(16),
        prims,
        rise,
    }
}

/// Силуэт с мягкой тенью и тонкой рамкой.
fn background(g: &Geo, pal: &Palette, dpi: u32) -> Canvas {
    let mut c = Canvas::new(g.w, g.h, 0);
    let dy = px(3, dpi);
    let a = if pal.light { 0x0C00_0000 } else { 0x1A00_0000 };
    for grow in [10.0, 7.0, 4.5, 2.5, 1.0] {
        let m = shape_mask(&g.prims, grow * dpi as f32 / 96.0, g.w, g.h);
        c.mask(&m, 0, dy, a);
    }
    c.mask(&shape_mask(&g.prims, 1.0, g.w, g.h), 0, 0, pal.border);
    c.mask(&shape_mask(&g.prims, 0.0, g.w, g.h), 0, 0, pal.bg);
    c
}

/// Шрифты меню.
struct Fonts {
    font: HFONT,
    small: HFONT,
    bold: HFONT,
    mono: HFONT,
}

impl Fonts {
    fn new(dpi: u32) -> Fonts {
        Fonts {
            font: font_face("Segoe UI Variable Text", px(13, dpi), 400, false),
            small: font_face("Segoe UI Variable Text", px(12, dpi), 400, false),
            bold: font_face("Segoe UI Variable Text", px(13, dpi), 600, false),
            mono: font_face("Cascadia Mono", px(11, dpi), 400, false),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.font as _);
            DeleteObject(self.small as _);
            DeleteObject(self.bold as _);
            DeleteObject(self.mono as _);
        }
    }
}

/// Пункты поверх силуэта: значок в цвете раздела, под курсором — неоновая рамка.
fn draw_items(c: &mut Canvas, items: &[Item], g: &Geo, pal: &Palette, f: &Fonts, hover: Option<usize>, dpi: u32) {
    let p = |v| px(v, dpi);
    let (x0, x1) = g.row_x;
    for (i, it) in items.iter().enumerate() {
        let (y, h) = g.rows[i];
        if it.id == 0 {
            c.fill_rect(x0 + p(10), y + h / 2, x1 - x0 - p(20), 1, pal.border);
            continue;
        }
        let tc = neon(crate::icons::color(it.icon), pal.light);
        let rgb = tc & 0x00FF_FFFF;
        let hot = hover == Some(i) && it.enabled;
        let r = p(10) as f32;
        if hot {
            c.glow(x0, y + p(1), x1 - x0, h - p(2), r, p(6), rgb | 0x2200_0000);
            c.round_rect(x0, y + p(1), x1 - x0, h - p(2), r, rgb | 0x1F00_0000);
            c.round_stroke(x0, y + p(1), x1 - x0, h - p(2), r, 1.0, rgb | 0x7300_0000);
        }
        if !it.icon.is_empty() {
            let d = crate::icons::path(it.icon);
            let isz = p(17) as f32;
            let (ix, iy) = ((x0 + p(10)) as f32, y as f32 + (h as f32 - isz) / 2.0);
            if hot {
                crate::icons::draw(c, d, ix, iy, isz, 4.5, rgb | 0x3000_0000);
            }
            let col = if !it.enabled { pal.sub } else if hot { tc } else { rgb | 0xD900_0000 };
            crate::icons::draw(c, d, ix, iy, isz, 1.8, col);
        }
        let col = if it.info || it.enabled { if hot { tc } else { pal.text } } else { pal.sub };
        let m = render(&it.label, if it.info { f.bold } else { f.font }, g.w);
        c.mask(&m, g.text_x, y + (h - m.h) / 2, col);
        // справа: переключатель, левее — подсказка
        let mut right = g.text_r;
        if it.toggle {
            let (sw, sh) = (p(26), p(14));
            let (sx, sy) = (right - sw, y + (h - sh) / 2);
            let on = neon(0xFFFF8A3D, pal.light) & 0x00FF_FFFF;
            if it.checked {
                c.glow(sx, sy, sw, sh, sh as f32 / 2.0, p(4), on | 0x3300_0000);
                c.round_rect(sx, sy, sw, sh, sh as f32 / 2.0, on | 0x3300_0000);
                c.round_stroke(sx, sy, sw, sh, sh as f32 / 2.0, 1.0, on | 0xFF00_0000);
                let k = (sh - p(6)) as f32 / 2.0;
                c.ellipse((sx + sw - sh / 2) as f32, (sy + sh / 2) as f32, k, k, on | 0xFF00_0000);
            } else {
                c.round_rect(sx, sy, sw, sh, sh as f32 / 2.0, pal.track);
                c.round_stroke(sx, sy, sw, sh, sh as f32 / 2.0, 1.0, pal.border);
                let k = (sh - p(6)) as f32 / 2.0;
                c.ellipse((sx + sh / 2) as f32, (sy + sh / 2) as f32, k, k, pal.sub);
            }
            right = sx - p(12);
        }
        if !it.hint.is_empty() {
            if keylike(&it.hint) {
                let m = render(&it.hint, f.mono, g.w);
                let (kw, kh) = (m.w + p(14), p(20));
                let (kx, ky) = (right - kw, y + (h - kh) / 2);
                c.round_rect(kx, ky, kw, kh, p(6) as f32, pal.track);
                c.round_stroke(kx, ky, kw, kh, p(6) as f32, 1.0, pal.border);
                c.mask(&m, kx + p(7), ky + (kh - m.h) / 2, pal.sub);
            } else {
                let m = render(&it.hint, f.small, g.w);
                c.mask(&m, right - m.w, y + (h - m.h) / 2, pal.sub);
            }
        }
    }
}

/// Картинка меню без окна — для снимков-проверок.
pub fn preview(items: &[Item], light: bool, thought: bool, hover: Option<usize>, dpi: u32) -> Canvas {
    let f = Fonts::new(dpi);
    let place = if thought { Place::Thought { cat_x: 200, edge: 1000, top_edge: false } } else { Place::At(100, 100) };
    let g = layout(items, place, dpi, f.font, f.small, f.mono);
    let pal = palette(light);
    let mut c = background(&g, &pal, dpi);
    draw_items(&mut c, items, &g, &pal, &f, hover, dpi);
    c
}

impl Menu {
    fn paint(&mut self) {
        let c = &mut self.canvas;
        c.px.copy_from_slice(&self.bg.px);
        draw_items(c, &self.items, &self.geo, &self.pal, &self.fonts, self.hover, self.dpi);
        self.present();
    }

    /// Выводит кадр с учётом появления: окно проявляется и чуть подъезжает.
    fn present(&mut self) {
        let k = (self.started.elapsed().as_secs_f32() * 1000.0 / FADE_MS).min(1.0);
        let e = 1.0 - (1.0 - k).powi(3);
        let y = self.geo.y + ((1.0 - e) * self.geo.rise as f32) as i32;
        let (w, h) = (self.geo.w, self.geo.h);
        if self.surface.as_ref().is_none_or(|s| s.w != w || s.h != h) {
            self.surface = Surface::new(w, h);
        }
        if let Some(s) = &mut self.surface {
            s.load(&self.canvas);
            s.present(self.hwnd, self.geo.x, y, (e * 255.0) as u8);
        }
        if k >= 1.0 {
            unsafe { KillTimer(self.hwnd, T_FADE) };
        }
    }

    fn row_at(&self, x: i32, y: i32) -> Option<usize> {
        if x < self.geo.row_x.0 || x >= self.geo.row_x.1 {
            return None;
        }
        self.geo
            .rows
            .iter()
            .position(|&(ry, rh)| y >= ry && y < ry + rh)
            .filter(|&i| self.items[i].id != 0 && self.items[i].enabled)
    }

    fn step(&mut self, dir: i32) {
        let n = self.items.len() as i32;
        let mut i = self.hover.map_or(if dir > 0 { -1 } else { n }, |h| h as i32);
        for _ in 0..n {
            i = (i + dir).rem_euclid(n);
            if self.items[i as usize].id != 0 && self.items[i as usize].enabled {
                self.hover = Some(i as usize);
                return;
            }
        }
    }

    fn set_hover(&mut self, h: Option<usize>) {
        if h != self.hover {
            self.hover = h;
            self.paint();
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_TIMER if wp == T_FADE => {
            with_menu(|m| m.present());
            return 0;
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            with_menu(|m| {
                if !m.tracking {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    m.tracking = TrackMouseEvent(&mut t) != 0;
                }
                let h = m.row_at(x, y);
                m.set_hover(h);
            });
            return 0;
        }
        WM_MOUSELEAVE => {
            with_menu(|m| {
                m.tracking = false;
                m.set_hover(None);
            });
            return 0;
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            with_menu(|m| {
                if let Some(i) = m.row_at(x, y) {
                    m.done = Some(Some(m.items[i].id));
                }
            });
            return 0;
        }
        WM_KEYDOWN => {
            with_menu(|m| match wp as u16 {
                VK_ESCAPE => m.done = Some(None),
                VK_DOWN => {
                    m.step(1);
                    m.paint();
                }
                VK_UP => {
                    m.step(-1);
                    m.paint();
                }
                VK_RETURN => {
                    if let Some(i) = m.hover {
                        m.done = Some(Some(m.items[i].id));
                    }
                }
                _ => {}
            });
            return 0;
        }
        WM_ACTIVATE if (wp & 0xFFFF) as u32 == WA_INACTIVE => {
            with_menu(|m| {
                if m.done.is_none() {
                    m.done = Some(None);
                }
            });
            return 0;
        }
        WM_MOUSEACTIVATE => return MA_ACTIVATE as LRESULT,
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Показывает меню у точки (x, y) экрана. Возвращает id выбранного пункта.
pub fn popup(items: Vec<Item>, x: i32, y: i32, dpi: u32) -> Option<usize> {
    show(items, Place::At(x, y), dpi)
}

/// Показывает меню. Облачко-мысль всегда тёмное, меню у курсора — в цвет панели задач.
pub fn show(items: Vec<Item>, place: Place, dpi: u32) -> Option<usize> {
    if MENU.with(|m| m.borrow().is_some()) {
        return None; // меню уже открыто
    }
    let fonts = Fonts::new(dpi);
    let pal = match place {
        Place::Thought { .. } => palette(false),
        Place::At(..) => palette(light_taskbar()),
    };
    let geo = layout(&items, place, dpi, fonts.font, fonts.small, fonts.mono);
    let bg = background(&geo, &pal, dpi);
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
        RegisterClassW(&wc); // повторная регистрация просто вернёт ошибку
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            cls.as_ptr(),
            null(),
            WS_POPUP,
            geo.x,
            geo.y + geo.rise,
            geo.w,
            geo.h,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let canvas = Canvas::new(geo.w, geo.h, 0);
        let mut m = Menu {
            items,
            geo,
            dpi,
            pal,
            fonts,
            hover: None,
            done: None,
            bg,
            canvas,
            surface: None,
            hwnd,
            started: Instant::now(),
            tracking: false,
        };
        m.paint();
        MENU.with(|s| *s.borrow_mut() = Some(m));
        SetTimer(hwnd, T_FADE, 15, None);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        let result = loop {
            if let Some(Some(done)) = with_menu(|m| m.done) {
                break done;
            }
            let r = GetMessageW(&mut msg, null_mut(), 0, 0);
            if r <= 0 {
                PostQuitMessage(msg.wParam as i32);
                break None;
            }
            // клик мимо меню закрывает его (и не доходит до окна под ним)
            let click = matches!(
                msg.message,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN
            );
            if click && msg.hwnd != hwnd {
                break None;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        };
        KillTimer(hwnd, T_FADE);
        DestroyWindow(hwnd);
        MENU.with(|s| *s.borrow_mut() = None);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{shape_mask, Prim};

    #[test]
    fn shape_is_union_with_soft_edge() {
        let m = shape_mask(&[Prim::Rect(2.0, 2.0, 10.0, 6.0, 2.0), Prim::Circle(16.0, 5.0, 3.0)], 0.0, 24, 12);
        let at = |x: i32, y: i32| m.cov[(y * 24 + x) as usize];
        assert_eq!(at(6, 5), 255, "внутри прямоугольника");
        assert_eq!(at(16, 5), 255, "внутри круга");
        assert_eq!(at(22, 5), 0, "снаружи");
        assert!(at(2, 2) < 200, "угол сглажен");
        let grown = shape_mask(&[Prim::Circle(16.0, 5.0, 3.0)], 2.0, 24, 12);
        assert!(grown.cov[(5 * 24 + 20) as usize] > 0, "раздутый круг шире");
    }
}
