//! Плашка «Плеера» на панели задач: обложка, название, исполнитель, ← ⏯ →.
//!
//! Где стоит — на выбор (страница «Плеер»): слева на панели (правее виджетов,
//! левее значков), правее значков, рядом с котиком или где поставили мышью.
//! Котика не закрывает. Пять стилей: «Котик» (рамка, оранжевая полоска,
//! ушки — как облачко котика), «Стекло», «Капсула», «Неон», «Мини».
//! Длинное название бежит строкой (только пока играет).
//! Визуализатор (`viz.rs`) между названием и кнопками: «Полоски», «Спектр», «Волна».
//! Наведёшь — над плашкой карточка: обложка крупно, время песни, громкость.
//! Колесо над плашкой — громкость той программы, что играет (или всей системы).
//! Ничего не играет — плашка остаётся (можно снова включить музыку),
//! а через 15 минут без музыки и любых звуков прячется до следующей песни.

use crate::canvas::{Canvas, Mask};
use crate::config::Player as Cfg;
use crate::player::{self, Cmd, Track};
use crate::scene::px;
use crate::sprites::Img;
use crate::text::{font_face, render};
use crate::viz;
use crate::win::{wide, Surface};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::DeleteObject;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "NortexCatPlayer";
const CARD_CLASS: &str = "NortexCatPlayerCard";
const T_MSG: usize = 1;
const T_SCROLL: usize = 2;
const T_HOVER: usize = 3;
const T_CARD: usize = 4;
/// Мышь ушла с плашки или карточки: спрятать карточку, если не перешла на другую.
const T_LEAVE: usize = 5;
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Ширина: узкая, обычная, широкая (логические пиксели).
const WIDTHS: [i32; 3] = [230, 300, 380];
/// Бегущая строка: пауза в начале (с), скорость (лог. пикселей в секунду), промежуток.
const SCROLL_WAIT: f32 = 2.5;
const SCROLL_SPEED: f32 = 28.0;
const SCROLL_GAP: i32 = 36;
/// Оранжевый котика (полоска облачка, кнопка ⏯).
const ORANGE: u32 = 0xFFD97757;
const ORANGE_HOT: u32 = 0xFFE88E6E;

/// Стили плашки (номер — `Cfg::style`).
pub const STYLES: [(&str, &str); 5] = [
    ("Котик", "рамка, полоска и ушки, как облачко котика"),
    ("Стекло", "полупрозрачная, как кнопки Windows"),
    ("Капсула", "тёмная таблетка, круглая обложка"),
    ("Неон", "оранжевый контур и подсветка"),
    ("Мини", "без фона: только обложка, название и кнопки"),
];

static CFG: Mutex<Option<Cfg>> = Mutex::new(None);

/// Настройки плеера (котик сообщает при запуске и после каждой смены).
pub fn set_cfg(c: &Cfg) {
    *CFG.lock().unwrap_or_else(|e| e.into_inner()) = Some(c.clone());
    refresh();
}

fn cfg() -> Cfg {
    CFG.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

/// Сколько ждать в тишине, прежде чем спрятаться (None — не прятать).
fn quiet(c: &Cfg) -> Option<Duration> {
    match c.quiet {
        1 => None,
        2 => Some(Duration::from_secs(60)),
        _ => Some(Duration::from_secs(15 * 60)),
    }
}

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

/// Зоны, куда можно встать: (левее значков, правее значков).
fn zones(b: &Bar, pad: i32) -> (Option<(i32, i32)>, Option<(i32, i32)>) {
    match b.icons {
        Some((lo, hi, left_end)) => (Some((left_end.unwrap_or(b.left) + pad, lo - pad)), Some((hi + pad, b.tray_left - pad))),
        None => (b.start_left.map(|s| (b.left + pad, s - pad)), None),
    }
}

/// Зона без котика: бо́льшая часть рядом с ним.
fn without_cat((lo, hi): (i32, i32), (cx, cw): (i32, i32), pad: i32) -> (i32, i32) {
    if cw > 0 && cx < hi && cx + cw > lo {
        let a = (lo, cx - pad);
        let c = (cx + cw + pad, hi);
        if a.1 - a.0 >= c.1 - c.0 {
            a
        } else {
            c
        }
    } else {
        (lo, hi)
    }
}

/// Куда встать: (x, ширина). None — места нет.
/// `place`: 0 — слева, 1 — правее значков, 2 — рядом с котиком, 3 — в `own_x`.
pub fn spot_x(b: &Bar, cat: (i32, i32), want: i32, min: i32, pad: i32, place: u8, own_x: i32) -> Option<(i32, i32)> {
    let (left, right) = zones(b, pad);
    match place {
        3 => {
            let hi = b.tray_left - pad;
            let w = want.min(hi - b.left);
            (w >= min).then(|| (own_x.clamp(b.left, hi - w), w))
        }
        2 => {
            // слева от котика, в той же зоне
            let zone = [left, right].into_iter().flatten().find(|z| cat.0 >= z.0 && cat.0 <= z.1 + pad);
            match zone {
                Some((lo, _)) if cat.0 - pad - lo >= min => {
                    let w = want.min(cat.0 - pad - lo);
                    Some((cat.0 - pad - w, w))
                }
                _ => spot_x(b, cat, want, min, pad, 0, own_x),
            }
        }
        _ => {
            let order = if place == 1 { [right, left] } else { [left, right] };
            order.into_iter().flatten().map(|z| without_cat(z, cat, pad)).find(|(lo, hi)| hi - lo >= min).map(|(lo, hi)| (lo, want.min(hi - lo)))
        }
    }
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
    /// Отступ панели сверху и снизу (там же ушки).
    m: i32,
    cs: i32,
    cx: i32,
    cy: i32,
    bw: i32,
    /// Левый край кнопок (без кнопок — правый край текста).
    b0: i32,
}

fn geo(w: i32, h: i32, dpi: u32, style: u8, buttons: bool) -> Geo {
    let p = |v| px(v, dpi);
    let m = p(5);
    let ph = h - 2 * m;
    let cs = (ph - p(8)).max(p(16));
    let bw = p(28);
    let cx = match style {
        0 => p(11),
        2 => m + p(1),
        _ => p(6),
    };
    let b0 = if buttons { w - p(if style == 2 { 8 } else { 4 }) - 3 * bw } else { w - p(4) };
    Geo { m, cs, cx, cy: (h - cs) / 2, bw, b0 }
}

pub fn hit(x: i32, w: i32, h: i32, dpi: u32, c: &Cfg) -> Hit {
    let g = geo(w, h, dpi, c.style, c.buttons);
    if !c.buttons || x < g.b0 {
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
    border: u32,
    hover: u32,
    text: u32,
    sub: u32,
    off: u32,
    accent: u32,
}

fn colors(light: bool) -> Colors {
    let th = crate::scene::theme(light);
    if light {
        Colors { panel: 0x1A000000, border: 0x30000000, hover: 0x18000000, text: th.text, sub: th.sub, off: 0x50000000, accent: th.accent }
    } else {
        Colors { panel: 0x1EFFFFFF, border: 0x38FFFFFF, hover: 0x22FFFFFF, text: th.text, sub: th.sub, off: 0x60FFFFFF, accent: th.accent }
    }
}

/// Обложка нужного размера со скруглёнными углами (`r` = половина — круг).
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

/// Сдвиг бегущей строки через `t` секунд после начала песни:
/// стоит `SCROLL_WAIT`, потом едет по кругу и снова стоит в начале.
pub fn marquee(t: f32, text_w: i32, gap: i32, speed: f32) -> i32 {
    let lap = (text_w + gap) as f32;
    let cycle = SCROLL_WAIT + lap / speed;
    let t = t % cycle;
    if t < SCROLL_WAIT {
        0
    } else {
        ((t - SCROLL_WAIT) * speed).min(lap) as i32
    }
}

/// Текст в полосе [x0, x1) с мягкими краями.
#[allow(clippy::too_many_arguments)]
fn mask_clip(c: &mut Canvas, m: &Mask, x: i32, y: i32, col: u32, x0: i32, x1: i32, fade: i32) {
    for yy in 0..m.h {
        for xx in 0..m.w {
            let px_x = x + xx;
            if px_x < x0 || px_x >= x1 {
                continue;
            }
            let cov = m.cov[(yy * m.w + xx) as usize] as i32;
            if cov == 0 {
                continue;
            }
            let edge = (px_x - x0).min(x1 - 1 - px_x);
            let k = if fade > 0 && edge < fade { (edge * 255 / fade).max(0) } else { 255 };
            c.blend(px_x, y + yy, col, (cov * k / 255) as u32);
        }
    }
}

/// Готовые надписи: растеризуем строку один раз, а не каждый кадр бегущей строки.
#[derive(Default)]
pub struct Masks(Vec<(String, i32, i32, i32, Mask)>);

impl Masks {
    fn get(&mut self, s: &str, size: i32, weight: i32, max_w: i32) -> &Mask {
        if let Some(i) = self.0.iter().position(|(t, sz, wg, mw, _)| t == s && *sz == size && *wg == weight && *mw == max_w) {
            return &self.0[i].4;
        }
        if self.0.len() >= 16 {
            self.0.remove(0);
        }
        let f = font_face("Segoe UI Variable Text", size, weight, false);
        let m = render(s, f, max_w);
        unsafe { DeleteObject(f as _) };
        self.0.push((s.to_string(), size, weight, max_w, m));
        &self.0.last().unwrap().4
    }
}

/// Что рисовать кроме самой песни.
struct Look<'a> {
    light: bool,
    hover: Option<Hit>,
    msg: Option<&'a str>,
    cover: Option<&'a Img>,
    /// Сколько секунд идёт эта песня на плашке (для бегущей строки).
    since: f32,
    cfg: &'a Cfg,
    /// Визуализатор: режим, что рисовать, цвет.
    viz: Option<(u8, viz::Data<'a>, u32)>,
}

/// Кошачьи ушки над краем: внешний треугольник и оранжевая серединка.
fn ears(c: &mut Canvas, x: i32, base: i32, dpi: u32, outer: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, b) = (x as f32, base as f32);
    for ex in [x, x + p(15.0)] {
        c.poly(&[(ex, b + p(1.0)), (ex + p(10.0), b + p(1.0)), (ex + p(2.0), b - p(7.5))], outer);
        c.poly(&[(ex + p(2.4), b), (ex + p(6.4), b), (ex + p(2.8), b - p(4.2))], ORANGE);
    }
}

/// Делает прямоугольник со скруглением прозрачным (под полупрозрачный фон).
fn clear_round(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, r: f32) {
    for yy in 0..h {
        for xx in 0..w {
            let (px_x, px_y) = (x + xx, y + yy);
            if px_x < 0 || px_y < 0 || px_x >= c.w || px_y >= c.h {
                continue;
            }
            let dx = if (xx as f32) < r { r - xx as f32 - 0.5 } else if (xx as f32) > w as f32 - r { xx as f32 + 0.5 - (w as f32 - r) } else { 0.0 };
            let dy = if (yy as f32) < r { r - yy as f32 - 0.5 } else if (yy as f32) > h as f32 - r { yy as f32 + 0.5 - (h as f32 - r) } else { 0.0 };
            if dx > 0.0 && dy > 0.0 && (dx * dx + dy * dy).sqrt() > r - 0.5 {
                continue;
            }
            c.px[(px_y * c.w + px_x) as usize] = 0;
        }
    }
}

/// Скругление обложки в этом стиле.
fn cover_r(style: u8, cs: i32, dpi: u32) -> f32 {
    if style == 2 {
        cs as f32 / 2.0
    } else {
        px(5, dpi) as f32
    }
}

/// Рисует плашку. Второе — надо ли перерисовывать для бегущей строки.
fn paint(t: &Track, w: i32, h: i32, dpi: u32, look: &Look, masks: &mut Masks) -> (Canvas, bool) {
    let p = |v| px(v, dpi);
    let st = look.cfg.style;
    let g = geo(w, h, dpi, st, look.cfg.buttons);
    let col = colors(look.light);
    let th = crate::scene::theme(look.light);
    let mut c = Canvas::new(w, h, 0);
    let ph = h - 2 * g.m;
    // фон: у каждого стиля свой; пиксели фона не бывают совсем прозрачными — иначе мышь «проваливается»
    match st {
        0 => {
            ears(&mut c, g.cx + g.cs / 2 - p(12), g.m + 1, dpi, if look.light { 0x60000000 } else { 0x70FFFFFF });
            let r = p(7) as f32;
            c.round_rect(0, g.m, w, ph, r, col.border);
            clear_round(&mut c, 1, g.m + 1, w - 2, ph - 2, r - 1.0);
            c.round_rect(1, g.m + 1, w - 2, ph - 2, r - 1.0, col.panel);
            c.round_rect(p(4), g.m + p(7), p(3), ph - p(14), 1.5, ORANGE);
        }
        1 => c.round_rect(0, g.m, w, ph, p(6) as f32, col.panel),
        2 => {
            c.round_rect(0, g.m, w, ph, ph as f32 / 2.0, th.bubble_border);
            c.round_rect(1, g.m + 1, w - 2, ph - 2, ph as f32 / 2.0 - 1.0, th.bubble_bg | 0xFF00_0000);
        }
        3 => {
            let r = p(8) as f32;
            c.round_rect(0, g.m, w, ph, r, 0x30D97757);
            c.round_rect(1, g.m + 1, w - 2, ph - 2, r - 1.0, ORANGE);
            clear_round(&mut c, p(2), g.m + p(2), w - p(4), ph - p(4), r - 2.0);
            c.round_rect(p(2), g.m + p(2), w - p(4), ph - p(4), r - 2.0, 0x22D97757);
        }
        _ => c.round_rect(0, g.m, w, ph, p(6) as f32, 0x02808080),
    }
    // обложка или нота
    match look.cover {
        Some(img) => c.image(img, g.cx, g.cy),
        None => {
            c.round_rect(g.cx, g.cy, g.cs, g.cs, cover_r(st, g.cs, dpi), ORANGE);
            let m = masks.get("♪", g.cs * 3 / 5, 400, g.cs);
            let (mw, mh) = (m.w, m.h);
            let m = masks.get("♪", g.cs * 3 / 5, 400, g.cs);
            c.mask(m, g.cx + (g.cs - mw) / 2, g.cy + (g.cs - mh) / 2, 0xFFFFFFFF);
        }
    }
    // кнопки
    let (text_c, sub_c) = match st {
        2 => (th.text, th.sub),
        _ => (col.text, col.sub),
    };
    if look.cfg.buttons {
        for (i, hb) in [Hit::Prev, Hit::Toggle, Hit::Next].into_iter().enumerate() {
            let x = g.b0 + i as i32 * g.bw;
            let on = match hb {
                Hit::Prev => t.can_prev,
                Hit::Next => t.can_next,
                _ => t.can_toggle,
            };
            let hot = look.hover == Some(hb) && on;
            let (cx, cy, s) = (x as f32 + g.bw as f32 / 2.0, h as f32 / 2.0, p(12) as f32);
            // ⏯ в кружке — у «Котика», «Капсулы» и «Неона»
            let round = hb == Hit::Toggle && matches!(st, 0 | 2 | 3);
            let ic = if round {
                let d = p(24) as f32;
                c.ellipse(cx, cy, d / 2.0, d / 2.0, if !on { col.off } else if hot { ORANGE_HOT } else { ORANGE });
                0xFFFFFFFF
            } else {
                if hot {
                    c.round_rect(x + p(2), g.m + p(6), g.bw - p(4), ph - p(12), p(5) as f32, col.hover);
                }
                match (on, st) {
                    (false, _) => col.off,
                    (true, 3) => ORANGE_HOT,
                    _ => text_c,
                }
            };
            match hb {
                Hit::Toggle if t.playing => {
                    let (bw, bh2) = ((s * 0.22).round().max(2.0), s * 0.34);
                    c.round_rect((cx - s * 0.28) as i32, (cy - bh2) as i32, bw as i32, (bh2 * 2.0) as i32, 1.0, ic);
                    c.round_rect((cx + s * 0.06) as i32, (cy - bh2) as i32, bw as i32, (bh2 * 2.0) as i32, 1.0, ic);
                }
                Hit::Toggle => c.poly(&[(cx - s * 0.22, cy - s * 0.38), (cx - s * 0.22, cy + s * 0.38), (cx + s * 0.42, cy)], ic),
                Hit::Next | Hit::Prev => {
                    let d = if hb == Hit::Next { 1.0 } else { -1.0 };
                    c.poly(&[(cx - d * s * 0.4, cy - s * 0.38), (cx - d * s * 0.4, cy + s * 0.38), (cx + d * s * 0.2, cy)], ic);
                    let bx = if d > 0.0 { cx + s * 0.22 } else { cx - s * 0.22 - s * 0.16 };
                    c.round_rect(bx as i32, (cy - s * 0.38) as i32, (s * 0.16).round().max(1.0) as i32, (s * 0.76) as i32, 1.0, ic);
                }
                Hit::Body => {}
            }
        }
    }
    // надписи
    let tx = g.cx + g.cs + p(8);
    let mut tw = g.b0 - p(6) - tx;
    // визуализатор — между названием и кнопками, если названию останется место
    if let Some((mode, data, vcol)) = look.viz {
        let vw = p(viz::zone_w(mode));
        if tw - vw - p(8) >= p(72) {
            let vx = g.b0 - p(4) - vw;
            viz::draw(&mut c, vx, g.m + p(6), vw, ph - p(12), mode, data, vcol, dpi);
            tw -= vw + p(8);
        }
    }
    let mut scrolling = false;
    if tw > p(10) {
        let title = if t.title.is_empty() { player::app_name(&t.app) } else { t.title.clone() };
        let (sub, sub_col) = match look.msg {
            Some(m) => (m.to_string(), col.accent),
            None if !t.artist.is_empty() => (t.artist.clone(), sub_c),
            None => (t.album.clone(), sub_c),
        };
        let title_col = match (t.playing, st) {
            (false, _) => sub_c,
            (true, 3) => ORANGE_HOT,
            _ => text_c,
        };
        let full_w = masks.get(&title, p(12), 600, 4000).w;
        let ah = masks.get(&title, p(12), 600, 4000).h;
        let bh = if sub.is_empty() { 0 } else { masks.get(&sub, p(11), 400, tw).h };
        let y = if bh > 0 { (h - (ah + bh - p(2))) / 2 } else { (h - ah) / 2 };
        if full_w > tw && t.playing && look.cfg.scroll {
            // не влезает и играет — бежит строкой
            scrolling = true;
            let off = marquee(look.since, full_w, p(SCROLL_GAP), p(SCROLL_SPEED as i32) as f32);
            let a = masks.get(&title, p(12), 600, 4000);
            for x in [tx - off, tx - off + full_w + p(SCROLL_GAP)] {
                mask_clip(&mut c, a, x, y, title_col, tx, tx + tw, if off > 0 { p(8) } else { 0 });
            }
        } else {
            let a = masks.get(&title, p(12), 600, tw);
            c.mask(a, tx, y, title_col);
        }
        if bh > 0 {
            let b = masks.get(&sub, p(11), 400, tw);
            c.mask(b, tx, y + ah - p(2), sub_col);
        }
    }
    (c, scrolling)
}

/// Плашка для страницы настроек: придуманная песня в нужном стиле.
pub fn preview(c: &Cfg, w: i32, h: i32, dpi: u32, light: bool, masks: &mut Masks) -> Canvas {
    let t = Track {
        title: "Мурлыкающий вечер на крыше".into(),
        artist: "Котик и друзья".into(),
        playing: true,
        can_prev: true,
        can_next: true,
        can_toggle: true,
        ..Default::default()
    };
    let demo = viz::demo();
    let data = if c.viz == 1 { viz::Data::Level(0.7, 1.3) } else { viz::Data::Frame(&demo) };
    let col = if c.viz_color == 2 { colors(light).text } else { ORANGE };
    let look = Look { light, hover: None, msg: None, cover: None, since: 0.0, cfg: c, viz: (c.viz > 0).then_some((c.viz, data, col)) };
    paint(&t, w, h, dpi, &look, masks).0
}

/// Ширина плашки при этих настройках (логические пиксели).
pub fn width(c: &Cfg) -> i32 {
    WIDTHS[c.size.min(2) as usize] - if c.buttons { 0 } else { 70 }
}

fn fmt_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Где на карточке что нажимать (координаты карточки).
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct CardZones {
    /// Полоса времени: (x, y, ширина, высота) — щелчок мотает.
    pub bar: Option<(i32, i32, i32, i32)>,
    /// Сердечко «Нравится».
    pub heart: Option<(i32, i32, i32, i32)>,
    /// «Поселить котика в браузер» — открыть страницу «Плеер».
    pub hint: Option<(i32, i32, i32, i32)>,
}

fn inside((x, y, w, h): (i32, i32, i32, i32), px_: i32, py: i32) -> bool {
    px_ >= x && px_ < x + w && py >= y && py < y + h
}

/// Сердечко: две окружности и треугольник; `on` — закрашено.
fn heart(c: &mut Canvas, x: f32, y: f32, s: f32, on: bool, col: u32, hole: u32) {
    let r = s * 0.27;
    let paint = |c: &mut Canvas, k: f32, col: u32| {
        let rr = r * k;
        c.ellipse(x - r, y - s * 0.12, rr, rr, col);
        c.ellipse(x + r, y - s * 0.12, rr, rr, col);
        let d = r * (1.0 - k);
        c.poly(&[(x - 2.0 * r + d * 0.9, y - s * 0.02), (x + 2.0 * r - d * 0.9, y - s * 0.02), (x, y + s * 0.42 - d * 1.6)], col);
    };
    paint(c, 1.0, col);
    if !on {
        paint(c, 0.6, hole);
    }
}

/// Карточка при наведении: обложка крупно, название целиком, время, громкость.
/// Полоса времени мотает песню, сердечко — лайк на сайте.
#[allow(clippy::too_many_arguments)]
fn paint_card(t: &Track, w: i32, h: i32, dpi: u32, light: bool, cover: Option<&Img>, vol: Option<f32>, masks: &mut Masks) -> (Canvas, CardZones) {
    let mut z = CardZones::default();
    let p = |v| px(v, dpi);
    let th = crate::scene::theme(light);
    let mut c = Canvas::new(w, h, 0);
    let r = p(8) as f32;
    c.round_rect(0, 0, w, h, r, th.bubble_border);
    c.round_rect(1, 1, w - 2, h - 2, r - 1.0, th.bubble_bg);
    c.round_rect(p(6), p(10), p(3), h - p(20), 1.5, th.fill);
    let cs = h - p(28);
    let (cx, cy) = (p(16), p(14));
    match cover {
        Some(img) => c.image(img, cx, cy),
        None => {
            c.round_rect(cx, cy, cs, cs, p(6) as f32, ORANGE);
            let m = masks.get("♪", cs / 2, 400, cs);
            let (mw, mh) = (m.w, m.h);
            let m = masks.get("♪", cs / 2, 400, cs);
            c.mask(m, cx + (cs - mw) / 2, cy + (cs - mh) / 2, 0xFFFFFFFF);
        }
    }
    let tx = cx + cs + p(12);
    let tw = w - tx - p(14);
    let mut y = p(14);
    // лайк — только если сайт даёт кнопку и на вкладке живёт котик
    if let Some(on) = t.like {
        let hs = p(18);
        let (hx, hy) = (w - p(14) - hs, p(10));
        heart(&mut c, (hx + hs / 2) as f32, (hy + hs / 2) as f32, hs as f32, on, if on { ORANGE } else { th.sub }, th.bubble_bg);
        z.heart = Some((hx - p(6), hy - p(4), hs + p(12), hs + p(8)));
    }
    let title_w = if t.like.is_some() { tw - p(26) } else { tw };
    let title = if t.title.is_empty() { player::app_name(&t.app) } else { t.title.clone() };
    let m = masks.get(&title, p(13), 600, title_w);
    let mh = m.h;
    c.mask(m, tx, y, th.text);
    y += mh;
    // музыка в браузере, а котика там нет — подсказать, что он умеет больше
    let hint = t.link.is_none() && player::in_browser(&t.app);
    let lines = if hint { 1 } else { 2 };
    for line in [&t.artist, &t.album].into_iter().filter(|s| !s.is_empty()).take(lines) {
        let m = masks.get(line, p(12), 400, tw);
        let mh = m.h;
        c.mask(m, tx, y, th.sub);
        y += mh;
    }
    // где играет и громкость этой программы в микшере Windows
    let mut what = player::app_name(&t.app);
    if let Some(v) = t.site_vol {
        what += &format!(" · на сайте {}%", (v * 100.0).round());
    } else if let Some(v) = vol {
        what += &format!(" · громкость {}%", (v * 100.0).round());
    }
    let m = masks.get(&what, p(11), 400, tw);
    let mh = m.h;
    c.mask(m, tx, y + p(2), th.accent);
    y += mh + p(2);
    if hint {
        let m = masks.get("Поселить котика в браузер ›", p(11), 600, tw);
        let (mw, mh) = (m.w, m.h);
        c.mask(m, tx, y + p(2), th.text);
        c.fill_rect(tx, y + p(3) + mh, mw, 1, th.sub);
        z.hint = Some((tx - p(4), y, mw + p(8), mh + p(6)));
    }
    // время песни
    if let Some((pos, dur)) = t.pos_now() {
        let by = h - p(22);
        let bw = tw;
        c.round_rect(tx, by, bw, p(4), p(2) as f32, th.track);
        let done = ((pos / dur).clamp(0.0, 1.0) * bw as f64) as i32;
        if done > 0 {
            c.round_rect(tx, by, done.max(p(4)), p(4), p(2) as f32, ORANGE);
        }
        if t.can_seek {
            // кружок — можно схватить и перемотать
            c.ellipse((tx + done) as f32, (by + p(2)) as f32, p(5) as f32, p(5) as f32, ORANGE);
            z.bar = Some((tx, by - p(8), bw, p(20)));
        }
        let a = fmt_time(pos);
        let b = fmt_time(dur);
        c.mask(masks.get(&a, p(10), 400, tw), tx, by + p(6), th.sub);
        let bw2 = masks.get(&b, p(10), 400, tw).w;
        c.mask(masks.get(&b, p(10), 400, tw), tx + bw - bw2, by + p(6), th.sub);
    }
    (c, z)
}

// ---------------------------------------------------------------- окно

struct Drag {
    /// Курсор и плашка, когда нажали.
    from: (i32, i32),
    moved: bool,
    x: i32,
}

struct Plate {
    hwnd: HWND,
    card: HWND,
    surface: Option<Surface>,
    card_surface: Option<Surface>,
    /// Где стоит сейчас: (x, y, w, h); None — спрятана.
    at: Option<(i32, i32, i32, i32)>,
    spot: Option<Spot>,
    track: Option<Track>,
    hover: Option<Hit>,
    /// Мышь над плашкой (для карточки).
    inside: bool,
    /// Мышь над карточкой.
    in_card: bool,
    /// Где на карточке что нажимать.
    zones: CardZones,
    card_on: bool,
    drag: Option<Drag>,
    /// Громкость программы для карточки и когда её узнавали.
    vol: (Option<f32>, Option<Instant>),
    msg: Option<String>,
    key: u64,
    /// Обложки под размер: (откуда, размер, скругление, картинка) — для плашки и для карточки.
    cover: Option<(usize, i32, i32, Img)>,
    big_cover: Option<(usize, i32, Img)>,
    masks: Masks,
    /// Какая песня на плашке и с какого момента (для бегущей строки).
    song: (String, Instant),
    scrolling: bool,
    /// Визуализатор живёт (нужен частый кадр).
    vizzing: bool,
    /// Таймер частого кадра включён.
    fast: bool,
    /// «Полоски»: сглаженный уровень программы.
    viz_lvl: f32,
    /// Главный цвет обложки: (какая обложка, светлая ли панель, цвет).
    viz_col: Option<(usize, bool, Option<u32>)>,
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
        let hwnd = create(CLASS, false);
        let card = create(CARD_CLASS, true);
        if hwnd.is_null() || card.is_null() {
            return;
        }
        player::set_wake(hwnd as isize);
        PLATE.with(|p| {
            *p.borrow_mut() = Some(Plate {
                hwnd,
                card,
                surface: None,
                card_surface: None,
                at: None,
                spot: None,
                track: None,
                hover: None,
                inside: false,
                in_card: false,
                zones: CardZones::default(),
                card_on: false,
                drag: None,
                vol: (None, None),
                msg: None,
                key: 0,
                cover: None,
                big_cover: None,
                masks: Masks::default(),
                song: (String::new(), now),
                scrolling: false,
                vizzing: false,
                fast: false,
                viz_lvl: 0.0,
                viz_col: None,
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
        let cfg = cfg();
        let track = player::track();
        // тишина: музыка или любой звук продлевают жизнь плашки
        match &track {
            Some(t) if t.playing => {
                self.sound_at = now;
                self.asleep = false;
            }
            _ if !self.asleep && now.duration_since(self.sound_check) >= Duration::from_secs(5) => {
                self.sound_check = now;
                // «прятать через минуту» — ждём именно музыку, не любые звуки
                if cfg.quiet != 2 && !crate::audio::active_pids(false).is_empty() {
                    self.sound_at = now;
                }
            }
            _ => {}
        }
        match quiet(&cfg) {
            Some(q) if now.duration_since(self.sound_at) >= q => self.asleep = true,
            None => self.asleep = false,
            _ => {}
        }
        let place = match (&spot, &track) {
            (Some(s), Some(_)) if !self.asleep => {
                let p = |v| px(v, s.dpi);
                let min = p(if cfg.buttons { 170 } else { 120 });
                let own = s.tb.left + p(cfg.x);
                let xw = match &self.drag {
                    Some(d) if d.moved => self.at.map(|(_, _, w, _)| (d.x, w)),
                    _ => spot_x(&bar(s), s.cat, p(width(&cfg)), min, p(8), cfg.place, own),
                };
                xw.map(|(x, w)| (x + test_dx(), s.tb.top, w, s.tb.bottom - s.tb.top))
            }
            _ => None,
        };
        self.track = track;
        let Some((x, y, w, h)) = place else {
            if self.at.take().is_some() {
                unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                self.hover = None;
                self.key = 0;
                self.scrolling = false;
                self.vizzing = false;
                self.set_fast();
                self.hide_card();
            }
            return;
        };
        let (Some(s), Some(t)) = (spot, self.track.as_ref()) else { return };
        if self.song.0 != t.title {
            self.song = (t.title.clone(), now);
        }
        let since = now.duration_since(self.song.1).as_secs_f32();
        // визуализатор: только пока играет (и плашка видна — иначе сюда не дошли)
        let viz_on = cfg.viz > 0 && t.playing;
        let mut frame = None;
        if viz_on {
            if cfg.viz == 1 {
                let pk = crate::audio::app_peak(&player::exes(&t.app)).unwrap_or(0.0);
                self.viz_lvl = pk.max(self.viz_lvl * 0.8);
            } else {
                frame = viz::spectrum();
            }
        }
        self.vizzing = viz_on;
        let off = if self.scrolling || viz_on { (since * 30.0) as u64 } else { 0 };
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hs = std::collections::hash_map::DefaultHasher::new();
            (t.key(), x, y, w, h, s.dpi, s.light, self.hover.map(|h| h as u8), &self.msg, off).hash(&mut hs);
            format!("{cfg:?}").hash(&mut hs);
            hs.finish()
        };
        let moved = self.at != Some((x, y, w, h));
        if key != self.key || moved {
            self.key = key;
            let g = geo(w, h, s.dpi, cfg.style, cfg.buttons);
            let r = cover_r(cfg.style, g.cs, s.dpi);
            let cover = t.cover.as_ref().map(|c| {
                let id = Arc::as_ptr(c) as usize;
                if self.cover.as_ref().is_none_or(|(i, sz, rr, _)| *i != id || *sz != g.cs || *rr != r as i32) {
                    self.cover = Some((id, g.cs, r as i32, fit_cover(c, g.cs, r)));
                }
                &self.cover.as_ref().unwrap().3
            });
            let vcol = match cfg.viz_color {
                1 => ORANGE,
                2 if cfg.style == 2 => crate::scene::theme(s.light).text,
                2 => colors(s.light).text,
                _ => {
                    let id = t.cover.as_ref().map_or(0, |c| Arc::as_ptr(c) as usize);
                    if self.viz_col.is_none_or(|(i, l, _)| i != id || l != s.light) {
                        self.viz_col = Some((id, s.light, t.cover.as_ref().and_then(|c| viz::cover_color(c, s.light))));
                    }
                    self.viz_col.and_then(|v| v.2).unwrap_or(ORANGE)
                }
            };
            let data = match (&frame, cfg.viz) {
                _ if !viz_on => viz::Data::Idle,
                (_, 1) => viz::Data::Level(self.viz_lvl, since),
                (Some(f), _) => viz::Data::Frame(f),
                (None, _) => viz::Data::Idle,
            };
            let look = Look { light: s.light, hover: self.hover, msg: self.msg.as_deref(), cover, since, cfg: &cfg, viz: (cfg.viz > 0).then_some((cfg.viz, data, vcol)) };
            let (c, scrolling) = paint(t, w, h, s.dpi, &look, &mut self.masks);
            if let Some(sf) = crate::win::ensure_surface(&mut self.surface, w, h) {
                sf.load(&c);
                sf.present(self.hwnd, x, y, 255);
            }
            self.scrolling = scrolling;
        }
        self.set_fast();
        if self.at.is_none() {
            unsafe {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            raise_hwnd(self.hwnd);
        }
        self.at = Some((x, y, w, h));
        if self.card_on {
            self.draw_card();
        }
    }

    /// Бегущей строке и визуализатору нужен частый кадр — только пока они живут.
    fn set_fast(&mut self) {
        let on = self.scrolling || self.vizzing;
        if on != self.fast {
            self.fast = on;
            unsafe {
                if on {
                    SetTimer(self.hwnd, T_SCROLL, 33, None);
                } else {
                    KillTimer(self.hwnd, T_SCROLL);
                }
            }
        }
    }

    fn redraw(&mut self) {
        self.key = 0;
        self.update(self.spot, Instant::now());
    }

    fn draw_card(&mut self) {
        let (Some((x, _, _, _)), Some(s), Some(t)) = (self.at, self.spot, self.track.as_ref()) else {
            self.hide_card();
            return;
        };
        let p = |v| px(v, s.dpi);
        let (w, h) = (p(340), p(128));
        if self.vol.1.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
            self.vol = (crate::audio::app_volume(&player::exes(&t.app), 0.0), Some(Instant::now()));
        }
        let cs = h - p(28);
        let cover = t.cover.as_ref().map(|c| {
            let id = Arc::as_ptr(c) as usize;
            if self.big_cover.as_ref().is_none_or(|(i, sz, _)| *i != id || *sz != cs) {
                self.big_cover = Some((id, cs, fit_cover(c, cs, p(6) as f32)));
            }
            &self.big_cover.as_ref().unwrap().2
        });
        let (c, z) = paint_card(t, w, h, s.dpi, s.light, cover, self.vol.0, &mut self.masks);
        self.zones = z;
        // над панелью (или под ней, если панель сверху), не за краем экрана
        let top_bar = s.tb.top <= 0 && s.tb.bottom < 400;
        let cy = if top_bar { s.tb.bottom + p(8) } else { s.tb.top - h - p(8) };
        let cx = x.clamp(s.tb.left + p(4), (s.tb.right - w - p(4)).max(s.tb.left));
        if let Some(sf) = crate::win::ensure_surface(&mut self.card_surface, w, h) {
            sf.load(&c);
            sf.present(self.card, cx, cy, 255);
        }
        unsafe { ShowWindow(self.card, SW_SHOWNOACTIVATE) };
        raise_hwnd(self.card);
    }

    fn show_card(&mut self) {
        if self.card_on || self.at.is_none() || self.drag.is_some() || !cfg().card {
            return;
        }
        self.card_on = true;
        self.vol.1 = None;
        // свежее время песни
        player::send(Cmd::Refresh);
        self.draw_card();
        unsafe { SetTimer(self.hwnd, T_CARD, 500, None) };
    }

    fn hide_card(&mut self) {
        unsafe { KillTimer(self.hwnd, T_HOVER) };
        if self.card_on {
            self.card_on = false;
            self.in_card = false;
            unsafe {
                KillTimer(self.hwnd, T_CARD);
                ShowWindow(self.card, SW_HIDE);
            }
        }
    }
}

/// Проверка рядом с настоящим котиком: тестовый сдвигает плашку (CLAUDECAT_PLAYER_DX).
fn test_dx() -> i32 {
    std::env::var_os("CLAUDECAT_DATA_DIR").and_then(|_| std::env::var("CLAUDECAT_PLAYER_DX").ok()).and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// Тестовому котику: показать карточку без мыши.
pub const WM_TEST_CARD: u32 = WM_APP + 7;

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

/// Игрушку выключили: окна убрать.
pub fn close() {
    player::set_wake(0);
    if let Some(p) = PLATE.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.take())) {
        unsafe {
            DestroyWindow(p.hwnd);
            DestroyWindow(p.card);
        }
    }
}

/// Перерисовать сейчас (пришли новые данные или поменялись настройки).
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
    let c = cfg();
    let Some((h, web, sources)) = with(|p| {
        p.hide_card();
        let (_, _, w, hh) = p.at?;
        let t = p.track.as_ref()?;
        Some((hit(x, w, hh, p.spot?.dpi, &c), t.web, t.sources))
    })
    .flatten() else {
        return;
    };
    let cmd = match h {
        Hit::Prev => Cmd::Prev,
        Hit::Toggle => Cmd::Toggle,
        Hit::Next => Cmd::Next,
        Hit::Body if sources > 1 => Cmd::Switch,
        Hit::Body => return,
    };
    // данные только со страницы — кнопками музыки на клавиатуре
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

/// Щелчок по карточке: перемотать, лайк, подсказка про браузер.
fn card_click(x: i32, y: i32) {
    let Some((z, t, m)) = with(|p| Some((p.zones, p.track.clone()?, px(8, p.spot?.dpi)))).flatten() else { return };
    // полосу легко задеть: по краям запас
    if let Some((bx, by, bw, bh)) = z.bar.filter(|&(bx, by, bw, bh)| inside((bx - m, by, bw + 2 * m, bh), x, y)) {
        let _ = (by, bh);
        if let Some((_, dur)) = t.pos_now() {
            let f = ((x - bx) as f64 / bw.max(1) as f64).clamp(0.0, 1.0);
            player::seek(&t, f * dur);
        }
    } else if z.heart.is_some_and(|h| inside(h, x, y)) {
        player::like(&t);
    } else if z.hint.is_some_and(|h| inside(h, x, y)) {
        with(|p| p.hide_card());
        crate::home::open(Some(crate::home::Page::Player));
        return;
    } else {
        return;
    }
    with(|p| p.draw_card());
}

fn wheel(delta: i32) {
    let c = cfg();
    if c.wheel == 2 {
        return;
    }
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
    let step = notches as f32 * 0.05;
    // на вкладке живёт котик — громкость самого сайта
    let site = if c.wheel == 0 { with(|p| p.track.clone()).flatten().and_then(|t| player::site_volume(&t, step)) } else { None };
    let (v, msg) = if let Some(sv) = site {
        (None, format!("Громкость на сайте {}%", (sv * 100.0).round()))
    } else if c.wheel == 1 {
        let v = crate::audio::system_volume(step);
        (None, v.map_or("Звук недоступен".to_string(), |v| format!("Громкость компьютера {}%", (v * 100.0).round())))
    } else {
        let v = crate::audio::app_volume(&player::exes(&app), step);
        (v, v.map_or("Звука этой программы не вижу".to_string(), |v| format!("Громкость {} {}%", player::app_name(&app), (v * 100.0).round())))
    };
    with(|p| {
        p.msg = Some(msg);
        if v.is_some() {
            p.vol = (v, Some(Instant::now()));
        }
        p.redraw();
    });
    unsafe { SetTimer(hwnd, T_MSG, 1500, None) };
}

fn cursor_x() -> i32 {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut pt) };
    pt.x
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = (lp & 0xFFFF) as i16 as i32;
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        // карточка: полоса времени, сердечко, подсказка; колесо — как над плашкой
        WM_MOUSEMOVE if is_card(hwnd) => {
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            with(|p| p.in_card = true);
            return 0;
        }
        WM_MOUSELEAVE if is_card(hwnd) => {
            with(|p| {
                p.in_card = false;
                SetTimer(p.hwnd, T_LEAVE, 250, None);
            });
            return 0;
        }
        WM_LBUTTONDOWN if is_card(hwnd) => return 0,
        WM_LBUTTONUP if is_card(hwnd) => {
            card_click(x, ((lp >> 16) & 0xFFFF) as i16 as i32);
            return 0;
        }
        WM_MOUSEWHEEL if is_card(hwnd) => {
            wheel(((wp >> 16) & 0xFFFF) as i16 as i32);
            with(|p| p.draw_card());
            return 0;
        }
        WM_TEST_CARD if std::env::var_os("CLAUDECAT_DATA_DIR").is_some() => {
            with(|p| p.show_card());
            return 0;
        }
        m if m == player::WM_PLAYER => {
            refresh();
            return 0;
        }
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            let cx = cursor_x();
            with(|p| {
                let at = p.at.map_or(0, |a| a.0);
                p.drag = Some(Drag { from: (cx, at), moved: false, x: at });
            });
            return 0;
        }
        WM_MOUSEMOVE => {
            // тащат плашку мышью — встанет, куда поставят
            let dragged = with(|p| {
                let d = p.drag.as_mut()?;
                let dx = cursor_x() - d.from.0;
                if !d.moved && dx.abs() < px(6, p.spot?.dpi) {
                    return Some(false);
                }
                d.moved = true;
                d.x = d.from.1 + dx;
                p.hide_card();
                p.redraw();
                Some(true)
            })
            .flatten()
            .unwrap_or(false);
            if dragged {
                return 0;
            }
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            let c = cfg();
            with(|p| {
                if !p.inside {
                    p.inside = true;
                    SetTimer(hwnd, T_HOVER, 450, None);
                }
                let (Some((_, _, w, h)), Some(s)) = (p.at, p.spot) else { return };
                let hv = Some(hit(x, w, h, s.dpi, &c)).filter(|h| *h != Hit::Body);
                if hv != p.hover {
                    p.hover = hv;
                    p.redraw();
                }
            });
            return 0;
        }
        WM_MOUSELEAVE => {
            with(|p| {
                p.inside = false;
                // карточку прячем чуть погодя: мышь могла уйти на неё
                SetTimer(hwnd, T_LEAVE, 250, None);
                if p.hover.take().is_some() {
                    p.redraw();
                }
            });
            return 0;
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            let d = with(|p| p.drag.take()).flatten();
            match d {
                Some(d) if d.moved => {
                    // запомнить место: отступ от левого края панели
                    let x = with(|p| p.spot.map(|s| ((d.x - s.tb.left) * 96) / s.dpi as i32)).flatten().unwrap_or(0);
                    crate::app::change_player(|c| {
                        c.place = 3;
                        c.x = x.max(0);
                    });
                }
                _ => click(x),
            }
            return 0;
        }
        WM_MOUSEWHEEL => {
            wheel(((wp >> 16) & 0xFFFF) as i16 as i32);
            return 0;
        }
        WM_TIMER => {
            match wp {
                T_MSG => {
                    KillTimer(hwnd, T_MSG);
                    with(|p| {
                        p.msg = None;
                        p.redraw();
                    });
                }
                T_SCROLL => {
                    with(|p| p.update(p.spot, Instant::now()));
                }
                T_HOVER => {
                    KillTimer(hwnd, T_HOVER);
                    with(|p| {
                        if p.inside {
                            p.show_card();
                        }
                    });
                }
                T_CARD => {
                    with(|p| p.draw_card());
                }
                T_LEAVE => {
                    KillTimer(hwnd, T_LEAVE);
                    with(|p| {
                        if !p.inside && !p.in_card {
                            p.hide_card();
                        }
                    });
                }
                _ => {}
            }
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

fn is_card(h: HWND) -> bool {
    with(|p| p.card == h).unwrap_or(false)
}

fn create(class: &str, card: bool) -> HWND {
    unsafe {
        let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(null());
        let cls = wide(class);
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
        let _ = card;
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
        CreateWindowExW(ex, cls.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hinst, null())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places() {
        // Windows 11: виджеты 0–180, значки 700–1100, область уведомлений с 1700
        let b = Bar { left: 0, right: 1920, icons: Some((700, 1100, Some(180))), start_left: None, tray_left: 1700 };
        let at = |cat, place, own| spot_x(&b, cat, 300, 190, 8, place, own);
        assert_eq!(at((1500, 120), 0, 0), Some((188, 300)));
        // котик слева — встаём правее него
        assert_eq!(at((190, 120), 0, 0), Some((318, 300)));
        // правее значков
        assert_eq!(at((1500, 120), 1, 0), Some((1108, 300)), "между значками и котиком");
        // рядом с котиком: вплотную слева от него
        assert_eq!(at((1500, 120), 2, 0), Some((1192, 300)));
        // своё место, но не за краем
        assert_eq!(at((1500, 120), 3, 900), Some((900, 300)));
        assert_eq!(at((1500, 120), 3, 5000), Some((1392, 300)));
        // значки слева (Windows 10) — правее значков, но не на котике
        let b = Bar { left: 0, right: 1920, icons: Some((0, 600, None)), start_left: Some(0), tray_left: 1700 };
        assert_eq!(spot_x(&b, (1500, 120), 300, 190, 8, 0, 0), Some((608, 300)));
        // тесно — не показываемся
        let b = Bar { left: 0, right: 900, icons: Some((0, 600, None)), start_left: Some(0), tray_left: 800 };
        assert_eq!(spot_x(&b, (650, 120), 300, 190, 8, 0, 0), None);
    }

    #[test]
    fn buttons_on_the_right() {
        let (w, h) = (300, 48);
        let mut c = Cfg::default();
        assert_eq!(hit(10, w, h, 96, &c), Hit::Body);
        assert_eq!(hit(w - 5, w, h, 96, &c), Hit::Next);
        assert_eq!(hit(w - 4 - 28 - 14, w, h, 96, &c), Hit::Toggle);
        assert_eq!(hit(w - 4 - 3 * 28 + 2, w, h, 96, &c), Hit::Prev);
        c.buttons = false;
        assert_eq!(hit(w - 5, w, h, 96, &c), Hit::Body, "без кнопок — вся плашка");
    }

    #[test]
    fn cover_is_rounded() {
        let img = Img { w: 4, h: 4, px: vec![0xFFFF0000; 16], ox: 0, oy: 0 };
        let c = fit_cover(&img, 32, 6.0);
        assert_eq!(c.px[16 * 32 + 16], 0xFFFF0000);
        assert_eq!(c.px[0] >> 24, 0, "угол прозрачный");
    }

    #[test]
    fn marquee_waits_then_loops() {
        assert_eq!(marquee(1.0, 200, 40, 20.0), 0, "сначала стоит");
        assert_eq!(marquee(SCROLL_WAIT + 2.0, 200, 40, 20.0), 40);
        // круг: пауза + (200+40)/20 = 12 с
        assert_eq!(marquee(SCROLL_WAIT + 12.0 + 0.5, 200, 40, 20.0), 0, "новый круг — снова пауза");
    }

    #[test]
    fn times() {
        assert_eq!(fmt_time(83.4), "1:23");
        assert_eq!(fmt_time(3725.0), "1:02:05");
    }

    #[test]
    fn every_style_paints() {
        let mut m = Masks::default();
        for s in 0..STYLES.len() as u8 {
            let c = Cfg { style: s, ..Default::default() };
            let img = preview(&c, 300, 48, 96, false, &mut m);
            // фон ловит мышь: на середине плашки нет совсем прозрачных пикселей
            assert!(img.px[(24 * 300 + 150) as usize] >> 24 > 0, "стиль {s}");
        }
    }
}
