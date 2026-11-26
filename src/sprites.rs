//! Рисованный котик: кадры из атласа `sprites/atlas.png` (его собирает
//! `sprites/slice.py`), заранее уменьшенные под высоту панели задач.
//!
//! Атлас распаковывается только на время уменьшения, в памяти остаются
//! маленькие готовые кадры.

use std::collections::HashMap;
use std::sync::OnceLock;

const ATLAS_PNG: &[u8] = include_bytes!("../sprites/atlas.png");
const ATLAS_JSON: &str = include_str!("../sprites/atlas.json");

/// Кадр в атласе: где лежит и где стоит относительно «коробки» котика.
#[derive(Clone, Copy, Debug)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    /// Левый край относительно левого края коробки.
    ox: i32,
    /// Верх относительно земли (обычно отрицательный).
    oy: i32,
}

pub struct Meta {
    /// Высота сидящего кота в атласе.
    pub master_h: i32,
    /// Ширина коробки, в которую влезают все анимации.
    pub box_w: i32,
    anims: HashMap<String, Vec<Rect>>,
}

pub fn meta() -> &'static Meta {
    static M: OnceLock<Meta> = OnceLock::new();
    M.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(ATLAS_JSON).expect("atlas.json");
        let mut anims = HashMap::new();
        for (name, frames) in v["anims"].as_object().expect("anims") {
            let list = frames
                .as_array()
                .unwrap()
                .iter()
                .map(|f| {
                    let n = |i: usize| f[i].as_i64().unwrap() as i32;
                    Rect { x: n(0), y: n(1), w: n(2), h: n(3), ox: n(4), oy: n(5) }
                })
                .collect();
            anims.insert(name.clone(), list);
        }
        Meta {
            master_h: v["master_h"].as_i64().unwrap() as i32,
            box_w: v["box_w"].as_i64().unwrap() as i32,
            anims,
        }
    })
}

impl Meta {
    pub fn count(&self, name: &str) -> usize {
        self.anims.get(name).map_or(0, |v| v.len())
    }
}

/// Готовая картинка: премультиплицированный ARGB и место относительно коробки.
pub struct Img {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
    pub ox: i32,
    pub oy: i32,
}

pub struct Sprites {
    /// Высота сидящего кота на экране, пикселей.
    pub unit: i32,
    pub face_h: i32,
    pub box_w: i32,
    anims: HashMap<String, Vec<Img>>,
}

impl Sprites {
    /// Уменьшает все кадры так, чтобы сидящий кот был `unit` пикселей
    /// в высоту, а мордочки для уведомлений — `face_h`.
    pub fn new(unit: i32, face_h: i32) -> Sprites {
        let m = meta();
        let atlas = decode();
        let f = unit as f32 / m.master_h as f32;
        let mut anims = HashMap::new();
        for (name, rects) in &m.anims {
            let imgs = rects
                .iter()
                .map(|r| {
                    if name.starts_with("face_") {
                        let ff = face_h as f32 / r.h as f32;
                        scale(&atlas, r, ff, 0.0, 0.0)
                    } else {
                        scale(&atlas, r, f, r.ox as f32, r.oy as f32)
                    }
                })
                .collect();
            anims.insert(name.clone(), imgs);
        }
        Sprites { unit, face_h, box_w: (m.box_w as f32 * f).ceil() as i32, anims }
    }

    pub fn frame(&self, name: &str, i: usize) -> Option<&Img> {
        let v = self.anims.get(name)?;
        v.get(i.min(v.len().saturating_sub(1)))
    }
}

/// Значки «Кошкина дома» (`icon_meter`, `icon_eye`…), вписанные в квадрат `size`.
pub fn icons(size: i32) -> HashMap<String, Img> {
    let m = meta();
    let atlas = decode();
    m.anims
        .iter()
        .filter(|(name, _)| name.starts_with("icon_"))
        .filter_map(|(name, rects)| {
            let r = rects.first()?;
            let f = size as f32 / r.w.max(r.h) as f32;
            Some((name.trim_start_matches("icon_").to_string(), scale(&atlas, r, f, 0.0, 0.0)))
        })
        .collect()
}

struct Atlas {
    w: i32,
    /// Байты PNG как есть (без копии во float — атлас большой).
    buf: Vec<u8>,
    ch: usize,
}

impl Atlas {
    /// Премультиплицированный RGBA пикселя `i` в 0..1.
    #[inline]
    fn get(&self, i: usize) -> [f32; 4] {
        let p = &self.buf[i * self.ch..i * self.ch + self.ch];
        let (r, g, b, a) = match self.ch {
            4 => (p[0], p[1], p[2], p[3]),
            3 => (p[0], p[1], p[2], 255),
            2 => (p[0], p[0], p[0], p[1]),
            _ => (p[0], p[0], p[0], 255),
        };
        let a = a as f32 / 255.0;
        [r as f32 / 255.0 * a, g as f32 / 255.0 * a, b as f32 / 255.0 * a, a]
    }
}

fn decode() -> Atlas {
    let mut dec = png::Decoder::new(std::io::Cursor::new(ATLAS_PNG));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut rd = dec.read_info().expect("atlas.png");
    let mut buf = vec![0u8; rd.output_buffer_size().expect("atlas size")];
    let info = rd.next_frame(&mut buf).expect("atlas.png");
    let ch = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        png::ColorType::GrayscaleAlpha => 2,
        _ => 1,
    };
    buf.truncate((info.width * info.height) as usize * ch);
    Atlas { w: info.width as i32, buf, ch }
}

/// Веса усреднения по площади: какие исходные пиксели попадают в каждый
/// новый и с какой долей. Исходный отрезок [0, len) стоит в точке `off`.
fn weights(dst0: i32, n: i32, f: f32, off: f32, len: i32) -> Vec<Vec<(usize, f32)>> {
    (0..n)
        .map(|d| {
            let a = (dst0 + d) as f32 / f - off;
            let b = (dst0 + d + 1) as f32 / f - off;
            let span = b - a;
            let mut out = Vec::new();
            let mut s = a.floor().max(0.0) as i32;
            while (s as f32) < b && s < len {
                let cov = (b.min(s as f32 + 1.0) - a.max(s as f32)).max(0.0);
                if cov > 0.0 {
                    out.push((s as usize, cov / span));
                }
                s += 1;
            }
            out
        })
        .collect()
}

/// Уменьшает кадр в `f` раз. Кадр стоит в точке (ox, oy) в единицах атласа,
/// результат выровнен по целой сетке экрана, чтобы кадры не дрожали.
fn scale(atlas: &Atlas, r: &Rect, f: f32, ox: f32, oy: f32) -> Img {
    let x0 = (ox * f).floor() as i32;
    let y0 = (oy * f).floor() as i32;
    let w = ((ox + r.w as f32) * f).ceil() as i32 - x0;
    let h = ((oy + r.h as f32) * f).ceil() as i32 - y0;
    let wx = weights(x0, w, f, ox, r.w);
    let wy = weights(y0, h, f, oy, r.h);
    // сначала по горизонтали
    let mut tmp = vec![[0f32; 4]; (w * r.h) as usize];
    for sy in 0..r.h {
        let row = ((r.y + sy) * atlas.w + r.x) as usize;
        for (dx, ws) in wx.iter().enumerate() {
            let mut acc = [0f32; 4];
            for &(sx, k) in ws {
                let p = atlas.get(row + sx);
                for c in 0..4 {
                    acc[c] += p[c] * k;
                }
            }
            tmp[(sy * w) as usize + dx] = acc;
        }
    }
    // потом по вертикали
    let mut px = vec![0u32; (w * h) as usize];
    for (dy, ws) in wy.iter().enumerate() {
        for dx in 0..w as usize {
            let mut acc = [0f32; 4];
            for &(sy, k) in ws {
                let p = tmp[sy * w as usize + dx];
                for c in 0..4 {
                    acc[c] += p[c] * k;
                }
            }
            let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
            let a = q(acc[3]);
            let cl = |v: f32| q(v).min(a);
            px[dy * w as usize + dx] = (a << 24) | (cl(acc[0]) << 16) | (cl(acc[1]) << 8) | cl(acc[2]);
        }
    }
    Img { w, h, px, ox: x0, oy: y0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_scales_and_keeps_cat_on_ground() {
        let s = Sprites::new(40, 36);
        let idle = s.frame("idle", 0).unwrap();
        // сидящий кот ростом около 40 пикселей и стоит на земле
        assert!((idle.h - 40).abs() <= 2, "{}", idle.h);
        assert!((idle.oy + idle.h).abs() <= 1);
        assert!(idle.ox >= 0 && idle.ox + idle.w <= s.box_w + 1);
        assert!(idle.px.iter().any(|p| p >> 24 == 255));
        assert_eq!(s.frame("face_happy", 0).unwrap().h, 36);
    }
}
