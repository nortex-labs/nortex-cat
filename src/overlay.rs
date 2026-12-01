//! Котоглаз: прозрачная плашка с цифрами поверх всех окон.
//!
//! Клики проходят сквозь неё (WS_EX_TRANSPARENT), фокус она не забирает.
//! Стоит в выбранном углу основного монитора с отступом от края.
//! Поверх игр в эксклюзивном полноэкранном режиме Windows её не покажет,
//! в оконном режиме без рамки — покажет.

use crate::canvas::Canvas;
use crate::config::Overlay as Cfg;
use crate::scene::px;
use crate::sensors::{fmt_bytes, fmt_mhz, fmt_rate, Snapshot};
use crate::text::{font_face, render};
use crate::win::{wide, Surface};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ClaudeCatEye";

/// Уровень значения: 0 — обычно, 1 — много, 2 — опасно.
pub type Level = u8;

fn level(v: f32, warn: f32, bad: f32) -> Level {
    if v >= bad {
        2
    } else if v >= warn {
        1
    } else {
        0
    }
}

/// Строки плашки: (подпись, значение, уровень).
pub fn lines(cfg: &Cfg, s: &Snapshot) -> Vec<(String, String, Level)> {
    let mut out = Vec::new();
    for key in &cfg.items {
        match key.as_str() {
            "cpu" => {
                let mut v = format!("{:.0}%", s.cpu);
                if let Some(m) = s.cpu_mhz {
                    v += &format!("  {}", fmt_mhz(m));
                }
                out.push(("ЦП".into(), v, level(s.cpu, 70.0, 90.0)));
            }
            "ram" => {
                let pct = s.ram_pct();
                out.push(("ОЗУ".into(), format!("{:.0}%  {}", pct, fmt_bytes(s.ram_used)), level(pct, 80.0, 92.0)));
            }
            "gpu" => {
                // самая загруженная видеокарта
                if let Some(g) = s.gpus.iter().max_by(|a, b| a.load.total_cmp(&b.load)) {
                    out.push(("ГП".into(), format!("{:.0}%  {}", g.load, fmt_bytes(g.vram_used)), level(g.load, 80.0, 95.0)));
                }
            }
            "gputemp" => {
                if let Some(g) = s.gpus.iter().find(|g| g.nvidia) {
                    match g.temp {
                        Some(t) => {
                            let mut v = format!("{:.0}°", t);
                            if let Some(p) = g.power {
                                v += &format!("  {:.0} Вт", p);
                            }
                            out.push(("ГП t°".into(), v, level(t, 80.0, 87.0)));
                        }
                        None => out.push(("ГП t°".into(), "спит".into(), 0)),
                    }
                }
            }
            "temp" => {
                if let Some(t) = s.temp {
                    out.push(("Ноут t°".into(), format!("{:.0}°", t), level(t, 80.0, 90.0)));
                }
            }
            "net" => out.push(("Сеть".into(), format!("↓{}  ↑{}", fmt_rate(s.net_down), fmt_rate(s.net_up)), 0)),
            "fps" => {
                use crate::fps::Fps;
                let (v, lv) = match s.fps {
                    Fps::Rate(f) => (format!("{:.0}", f), 0),
                    Fps::Idle => ("—".to_string(), 0),
                    Fps::Off => ("нет прав".to_string(), 1),
                };
                out.push(("FPS".into(), v, lv));
            }
            "disk" => out.push((
                "Диск".into(),
                format!("{:.0}%  {}", s.disk_active, fmt_rate(s.disk_read + s.disk_write)),
                level(s.disk_active, 80.0, 95.0),
            )),
            "battery" => {
                if let Some(b) = &s.battery {
                    let mut v = format!("{}%", b.percent);
                    match b.rate_w {
                        Some(r) if r.abs() >= 0.5 => v += &format!("  {}{:.0} Вт", if r > 0.0 { "+" } else { "−" }, r.abs()),
                        _ if b.on_ac => v += "  сеть",
                        _ => {}
                    }
                    let lv = if b.on_ac { 0 } else { 2 - level(b.percent as f32, 15.0, 30.0) };
                    out.push(("Бат".into(), v, lv));
                }
            }
            "clock" => out.push(("Время".into(), clock(), 0)),
            _ => {}
        }
    }
    out
}

fn clock() -> String {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

const BG: u32 = 0xB4141210;
const LABEL: u32 = 0xFFB9AEA5;
const VALUE: u32 = 0xFFFFFFFF;
const WARN: u32 = 0xFFFFC857;
const BAD: u32 = 0xFFFF6B5B;

/// Рисует плашку. Пустая картинка 1×1, если показывать нечего.
pub fn paint(cfg: &Cfg, s: &Snapshot, dpi: u32) -> Canvas {
    let rows = lines(cfg, s);
    if rows.is_empty() {
        return Canvas::new(1, 1, 0);
    }
    let size = if cfg.big { 15 } else { 12 };
    let lf = font_face("Segoe UI Variable Text", px(size, dpi), 400, false);
    let vf = font_face("Segoe UI Variable Text", px(size, dpi), 600, false);
    let p = |v: i32| px(v, dpi);
    let masks: Vec<_> = rows.iter().map(|(l, v, lv)| (render(l, lf, 2000), render(v, vf, 2000), *lv)).collect();
    unsafe {
        DeleteObject(lf as _);
        DeleteObject(vf as _);
    }
    let (padx, pady, gap) = (p(9), p(6), p(6));
    let lh = masks.iter().map(|(l, v, _)| l.h.max(v.h)).max().unwrap_or(1);
    let color = |lv: Level| match lv {
        2 => BAD,
        1 => WARN,
        _ => VALUE,
    };
    if cfg.row {
        let sep = p(14);
        let w: i32 = padx * 2 + masks.iter().map(|(l, v, _)| l.w + gap + v.w).sum::<i32>() + sep * (masks.len() as i32 - 1);
        let h = pady * 2 + lh;
        let mut c = Canvas::new(w, h, 0);
        c.round_rect(0, 0, w, h, p(8) as f32, BG);
        let mut x = padx;
        for (l, v, lv) in &masks {
            c.mask(l, x, pady + (lh - l.h) / 2, LABEL);
            x += l.w + gap;
            c.mask(v, x, pady + (lh - v.h) / 2, color(*lv));
            x += v.w + sep;
        }
        c
    } else {
        let lw = masks.iter().map(|(l, _, _)| l.w).max().unwrap_or(0);
        let vw = masks.iter().map(|(_, v, _)| v.w).max().unwrap_or(0);
        let w = padx * 2 + lw + gap + vw;
        let step = lh + p(1);
        let h = pady * 2 + step * masks.len() as i32 - p(1);
        let mut c = Canvas::new(w, h, 0);
        c.round_rect(0, 0, w, h, p(8) as f32, BG);
        for (i, (l, v, lv)) in masks.iter().enumerate() {
            let y = pady + i as i32 * step;
            c.mask(l, padx, y + (lh - l.h) / 2, LABEL);
            c.mask(v, padx + lw + gap, y + (lh - v.h) / 2, color(*lv));
        }
        c
    }
}

/// Левый верхний угол плашки размера (w, h) в прямоугольнике экрана.
pub fn place(cfg: &Cfg, screen: RECT, w: i32, h: i32, dpi: u32) -> (i32, i32) {
    let (dx, dy) = (px(cfg.dx, dpi), px(cfg.dy, dpi));
    let x = if cfg.corner.is_multiple_of(2) { screen.left + dx } else { screen.right - w - dx };
    let y = if cfg.corner < 2 { screen.top + dy } else { screen.bottom - h - dy };
    (x.clamp(screen.left, (screen.right - w).max(screen.left)), y.clamp(screen.top, (screen.bottom - h).max(screen.top)))
}

// ---------------------------------------------------------------- окно

struct Eye {
    hwnd: HWND,
    surface: Option<Surface>,
}

thread_local! {
    static EYE: RefCell<Option<Eye>> = const { RefCell::new(None) };
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn primary() -> (RECT, u32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let rect = if GetMonitorInfoW(mon, &mut mi) != 0 {
            mi.rcMonitor
        } else {
            RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) }
        };
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (rect, dx.max(96))
    }
}

/// Показывает плашку со свежими цифрами или прячет, если она выключена.
pub fn update(cfg: &Cfg, s: &Snapshot) {
    if !cfg.on || cfg.items.is_empty() {
        hide();
        return;
    }
    let (screen, dpi) = primary();
    let c = paint(cfg, s, dpi);
    if c.w <= 1 {
        hide();
        return;
    }
    let (x, y) = place(cfg, screen, c.w, c.h, dpi);
    EYE.with(|e| {
        let mut e = e.borrow_mut();
        if e.is_none() {
            let hwnd = create();
            if hwnd.is_null() {
                return;
            }
            *e = Some(Eye { hwnd, surface: None });
        }
        let eye = e.as_mut().unwrap();
        if eye.surface.as_ref().is_none_or(|s| s.w != c.w || s.h != c.h) {
            eye.surface = Surface::new(c.w, c.h);
        }
        if let Some(sf) = &mut eye.surface {
            sf.load(&c);
            sf.present(eye.hwnd, x, y, 255);
        }
        unsafe {
            ShowWindow(eye.hwnd, SW_SHOWNOACTIVATE);
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            SetWindowPos(eye.hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
        }
    });
}

pub fn hide() {
    if let Some(e) = EYE.with(|e| e.borrow_mut().take()) {
        unsafe { DestroyWindow(e.hwnd) };
    }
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
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: cls.as_ptr(),
        };
        RegisterClassW(&wc);
        let title = wide("Котоглаз");
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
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
    use crate::sensors::{Battery, Gpu};

    fn snap() -> Snapshot {
        Snapshot {
            cpu: 93.0,
            cpu_mhz: Some(2900.0),
            ram_used: 8 << 30,
            ram_total: 16 << 30,
            gpus: vec![
                Gpu { name: "AMD".into(), load: 4.0, ..Default::default() },
                Gpu { name: "NVIDIA".into(), nvidia: true, load: 60.0, temp: Some(82.0), power: Some(41.0), ..Default::default() },
            ],
            battery: Some(Battery { percent: 12, on_ac: false, rate_w: Some(-14.0), ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn lines_follow_settings() {
        let mut cfg = Cfg { items: vec!["cpu".into(), "gpu".into(), "gputemp".into(), "battery".into()], ..Default::default() };
        let l = lines(&cfg, &snap());
        assert_eq!(l[0], ("ЦП".to_string(), "93%  2,9 ГГц".to_string(), 2));
        assert_eq!(l[1].1, "60%  0 КБ", "самая загруженная видеокарта");
        assert_eq!(l[2], ("ГП t°".to_string(), "82°  41 Вт".to_string(), 1));
        assert_eq!(l[3], ("Бат".to_string(), "12%  −14 Вт".to_string(), 2));
        cfg.items = vec!["temp".into()];
        assert!(lines(&cfg, &snap()).is_empty(), "нет датчика — нет строки");
    }

    #[test]
    fn corners() {
        let scr = RECT { left: 0, top: 0, right: 1000, bottom: 800 };
        let mut cfg = Cfg { dx: 10, dy: 20, ..Default::default() };
        let at = |cfg: &Cfg| place(cfg, scr, 100, 50, 96);
        cfg.corner = 0;
        assert_eq!(at(&cfg), (10, 20));
        cfg.corner = 1;
        assert_eq!(at(&cfg), (890, 20));
        cfg.corner = 3;
        assert_eq!(at(&cfg), (890, 730));
        cfg.dx = 5000;
        assert_eq!(at(&cfg).0, 0, "не уезжает за экран");
    }
}
