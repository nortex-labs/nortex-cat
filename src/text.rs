//! Растеризация текста через GDI в маску покрытия. GDI не умеет рисовать
//! с альфой, поэтому рисуем белым по чёрному (сглаживание в оттенках серого)
//! и берём яркость как прозрачность.

use crate::canvas::Mask;
use crate::win::wide;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

pub struct Fonts {
    pub bold: HFONT,
    pub regular: HFONT,
    pub dpi: u32,
}

fn make_font(px: i32, weight: i32) -> HFONT {
    font(px, weight, false)
}

/// Segoe UI нужного размера. `cleartype` — для полей ввода (рисует сам Windows).
pub fn font(px: i32, weight: i32, cleartype: bool) -> HFONT {
    font_face("Segoe UI", px, weight, cleartype)
}

/// Шрифт с заданным именем (если его нет, Windows подставит похожий).
pub fn font_face(face_name: &str, px: i32, weight: i32, cleartype: bool) -> HFONT {
    unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfHeight = -px;
        lf.lfWeight = weight;
        lf.lfCharSet = DEFAULT_CHARSET as _;
        lf.lfQuality = if cleartype { CLEARTYPE_QUALITY as _ } else { ANTIALIASED_QUALITY as _ };
        let face = wide(face_name);
        for (i, c) in face.iter().take(31).enumerate() {
            lf.lfFaceName[i] = *c;
        }
        CreateFontIndirectW(&lf)
    }
}

impl Fonts {
    pub fn new(dpi: u32) -> Fonts {
        let s = |v: i32| (v * dpi as i32 + 48) / 96;
        Fonts { bold: make_font(s(12), 600), regular: make_font(s(11), 400), dpi }
    }
}

impl Fonts {
    /// Ширина строки целиком, без обрезки.
    pub fn width(&self, s: &str, bold: bool) -> i32 {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let old = SelectObject(dc, if bold { self.bold } else { self.regular } as _);
            let mut text = wide(s);
            let len = (text.len() - 1) as i32;
            let mut rc = RECT { left: 0, top: 0, right: 100_000, bottom: 100 };
            DrawTextW(dc, text.as_mut_ptr(), len, &mut rc, FLAGS | DT_CALCRECT);
            SelectObject(dc, old);
            DeleteDC(dc);
            rc.right - rc.left
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.bold as _);
            DeleteObject(self.regular as _);
        }
    }
}

const FLAGS: u32 = DT_SINGLELINE | DT_NOPREFIX | DT_LEFT | DT_TOP;

pub fn render(s: &str, font: HFONT, max_w: i32) -> Mask {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let old_font = SelectObject(dc, font as _);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        GetTextMetricsW(dc, &mut tm);
        let h = tm.tmHeight.max(1);
        let mut text = wide(s);
        let len = (text.len() - 1) as i32;
        let mut rc = RECT { left: 0, top: 0, right: max_w, bottom: h };
        DrawTextW(dc, text.as_mut_ptr(), len, &mut rc, FLAGS | DT_CALCRECT);
        let w = (rc.right - rc.left).clamp(1, max_w.max(1));

        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB as _;
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let mut cov = vec![0u8; (w * h) as usize];
        if !bmp.is_null() && !bits.is_null() {
            let old_bmp = SelectObject(dc, bmp as _);
            std::ptr::write_bytes(bits as *mut u32, 0, (w * h) as usize);
            SetBkMode(dc, TRANSPARENT as _);
            SetTextColor(dc, 0x00FF_FFFF);
            let mut rc = RECT { left: 0, top: 0, right: w, bottom: h };
            DrawTextW(dc, text.as_mut_ptr(), len, &mut rc, FLAGS | DT_END_ELLIPSIS);
            GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
            for (c, p) in cov.iter_mut().zip(px) {
                *c = ((p >> 8) & 0xFF) as u8;
            }
            SelectObject(dc, old_bmp);
            DeleteObject(bmp as _);
        }
        SelectObject(dc, old_font);
        DeleteDC(dc);
        Mask { w, h, cov }
    }
}

/// Небольшой кеш, чтобы не растеризовать одну и ту же строку каждый кадр.
#[derive(Default)]
pub struct TextCache {
    items: Vec<(String, bool, i32, u32, Mask)>,
}

impl TextCache {
    pub fn get(&mut self, fonts: &Fonts, s: &str, bold: bool, max_w: i32) -> &Mask {
        let pos = self
            .items
            .iter()
            .position(|(k, b, m, d, _)| k == s && *b == bold && *m == max_w && *d == fonts.dpi);
        let idx = match pos {
            Some(i) => i,
            None => {
                let font = if bold { fonts.bold } else { fonts.regular };
                let mask = render(s, font, max_w);
                if self.items.len() >= 8 {
                    self.items.remove(0);
                }
                self.items.push((s.to_string(), bold, max_w, fonts.dpi, mask));
                self.items.len() - 1
            }
        };
        &self.items[idx].4
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }
}
