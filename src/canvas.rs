//! Простой программный растеризатор: буфер BGRA с премультиплицированной альфой,
//! ровно в том формате, который ждёт UpdateLayeredWindow.

use crate::sprites::Img;

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

/// Маска покрытия текста (0..255 на пиксель).
pub struct Mask {
    pub w: i32,
    pub h: i32,
    pub cov: Vec<u8>,
}

#[inline]
fn premul(c: u32, cov: u32) -> (u32, u32, u32, u32) {
    let a = ((c >> 24) * cov + 127) / 255;
    let r = (((c >> 16) & 0xFF) * a + 127) / 255;
    let g = (((c >> 8) & 0xFF) * a + 127) / 255;
    let b = ((c & 0xFF) * a + 127) / 255;
    (a, r, g, b)
}

impl Canvas {
    pub fn new(w: i32, h: i32, fill: u32) -> Self {
        Canvas { w, h, px: vec![fill; (w.max(1) * h.max(1)) as usize] }
    }

    /// Смешивает цвет `c` (обычный ARGB) с покрытием `cov` поверх пикселя.
    pub fn blend(&mut self, x: i32, y: i32, c: u32, cov: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || cov == 0 {
            return;
        }
        let i = (y * self.w + x) as usize;
        // непрозрачный цвет целиком — просто записать (так рисуется почти вся заливка)
        if cov >= 255 && c >> 24 == 255 {
            self.px[i] = c;
            return;
        }
        let (a, r, g, b) = premul(c, cov);
        let d = self.px[i];
        let inv = 255 - a;
        let mix = |s: u32, d: u32| s + (d * inv + 127) / 255;
        let na = mix(a, d >> 24);
        let nr = mix(r, (d >> 16) & 0xFF);
        let ng = mix(g, (d >> 8) & 0xFF);
        let nb = mix(b, d & 0xFF);
        self.px[i] = (na << 24) | (nr << 16) | (ng << 8) | nb;
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        for yy in y.max(0)..(y + h).min(self.h) {
            for xx in x.max(0)..(x + w).min(self.w) {
                self.blend(xx, yy, c, 255);
            }
        }
    }

    /// Скруглённый прямоугольник со сглаженными углами.
    pub fn round_rect(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, c: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = r.min(w as f32 / 2.0).min(h as f32 / 2.0);
        for yy in y.max(0)..(y + h).min(self.h) {
            for xx in x.max(0)..(x + w).min(self.w) {
                let px = xx as f32 + 0.5;
                let py = yy as f32 + 0.5;
                let cxl = x as f32 + r;
                let cxr = (x + w) as f32 - r;
                let cyt = y as f32 + r;
                let cyb = (y + h) as f32 - r;
                let dx = if px < cxl { cxl - px } else if px > cxr { px - cxr } else { 0.0 };
                let dy = if py < cyt { cyt - py } else if py > cyb { py - cyb } else { 0.0 };
                let cov = if dx > 0.0 && dy > 0.0 {
                    let d = (dx * dx + dy * dy).sqrt();
                    (r - d + 0.5).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                self.blend(xx, yy, c, (cov * 255.0) as u32);
            }
        }
    }

    /// Расстояние от точки до края скруглённого прямоугольника: внутри — меньше нуля.
    fn rr_dist(x: i32, y: i32, w: i32, h: i32, r: f32, px: f32, py: f32) -> f32 {
        let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
        let (cx, cy) = (x as f32 + hw, y as f32 + hh);
        let qx = (px - cx).abs() - (hw - r);
        let qy = (py - cy).abs() - (hh - r);
        let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
        out + qx.max(qy).min(0.0) - r
    }

    /// Рамка скруглённого прямоугольника толщиной `t` (внутрь), без заливки.
    #[allow(clippy::too_many_arguments)]
    pub fn round_stroke(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, t: f32, c: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let r = r.min(w as f32 / 2.0).min(h as f32 / 2.0);
        for yy in y.max(0)..(y + h).min(self.h) {
            for xx in x.max(0)..(x + w).min(self.w) {
                let d = Self::rr_dist(x, y, w, h, r, xx as f32 + 0.5, yy as f32 + 0.5);
                // внешний край сглажен, внутренний — на глубине t
                let cov = (0.5 - d).clamp(0.0, 1.0) * (d + t + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(xx, yy, c, (cov * 255.0) as u32);
                }
            }
        }
    }

    /// Неоновое свечение вокруг скруглённого прямоугольника: мягко гаснет на `spread` пикселей наружу.
    #[allow(clippy::too_many_arguments)]
    pub fn glow(&mut self, x: i32, y: i32, w: i32, h: i32, r: f32, spread: i32, c: u32) {
        if w <= 0 || h <= 0 || spread <= 0 {
            return;
        }
        let r = r.min(w as f32 / 2.0).min(h as f32 / 2.0);
        let s = spread as f32;
        for yy in (y - spread).max(0)..(y + h + spread).min(self.h) {
            for xx in (x - spread).max(0)..(x + w + spread).min(self.w) {
                let d = Self::rr_dist(x, y, w, h, r, xx as f32 + 0.5, yy as f32 + 0.5);
                if d <= 0.0 || d >= s {
                    continue;
                }
                let k = 1.0 - d / s;
                self.blend(xx, yy, c, (k * k * 255.0) as u32);
            }
        }
    }

    /// Дуга кольца толщиной `t` от 12 часов по часовой стрелке, `frac` — доля круга (0…1), концы круглые.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, t: f32, frac: f32, c: u32) {
        let frac = frac.clamp(0.0, 1.0);
        if frac <= 0.0 || r <= 0.0 {
            return;
        }
        let tau = std::f32::consts::TAU;
        let sweep = frac * tau;
        let ht = t / 2.0;
        // концы дуги: начало сверху, конец — после поворота на sweep
        let end = (cx + r * sweep.sin(), cy - r * sweep.cos());
        let start = (cx, cy - r);
        let ext = r + ht + 1.0;
        for y in ((cy - ext).floor() as i32).max(0)..((cy + ext).ceil() as i32).min(self.h) {
            for x in ((cx - ext).floor() as i32).max(0)..((cx + ext).ceil() as i32).min(self.w) {
                let (px, py) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                // угол от 12 часов по часовой
                let mut a = px.atan2(-py);
                if a < 0.0 {
                    a += tau;
                }
                let d = if frac >= 1.0 || a <= sweep {
                    ((px * px + py * py).sqrt() - r).abs()
                } else {
                    let ds = ((x as f32 + 0.5 - start.0).powi(2) + (y as f32 + 0.5 - start.1).powi(2)).sqrt();
                    let de = ((x as f32 + 0.5 - end.0).powi(2) + (y as f32 + 0.5 - end.1).powi(2)).sqrt();
                    ds.min(de)
                };
                let cov = (ht - d + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, c, (cov * 255.0) as u32);
                }
            }
        }
    }

    /// Кусок кольца с прямыми краями: от доли `start` до `start + frac` (0…1, от 12 часов по часовой).
    #[allow(clippy::too_many_arguments)]
    pub fn arc_seg(&mut self, cx: f32, cy: f32, r: f32, t: f32, start: f32, frac: f32, c: u32) {
        if frac <= 0.0 || r <= 0.0 {
            return;
        }
        let tau = std::f32::consts::TAU;
        let (a0, a1) = (start * tau, (start + frac).min(1.0) * tau);
        let ht = t / 2.0;
        let ext = r + ht + 1.0;
        for y in ((cy - ext).floor() as i32).max(0)..((cy + ext).ceil() as i32).min(self.h) {
            for x in ((cx - ext).floor() as i32).max(0)..((cx + ext).ceil() as i32).min(self.w) {
                let (px, py) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let len = (px * px + py * py).sqrt();
                let radial = (ht - (len - r).abs() + 0.5).clamp(0.0, 1.0);
                if radial <= 0.0 {
                    continue;
                }
                let mut a = px.atan2(-py);
                if a < 0.0 {
                    a += tau;
                }
                // края по касательной: расстояние в пикселях до границы куска
                let edge = ((a - a0).min(a1 - a) * len + 0.5).clamp(0.0, 1.0);
                let cov = radial * edge;
                if cov > 0.0 {
                    self.blend(x, y, c, (cov * 255.0) as u32);
                }
            }
        }
    }

    /// Сглаженный эллипс с центром (cx, cy).
    pub fn ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: u32) {
        if rx <= 0.0 || ry <= 0.0 {
            return;
        }
        let edge = rx.min(ry);
        let (x0, x1) = ((cx - rx - 1.0).floor() as i32, (cx + rx + 1.0).ceil() as i32);
        let (y0, y1) = ((cy - ry - 1.0).floor() as i32, (cy + ry + 1.0).ceil() as i32);
        for y in y0.max(0)..y1.min(self.h) {
            for x in x0.max(0)..x1.min(self.w) {
                let dx = (x as f32 + 0.5 - cx) / rx;
                let dy = (y as f32 + 0.5 - cy) / ry;
                let d = (dx * dx + dy * dy).sqrt();
                let cov = ((1.0 - d) * edge + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, c, (cov * 255.0) as u32);
                }
            }
        }
    }

    /// Залитый многоугольник со сглаживанием (4×4 точки на пиксель).
    pub fn poly(&mut self, pts: &[(f32, f32)], c: u32) {
        if pts.len() < 3 {
            return;
        }
        let x0 = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
        let x1 = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil().min(self.w as f32) as i32;
        let y0 = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
        let y1 = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil().min(self.h as f32) as i32;
        let inside = |x: f32, y: f32| {
            let mut odd = false;
            let mut j = pts.len() - 1;
            for i in 0..pts.len() {
                let (a, b) = (pts[i], pts[j]);
                if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
                    odd = !odd;
                }
                j = i;
            }
            odd
        };
        for y in y0..y1 {
            for x in x0..x1 {
                let mut n = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        if inside(x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0) {
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    self.blend(x, y, c, n * 255 / 16);
                }
            }
        }
    }

    /// Бумажный самолётик (значок Telegram-страницы). `s` — ширина.
    pub fn plane(&mut self, cx: f32, cy: f32, s: f32, light: u32, dark: u32) {
        let p = |x: f32, y: f32| (cx + x * s, cy + y * s);
        // крыло, сгиб и хвостик
        self.poly(&[p(0.5, -0.42), p(-0.5, 0.0), p(-0.12, 0.12)], light);
        self.poly(&[p(0.5, -0.42), p(-0.12, 0.12), p(0.08, 0.42)], light);
        self.poly(&[p(0.5, -0.42), p(-0.12, 0.12), p(-0.06, 0.36)], dark);
    }

    /// Кошачья лапка: подушечка и четыре пальчика. `s` — ширина лапки.
    pub fn paw(&mut self, cx: f32, cy: f32, s: f32, c: u32) {
        self.ellipse(cx, cy + s * 0.2, s * 0.36, s * 0.29, c);
        for (dx, dy) in [(-0.4, -0.08), (-0.15, -0.34), (0.15, -0.34), (0.4, -0.08)] {
            self.ellipse(cx + dx * s, cy + dy * s, s * 0.13, s * 0.15, c);
        }
    }

    /// Кладёт готовую картинку (премультиплицированный ARGB) левым верхним углом в (x0, y0).
    pub fn image(&mut self, img: &Img, x0: i32, y0: i32) {
        for y in 0..img.h {
            let yy = y0 + y;
            if yy < 0 || yy >= self.h {
                continue;
            }
            for x in 0..img.w {
                let xx = x0 + x;
                if xx < 0 || xx >= self.w {
                    continue;
                }
                let s = img.px[(y * img.w + x) as usize];
                let a = s >> 24;
                if a == 0 {
                    continue;
                }
                let i = (yy * self.w + xx) as usize;
                if a == 255 {
                    self.px[i] = s;
                    continue;
                }
                let d = self.px[i];
                let inv = 255 - a;
                let ch = |sh: u32| ((s >> sh) & 0xFF) + (((d >> sh) & 0xFF) * inv + 127) / 255;
                self.px[i] = (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0);
            }
        }
    }

    /// Та же картинка, отражённая по горизонтали.
    pub fn image_flipped(&mut self, img: &Img, x0: i32, y0: i32) {
        let mut f = Img { w: img.w, h: img.h, px: Vec::with_capacity(img.px.len()), ox: img.ox, oy: img.oy };
        for row in img.px.chunks(img.w.max(1) as usize) {
            f.px.extend(row.iter().rev());
        }
        self.image(&f, x0, y0);
    }

    pub fn mask(&mut self, m: &Mask, x0: i32, y0: i32, c: u32) {
        for y in 0..m.h {
            for x in 0..m.w {
                let cov = m.cov[(y * m.w + x) as usize];
                if cov != 0 {
                    self.blend(x0 + x, y0 + y, c, cov as u32);
                }
            }
        }
    }

    /// Быстрый хеш содержимого, чтобы не перерисовывать окно без изменений.
    pub fn hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &p in &self.px {
            h ^= p as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h ^ ((self.w as u64) << 32 | self.h as u64)
    }
}
