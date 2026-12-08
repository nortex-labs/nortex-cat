//! Всплывающее меню котика (вместо стандартного меню Windows).
//!
//! Два вида:
//! - у курсора — скруглённая карточка;
//! - облачко-мысль над котиком — тёмное облако с «пузырьками» к его голове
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

/// Цвета меню.
pub struct Palette {
    pub bg: u32,
    pub card: u32,
    pub border: u32,
    pub text: u32,
    pub sub: u32,
    pub accent: u32,
    pub accent_hi: u32,
    pub on_accent: u32,
    pub hover: u32,
    pub hover_strong: u32,
    pub deco: u32,
}

pub fn palette(light: bool) -> Palette {
    if light {
        Palette {
            bg: 0xFFFFF6EC,
            card: 0xFFFFFFFF,
            border: 0xFFF0D9C4,
            text: 0xFF2E1C12,
            sub: 0xFF7D6252,
            accent: 0xFFE07434,
            accent_hi: 0xFFEC874A,
            on_accent: 0xFFFFFFFF,
            hover: 0x14000000,
            hover_strong: 0x26E07434,
            deco: 0x18B9603A,
        }
    } else {
        Palette {
            bg: 0xFF2A2220,
            card: 0xFF372E2A,
            border: 0xFF4D4039,
            text: 0xFFFAF1EA,
            sub: 0xFFC9B6A8,
            accent: 0xFFEE8C52,
            accent_hi: 0xFFF7A06C,
            on_accent: 0xFF2A1A12,
            hover: 0x1EFFFFFF,
            hover_strong: 0x3AEE8C52,
            deco: 0x14FFFFFF,
        }
    }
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
}

impl Item {
    pub fn new(id: usize, label: &str) -> Item {
        Item { id, label: label.into(), hint: String::new(), checked: false, enabled: true, info: false }
    }
    /// Строка-сообщение: читается как текст, не нажимается.
    pub fn info(label: &str) -> Item {
        Item { id: 1, label: label.into(), hint: String::new(), checked: false, enabled: false, info: true }
    }
    pub fn hint(mut self, h: &str) -> Item {
        self.hint = h.into();
        self
    }
    pub fn checked(mut self, c: bool) -> Item {
        self.checked = c;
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
    font: HFONT,
    small: HFONT,
    bold: HFONT,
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

/// Раскладка: размеры пунктов, силуэт и место на экране.
fn layout(items: &[Item], place: Place, dpi: u32, font: HFONT, small: HFONT) -> Geo {
    let p = |v: i32| px(v, dpi);
    let pf = |v: f32| v * dpi as f32 / 96.0;
    let thought = matches!(place, Place::Thought { .. });
    let checks = items.iter().any(|i| i.checked);
    let lead = if checks { p(28) } else { p(14) };
    // ширина тела меню
    let mut content = 0;
    for it in items.iter().filter(|i| i.id != 0) {
        let lw = render(&it.label, font, 2000).w;
        let hw = if it.hint.is_empty() { 0 } else { render(&it.hint, small, 2000).w + p(22) };
        content = content.max(lw + hw);
    }
    let bw = (lead + content + p(14)).max(p(132));
    let pad = if thought { p(10) } else { p(6) };
    let rows_h: i32 = items.iter().map(|i| if i.id == 0 { p(9) } else { p(28) }).sum();
    let bh = pad * 2 + rows_h;
    // поля окна: тень и «пузыри» облака
    let m = p(14);
    let tail = p(30);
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
        let rh = if it.id == 0 { p(9) } else { p(28) };
        rows.push((ry, rh));
        ry += rh;
    }
    // силуэт
    let (fx, fy, fw, fh) = (bx as f32, by as f32, bw as f32, bh as f32);
    let mut prims = Vec::new();
    if let Place::Thought { cat_x, top_edge, .. } = place {
        prims.push(Prim::Rect(fx, fy, fw, fh, pf(22.0)));
        // «пузыри» по краям — силуэт облака
        // крупные редкие «пузыри» выступают за край на ~7 px
        let (r, out) = (pf(22.0), pf(7.0));
        let edge_x = pf(30.0);
        let n = ((bw - p(60)) / p(70)).max(1) + 1;
        let xs: Vec<f32> = (0..n).map(|i| fx + edge_x + (fw - 2.0 * edge_x) * i as f32 / (n - 1) as f32).collect();
        for (i, &cx) in xs.iter().enumerate() {
            let k = if i % 2 == 0 { 1.0 } else { 0.8 };
            prims.push(Prim::Circle(cx, fy - out + r * k, r * k));
        }
        for (i, pair) in xs.windows(2).enumerate() {
            let k = if i % 2 == 0 { 0.85 } else { 1.0 };
            prims.push(Prim::Circle((pair[0] + pair[1]) / 2.0, fy + fh + out - r * k, r * k));
        }
        let ny = ((bh - p(70)) / p(64)).max(0) + 1;
        for i in 0..ny {
            let cy = if ny == 1 { fy + fh / 2.0 } else { fy + pf(35.0) + (fh - pf(70.0)) * i as f32 / (ny - 1) as f32 };
            let k = if i % 2 == 0 { 0.9 } else { 0.75 };
            prims.push(Prim::Circle(fx - out + r * k, cy, r * k));
            prims.push(Prim::Circle(fx + fw + out - r * k, cy + pf(10.0), r * k));
        }
        // «мысли» от головы котика к облаку
        let cx1 = ((cat_x - x) as f32).clamp(fx + pf(20.0), fx + fw - pf(20.0));
        let centre = fx + fw / 2.0;
        let cx2 = cx1 + (centre - cx1).signum() * ((centre - cx1).abs() * 0.3).min(pf(8.0));
        let (y1, y2) = if top_edge {
            (fy - pf(27.0), fy - pf(16.0))
        } else {
            (fy + fh + pf(27.0), fy + fh + pf(16.0))
        };
        prims.push(Prim::Circle(cx2, y2, pf(5.0)));
        prims.push(Prim::Circle(cx1, y1, pf(3.0)));
    } else {
        prims.push(Prim::Rect(fx, fy, fw, fh, pf(12.0)));
    }
    Geo {
        w,
        h,
        x,
        y,
        rows,
        row_x: (bx + p(6), bx + bw - p(6)),
        text_x: bx + lead,
        text_r: bx + bw - p(14),
        prims,
        rise,
    }
}

/// Силуэт с мягкой тенью и тонкой рамкой.
fn background(g: &Geo, pal: &Palette, dpi: u32) -> Canvas {
    let mut c = Canvas::new(g.w, g.h, 0);
    let dy = px(2, dpi);
    for grow in [7.0, 5.0, 3.0, 1.5] {
        let m = shape_mask(&g.prims, grow * dpi as f32 / 96.0, g.w, g.h);
        c.mask(&m, 0, dy, 0x10000000);
    }
    c.mask(&shape_mask(&g.prims, 1.0, g.w, g.h), 0, 0, pal.border);
    c.mask(&shape_mask(&g.prims, 0.0, g.w, g.h), 0, 0, pal.bg);
    c
}

impl Menu {
    fn paint(&mut self) {
        let p = |v| px(v, self.dpi);
        let (pal, g) = (&self.pal, &self.geo);
        let c = &mut self.canvas;
        c.px.copy_from_slice(&self.bg.px);
        let (x0, x1) = g.row_x;
        for (i, it) in self.items.iter().enumerate() {
            let (y, h) = g.rows[i];
            if it.id == 0 {
                c.fill_rect(x0 + p(8), y + h / 2, x1 - x0 - p(16), 1, pal.border);
                continue;
            }
            let hot = self.hover == Some(i) && it.enabled;
            if hot {
                c.round_rect(x0, y + p(1), x1 - x0, h - p(2), p(9) as f32, pal.hover_strong);
            }
            if it.checked {
                c.paw((x0 + p(11)) as f32, (y + h / 2) as f32, p(11) as f32, pal.accent);
            }
            let col = if it.info { pal.text } else if !it.enabled { pal.sub } else if hot { pal.accent_hi } else { pal.text };
            let m = render(&it.label, if it.info { self.bold } else { self.font }, g.w);
            c.mask(&m, g.text_x, y + (h - m.h) / 2, col);
            if !it.hint.is_empty() {
                let m = render(&it.hint, self.small, g.w);
                c.mask(&m, g.text_r - m.w, y + (h - m.h) / 2, pal.sub);
            }
        }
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
    let font = font_face("Segoe UI Variable Text", px(13, dpi), 400, false);
    let small = font_face("Segoe UI Variable Text", px(12, dpi), 400, false);
    let bold = font_face("Segoe UI Variable Text", px(13, dpi), 600, false);
    let pal = match place {
        Place::Thought { .. } => palette(false),
        Place::At(..) => palette(light_taskbar()),
    };
    let geo = layout(&items, place, dpi, font, small);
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
            DeleteObject(font as _);
            DeleteObject(small as _);
            DeleteObject(bold as _);
            return None;
        }
        let canvas = Canvas::new(geo.w, geo.h, 0);
        let mut m = Menu {
            items,
            geo,
            dpi,
            pal,
            font,
            small,
            bold,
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
        DeleteObject(font as _);
        DeleteObject(small as _);
        DeleteObject(bold as _);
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
