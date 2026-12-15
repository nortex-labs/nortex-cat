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
    /// Неон события: радость — зелёный, тревога — жёлтый, беда — красный.
    pub fn color(self, light: bool) -> u32 {
        let c: u32 = match self {
            Face::Happy => 0xFF3D_D68C,
            Face::Alert => 0xFFFF_B547,
            Face::Sad => 0xFFFF_5C5C,
        };
        if !light {
            return c;
        }
        let k = |v: u32| (v as f32 * 0.68).round() as u32;
        0xFF00_0000 | (k((c >> 16) & 0xFF) << 16) | (k((c >> 8) & 0xFF) << 8) | k(c & 0xFF)
    }

    pub fn key(self) -> &'static str {
        match self {
            Face::Happy => "face_happy",
            Face::Alert => "face_alert",
            Face::Sad => "face_sad",
        }
    }
}

/// Ширина кнопки в облачке (без отступа справа).
pub fn bubble_button_w(label: &str, fonts: &Fonts) -> i32 {
    fonts.width(label, true) + px(28, fonts.dpi)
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
    button: Option<&str>,
) -> Canvas {
    let th = theme(light);
    let dpi = fonts.dpi;
    let mut c = Canvas::new(w, h, 0);
    // как карточки «Кошкина дома»: тёмная, тонкая рамка, неоновая черта цвета события
    let (bg, border, text_col, sub_col) = if light {
        (0xFAFF_FFFF, 0xFFD9_DDE3, 0xFF0D_0E11, 0xFF55_5A64)
    } else {
        (0xF512_1418, 0xFF26_2A31, 0xFFE9_EAEE, 0xFF8A_8E98)
    };
    let tone = face.color(light);
    let rgb = tone & 0x00FF_FFFF;
    let r = px(12, dpi) as f32;
    c.round_rect(0, 0, w, h, r, border);
    c.round_rect(1, 1, w - 2, h - 2, r - 1.0, bg);
    let (lx, ly, lw, lh) = (px(7, dpi), px(12, dpi), px(3, dpi), h - px(24, dpi));
    c.glow(lx, ly, lw, lh, 1.5, px(4, dpi), rgb | 0x6600_0000);
    c.round_rect(lx, ly, lw, lh, 1.5, tone);
    // кнопка справа («Отмена»): неоновая рамка, нажимается вся правая часть
    let w = if let Some(label) = button {
        let bw = bubble_button_w(label, fonts);
        let bh = px(28, dpi);
        let bx = w - bw - px(12, dpi);
        let by = (h - bh) / 2;
        let br = bh as f32 / 2.0;
        c.round_rect(bx, by, bw, bh, br, rgb | 0x1F00_0000);
        c.round_stroke(bx, by, bw, bh, br, 1.0, rgb | 0x9900_0000);
        let m = cache.get(fonts, label, true, bw);
        let (mw, mh) = (m.w, m.h);
        c.mask(cache.get(fonts, label, true, bw), bx + (bw - mw) / 2, by + (bh - mh) / 2, tone);
        bx
    } else {
        w
    };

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
    c.mask(m1, tx, y, if face == Face::Happy { text_col } else { tone });
    y += h1;
    if h2 > 0 {
        let m2 = cache.get(fonts, sub, false, max_w);
        c.mask(m2, tx, y, sub_col);
    }
    let _ = th;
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

/// Мини-мир котика: небо, ветер, время для анимации (мс) и «кот на клавиатуре».
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct World {
    pub sky: Option<Sky>,
    pub wind: bool,
    pub t: u32,
    /// Компьютер не засыпает: котик лежит на клавиатуре.
    pub awake: bool,
}

impl World {
    /// Котик просто сидит, а на улице дождь — сидит под зонтиком.
    pub fn dress(&self, anim: Anim) -> Anim {
        match (anim, self.sky) {
            (Anim::Idle, Some(Sky::Rain | Sky::Downpour | Sky::Storm)) => Anim::Rainy,
            _ => anim,
        }
    }

    /// Мир движется (капли, снег, ветер) — кадры нужны чаще.
    pub fn moving(&self) -> bool {
        self.wind || matches!(self.sky, Some(Sky::Rain | Sky::Downpour | Sky::Storm | Sky::Snow | Sky::Fog | Sky::Clouds | Sky::Sun))
    }

    /// Летят частицы (капли, снег, ветер) — нужна плавность.
    pub fn busy(&self) -> bool {
        self.wind || matches!(self.sky, Some(Sky::Rain | Sky::Downpour | Sky::Storm | Sky::Snow))
    }

    /// Сила ветра сейчас, 0..1: порывы накатывают и стихают.
    pub fn gust(&self) -> f32 {
        if !self.wind {
            return 0.0;
        }
        let t = self.t;
        let g = 0.42 + 0.34 * wave(t, 6100, 0.0) + 0.22 * wave(t, 2300, 0.31) + 0.1 * wave(t, 870, 0.67);
        g.clamp(0.0, 1.0).powf(1.4)
    }
}

/// Доля 0..1 внутри периода (мс) со сдвигом 0..1. Считается в целых числах:
/// время в мс велико, и в f32 оно огрублялось до десятков мс — движение дёргалось.
fn cyc(t: u32, period: u32, shift: f32) -> f32 {
    let p = period.max(1);
    let off = (shift.rem_euclid(1.0) * p as f32) as u32 % p;
    ((t % p + off) % p) as f32 / p as f32
}

/// Плавная волна −1..1 с периодом в мс.
fn wave(t: u32, period: u32, shift: f32) -> f32 {
    (cyc(t, period, shift) * std::f32::consts::TAU).sin()
}

/// Псевдослучайное 0..1 для частицы `i` (каждый раз одно и то же).
fn rnd(i: u32, salt: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Цвет с другой прозрачностью (0..1 от его собственной).
fn alpha(col: u32, k: f32) -> u32 {
    let a = ((col >> 24) as f32 * k.clamp(0.0, 1.0)) as u32;
    (a << 24) | (col & 0x00FF_FFFF)
}

/// Отрезок с прозрачностью от `a0` у начала до `a1` у конца.
fn streak(c: &mut Canvas, (x0, y0): (f32, f32), (x1, y1): (f32, f32), col: u32, a0: f32, a1: f32, thick: i32) {
    let n = (x1 - x0).abs().max((y1 - y0).abs()).ceil().max(1.0) as i32;
    for k in 0..=n {
        let f = k as f32 / n as f32;
        let (x, y) = (x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
        let a = ((a0 + (a1 - a0) * f) * 255.0) as u32;
        for q in 0..thick {
            c.blend(x.round() as i32 + q, y.round() as i32, col, if q == 0 { a } else { a / 2 });
        }
    }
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

/// Туча: клубы «дышат», ветер вытягивает её и срывает с края клочья.
fn cloud(c: &mut Canvas, w: &World, cx: f32, cy: f32, s: f32, body: u32, shade: u32) {
    let t = w.t;
    let g = w.gust();
    let b = |i: u32| 1.0 + 0.08 * wave(t, 2300 + i * 770, i as f32 * 0.29);
    let stretch = 1.0 + 0.12 * g;
    // клочья с подветренного края: отрываются и тают
    if g > 0.15 {
        for i in 0..2u32 {
            let ph = cyc(t, 1500 + i * 400, i as f32 * 0.5);
            let (x, y) = (cx + s * (0.9 + ph * 1.1), cy + s * (0.05 - 0.15 * i as f32) + wave(t, 900, i as f32 * 0.4) * s * 0.05);
            let rad = s * (0.22 - 0.12 * ph);
            c.ellipse(x, y, rad * 1.3, rad, alpha(body, (1.0 - ph) * g.min(1.0) * 0.9));
        }
    }
    c.round_rect((cx - 1.0 * s) as i32, (cy - 0.05 * s) as i32, (2.0 * s * stretch) as i32, (0.55 * s).max(2.0) as i32, 0.27 * s, shade);
    c.ellipse(cx - 0.5 * s, cy, 0.48 * s * b(0), 0.38 * s * b(0), body);
    c.ellipse(cx + 0.15 * s, cy - 0.2 * s + wave(t, 3100, 0.5) * s * 0.04, 0.58 * s * b(1), 0.48 * s * b(1), body);
    c.ellipse(cx + 0.7 * s * stretch, cy + 0.05 * s, 0.38 * s * b(2), 0.32 * s * b(2), body);
    c.round_rect((cx - 0.95 * s) as i32, (cy - 0.05 * s) as i32, (1.9 * s * stretch) as i32, (0.4 * s).max(2.0) as i32, 0.2 * s, body);
}

/// Где туча: центр и размер. В правом верхнем углу, где солнце, — голову и
/// уши не закрывает; плывёт и качается, ветер сносит её чуть вправо.
fn cloud_at(w: &World, r: Room) -> (f32, f32, f32) {
    let u = r.unit;
    let drift = wave(w.t, 9000, 0.0) * u * 0.03 + w.gust() * u * 0.04;
    let bob = wave(w.t, 4100, 0.2) * u * 0.015;
    (r.x + r.w * 0.8 + drift, r.top + u * 0.02 + bob, u * 0.15)
}

/// Вспышка молнии сейчас: (номер вспышки, яркость 0..1). Не по часам, а вразнобой,
/// иногда двойная.
fn lightning(t: u32) -> Option<(u32, f32)> {
    let period = 4200;
    let k = t / period;
    if rnd(k, 9) < 0.3 {
        return None;
    }
    let ph = t % period;
    let start = (rnd(k, 10) * 2500.0) as u32;
    let d = ph.checked_sub(start)?;
    match d {
        0..=90 => Some((k, 1.0)),
        170..=230 if rnd(k, 11) > 0.4 => Some((k, 0.7)),
        _ => None,
    }
}

/// Задний план: небо, ветер и дальние капли — за котиком.
fn world_back(c: &mut Canvas, w: &World, r: Room, light: bool) {
    let t = w.t;
    let u = r.unit;
    let g = w.gust();
    if w.wind {
        // ветер: волнистые струи летят слева направо; в порыв — больше, длиннее, ярче
        let col = if light { 0xB040_4A56 } else { 0xB0E6_ECF2 };
        for i in 0..6u32 {
            let vis = (g * 1.5 - rnd(i, 7) * 0.7).clamp(0.0, 1.0);
            if vis <= 0.02 {
                continue;
            }
            let ph = cyc(t, 800 + (rnd(i, 5) * 600.0) as u32, rnd(i, 6));
            let len = u * (0.18 + 0.32 * g + 0.1 * rnd(i, 8));
            let x = r.x - len + ph * (r.w + len * 2.0);
            let y = r.top + (r.ground - r.top) * (0.05 + 0.85 * rnd(i, 9));
            let fade = 1.0 - (ph * 2.0 - 1.0).abs();
            let n = len.max(2.0) as i32;
            for k in 0..n {
                let f = k as f32 / n as f32;
                let yy = y + (f * 6.3 + cyc(t, 700, rnd(i, 4)) * 6.3).sin() * u * 0.025 * (0.5 + g);
                let a = (f * std::f32::consts::PI).sin() * fade * vis;
                c.blend((x + k as f32) as i32, yy.round() as i32, col, (a * 255.0) as u32);
            }
        }
    }
    let Some(sky) = w.sky else { return };
    match sky {
        Sky::Sun => {
            let (cx, cy, rad) = (r.x + r.w * 0.86, r.top - u * 0.02, u * 0.13);
            let pulse = 0.5 + 0.5 * wave(t, 5600, 0.0);
            c.ellipse(cx, cy, rad * (1.7 + 0.2 * pulse), rad * (1.7 + 0.2 * pulse), 0x30FF_C83D);
            // лучи медленно поворачиваются и мерцают
            let turn = cyc(t, 16000, 0.0) * std::f32::consts::TAU;
            for i in 0..8u32 {
                let a = turn + i as f32 * std::f32::consts::TAU / 8.0;
                let len = rad * (0.35 + 0.15 * wave(t, 1800, i as f32 / 8.0));
                let (s0, s1) = (rad * 1.3, rad * 1.3 + len);
                streak(c, (cx + a.cos() * s0, cy + a.sin() * s0), (cx + a.cos() * s1, cy + a.sin() * s1), 0xFFFF_C83D, 0.8, 0.2, 1);
            }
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
                let a = (0.5 + 0.5 * wave(t, 4400, i as f32 * 0.33)) * 255.0;
                let (sx, sy) = (r.x + r.w * (0.12 + 0.28 * i as f32), r.top - u * (0.12 - 0.07 * (i % 2) as f32));
                let col = ((a as u32) << 24) | if light { 0x00B0_9030 } else { 0x00FF_F6D8 };
                let s = (u * 0.03).max(1.0);
                c.fill_rect((sx - s) as i32, sy as i32, (2.0 * s + 1.0) as i32, 1, col);
                c.fill_rect(sx as i32, (sy - s) as i32, 1, (2.0 * s + 1.0) as i32, col);
            }
        }
        Sky::Rain | Sky::Downpour | Sky::Storm | Sky::Clouds => {
            if sky != Sky::Clouds {
                rain(c, w, r, light);
            }
            let (cx, cy, s) = cloud_at(w, r);
            let flash = if sky == Sky::Storm { lightning(t) } else { None };
            if let Some((k, a)) = flash {
                // молния каждый раз своя
                let (lx, ly) = (cx + s * (0.4 * rnd(k, 12) - 0.1), cy + s * 0.2);
                let m = if rnd(k, 13) > 0.5 { 1.0 } else { -1.0 };
                c.poly(
                    &[(lx, ly), (lx - m * s * 0.35, ly + s * 0.55), (lx - m * s * 0.05, ly + s * 0.55), (lx - m * s * 0.3, ly + s * 1.1), (lx + m * s * 0.3, ly + s * 0.4), (lx + m * s * 0.02, ly + s * 0.4), (lx + m * s * 0.2, ly)],
                    alpha(0xFFFF_E066, a),
                );
            }
            let (body, shade) = match sky {
                // туча подсвечивается изнутри во вспышку
                Sky::Storm if flash.is_some() => (0xFFB8_C0D0, 0xFF8A_94A6),
                Sky::Storm => (0xFF6E_7886, 0xFF55_5E6B),
                Sky::Downpour if light => (0xFF8E_9AA8, 0xFF73_7F8D),
                Sky::Downpour => (0xFFA9_B4C0, 0xFF8A_96A4),
                _ if light => (0xFFB4_BFCB, 0xFF94_A1AF),
                _ => (0xFFE9_EEF3, 0xFFC2_CBD5),
            };
            cloud(c, w, cx, cy, s, body, shade);
        }
        Sky::Snow => snow(c, w, r, light, false),
        _ => {}
    }
}

/// Дождь: капли падают с разной скоростью, ветер их клонит, у земли — брызги
/// и круги. Все капли за котиком: мордочку не закрывают.
fn rain(c: &mut Canvas, w: &World, r: Room, light: bool) {
    let t = w.t;
    let u = r.unit;
    let g = w.gust();
    let (n, base) = match w.sky {
        Some(Sky::Rain) => (11u32, 700.0),
        _ => (18u32, 460.0),
    };
    let top = r.top - u * 0.1;
    let fall_h = (r.ground - top).max(1.0);
    let slant = u * (0.05 + 0.5 * g);
    let col = if light { 0xFF30_70B8 } else { 0xFF9A_CCF4 };
    for i in 0..n {
        let near = i % 3 == 0;
        let speed = 0.8 + 0.4 * rnd(i, 3);
        let ph = cyc(t, (base / speed) as u32, rnd(i, 2));
        let x0 = r.x + r.w * (-0.05 + 1.1 * (i as f32 + rnd(i, 1)) / n as f32);
        // 80% — полёт, остальное — брызги
        const FALL: f32 = 0.8;
        let (land_x, ground) = (x0 + slant, r.ground);
        if ph < FALL {
            let f = ph / FALL;
            let f = f * (0.7 + 0.3 * f); // чуть разгоняется
            let (x, y) = (x0 + f * slant, top + f * fall_h);
            let len = u * (0.09 + 0.06 * speed) * if near { 1.3 } else { 1.0 };
            let k = slant / fall_h;
            let tail = (x - k * len, y - len);
            let a = if near { 0.95 } else { 0.6 };
            streak(c, tail, (x, y), col, a * 0.15, a, if near && u >= 30.0 { 2 } else { 1 });
        } else {
            let s = (ph - FALL) / (1.0 - FALL);
            let fade = 1.0 - s;
            // круг расходится по земле
            let rx = u * (0.03 + 0.08 * s);
            c.ellipse(land_x, ground - 0.5, rx, (u * 0.012).max(0.8), alpha(col, fade * 0.45));
            // две брызги подпрыгивают в стороны (по ветру — дальше)
            for side in [-1.0f32, 1.0] {
                let dx = side * u * 0.07 * s * (1.0 + if side > 0.0 { g } else { 0.0 });
                let dy = (s * std::f32::consts::PI).sin() * u * 0.07;
                c.blend((land_x + dx).round() as i32, (ground - 1.0 - dy).round() as i32, col, (fade * 230.0) as u32);
            }
        }
    }
}

/// Снег: снежинки кружат, в порыв их сносит; ближние крупнее и ярче,
/// иногда искрятся.
fn snow(c: &mut Canvas, w: &World, r: Room, light: bool, front: bool) {
    let t = w.t;
    let u = r.unit;
    let g = w.gust();
    let col = if light { 0xFF8F_A9C6 } else { 0xFFFF_FFFF };
    for i in 0..18u32 {
        if (i % 3 == 0) != front {
            continue;
        }
        let near = i % 3 == 0;
        let period = (2400.0 * (0.8 + 0.6 * rnd(i, 3)) * if near { 1.0 } else { 1.6 }) as u32;
        let ph = cyc(t, period, rnd(i, 7));
        let base = r.x + r.w * (-0.1 + 1.2 * (i as f32 + rnd(i, 4)) / 18.0);
        // кружит: два колебания разной длины
        let swirl = wave(t, 1500 + (rnd(i, 5) * 1300.0) as u32, rnd(i, 6)) * u * (0.04 + 0.05 * rnd(i, 8))
            + wave(t, 5200, rnd(i, 9)) * u * 0.03;
        let blown = (ph - 0.3) * u * 1.0 * g;
        let (x, y) = (base + swirl + blown, r.top - u * 0.2 + ph * (r.ground - r.top + u * 0.2));
        let fade = (ph * 8.0).min(1.0) * ((1.0 - ph) * 12.0).min(1.0);
        let rad = (u * if near { 0.04 } else { 0.022 }).max(if near { 1.2 } else { 0.8 });
        let k = if near { 1.0 } else { 0.7 };
        c.ellipse(x, y, rad, rad, alpha(col, fade * k));
        // искорка
        if near && wave(t, 900 + i * 37, rnd(i, 2)) > 0.85 {
            let s = rad * 2.2;
            streak(c, (x - s, y), (x + s, y), col, 0.0, 0.0, 1);
            streak(c, (x - s, y), (x, y), col, 0.0, fade * 0.8, 1);
            streak(c, (x, y), (x + s, y), col, fade * 0.8, 0.0, 1);
            streak(c, (x, y - s), (x, y), col, 0.0, fade * 0.8, 1);
            streak(c, (x, y), (x, y + s), col, fade * 0.8, 0.0, 1);
        }
    }
}

/// Передний план: ближний снег, туман, ветер — поверх котика.
fn world_front(c: &mut Canvas, w: &World, r: Room, light: bool) {
    let t = w.t;
    let u = r.unit;
    if let Some(sky) = w.sky {
        match sky {
            Sky::Fog => {
                // туман: мягкие полосы поверх котика, медленно плывут
                for i in 0..3u32 {
                    let y = r.top + (r.ground - r.top) * (0.15 + 0.32 * i as f32) + wave(t, 7000, i as f32 * 0.3) * u * 0.03;
                    let drift = wave(t, 16000, i as f32 * 0.27) * r.w * 0.12;
                    let col = if light { 0x4890_99A4 } else { 0x38D8_DEE6 };
                    c.round_rect((r.x - r.w * 0.05 + drift) as i32, y as i32, (r.w * 1.1) as i32, (u * 0.1).max(3.0) as i32, u * 0.05, col);
                }
            }
            Sky::Snow => {
                // сугроб под котиком и ближние снежинки
                let drift_col = if light { 0xFFC4_D3E3 } else { 0xE0F2_F6FA };
                c.ellipse(r.x + r.w * 0.5, r.ground, r.w * 0.46, (u * 0.05).max(2.0), drift_col);
                snow(c, w, r, light, true);
            }
            _ => {}
        }
    }
    if w.wind {
        // листик: в порыв летит выше, кувыркается; в затишье его почти не видно
        let g = w.gust();
        let ph = cyc(t, 2300, 0.0);
        let lx = r.x - u * 0.1 + ph * (r.w + u * 0.2);
        let ly = r.top + (r.ground - r.top) * (0.55 - 0.25 * g) + wave(t, 1100, 0.0) * u * (0.05 + 0.1 * g);
        let flip = wave(t, 520, 0.0).abs().max(0.25);
        let a = (0.25 + g).min(1.0);
        c.ellipse(lx, ly, (u * 0.06 * flip).max(1.0), (u * 0.035).max(1.0), alpha(0xFFE0_8A3A, a));
    }
    if w.awake {
        keyboard(c, w, r, light);
    }
}

/// Кот на клавиатуре: клавиатурка под лапами и зелёный огонёк «не сплю».
fn keyboard(c: &mut Canvas, w: &World, r: Room, light: bool) {
    let u = r.unit;
    let (kw, kh) = (u * 0.66, (u * 0.15).max(5.0));
    let (kx, ky) = (r.x + r.w * 0.5 - kw / 2.0, r.ground - kh + 1.0);
    let (body, key) = if light { (0xFF4B_515B, 0xFFC9_CED6) } else { (0xFF2E_3239, 0xFF9A_A2AE) };
    c.round_rect(kx as i32, ky as i32, kw as i32, kh as i32, (kh * 0.3).max(1.0), body);
    // два ряда клавиш
    let (cols, kpad) = (7, (kh * 0.18).max(1.0));
    let cell = (kw - 2.0 * kpad) / cols as f32;
    let rowh = ((kh - 3.0 * kpad) / 2.0).max(1.0);
    for row in 0..2 {
        for i in 0..cols {
            let x = kx + kpad + i as f32 * cell;
            let y = ky + kpad + row as f32 * (rowh + kpad);
            c.fill_rect(x.round() as i32, y.round() as i32, (cell - 1.0).max(1.0) as i32, rowh as i32, key);
        }
    }
    // огонёк мигает спокойно, как у спящего ноутбука — только наоборот
    let glow = 0.55 + 0.45 * wave(w.t, 2000, 0.0);
    let (lx, ly, lr) = (kx + kw - kpad * 1.5, ky - (u * 0.05).max(2.0), (u * 0.035).max(1.5));
    c.ellipse(lx, ly, lr * 2.2, lr * 2.2, alpha(0x6038_D86A, glow));
    c.ellipse(lx, ly, lr, lr, 0xFF38_D86A);
}
