//! Сборка готовой картинки: котик + подписи + полоска плана, и всплывашка.

use crate::art::Anim;
use crate::canvas::Canvas;
use crate::sprites::{meta, Sprites};
use crate::state::Display;
use crate::text::{Fonts, TextCache};

pub struct Theme {
    pub text: u32,
    pub sub: u32,
    pub accent: u32,
    pub track: u32,
    pub fill: u32,
    pub bubble_bg: u32,
    pub bubble_border: u32,
    pub zzz: u32,
}

pub fn theme(light: bool) -> Theme {
    if light {
        Theme {
            text: 0xFF1A1A1A,
            sub: 0xFF5C5C5C,
            accent: 0xFFC2410C,
            track: 0x33000000,
            fill: 0xFFD97757,
            bubble_bg: 0xF5F7F7F7,
            bubble_border: 0x22000000,
            zzz: 0xFF5A6A9A,
        }
    } else {
        Theme {
            text: 0xFFFFFFFF,
            sub: 0xFFB4B4B4,
            accent: 0xFFFFB26B,
            track: 0x40FFFFFF,
            fill: 0xFFD97757,
            bubble_bg: 0xF52B2B2B,
            bubble_border: 0x30FFFFFF,
            zzz: 0xFFD6DEFF,
        }
    }
}

/// Рост сидящего кота и ширина места под него при высоте панели `h`.
pub fn art_size(h: i32) -> (i32, i32) {
    let m = meta();
    let unit = (h * 66 / 100).max(8);
    let box_w = (m.box_w * unit + m.master_h - 1) / m.master_h;
    (unit, box_w)
}

/// Высота мордочки во всплывашке (сама всплывашка `px(56)`).
pub fn face_h(dpi: u32) -> i32 {
    px(40, dpi)
}

pub fn px(v: i32, dpi: u32) -> i32 {
    (v * dpi as i32 + 48) / 96
}

/// Буквы Z над спящим котом: всплывают и тают.
fn zzz(c: &mut Canvas, x: i32, y: i32, unit: i32, t: u32, color: u32) {
    const Z: [&str; 5] = ["#####", "...#.", "..#..", ".#...", "#####"];
    let p = (unit / 24).max(1);
    for i in 0..3u32 {
        let ph = (t + i * 8) % 24;
        if ph >= 20 {
            continue;
        }
        let k = ph as i32;
        let zx = x + k * unit / 40 + i as i32 * p;
        let zy = y - k * unit / 28;
        let cov = 255 - ph * 255 / 20;
        let s = if i == 1 { p + p / 2 } else { p };
        for (j, row) in Z.iter().enumerate() {
            for (q, ch) in row.bytes().enumerate() {
                if ch == b'#' {
                    for yy in 0..s {
                        for xx in 0..s {
                            c.blend(zx + q as i32 * s + xx, zy + j as i32 * s + yy, color, cov);
                        }
                    }
                }
            }
        }
    }
}

/// Плашка на панели задач. Фон почти прозрачный (альфа 1), чтобы по ней
/// можно было кликать, но её не было видно.
#[allow(clippy::too_many_arguments)]
pub fn widget(
    d: &Display,
    anim: Anim,
    tick: u32,
    flip: bool,
    w: i32,
    h: i32,
    light: bool,
    fonts: &Fonts,
    cache: &mut TextCache,
    sprites: &Sprites,
) -> Canvas {
    let th = theme(light);
    let dpi = fonts.dpi;
    let mut c = Canvas::new(w, h, 0x0100_0000);
    let ax = px(2, dpi);
    let ground = h - (h * 6 / 100).max(1);
    let anim = anim.resolve();
    let (frame, lift) = anim.pose(tick);
    if let Some(img) = sprites.frame(anim.key(), frame) {
        let lift = (lift * sprites.unit as f32).round() as i32;
        let y = ground + img.oy - lift;
        // отражённый кадр — зеркально и внутри места котика
        let x = if flip { ax + sprites.box_w - img.ox - img.w } else { ax + img.ox };
        if flip {
            c.image_flipped(img, x, y);
        } else {
            c.image(img, x, y);
        }
        if anim == Anim::Sleep {
            zzz(&mut c, x + img.w / 2, y - sprites.unit / 6, sprites.unit, tick, th.zzz);
        }
    }

    let tx = ax + sprites.box_w + px(3, dpi);
    let max_w = w - tx - px(2, dpi);
    if max_w < px(24, dpi) || d.line1.is_empty() {
        return c;
    }
    let gap = px(3, dpi);
    let bar_h = if d.progress.is_some() { px(3, dpi).max(2) } else { 0 };
    let (h1, h2) = {
        let m1 = cache.get(fonts, &d.line1, true, max_w).h;
        let m2 = if d.line2.is_empty() { 0 } else { cache.get(fonts, &d.line2, false, max_w).h };
        (m1, m2)
    };
    let total = h1 + h2 + if bar_h > 0 { gap + bar_h } else { 0 };
    let mut y = (h - total) / 2;
    let c1 = if d.accent { th.accent } else { th.text };
    let m1 = cache.get(fonts, &d.line1, true, max_w);
    c.mask(m1, tx, y, c1);
    y += h1;
    if h2 > 0 {
        let m2 = cache.get(fonts, &d.line2, false, max_w);
        c.mask(m2, tx, y, th.sub);
        y += h2;
    }
    if let Some((done, total)) = d.progress {
        y += gap;
        let bw = max_w.min(px(120, dpi));
        c.round_rect(tx, y, bw, bar_h, bar_h as f32 / 2.0, th.track);
        let fw = (bw as i64 * done as i64 / total.max(1) as i64) as i32;
        if fw > 0 {
            c.round_rect(tx, y, fw.max(bar_h), bar_h, bar_h as f32 / 2.0, th.fill);
        }
    }
    c
}

/// Мордочка во всплывашке.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Face {
    Happy,
    Alert,
    Sad,
}

impl Face {
    pub fn key(self) -> &'static str {
        match self {
            Face::Happy => "face_happy",
            Face::Alert => "face_alert",
            Face::Sad => "face_sad",
        }
    }
}

/// Всплывающее уведомление над панелью задач.
#[allow(clippy::too_many_arguments)]
pub fn bubble(
    title: &str,
    sub: &str,
    face: Face,
    w: i32,
    h: i32,
    light: bool,
    fonts: &Fonts,
    cache: &mut TextCache,
    sprites: &Sprites,
) -> Canvas {
    let th = theme(light);
    let dpi = fonts.dpi;
    let mut c = Canvas::new(w, h, 0);
    let r = px(8, dpi) as f32;
    c.round_rect(0, 0, w, h, r, th.bubble_border);
    c.round_rect(1, 1, w - 2, h - 2, r - 1.0, th.bubble_bg);
    c.round_rect(px(6, dpi), px(8, dpi), px(3, dpi), h - px(16, dpi), 1.5, th.fill);

    let fx = px(14, dpi);
    let mut tx = fx + px(10, dpi);
    if let Some(img) = sprites.frame(face.key(), 0) {
        c.image(img, fx, (h - img.h) / 2);
        tx += img.w;
    }
    let max_w = w - tx - px(10, dpi);
    let h1 = cache.get(fonts, title, true, max_w).h;
    let h2 = if sub.is_empty() { 0 } else { cache.get(fonts, sub, false, max_w).h };
    let mut y = (h - h1 - h2) / 2;
    let m1 = cache.get(fonts, title, true, max_w);
    c.mask(m1, tx, y, if face == Face::Happy { th.text } else { th.accent });
    y += h1;
    if h2 > 0 {
        let m2 = cache.get(fonts, sub, false, max_w);
        c.mask(m2, tx, y, th.sub);
    }
    c
}
