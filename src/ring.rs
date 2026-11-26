//! Звонок «Будильника»: окошко поверх всех окон с кнопками «Сделал» и
//! «Отложить на 10 минут».
//!
//! - Таймер и будильник — карточка над котиком с красной рамкой (без звука
//!   рамка ярче и мигает). У будильника из котика вылетают «!».
//! - Напоминание со звуком — котик слезает с панели, идёт к курсору,
//!   садится рядом и изредка мяукает; ушёл курсор далеко — идёт следом.
//! - Напоминание без звука — полупрозрачное облачко «Мяу, ты не забыл: …».
//!
//! Окно не забирает фокус: печатать можно дальше. Прозрачные места
//! пропускают клики насквозь.

use crate::alarm::Kind;
use crate::canvas::{Canvas, Mask};
use crate::meow::{self, Voice};
use crate::scene::{px, theme};
use crate::sprites::{Img, Sprites};
use crate::text::{font_face, render};
use crate::win::{ensure_surface, wide, Surface};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ClaudeCatRing";
const T_FRAME: usize = 1;
const FRAME_MS: u32 = 40;
const RED: u32 = 0xFFE5_3935;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Answer {
    Done,
    Snooze,
}

/// Как выглядит звонок сейчас.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Карточка над котиком (таймер, будильник).
    Card,
    /// Полупрозрачное облачко над котиком (напоминание без звука).
    Cloud,
    /// Котик идёт к курсору.
    Walk,
    /// Котик сидит у курсора с облачком.
    Sit,
}

/// Где котик на панели (экранные пиксели) и как рисовать.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub top_edge: bool,
    pub dpi: u32,
    pub light: bool,
}

pub struct Spec {
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub sub: String,
    pub sound: bool,
    pub anchor: Anchor,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Done,
    Snooze,
}

/// Вылетающий «!».
struct Bang {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    age: f32,
}

struct Fonts {
    title: HFONT,
    body: HFONT,
    bold: HFONT,
    bang: HFONT,
}

impl Fonts {
    fn new(dpi: u32) -> Fonts {
        let f = |s: i32, w: i32| font_face("Segoe UI Variable Text", px(s, dpi), w, false);
        Fonts { title: f(16, 600), body: f(12, 400), bold: f(12, 600), bang: font_face("Segoe UI Black", px(22, dpi), 900, false) }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for f in [self.title, self.body, self.bold, self.bang] {
                DeleteObject(f as _);
            }
        }
    }
}

struct Ring {
    hwnd: HWND,
    spec: Spec,
    mode: Mode,
    sprites: Sprites,
    flipped: Vec<Img>,
    fonts: Fonts,
    bang_mask: Mask,
    surface: Option<Surface>,
    /// Котик у курсора: левый верхний угол его коробки на экране.
    pos: (f32, f32),
    left: bool,
    /// Облачко у сидящего котика — слева от него.
    card_left: bool,
    start: Instant,
    mode_since: Instant,
    last_sound: Option<Instant>,
    sounds: u32,
    far_since: Option<Instant>,
    bangs: Vec<Bang>,
    rng: u32,
    hits: Vec<(i32, i32, i32, i32, Hit)>,
    hover: Option<Hit>,
    /// Где окно сейчас (экран).
    at: (i32, i32),
    tracking: bool,
}

thread_local! {
    static RING: RefCell<Option<Ring>> = const { RefCell::new(None) };
}

fn with_ring<R>(f: impl FnOnce(&mut Ring) -> R) -> Option<R> {
    RING.with(|r| r.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// Что звенит сейчас: id, вид, как выглядит, название. Для котика на панели.
pub fn status() -> Option<(u64, Kind, Mode, String)> {
    RING.with(|r| r.try_borrow().ok().and_then(|g| g.as_ref().map(|r| (r.spec.id, r.spec.kind, r.mode, r.spec.title.clone()))))
}

/// Котик ушёл с панели к курсору.
pub fn cat_away() -> bool {
    matches!(status(), Some((_, _, Mode::Walk | Mode::Sit, _)))
}

/// Убрать звонок (без ответа).
pub fn stop() {
    let gone = RING.with(|r| r.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(r) = gone {
        unsafe {
            KillTimer(r.hwnd, T_FRAME);
            DestroyWindow(r.hwnd);
        }
    }
}

/// Зазвонить. Прошлый звонок, если был, убирается.
pub fn start(spec: Spec) {
    stop();
    let dpi = spec.anchor.dpi.max(96);
    let unit = px(64, dpi);
    let sprites = Sprites::new(unit, px(30, dpi));
    let flipped = (0..6).filter_map(|i| sprites.frame("walk", i).map(flip)).collect();
    let fonts = Fonts::new(dpi);
    let bang_mask = render("!", fonts.bang, 1000);
    let mode = match (spec.kind, spec.sound) {
        (Kind::Remind, true) => Mode::Walk,
        (Kind::Remind, false) => Mode::Cloud,
        _ => Mode::Card,
    };
    let a = spec.anchor;
    // котик слезает с панели там, где сидит
    let (_, bh) = cat_box(dpi);
    let pos = (a.x as f32, if a.top_edge { (a.y + a.h) as f32 } else { (a.y + a.h - bh) as f32 });
    let hwnd = unsafe { create_window() };
    if hwnd.is_null() {
        return;
    }
    let now = Instant::now();
    let r = Ring {
        hwnd,
        spec,
        mode,
        sprites,
        flipped,
        fonts,
        bang_mask,
        surface: None,
        pos,
        left: false,
        card_left: false,
        start: now,
        mode_since: now,
        last_sound: None,
        sounds: 0,
        far_since: None,
        bangs: Vec::new(),
        rng: 0x2545_F491,
        hits: Vec::new(),
        hover: None,
        at: (0, 0),
        tracking: false,
    };
    RING.with(|g| *g.borrow_mut() = Some(r));
    with_ring(|r| r.frame());
    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, T_FRAME, FRAME_MS, None);
    }
}

/// Непрозрачный цвет рамки: полупрозрачная рамка темы поверх фона.
fn edge_color(light: bool) -> u32 {
    let th = theme(light);
    let (b, f) = (th.bubble_bg, th.bubble_border);
    let a = (f >> 24) as f32 / 255.0;
    let ch = |s: u32| ((((b >> s) & 0xFF) as f32) * (1.0 - a) + (((f >> s) & 0xFF) as f32) * a) as u32;
    0xFF00_0000 | (ch(16) << 16) | (ch(8) << 8) | ch(0)
}

fn cat_box(dpi: u32) -> (i32, i32) {
    (px(96, dpi), px(84, dpi))
}

/// Зеркальная копия кадра (котик идёт влево).
fn flip(img: &Img) -> Img {
    let mut px = Vec::with_capacity(img.px.len());
    for row in img.px.chunks(img.w.max(1) as usize) {
        px.extend(row.iter().rev());
    }
    Img { w: img.w, h: img.h, px, ox: img.ox, oy: img.oy }
}

fn work_area(x: i32, y: i32) -> RECT {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        mi.rcWork
    }
}

fn cursor() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

impl Ring {
    fn p(&self, v: i32) -> i32 {
        px(v, self.spec.anchor.dpi.max(96))
    }

    fn rand(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        self.rng as f32 / u32::MAX as f32
    }

    fn set_mode(&mut self, m: Mode) {
        self.mode = m;
        self.mode_since = Instant::now();
    }

    /// Звук по расписанию: таймер ворчит каждые 30 с, будильник зовёт
    /// каждые 20 с, напоминание мяукает раз в полторы минуты.
    fn sound(&mut self) {
        if !self.spec.sound {
            return;
        }
        let (voice, every, max) = match (self.spec.kind, self.mode) {
            (Kind::Timer, _) => (Voice::Grumble, 30, 10),
            (Kind::Alarm, _) => (Voice::Urgent, 20, 15),
            (Kind::Remind, Mode::Sit) => (Voice::Meow, 90, 10),
            _ => return,
        };
        let due = self.last_sound.is_none_or(|t| t.elapsed() >= Duration::from_secs(every));
        if due && self.sounds < max {
            meow::play(voice);
            self.last_sound = Some(Instant::now());
            self.sounds += 1;
        }
    }

    fn frame(&mut self) {
        self.sound();
        let dpi = self.spec.anchor.dpi.max(96);
        let (canvas, x, y, alpha) = match self.mode {
            Mode::Card | Mode::Cloud => self.card_frame(),
            Mode::Walk => self.walk_frame(dpi),
            Mode::Sit => self.sit_frame(dpi),
        };
        self.at = (x, y);
        let hwnd = self.hwnd;
        if let Some(s) = ensure_surface(&mut self.surface, canvas.w, canvas.h) {
            s.load(&canvas);
            s.present(hwnd, x, y, alpha);
        }
    }

    // ------------------------------------------------------------ карточка

    fn card_frame(&mut self) -> (Canvas, i32, i32, u8) {
        let a = self.spec.anchor;
        let cloud = self.mode == Mode::Cloud;
        let (cw, ch) = (self.p(350), self.p(if cloud { 136 } else { 108 }));
        let m = if self.spec.kind == Kind::Alarm { self.p(34) } else { self.p(4) };
        let (w, h) = (cw + 2 * m, ch + 2 * m);
        let wa = work_area(a.x + a.w / 2, a.y + a.h / 2);
        let cx = (a.x + a.w - cw).min(wa.right - cw - self.p(8)).max(wa.left + self.p(8));
        let cy = if a.top_edge { a.y + a.h + self.p(10) } else { a.y - ch - self.p(10) };
        let (wx, wy) = (cx - m, cy - m);
        let mut c = Canvas::new(w, h, 0);
        self.hits.clear();
        let t = self.start.elapsed().as_secs_f32();
        if cloud {
            // облачко чуть покачивается
            let bob = ((t * 2.0).sin() * self.p(2) as f32) as i32;
            self.draw_cloud(&mut c, m, m + bob, cw, ch);
            return (c, wx, wy, 225);
        }
        // без звука рамка ярче и мигает
        let (bw, alpha) = if self.spec.sound { (self.p(2), 255) } else { (self.p(3), (170.0 + 85.0 * (t * 5.0).sin()) as u32) };
        let red = (RED & 0x00FF_FFFF) | (alpha << 24);
        // будильник звенит: карточка дрожит первые секунды каждого звонка
        let ring_t = self.last_sound.map_or(t, |s| s.elapsed().as_secs_f32());
        let shake = if self.spec.kind == Kind::Alarm && ring_t < 1.5 { ((t * 60.0).sin() * self.p(2) as f32) as i32 } else { 0 };
        self.draw_card(&mut c, m + shake, m, cw, ch, Some((red, bw)), None);
        if self.spec.kind == Kind::Alarm {
            // «!» разлетаются от краёв карточки наружу — в поля вокруг неё
            if self.rand() < 0.3 {
                let s = self.p(1) as f32;
                let side = self.rand();
                let (x, y, vx, vy) = if side < 0.35 {
                    // слева
                    (m as f32, m as f32 + self.rand() * ch as f32, -(1.0 + self.rand()) * s, -(0.3 + self.rand()) * s)
                } else if side < 0.7 {
                    // справа
                    ((m + cw) as f32, m as f32 + self.rand() * ch as f32, (1.0 + self.rand()) * s, -(0.3 + self.rand()) * s)
                } else {
                    // сверху
                    (m as f32 + self.rand() * cw as f32, m as f32, (self.rand() - 0.5) * 2.0 * s, -(1.2 + self.rand()) * s)
                };
                self.bangs.push(Bang { x, y, vx, vy, age: 0.0 });
            }
            self.draw_bangs(&mut c);
        }
        (c, wx, wy, 255)
    }

    fn draw_bangs(&mut self, c: &mut Canvas) {
        let dt = FRAME_MS as f32 / 1000.0;
        for b in &mut self.bangs {
            b.x += b.vx;
            b.y += b.vy;
            b.vy *= 0.98;
            b.age += dt;
        }
        self.bangs.retain(|b| b.age < 0.8);
        for b in &self.bangs {
            let fade = (1.0 - b.age / 0.8).clamp(0.0, 1.0);
            let col = (RED & 0x00FF_FFFF) | (((255.0 * fade) as u32) << 24);
            c.mask(&self.bang_mask, b.x as i32 - self.bang_mask.w / 2, b.y as i32 - self.bang_mask.h / 2, col);
        }
    }

    /// Карточка: рамка, заголовок, подпись, кнопки.
    #[allow(clippy::too_many_arguments)]
    fn draw_card(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, border: Option<(u32, i32)>, pre: Option<&str>) {
        let th = theme(self.spec.anchor.light);
        let bg = th.bubble_bg | 0xFF00_0000;
        let r = self.p(12) as f32;
        match border {
            Some((col, bw)) => {
                c.round_rect(x, y, w, h, r, bg);
                c.round_rect(x, y, w, h, r, col);
                c.round_rect(x + bw, y + bw, w - 2 * bw, h - 2 * bw, r - bw as f32, bg);
            }
            None => {
                c.round_rect(x, y, w, h, r, edge_color(self.spec.anchor.light));
                c.round_rect(x + 1, y + 1, w - 2, h - 2, r - 1.0, bg);
            }
        }
        self.draw_text(c, x, y, w, h, pre);
    }

    fn draw_text(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, pre: Option<&str>) {
        let th = theme(self.spec.anchor.light);
        let pad = self.p(16);
        let mut ty = y + self.p(12);
        if let Some(pre) = pre {
            let m = render(pre, self.fonts.body, w - 2 * pad);
            c.mask(&m, x + pad, ty, th.sub);
            ty += m.h;
        }
        let m = render(&self.spec.title, self.fonts.title, w - 2 * pad);
        c.mask(&m, x + pad, ty, th.text);
        ty += m.h;
        if pre.is_none() {
            let m = render(&self.spec.sub, self.fonts.body, w - 2 * pad);
            c.mask(&m, x + pad, ty, th.sub);
        }
        // кнопки внизу
        let bh = self.p(30);
        let by = y + h - pad + self.p(4) - bh;
        let w1 = self.p(110);
        let w2 = w - 2 * pad - w1 - self.p(8);
        self.button(c, x + pad, by, w1, bh, "Сделал", true, Hit::Done);
        self.button(c, x + pad + w1 + self.p(8), by, w2, bh, "Отложить на 10 минут", false, Hit::Snooze);
    }

    #[allow(clippy::too_many_arguments)]
    fn button(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, label: &str, main: bool, hit: Hit) {
        let th = theme(self.spec.anchor.light);
        let hot = self.hover == Some(hit);
        self.hits.push((x, y, w, h, hit));
        let r = self.p(8) as f32;
        let (bg, fg) = if main { (th.fill | 0xFF00_0000, 0xFFFF_FFFF) } else { (th.track, th.text) };
        c.round_rect(x, y, w, h, r, bg);
        if hot {
            c.round_rect(x, y, w, h, r, if self.spec.anchor.light { 0x22000000 } else { 0x26FFFFFF });
        }
        let m = render(label, if main { self.fonts.bold } else { self.fonts.body }, w - self.p(8));
        c.mask(&m, x + (w - m.w) / 2, y + (h - m.h) / 2, fg);
    }

    /// Облачко: округлое, с «барашками» сверху.
    fn draw_cloud(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
        let th = theme(self.spec.anchor.light);
        let bg = th.bubble_bg | 0xFF00_0000;
        let edge = edge_color(self.spec.anchor.light);
        let top = self.p(22);
        let bumps: Vec<(f32, f32)> = [0.18f32, 0.4, 0.62, 0.82]
            .iter()
            .zip([16, 20, 17, 14])
            .map(|(k, r)| (x as f32 + w as f32 * k, self.p(r) as f32))
            .collect();
        let by = (y + top) as f32 + self.p(4) as f32;
        let r = self.p(22) as f32;
        // сначала все контуры, потом все заливки: так шов между «барашками» и телом не виден
        for &(cx, br) in &bumps {
            c.ellipse(cx, by, br + 1.0, br + 1.0, edge);
        }
        c.round_rect(x, y + top, w, h - top, r, edge);
        for &(cx, br) in &bumps {
            c.ellipse(cx, by, br, br, bg);
        }
        c.round_rect(x + 1, y + top + 1, w - 2, h - top - 2, r - 1.0, bg);
        self.draw_text(c, x, y + top, w, h - top, Some("Мяу, ты не забыл:"));
    }

    // ------------------------------------------------------------ котик у курсора

    fn draw_cat(&self, c: &mut Canvas, x: i32, y: i32, dpi: u32) {
        let (bw, bh) = cat_box(dpi);
        let ms = self.mode_since.elapsed().as_millis() as usize;
        let (img, flip) = if self.mode == Mode::Walk {
            let i = ms / 110 % 6;
            if self.left {
                (self.flipped.get(i), true)
            } else {
                (self.sprites.frame("walk", i), false)
            }
        } else {
            // сразу после мяу — рот открыт
            let meowing = self.last_sound.is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
            let (key, anim) = if meowing { ("meow", crate::art::Anim::Meow) } else { ("idle", crate::art::Anim::Idle) };
            let (f, _) = anim.pose((ms / 75) as u32);
            (self.sprites.frame(key, f), false)
        };
        let Some(img) = img else { return };
        let box_w = self.sprites.box_w;
        let ground = y + bh - self.p(4);
        let bx = x + (bw - box_w) / 2;
        let ix = if flip { bx + box_w - img.ox - img.w } else { bx + img.ox };
        c.image(img, ix, ground + img.oy);
    }

    /// Куда садиться: правее-ниже курсора, а если не помещается облачко — левее.
    fn target(&mut self, dpi: u32) -> (f32, f32) {
        let (bw, bh) = cat_box(dpi);
        let (cx, cy) = cursor();
        let wa = work_area(cx, cy);
        let cw = self.p(300) + self.p(8);
        let mut tx = cx + self.p(18);
        self.card_left = tx + bw + cw > wa.right;
        if self.card_left {
            tx = (cx - bw - self.p(10)).max(wa.left + cw);
        }
        let ty = (cy + self.p(8)).clamp(wa.top + self.p(40), wa.bottom - bh);
        (tx.min(wa.right - bw) as f32, ty as f32)
    }

    fn walk_frame(&mut self, dpi: u32) -> (Canvas, i32, i32, u8) {
        let (tx, ty) = self.target(dpi);
        let (dx, dy) = (tx - self.pos.0, ty - self.pos.1);
        let dist = (dx * dx + dy * dy).sqrt();
        let step = self.p(12) as f32;
        if dist.abs() > 1.0 && dx.abs() > step * 0.5 {
            self.left = dx < 0.0;
        }
        // слишком долго идти — котик бежит быстрее
        let speed = if self.mode_since.elapsed() > Duration::from_secs(6) { step * 3.0 } else { step };
        if dist <= speed {
            self.pos = (tx, ty);
            self.set_mode(Mode::Sit);
            self.far_since = None;
            return self.sit_frame(dpi);
        }
        self.pos.0 += dx / dist * speed;
        self.pos.1 += dy / dist * speed;
        let (bw, bh) = cat_box(dpi);
        let mut c = Canvas::new(bw, bh, 0);
        self.hits.clear();
        self.draw_cat(&mut c, 0, 0, dpi);
        (c, self.pos.0 as i32, self.pos.1 as i32, 255)
    }

    fn sit_frame(&mut self, dpi: u32) -> (Canvas, i32, i32, u8) {
        let (bw, bh) = cat_box(dpi);
        // курсор ушёл далеко и не возвращается — котик идёт следом
        let (cx, cy) = cursor();
        let (mx, my) = (self.pos.0 + bw as f32 / 2.0, self.pos.1 + bh as f32 / 2.0);
        let far = ((cx as f32 - mx).powi(2) + (cy as f32 - my).powi(2)).sqrt() > self.p(450) as f32;
        if far && self.hover.is_none() {
            let since = *self.far_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_millis(1500) {
                self.set_mode(Mode::Walk);
                return self.walk_frame(dpi);
            }
        } else {
            self.far_since = None;
        }
        let (cw, ch) = (self.p(300), self.p(118));
        let gap = self.p(4);
        let w = bw + gap + cw;
        let h = bh.max(ch);
        let mut c = Canvas::new(w, h, 0);
        self.hits.clear();
        let (cat_x, card_x) = if self.card_left { (cw + gap, 0) } else { (0, bw + gap) };
        self.draw_cat(&mut c, cat_x, h - bh, dpi);
        let card_y = (h - bh) + (bh - ch) / 2;
        let card_y = card_y.clamp(0, h - ch);
        self.draw_card(&mut c, card_x, card_y, cw, ch, None, Some("Мяу, ты не забыл:"));
        let x = self.pos.0 as i32 - cat_x;
        let y = self.pos.1 as i32 - (h - bh);
        (c, x, y, 255)
    }

    fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits.iter().find(|&&(hx, hy, hw, hh, _)| x >= hx && x < hx + hw && y >= hy && y < hy + hh).map(|h| h.4)
    }
}

// ---------------------------------------------------------------- окно

unsafe fn create_window() -> HWND {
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
    RegisterClassW(&wc);
    let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
    let title = wide("Будильник котика");
    CreateWindowExW(ex, cls.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hinst, null())
}

const WM_MOUSELEAVE: u32 = 0x02A3;

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_TIMER if wp == T_FRAME => {
            with_ring(|r| r.frame());
            return 0;
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            with_ring(|r| {
                if !r.tracking {
                    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    r.tracking = TrackMouseEvent(&mut t) != 0;
                }
                r.hover = r.hit_at(x, y);
            });
            return 0;
        }
        WM_MOUSELEAVE => {
            with_ring(|r| {
                r.tracking = false;
                r.hover = None;
            });
            return 0;
        }
        WM_SETCURSOR => {
            let hand = with_ring(|r| r.hover.is_some()).unwrap_or(false);
            SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
            return 1;
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            let got = with_ring(|r| r.hit_at(x, y).map(|h| (r.spec.id, h))).flatten();
            if let Some((id, hit)) = got {
                stop();
                let ans = if hit == Hit::Done { Answer::Done } else { Answer::Snooze };
                crate::app::alarm_answer(id, ans);
            }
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
    fn flip_mirrors_rows() {
        let img = Img { w: 3, h: 2, px: vec![1, 2, 3, 4, 5, 6], ox: 0, oy: 0 };
        assert_eq!(flip(&img).px, vec![3, 2, 1, 6, 5, 4]);
    }
}
