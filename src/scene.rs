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
    world: &World,
) -> Canvas {
    let th = theme(light);
    let dpi = fonts.dpi;
    let mut c = Canvas::new(w, h, 0x0100_0000);
    let ax = px(2, dpi);
    let ground = h - (h * 6 / 100).max(1);
    let anim = anim.resolve();
    let (frame, lift) = anim.pose(tick);
    let room = Room { x: ax as f32, w: sprites.box_w as f32, top: (ground - sprites.unit) as f32, ground: ground as f32, unit: sprites.unit as f32 };
    world_back(&mut c, world, room, light);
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
    world_front(&mut c, world, room, light);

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

// ---------------------------------------------------------------- мир котика

/// Небо над котиком: по нему видно, что на улице.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sky {
    Sun,
    Moon,
    Clouds,
    Rain,
    Downpour,
    Storm,
    Snow,
    Fog,
}

/// Мини-мир котика: небо, ветер и время для анимации (мс).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct World {
    pub sky: Option<Sky>,
    pub wind: bool,
    pub t: u32,
}

impl World {
    /// Мир движется (капли, снег, ветер) — кадры нужны чаще.
    pub fn moving(&self) -> bool {
        self.wind || matches!(self.sky, Some(Sky::Rain | Sky::Downpour | Sky::Storm | Sky::Snow | Sky::Fog))
    }
}

/// Псевдослучайное 0..1 для частицы `i` (каждый раз одно и то же).
fn rnd(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Место котика на плашке: (левый край, ширина, верх головы, земля, рост).
#[derive(Clone, Copy)]
struct Room {
    x: f32,
    w: f32,
    top: f32,
    ground: f32,
    unit: f32,
}

fn cloud(c: &mut Canvas, cx: f32, cy: f32, s: f32, body: u32, shade: u32) {
    // низ потемнее, сверху «шапки»
    c.round_rect((cx - 1.0 * s) as i32, (cy - 0.05 * s) as i32, (2.0 * s) as i32, (0.55 * s).max(2.0) as i32, 0.27 * s, shade);
    c.ellipse(cx - 0.5 * s, cy, 0.48 * s, 0.38 * s, body);
    c.ellipse(cx + 0.15 * s, cy - 0.2 * s, 0.58 * s, 0.48 * s, body);
    c.ellipse(cx + 0.7 * s, cy + 0.05 * s, 0.38 * s, 0.32 * s, body);
    c.round_rect((cx - 0.95 * s) as i32, (cy - 0.05 * s) as i32, (1.9 * s) as i32, (0.4 * s).max(2.0) as i32, 0.2 * s, body);
}

/// Где туча: центр и размер. Над головой, не на ушах.
fn cloud_at(w: &World, r: Room) -> (f32, f32, f32) {
    let drift = (w.t as f32 / 3000.0).sin() * r.unit * 0.05;
    (r.x + r.w * 0.5 + drift, r.top - r.unit * 0.1, r.unit * 0.26)
}

/// Задний план: небо, капли и ветер за котиком.
fn world_back(c: &mut Canvas, w: &World, r: Room, light: bool) {
    let t = w.t as f32;
    let u = r.unit;
    if w.wind {
        // ветер: черточки за котиком летят слева направо
        let col = if light { 0xA040_4A56 } else { 0xA0E6_ECF2 };
        let period = 1100.0;
        for i in 0..4u32 {
            let ph = ((t + rnd(i, 5) * period) % period) / period;
            let len = u * (0.2 + 0.15 * rnd(i, 6));
            let x = r.x - len + ph * (r.w + len * 2.0);
            let y = r.top + (r.ground - r.top) * (0.1 + 0.25 * i as f32);
            let fade = (1.0 - (ph * 2.0 - 1.0).abs()) * 255.0;
            let a = ((col >> 24) as f32 * fade / 255.0) as u32;
            c.round_rect(x as i32, y as i32, len as i32, 1.max((u * 0.03) as i32), 1.0, (a << 24) | (col & 0x00FF_FFFF));
        }
    }
    let Some(sky) = w.sky else { return };
    match sky {
        Sky::Sun => {
            let (cx, cy, rad) = (r.x + r.w * 0.86, r.top - u * 0.02, u * 0.13);
            let pulse = 0.5 + 0.5 * (t / 900.0).sin();
            c.ellipse(cx, cy, rad * (1.7 + 0.15 * pulse), rad * (1.7 + 0.15 * pulse), 0x30FF_C83D);
            c.ellipse(cx, cy, rad, rad, 0xFFFF_C83D);
            c.ellipse(cx - rad * 0.3, cy - rad * 0.3, rad * 0.35, rad * 0.35, 0xFFFF_E9A0);
        }
        Sky::Moon => {
            let (cx, cy, rad) = (r.x + r.w * 0.86, r.top - u * 0.02, u * 0.11);
            let (moon, crater) = if light { (0xFFE8_C860, 0xFFCF_AE45) } else { (0xFFF2_EBC8, 0xFFD9_D0AA) };
            c.ellipse(cx, cy, rad * 1.6, rad * 1.6, (0x26 << 24) | (moon & 0x00FF_FFFF));
            c.ellipse(cx, cy, rad, rad, moon);
            c.ellipse(cx + rad * 0.3, cy - rad * 0.2, rad * 0.25, rad * 0.25, crater);
            c.ellipse(cx - rad * 0.25, cy + rad * 0.35, rad * 0.18, rad * 0.18, crater);
            // звёзды мерцают
            for i in 0..3u32 {
                let a = (0.5 + 0.5 * (t / 700.0 + i as f32 * 2.1).sin()) * 255.0;
                let (sx, sy) = (r.x + r.w * (0.12 + 0.28 * i as f32), r.top - u * (0.12 - 0.07 * (i % 2) as f32));
                let col = ((a as u32) << 24) | if light { 0x00B0_9030 } else { 0x00FF_F6D8 };
                let s = (u * 0.03).max(1.0);
                c.fill_rect((sx - s) as i32, sy as i32, (2.0 * s + 1.0) as i32, 1, col);
                c.fill_rect(sx as i32, (sy - s) as i32, 1, (2.0 * s + 1.0) as i32, col);
            }
        }
        Sky::Rain | Sky::Downpour | Sky::Storm => {
            let (n, period) = match sky {
                Sky::Rain => (9u32, 650.0),
                _ => (15u32, 420.0),
            };
            let (ccx, ccy, cs) = cloud_at(w, r);
            let top = ccy + cs * 0.3;
            let slant = if w.wind { u * 0.25 } else { u * 0.04 };
            let col = if light { 0xE030_70B8 } else { 0xE09A_CCF4 };
            let len = (u * 0.12).max(3.0);
            let thick = if u >= 36.0 { 2 } else { 1 };
            for i in 0..n {
                let x0 = ccx - cs * 0.9 + cs * 1.8 * (i as f32 + rnd(i, 1)) / n as f32;
                let ph = ((t + rnd(i, 2) * period) % period) / period;
                let y = top + ph * (r.ground - top);
                let x = x0 + ph * slant;
                let dx = slant / (r.ground - top) * len;
                for k in 0..len as i32 {
                    let f = k as f32 / len;
                    for q in 0..thick {
                        c.blend((x + dx * f) as i32 + q, (y + k as f32) as i32, col, if q == 0 { 255 } else { 120 });
                    }
                }
                // брызги у земли
                if ph > 0.92 {
                    c.blend(x as i32 - 1, r.ground as i32 - 1, col, 160);
                    c.blend(x as i32 + 1, r.ground as i32 - 1, col, 160);
                }
            }
        }
        _ => {}
    }
}

/// Передний план: туча, снег, сугроб, ветер — поверх котика.
fn world_front(c: &mut Canvas, w: &World, r: Room, light: bool) {
    let t = w.t as f32;
    let u = r.unit;
    if let Some(sky) = w.sky {
        let (cx, cy, s) = cloud_at(w, r);
        match sky {
            Sky::Clouds | Sky::Rain => {
                let (body, shade) = if light { (0xFFB4_BFCB, 0xFF94_A1AF) } else { (0xFFE9_EEF3, 0xFFC2_CBD5) };
                cloud(c, cx, cy, s, body, shade);
            }
            Sky::Downpour => {
                let (body, shade) = if light { (0xFF8E_9AA8, 0xFF73_7F8D) } else { (0xFFA9_B4C0, 0xFF8A_96A4) };
                cloud(c, cx, cy, s, body, shade);
            }
            Sky::Fog => {
                // туман: мягкие полосы поверх котика, медленно плывут
                for i in 0..3u32 {
                    let y = r.top + (r.ground - r.top) * (0.15 + 0.32 * i as f32);
                    let drift = ((t / 2600.0 + i as f32 * 1.7).sin()) * r.w * 0.12;
                    let col = if light { 0x4890_99A4 } else { 0x38D8_DEE6 };
                    c.round_rect((r.x - r.w * 0.05 + drift) as i32, y as i32, (r.w * 1.1) as i32, (u * 0.1).max(3.0) as i32, u * 0.05, col);
                }
            }
            Sky::Storm => {
                // молния — короткая вспышка раз в 3,5 с
                if (w.t % 3500) < 160 {
                    let (lx, ly) = (cx + s * 0.1, cy + s * 0.2);
                    c.poly(
                        &[(lx, ly), (lx - s * 0.35, ly + s * 0.55), (lx - s * 0.05, ly + s * 0.55), (lx - s * 0.3, ly + s * 1.1), (lx + s * 0.3, ly + s * 0.4), (lx + s * 0.02, ly + s * 0.4), (lx + s * 0.2, ly)],
                        0xFFFF_E066,
                    );
                }
                cloud(c, cx, cy, s, 0xFF6E_7886, 0xFF55_5E6B);
            }
            Sky::Snow => {
                // сугроб под котиком и снежинки
                let (snow, drift_col) = if light { (0xFF9F_B6CF, 0xFFC4_D3E3) } else { (0xFFFF_FFFF, 0xE0F2_F6FA) };
                c.ellipse(r.x + r.w * 0.5, r.ground, r.w * 0.46, (u * 0.05).max(2.0), drift_col);
                let period = 2600.0;
                for i in 0..10u32 {
                    let ph = ((t + rnd(i, 3) * period) % period) / period;
                    let base = r.x + r.w * (0.05 + 0.9 * (i as f32 + rnd(i, 4)) / 10.0);
                    let sway = (t / 450.0 + i as f32).sin() * u * 0.04 + if w.wind { ph * u * 0.3 } else { 0.0 };
                    let (x, y) = (base + sway, r.top - u * 0.15 + ph * (r.ground - r.top + u * 0.15));
                    let rad = (u * if i % 3 == 0 { 0.035 } else { 0.025 }).max(1.0);
                    c.ellipse(x, y, rad, rad, snow);
                }
            }
            _ => {}
        }
    }
    if w.wind {
        // листик летит мимо котика
        let ph = (w.t % 2300) as f32 / 2300.0;
        let lx = r.x - u * 0.1 + ph * (r.w + u * 0.2);
        let ly = r.top + (r.ground - r.top) * 0.45 + (t / 180.0).sin() * u * 0.08;
        c.ellipse(lx, ly, (u * 0.06).max(1.5), (u * 0.035).max(1.0), 0xFFE0_8A3A);
    }
}
