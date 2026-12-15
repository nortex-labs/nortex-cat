//! Контурные значки меню: пути в формате SVG (сетка 24×24), обводка круглыми
//! концами. Пути те же, что в утверждённом макете «Кошкина дома».

use crate::canvas::Canvas;

/// Значок по ключу раздела (как в `tab_color`).
/// Неоновый цвет значка (цвет вкладки); у служебных значков — цвет котика.
pub fn color(key: &str) -> u32 {
    match key {
        "meter" => 0xFFFF5C8A,
        "alarm" => 0xFFFFB547,
        "paw" | "logo" => 0xFFFF8A3D,
        "eye" | "picker" | "ocr" => 0xFF4DD8FF,
        "litter" => 0xFF8BEA5B,
        "ears" | "sound" | "mute" => 0xFFC08CFF,
        "music" => 0xFFFF6BD5,
        "keys" | "keyboard" => 0xFFFFE14D,
        "tools" | "bright" => 0xFF7FA6FF,
        "ai" | "term" => 0xFFA78BFA,
        "news" | "cal" => 0xFF5CF2D6,
        "health" | "flea" | "inuse" | "slow" => 0xFFFF5C5C,
        "upd" => 0xFF3DD68C,
        "tg" => 0xFF4DA3FF,
        "shop" => 0xFFFF9F6B,
        _ => 0xFFFF8A3D,
    }
}

pub fn path(key: &str) -> &'static str {
    match key {
        "meter" => "M4 16a8 8 0 1 1 16 0 M12 16l4-5",
        "alarm" => "M5 13a7 7 0 1 0 14 0a7 7 0 1 0 -14 0 M12 10v3l2 2 M5 4L3 6 M19 4l2 2",
        "paw" => "M12 20c-3 0-5.5-1.3-5.5-4S9 11 12 11s5.5 2.3 5.5 5-2.5 4-5.5 4z M4.4 10a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0 -3.2 0 M16.4 10a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0 -3.2 0 M7.9 6a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0 -3.2 0 M12.9 6a1.6 1.6 0 1 0 3.2 0a1.6 1.6 0 1 0 -3.2 0",
        "eye" => "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0",
        "litter" => "M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13",
        "ears" => "M4 16v-4a8 8 0 0 1 16 0v4 M4 15h3v5H4z M17 15h3v5h-3z",
        "music" => "M9 18V5l11-2v13 M3 18a3 3 0 1 0 6 0a3 3 0 1 0 -6 0 M14 16a3 3 0 1 0 6 0a3 3 0 1 0 -6 0",
        "keys" => "M5 6h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z M7 10h1 M11 10h2 M16 10h1 M8 14h8",
        "tools" => "M14.7 6.3a4 4 0 0 0-5.4 5.4L3 18l3 3 6.3-6.3a4 4 0 0 0 5.4-5.4l-2.5 2.5-2.4-.6-.6-2.4z",
        "ai" => "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8z M19 15l.8 2.2 2.2.8-2.2.8L19 21l-.8-2.2-2.2-.8 2.2-.8z",
        "news" => "M5 5h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z M3 10h18 M8 3v4 M16 3v4",
        "health" => "M20.8 8.6a5 5 0 0 0-8.8-3.2A5 5 0 0 0 3.2 8.6c0 5.4 8.8 11.4 8.8 11.4s8.8-6 8.8-11.4z M7 12h3l1.5-3 2 5 1.5-2h2",
        "upd" => "M20 11a8 8 0 0 0-14.9-3 M4 4v4h4 M4 13a8 8 0 0 0 14.9 3 M20 20v-4h-4",
        "tg" => "M21 4L3 11l6 2.5 M21 4l-3 16-9-6.5 M21 4L9 13.5V19l3-3",
        "shop" => "M4 9l1.5-5h13L20 9 M4 9h16v10a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1z M9 20v-6h6v6",
        "gear" => "M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0 M12 2v3 M12 19v3 M2 12h3 M19 12h3 M4.9 4.9L7 7 M17 17l2.1 2.1 M4.9 19.1L7 17 M17 7l2.1-2.1",
        // инструменты
        "picker" => "M14 4l6 6-2 2-6-6z M12 8l-8 8v4h4l8-8",
        "ocr" => "M4 8V5a1 1 0 0 1 1-1h3 M16 4h3a1 1 0 0 1 1 1v3 M20 16v3a1 1 0 0 1-1 1h-3 M8 20H5a1 1 0 0 1-1-1v-3 M8 10h8 M8 14h5",
        "keyboard" => "M5 6h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2z M7 10h1 M11 10h2 M16 10h1 M8 14h8",
        "bright" => "M8 12a4 4 0 1 0 8 0a4 4 0 1 0 -8 0 M12 2v2 M12 20v2 M2 12h2 M20 12h2 M5 5l1.4 1.4 M17.6 17.6L19 19 M5 19l1.4-1.4 M17.6 6.4L19 5",
        "drop" => "M12 3v12 M7 10l5 5 5-5 M5 21h14",
        "inuse" | "flea" => "M6 11h12v9H6z M9 11V8a3 3 0 0 1 6 0v3",
        // логотип: голова кота
        "logo" => "M5 20V8l3-4 3 4h2l3-4 3 4v12a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2z M9.5 13v1 M14.5 13v1 M11 17h2",
        // меню котика
        "term" => "M4 17l6-6-6-6 M12 19h8",
        "sound" => "M11 5L6 9H2v6h4l5 4z M15.5 8.5a5 5 0 0 1 0 7 M19 5a10 10 0 0 1 0 14",
        "mute" => "M11 5L6 9H2v6h4l5 4z M22 9l-6 6 M16 9l6 6",
        "power" => "M18.4 6.6a9 9 0 1 1-12.8 0 M12 2v10",
        "reset" => "M3 12a9 9 0 1 0 3-6.7 M3 3v6h6",
        "x" => "M18 6L6 18 M6 6l12 12",
        "plus" => "M12 5v14 M5 12h14",
        "minus" => "M5 12h14",
        "check" => "M5 12l5 5 9-10",
        "folder" => "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
        "cal" => "M5 5h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z M3 10h18 M8 3v4 M16 3v4",
        "slow" => "M12 14l4-4 M3.3 19a10 10 0 1 1 17.4 0",
        _ => "",
    }
}

/// Разбирает путь SVG в ломаные (кривые и дуги — отрезками).
pub fn polylines(d: &str) -> Vec<Vec<(f32, f32)>> {
    let toks = tokens(d);
    let mut out: Vec<Vec<(f32, f32)>> = Vec::new();
    let mut cur: Vec<(f32, f32)> = Vec::new();
    let (mut x, mut y) = (0.0f32, 0.0f32);
    let (mut sx, mut sy) = (0.0f32, 0.0f32);
    // последняя управляющая точка кривой — для S/s
    let mut last_c: Option<(f32, f32)> = None;
    let mut cmd = 'M';
    let mut i = 0;
    let num = |i: &mut usize| -> f32 {
        let v = match toks.get(*i) {
            Some(Tok::N(v)) => *v,
            _ => 0.0,
        };
        *i += 1;
        v
    };
    while i < toks.len() {
        if let Tok::C(c) = toks[i] {
            cmd = c;
            i += 1;
            if c == 'z' || c == 'Z' {
                if !cur.is_empty() {
                    cur.push((sx, sy));
                }
                x = sx;
                y = sy;
                last_c = None;
                continue;
            }
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                let (nx, ny) = (num(&mut i) + ox, num(&mut i) + oy);
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
                cur.push((nx, ny));
                x = nx;
                y = ny;
                sx = nx;
                sy = ny;
                // следующие пары после M — это L
                cmd = if rel { 'l' } else { 'L' };
                last_c = None;
            }
            'L' => {
                x = num(&mut i) + ox;
                y = num(&mut i) + oy;
                cur.push((x, y));
                last_c = None;
            }
            'H' => {
                x = num(&mut i) + ox;
                cur.push((x, y));
                last_c = None;
            }
            'V' => {
                y = num(&mut i) + oy;
                cur.push((x, y));
                last_c = None;
            }
            'C' | 'S' => {
                let (x1, y1) = if cmd.to_ascii_uppercase() == 'C' {
                    (num(&mut i) + ox, num(&mut i) + oy)
                } else {
                    last_c.map_or((x, y), |(cx, cy)| (2.0 * x - cx, 2.0 * y - cy))
                };
                let (x2, y2) = (num(&mut i) + ox, num(&mut i) + oy);
                let (ex, ey) = (num(&mut i) + ox, num(&mut i) + oy);
                for k in 1..=12 {
                    let t = k as f32 / 12.0;
                    let u = 1.0 - t;
                    let px = u * u * u * x + 3.0 * u * u * t * x1 + 3.0 * u * t * t * x2 + t * t * t * ex;
                    let py = u * u * u * y + 3.0 * u * u * t * y1 + 3.0 * u * t * t * y2 + t * t * t * ey;
                    cur.push((px, py));
                }
                last_c = Some((x2, y2));
                x = ex;
                y = ey;
            }
            'A' => {
                let (rx, ry) = (num(&mut i).abs(), num(&mut i).abs());
                let rot = num(&mut i).to_radians();
                let large = num(&mut i) != 0.0;
                let sweep = num(&mut i) != 0.0;
                let (ex, ey) = (num(&mut i) + ox, num(&mut i) + oy);
                arc(&mut cur, (x, y), (ex, ey), rx, ry, rot, large, sweep);
                x = ex;
                y = ey;
                last_c = None;
            }
            _ => {
                i += 1;
            }
        }
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

#[derive(Clone, Copy, Debug)]
enum Tok {
    C(char),
    N(f32),
}

fn tokens(d: &str) -> Vec<Tok> {
    let b = d.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let ch = b[i] as char;
        if ch.is_ascii_alphabetic() {
            out.push(Tok::C(ch));
            i += 1;
        } else if ch == '-' || ch == '.' || ch.is_ascii_digit() {
            let st = i;
            i += 1;
            let mut dot = ch == '.';
            while i < b.len() {
                let c = b[i] as char;
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == '.' && !dot {
                    dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            out.push(Tok::N(d[st..i].parse().unwrap_or(0.0)));
        } else {
            i += 1;
        }
    }
    out
}

/// Дуга эллипса SVG (из концов в центр), точки добавляются в `pts`.
#[allow(clippy::too_many_arguments)]
fn arc(pts: &mut Vec<(f32, f32)>, p0: (f32, f32), p1: (f32, f32), mut rx: f32, mut ry: f32, rot: f32, large: bool, sweep: bool) {
    if rx == 0.0 || ry == 0.0 || p0 == p1 {
        pts.push(p1);
        return;
    }
    let (cs, sn) = (rot.cos(), rot.sin());
    let dx = (p0.0 - p1.0) / 2.0;
    let dy = (p0.1 - p1.1) / 2.0;
    let x1 = cs * dx + sn * dy;
    let y1 = -sn * dx + cs * dy;
    let l = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if l > 1.0 {
        rx *= l.sqrt();
        ry *= l.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = (num / den).max(0.0).sqrt();
    if large == sweep {
        k = -k;
    }
    let cx1 = k * rx * y1 / ry;
    let cy1 = -k * ry * x1 / rx;
    let cx = cs * cx1 - sn * cy1 + (p0.0 + p1.0) / 2.0;
    let cy = sn * cx1 + cs * cy1 + (p0.1 + p1.1) / 2.0;
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| {
        let a = (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
        a
    };
    let t1 = ang(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut dt = ang((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry);
    let tau = std::f32::consts::TAU;
    if !sweep && dt > 0.0 {
        dt -= tau;
    } else if sweep && dt < 0.0 {
        dt += tau;
    }
    let n = ((dt.abs() / tau) * 32.0).ceil().max(2.0) as i32;
    for s in 1..=n {
        let t = t1 + dt * s as f32 / n as f32;
        let (ex, ey) = (rx * t.cos(), ry * t.sin());
        pts.push((cs * ex - sn * ey + cx, sn * ex + cs * ey + cy));
    }
}

/// Рисует значок: путь в сетке 24×24, `size` — сторона в пикселях, `w` — толщина в единицах сетки.
pub fn draw(c: &mut Canvas, d: &str, x: f32, y: f32, size: f32, w: f32, col: u32) {
    let k = size / 24.0;
    let lines: Vec<Vec<(f32, f32)>> = polylines(d).into_iter().map(|l| l.into_iter().map(|(px, py)| (x + px * k, y + py * k)).collect()).collect();
    let half = w * k / 2.0;
    let segs: Vec<((f32, f32), (f32, f32))> = lines.iter().flat_map(|l| l.windows(2).map(|s| (s[0], s[1]))).collect();
    if segs.is_empty() {
        return;
    }
    let pad = half + 1.0;
    let (x0, y0) = ((x - pad).floor() as i32, (y - pad).floor() as i32);
    let (x1, y1) = ((x + size + pad).ceil() as i32, (y + size + pad).ceil() as i32);
    for py in y0..=y1 {
        for px in x0..=x1 {
            let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
            let mut best = f32::MAX;
            for &((ax, ay), (bx, by)) in &segs {
                let (vx, vy) = (bx - ax, by - ay);
                let len = vx * vx + vy * vy;
                let t = if len > 0.0 { (((fx - ax) * vx + (fy - ay) * vy) / len).clamp(0.0, 1.0) } else { 0.0 };
                let (qx, qy) = (ax + vx * t - fx, ay + vy * t - fy);
                let d2 = qx * qx + qy * qy;
                if d2 < best {
                    best = d2;
                }
            }
            let cov = (half - best.sqrt() + 0.5).clamp(0.0, 1.0);
            if cov > 0.0 {
                c.blend(px, py, col, (cov * 255.0) as u32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_icons_parse() {
        for k in ["picker", "ocr", "keyboard", "bright", "drop", "inuse", "meter", "alarm", "paw", "eye", "litter", "ears", "music", "keys", "tools", "ai", "news", "health", "upd", "tg", "shop", "gear", "logo"] {
            let l = polylines(path(k));
            assert!(!l.is_empty(), "{k}");
            for line in &l {
                for &(x, y) in line {
                    assert!((-1.0..=25.0).contains(&x) && (-1.0..=25.0).contains(&y), "{k}: {x},{y}");
                }
            }
        }
    }
}
