//! Пипетка: взять цвет с экрана.
//!
//! По сочетанию экран замирает (снимок), у курсора — лупа с пикселями и кодом
//! цвета. Клик, Enter или Пробел — цвет взят, Esc или правый клик — отмена.
//! Стрелки двигают курсор на один пиксель. Окно своё, в отдельном потоке:
//! котик в это время живёт как обычно.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::canvas::Canvas;
use crate::win::wide;

/// Пипетка уже открыта.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Ответ котику: wParam — `PICKED | 0xRRGGBB` или 0 (отмена).
pub const PICKED: usize = 1 << 24;

/// Сколько пикселей видно в лупе по стороне.
const CELLS: i32 = 11;

/// `#3A7BD5`.
pub fn hex(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0xFF_FFFF)
}

/// `58, 123, 213`.
pub fn rgb_text(rgb: u32) -> String {
    format!("{}, {}, {}", (rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF)
}

/// Открыть пипетку. Ответ придёт окну `hwnd` сообщением `msg`.
pub fn start(hwnd: HWND, msg: u32) {
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    let (to, m) = (hwnd as isize, msg);
    std::thread::spawn(move || {
        let r = run();
        BUSY.store(false, Ordering::Relaxed);
        unsafe { PostMessageW(to as HWND, m, r.map_or(0, |c| PICKED | c as usize), 0) };
    });
}

struct Shot {
    /// Левый верхний угол всех экранов.
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    dc: HDC,
    bmp: HBITMAP,
    bits: *const u32,
}

impl Shot {
    fn take() -> Option<Shot> {
        unsafe {
            let x0 = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let y0 = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            if w <= 0 || h <= 0 {
                return None;
            }
            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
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
                ReleaseDC(std::ptr::null_mut(), screen);
                return None;
            }
            SelectObject(dc, bmp as _);
            BitBlt(dc, 0, 0, w, h, screen, x0, y0, SRCCOPY | CAPTUREBLT);
            GdiFlush();
            ReleaseDC(std::ptr::null_mut(), screen);
            Some(Shot { x0, y0, w, h, dc, bmp, bits: bits as *const u32 })
        }
    }

    /// Цвет точки экрана (координаты экрана), None — за краем.
    fn at(&self, sx: i32, sy: i32) -> Option<u32> {
        let (x, y) = (sx - self.x0, sy - self.y0);
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return None;
        }
        Some(unsafe { *self.bits.add((y * self.w + x) as usize) } & 0xFF_FFFF)
    }
}

impl Drop for Shot {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bmp as _);
        }
    }
}

struct St {
    shot: Shot,
    /// Где сейчас нарисована лупа (координаты окна).
    panel: RECT,
    result: Option<u32>,
    done: bool,
    was_active: bool,
}

thread_local! {
    static ST: RefCell<Option<St>> = const { RefCell::new(None) };
}

pub fn run() -> Option<u32> {
    let shot = Shot::take()?;
    let (x0, y0, w, h) = (shot.x0, shot.y0, shot.w, shot.h);
    ST.with(|s| *s.borrow_mut() = Some(St { shot, panel: RECT { left: 0, top: 0, right: 0, bottom: 0 }, result: None, done: false, was_active: false }));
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
        let title = wide("Пипетка");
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
        // забыли открытой — сама закроется через минуту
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
    let mut pt = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut pt) };
    ST.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            if pick {
                s.result = s.shot.at(pt.x, pt.y);
            }
            s.done = true;
        }
    });
    unsafe { PostThreadMessageW(windows_sys::Win32::System::Threading::GetCurrentThreadId(), WM_NULL, 0, 0) };
}

/// Масштаб монитора под точкой.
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

fn panel_size(dpi: u32) -> (i32, i32, i32) {
    let p = |v: i32| (v * dpi as i32 + 48) / 96;
    let cell = p(11);
    let w = CELLS * cell + p(16);
    (w, w + p(46), cell)
}

/// Курсор в точке экрана (sx, sy): лупа переезжает к нему.
fn move_to(hwnd: HWND, sx: i32, sy: i32) {
    let (dpi, mon) = dpi_at(sx, sy);
    let (pw, ph, _) = panel_size(dpi);
    let off = (24 * dpi as i32) / 96;
    // справа снизу от курсора, у края экрана — с другой стороны
    let mut x = sx + off;
    let mut y = sy + off;
    if x + pw > mon.right {
        x = sx - off - pw;
    }
    if y + ph > mon.bottom {
        y = sy - off - ph;
    }
    ST.with(|s| {
        let mut b = s.borrow_mut();
        let Some(s) = b.as_mut() else { return };
        let r = RECT { left: x - s.shot.x0, top: y - s.shot.y0, right: x - s.shot.x0 + pw, bottom: y - s.shot.y0 + ph };
        unsafe {
            InvalidateRect(hwnd, &s.panel, 0);
            InvalidateRect(hwnd, &r, 0);
        }
        s.panel = r;
    });
}

/// Рисует лупу: пиксели вокруг курсора, цвет, код.
fn draw_panel(s: &St, sx: i32, sy: i32) -> Canvas {
    let (dpi, _) = dpi_at(sx, sy);
    let (pw, ph, cell) = panel_size(dpi);
    let p = |v: i32| (v * dpi as i32 + 48) / 96;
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
    c.round_rect(pad, ty, p(30), 1, 0.0, 0x40FF_FFFF);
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

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        ST.with(|s| {
            let b = s.borrow();
            let Some(s) = b.as_ref() else { return };
            let r = ps.rcPaint;
            BitBlt(hdc, r.left, r.top, r.right - r.left, r.bottom - r.top, s.shot.dc, r.left, r.top, SRCCOPY);
            let pr = s.panel;
            let (w, h) = (pr.right - pr.left, pr.bottom - pr.top);
            if w <= 0 || h <= 0 {
                return;
            }
            let c = draw_panel(s, pt.x, pt.y);
            // лупа поверх снимка: уголки прозрачные
            let mut out = vec![0u32; (w * h) as usize];
            for y in 0..h.min(c.h) {
                for x in 0..w.min(c.w) {
                    let under = s.shot.at(pr.left + x + s.shot.x0, pr.top + y + s.shot.y0).unwrap_or(0);
                    let src = c.px[(y * c.w + x) as usize];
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
            SetDIBitsToDevice(hdc, pr.left, pr.top, w as u32, h as u32, 0, 0, 0, h as u32, out.as_ptr() as _, &bi, DIB_RGB_COLORS);
        });
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEMOVE => {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            move_to(hwnd, pt.x, pt.y);
            return 0;
        }
        WM_LBUTTONDOWN => {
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
                VK_RETURN | VK_SPACE => finish(true),
                VK_LEFT => _ = SetCursorPos(pt.x - 1, pt.y),
                VK_RIGHT => _ = SetCursorPos(pt.x + 1, pt.y),
                VK_UP => _ = SetCursorPos(pt.x, pt.y - 1),
                VK_DOWN => _ = SetCursorPos(pt.x, pt.y + 1),
                _ => {}
            }
            return 0;
        }
        WM_ACTIVATE => {
            // ушли в другое окно (Alt+Tab) — пипетка закрывается
            let active = (wp & 0xFFFF) as u32 != WA_INACTIVE;
            let was = ST.with(|s| s.borrow_mut().as_mut().map(|s| {
                let was = s.was_active;
                s.was_active |= active;
                was
            }));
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
