//! Замерший экран: пипетка цвета и рамка для «Текста с экрана».
//!
//! По сочетанию экран замирает (снимок). Пипетка: у курсора лупа с пикселями и
//! кодом цвета; клик, Enter или Пробел — цвет взят, стрелки — на пиксель.
//! Рамка: экран темнеет, обводишь мышью нужное — кусок снимка уходит в
//! распознавание. Esc, правый клик или Alt+Tab — отмена. Окно своё, в
//! отдельном потоке: котик в это время живёт как обычно.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::canvas::Canvas;
use crate::win::wide;

/// Экран уже замер.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Ответ котику, wParam: `PICKED | 0xRRGGBB` — цвет; `AREA` — текст в коробке
/// `Result<String, String>` в lParam; 0 — отмена.
pub const PICKED: usize = 1 << 24;
pub const AREA: usize = 1 << 25;

/// Сколько пикселей видно в лупе по стороне.
const CELLS: i32 = 11;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Color,
    Area,
}

/// Что взяли с экрана.
pub enum Got {
    Color(u32),
    /// Кусок снимка: ширина, высота, пиксели 0x00RRGGBB построчно.
    Area(i32, i32, Vec<u32>),
}

/// `#3A7BD5`.
pub fn hex(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFF_FFFF)
}

/// `58, 123, 213`.
pub fn rgb_text(rgb: u32) -> String {
    format!("{}, {}, {}", (rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF)
}

/// Заморозить экран. Ответ придёт окну `hwnd` сообщением `msg`.
pub fn start(hwnd: HWND, msg: u32, mode: Mode) {
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    let (to, m) = (hwnd as isize, msg);
    std::thread::spawn(move || {
        let r = run(mode);
        BUSY.store(false, Ordering::Relaxed);
        let (wp, lp) = match r {
            Some(Got::Color(c)) => (PICKED | c as usize, 0),
            Some(Got::Area(w, h, px)) => (AREA, Box::into_raw(Box::new(crate::ocr::read(&px, w, h))) as isize),
            None => (0, 0),
        };
        unsafe { PostMessageW(to as HWND, m, wp, lp) };
    });
}

/// Снимок экрана (DIB, чтобы читать пиксели).
struct Bits {
    dc: HDC,
    bmp: HBITMAP,
    bits: *mut u32,
}

impl Bits {
    fn new(w: i32, h: i32) -> Option<Bits> {
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB as _;
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            SelectObject(dc, bmp as _);
            Some(Bits { dc, bmp, bits: bits as *mut u32 })
        }
    }
}

impl Drop for Bits {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bmp as _);
        }
    }
}

struct Shot {
    /// Левый верхний угол всех экранов.
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    img: Bits,
    /// Затемнённая копия — фон для рамки.
    dim: Option<Bits>,
}

impl Shot {
    fn take(dim: bool) -> Option<Shot> {
        unsafe {
            let x0 = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let y0 = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            if w <= 0 || h <= 0 {
                return None;
            }
            let img = Bits::new(w, h)?;
            let screen = GetDC(std::ptr::null_mut());
            BitBlt(img.dc, 0, 0, w, h, screen, x0, y0, SRCCOPY | CAPTUREBLT);
            GdiFlush();
            ReleaseDC(std::ptr::null_mut(), screen);
            let dim = if dim {
                let d = Bits::new(w, h)?;
                let n = (w * h) as usize;
                let src = std::slice::from_raw_parts(img.bits, n);
                let dst = std::slice::from_raw_parts_mut(d.bits, n);
                for (o, p) in dst.iter_mut().zip(src) {
                    // ~45% яркости, чуть в синеву
                    *o = (((p >> 16 & 0xFF) * 110 / 255) << 16) | (((p >> 8 & 0xFF) * 112 / 255) << 8) | ((p & 0xFF) * 125 / 255 + 8);
                }
                Some(d)
            } else {
                None
            };
            Some(Shot { x0, y0, w, h, img, dim })
        }
    }

    /// Цвет точки экрана (координаты экрана), None — за краем.
    fn at(&self, sx: i32, sy: i32) -> Option<u32> {
        let (x, y) = (sx - self.x0, sy - self.y0);
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        Some(unsafe { *self.img.bits.add((y * self.w + x) as usize) } & 0xFF_FFFF)
    }

    /// Кусок снимка (координаты окна).
    fn crop(&self, r: RECT) -> (i32, i32, Vec<u32>) {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let mut out = Vec::with_capacity((w * h) as usize);
        for y in r.top..r.bottom {
            for x in r.left..r.right {
                out.push(unsafe { *self.img.bits.add((y * self.w + x) as usize) } & 0xFF_FFFF);
            }
        }
        (w, h, out)
    }
}

struct St {
    mode: Mode,
    shot: Shot,
    /// Где сейчас нарисована подсказка или лупа (координаты окна).
    panel: RECT,
    /// Рамка: откуда тянут (координаты окна) и где сейчас.
    from: Option<POINT>,
    sel: RECT,
    result: Option<Got>,
    done: bool,
    was_active: bool,
    /// Где курсор (координаты экрана).
    cur: POINT,
}

const EMPTY: RECT = RECT { left: 0, top: 0, right: 0, bottom: 0 };

thread_local! {
    static ST: RefCell<Option<St>> = const { RefCell::new(None) };
}

/// Заморозить экран и ждать: что взяли или None.
pub fn run(mode: Mode) -> Option<Got> {
    let shot = Shot::take(mode == Mode::Area)?;
    let (x0, y0, w, h) = (shot.x0, shot.y0, shot.w, shot.h);
    ST.with(|s| *s.borrow_mut() = Some(St { mode, shot, panel: EMPTY, from: None, sel: EMPTY, result: None, done: false, was_active: false, cur: POINT { x: 0, y: 0 } }));
    unsafe {
        let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let cls = wide("NortexCatPick");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: hinst,
            lpszClassName: cls.as_ptr(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_CROSS),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        let title = wide(if mode == Mode::Color { "Пипетка" } else { "Текст с экрана" });
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            x0,
            y0,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            ST.with(|s| s.borrow_mut().take());
            return None;
        }
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        move_to(hwnd, pt.x, pt.y);
        // забыли открытым — само закроется через минуту
        SetTimer(hwnd, 1, 60_000, None);
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
            if ST.with(|s| s.borrow().as_ref().is_none_or(|s| s.done)) {
                break;
            }
        }
        DestroyWindow(hwnd);
    }
    ST.with(|s| s.borrow_mut().take()).and_then(|s| s.result)
}

fn finish(pick: bool) {
    ST.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            let pt = s.cur;
            if pick {
                s.result = match s.mode {
                    Mode::Color => s.shot.at(pt.x, pt.y).map(Got::Color),
                    Mode::Area => {
                        let (w, h, px) = s.shot.crop(s.sel);
                        (w >= 4 && h >= 4).then_some(Got::Area(w, h, px))
                    }
                };
            }
            s.done = true;
        }
    });
    unsafe {
        ReleaseCapture();
        PostThreadMessageW(windows_sys::Win32::System::Threading::GetCurrentThreadId(), WM_NULL, 0, 0)
    };
}

/// Масштаб монитора под точкой и его прямоугольник.
fn dpi_at(x: i32, y: i32) -> (u32, RECT) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        (dx.max(96), mi.rcMonitor)
    }
}

fn sc(v: i32, dpi: u32) -> i32 {
    (v * dpi as i32 + 48) / 96
}

fn loupe_size(dpi: u32) -> (i32, i32, i32) {
    let cell = sc(11, dpi);
    let w = CELLS * cell + sc(16, dpi);
    (w, w + sc(46, dpi), cell)
}

const HINT: &str = "Обведи текст рамкой · Esc — отмена";

fn hint_size(dpi: u32) -> (i32, i32) {
    (sc(300, dpi), sc(40, dpi))
}

/// Курсор в точке экрана (sx, sy): лупа переезжает к нему, рамка тянется.
fn move_to(hwnd: HWND, sx: i32, sy: i32) {
    let (dpi, mon) = dpi_at(sx, sy);
    ST.with(|s| {
        let mut b = s.borrow_mut();
        let Some(s) = b.as_mut() else { return };
        s.cur = POINT { x: sx, y: sy };
        let r = match s.mode {
            Mode::Color => {
                let (pw, ph, _) = loupe_size(dpi);
                let off = sc(24, dpi);
                // справа снизу от курсора, у края экрана — с другой стороны
                let mut x = sx + off;
                let mut y = sy + off;
                if x + pw > mon.right {
                    x = sx - off - pw;
                }
                if y + ph > mon.bottom {
                    y = sy - off - ph;
                }
                RECT { left: x, top: y, right: x + pw, bottom: y + ph }
            }
            Mode::Area => {
                // подсказка сверху по центру монитора с курсором
                let (pw, ph) = hint_size(dpi);
                let x = (mon.left + mon.right - pw) / 2;
                let y = mon.top + sc(24, dpi);
                RECT { left: x, top: y, right: x + pw, bottom: y + ph }
            }
        };
        let r = RECT { left: r.left - s.shot.x0, top: r.top - s.shot.y0, right: r.right - s.shot.x0, bottom: r.bottom - s.shot.y0 };
        unsafe {
            if s.mode == Mode::Color || !same(&r, &s.panel) {
                InvalidateRect(hwnd, &s.panel, 0);
                InvalidateRect(hwnd, &r, 0);
            }
            s.panel = r;
            if let Some(f) = s.from {
                let (cx, cy) = (sx - s.shot.x0, sy - s.shot.y0);
                let sel = RECT { left: f.x.min(cx), top: f.y.min(cy), right: f.x.max(cx) + 1, bottom: f.y.max(cy) + 1 };
                let sel = RECT { left: sel.left.max(0), top: sel.top.max(0), right: sel.right.min(s.shot.w), bottom: sel.bottom.min(s.shot.h) };
                let pad = sc(4, dpi);
                for x in [s.sel, sel] {
                    let g = RECT { left: x.left - pad, top: x.top - pad, right: x.right + pad, bottom: x.bottom + pad };
                    InvalidateRect(hwnd, &g, 0);
                }
                s.sel = sel;
            }
        }
    });
}

fn same(a: &RECT, b: &RECT) -> bool {
    a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
}

/// Лупа: пиксели вокруг курсора, цвет, код.
fn draw_loupe(s: &St, sx: i32, sy: i32) -> Canvas {
    let (dpi, _) = dpi_at(sx, sy);
    let (pw, ph, cell) = loupe_size(dpi);
    let p = |v: i32| sc(v, dpi);
    let mut c = Canvas::new(pw, ph, 0);
    c.round_rect(0, 0, pw, ph, p(10) as f32, 0xFF1E_2128);
    let pad = p(8);
    let half = CELLS / 2;
    for j in 0..CELLS {
        for i in 0..CELLS {
            let col = s.shot.at(sx + i - half, sy + j - half).map_or(0xFF30_333A, |v| 0xFF00_0000 | v);
            c.fill_rect(pad + i * cell, pad + j * cell, cell, cell, col);
        }
    }
    // сетка, чтобы видеть отдельные пиксели
    for k in 0..=CELLS {
        c.fill_rect(pad + k * cell, pad, 1, CELLS * cell, 0x30FF_FFFF);
        c.fill_rect(pad, pad + k * cell, CELLS * cell, 1, 0x30FF_FFFF);
    }
    // рамка вокруг центрального пикселя: чёрная и белая — видна на любом фоне
    let (cx, cy) = (pad + half * cell, pad + half * cell);
    for (o, col) in [(-2, 0xFF00_0000), (-1, 0xFFFF_FFFF)] {
        let (x, y, w) = (cx + o, cy + o, cell - 2 * o);
        c.fill_rect(x, y, w, 1, col);
        c.fill_rect(x, y + w - 1, w, 1, col);
        c.fill_rect(x, y, 1, w, col);
        c.fill_rect(x + w - 1, y, 1, w, col);
    }
    let rgb = s.shot.at(sx, sy).unwrap_or(0);
    let ty = pad + CELLS * cell + p(8);
    c.round_rect(pad, ty, p(30), p(30), p(6) as f32, 0xFF00_0000 | rgb);
    let big = crate::text::font(p(15), 700, false);
    let small = crate::text::font(p(11), 400, false);
    let m = crate::text::render(&hex(rgb), big, pw);
    c.mask(&m, pad + p(38), ty - p(2), 0xFFFF_FFFF);
    let m = crate::text::render(&rgb_text(rgb), small, pw);
    c.mask(&m, pad + p(38), ty + p(16), 0xFFA8_AEB8);
    unsafe {
        DeleteObject(big as _);
        DeleteObject(small as _);
    }
    c
}

/// Подсказка над рамкой.
fn draw_hint(sx: i32, sy: i32) -> Canvas {
    let (dpi, _) = dpi_at(sx, sy);
    let (pw, ph) = hint_size(dpi);
    let mut c = Canvas::new(pw, ph, 0);
    c.round_rect(0, 0, pw, ph, (ph / 2) as f32, 0xF01E_2128);
    c.paw(sc(22, dpi) as f32, (ph / 2) as f32, sc(9, dpi) as f32, 0xFFFF_B347);
    let f = crate::text::font(sc(13, dpi), 600, false);
    let m = crate::text::render(HINT, f, pw - sc(48, dpi));
    c.mask(&m, sc(38, dpi), (ph - m.h) / 2, 0xFFFF_FFFF);
    unsafe { DeleteObject(f as _) };
    c
}

/// Рисует картинку из Canvas поверх снимка (уголки прозрачные).
unsafe fn put(hdc: HDC, s: &St, c: &Canvas, at: RECT, dimmed: bool) {
    let (w, h) = (c.w, c.h);
    let base = if dimmed { s.shot.dim.as_ref().unwrap_or(&s.shot.img) } else { &s.shot.img };
    let mut out = vec![0u32; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let (bx, by) = (at.left + x, at.top + y);
            let under = if bx >= 0 && by >= 0 && bx < s.shot.w && by < s.shot.h { *base.bits.add((by * s.shot.w + bx) as usize) } else { 0 };
            let src = c.px[(y * w + x) as usize];
            let a = src >> 24;
            let mix = |sh: u32| {
                let sv = (src >> sh) & 0xFF;
                let dv = (under >> sh) & 0xFF;
                (sv + (dv * (255 - a) + 127) / 255).min(255) << sh
            };
            out[(y * w + x) as usize] = mix(16) | mix(8) | mix(0);
        }
    }
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB as _;
    SetDIBitsToDevice(hdc, at.left, at.top, w as u32, h as u32, 0, 0, 0, h as u32, out.as_ptr() as _, &bi, DIB_RGB_COLORS);
}

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        ST.with(|s| {
            let b = s.borrow();
            let Some(s) = b.as_ref() else { return };
            let pt = s.cur;
            let r = ps.rcPaint;
            let bg = s.shot.dim.as_ref().unwrap_or(&s.shot.img);
            BitBlt(hdc, r.left, r.top, r.right - r.left, r.bottom - r.top, bg.dc, r.left, r.top, SRCCOPY);
            let sel = s.sel;
            if s.mode == Mode::Area && sel.right > sel.left {
                // внутри рамки — как есть, вокруг — оранжевая рамка котика
                BitBlt(hdc, sel.left, sel.top, sel.right - sel.left, sel.bottom - sel.top, s.shot.img.dc, sel.left, sel.top, SRCCOPY);
                let br = CreateSolidBrush(0x0047_B3FF);
                let t = sc(2, dpi_at(pt.x, pt.y).0);
                for e in [
                    RECT { left: sel.left - t, top: sel.top - t, right: sel.right + t, bottom: sel.top },
                    RECT { left: sel.left - t, top: sel.bottom, right: sel.right + t, bottom: sel.bottom + t },
                    RECT { left: sel.left - t, top: sel.top, right: sel.left, bottom: sel.bottom },
                    RECT { left: sel.right, top: sel.top, right: sel.right + t, bottom: sel.bottom },
                ] {
                    FillRect(hdc, &e, br);
                }
                DeleteObject(br as _);
            }
            let pr = s.panel;
            if pr.right > pr.left {
                let c = match s.mode {
                    Mode::Color => draw_loupe(s, pt.x, pt.y),
                    Mode::Area => draw_hint(pt.x, pt.y),
                };
                put(hdc, s, &c, pr, s.mode == Mode::Area);
            }
        });
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mode = ST.with(|s| s.borrow().as_ref().map(|s| s.mode));
    // точка экрана из координат окна в сообщении мыши
    let at = || {
        let (x0, y0) = ST.with(|s| s.borrow().as_ref().map_or((0, 0), |s| (s.shot.x0, s.shot.y0)));
        ((lp & 0xFFFF) as i16 as i32 + x0, (lp >> 16 & 0xFFFF) as i16 as i32 + y0)
    };
    match msg {
        WM_PAINT => {
            paint(hwnd);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => {
            let (x, y) = at();
            move_to(hwnd, x, y);
            return 0;
        }
        WM_LBUTTONDOWN if mode == Some(Mode::Area) => {
            let (x, y) = ((lp & 0xFFFF) as i16 as i32, (lp >> 16 & 0xFFFF) as i16 as i32);
            ST.with(|s| {
                if let Some(s) = s.borrow_mut().as_mut() {
                    s.from = Some(POINT { x, y });
                    s.sel = RECT { left: x, top: y, right: x + 1, bottom: y + 1 };
                }
            });
            SetCapture(hwnd);
            return 0;
        }
        WM_LBUTTONUP if mode == Some(Mode::Area) => {
            let (x, y) = at();
            move_to(hwnd, x, y);
            let small = ST.with(|s| s.borrow().as_ref().is_none_or(|s| s.sel.right - s.sel.left < 4 || s.sel.bottom - s.sel.top < 4));
            if small {
                // просто щёлкнули — рамки нет, ждём дальше
                ReleaseCapture();
                ST.with(|s| {
                    if let Some(s) = s.borrow_mut().as_mut() {
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        s.from = None;
                        s.sel = EMPTY;
                    }
                });
            } else {
                finish(true);
            }
            return 0;
        }
        WM_LBUTTONDOWN => {
            let (x, y) = at();
            move_to(hwnd, x, y);
            finish(true);
            return 0;
        }
        WM_RBUTTONDOWN => {
            finish(false);
            return 0;
        }
        WM_KEYDOWN => {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            match wp as u16 {
                VK_ESCAPE => finish(false),
                VK_RETURN | VK_SPACE if mode == Some(Mode::Color) => finish(true),
                VK_LEFT => _ = SetCursorPos(pt.x - 1, pt.y),
                VK_RIGHT => _ = SetCursorPos(pt.x + 1, pt.y),
                VK_UP => _ = SetCursorPos(pt.x, pt.y - 1),
                VK_DOWN => _ = SetCursorPos(pt.x, pt.y + 1),
                _ => {}
            }
            return 0;
        }
        WM_ACTIVATE => {
            // ушли в другое окно (Alt+Tab) — закрываемся
            let active = (wp & 0xFFFF) as u32 != WA_INACTIVE;
            let was = ST.with(|s| {
                s.borrow_mut().as_mut().map(|s| {
                    let was = s.was_active;
                    s.was_active |= active;
                    was
                })
            });
            if !active && was == Some(true) {
                finish(false);
            }
        }
        WM_TIMER => {
            finish(false);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_text() {
        assert_eq!(hex(0x3A7BD5), "#3A7BD5");
        assert_eq!(hex(0xFF00_0A0B), "#000A0B");
        assert_eq!(rgb_text(0x3A7BD5), "58, 123, 213");
    }
}
