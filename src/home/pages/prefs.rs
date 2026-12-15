//! Настройки «Кошкина дома»: тема, яркость неона и порядок разделов слева.

use crate::home::*;

impl Home {
    pub(in crate::home) fn prefs_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let y0 = self.header(c, x0, "Настройки", "Как выглядит Кошкин дом. Котик на экране от этого не меняется.");
        let gap = p(12);
        // бенто: слева тема и цвета вкладок, справа столбец разделов; узкое окно — всё в столбик
        let wide = cw >= p(760);
        let lw = if wide { (cw - gap) * 2 / 3 } else { cw };
        let (rx, rw) = if wide { (x0 + lw + gap, cw - lw - gap) } else { (x0, cw) };
        let mut y = self.theme_card(c, x0, y0, lw) + gap;
        y = self.tab_colors_card(c, x0, y, lw);
        let ry = if wide { y0 } else { y + gap };
        let bottom = self.sections_card(c, rx, ry, rw);
        if wide { y.max(bottom) } else { bottom }
    }

    /// Тема: три плитки с маленьким превью и выключатель яркого неона.
    fn theme_card(&mut self, c: &mut Canvas, x0: i32, y: i32, w: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let (theme, bright) = (self.look.0, self.look.1 == 1);
        let tile_h = p(150);
        let h = pad + p(30) + tile_h + p(14) + p(52) + pad;
        card(c, &self.pal, x0, y, w, h, dpi);
        text(c, "Тема", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let tg = p(10);
        let tw = (w - 2 * pad - 2 * tg) / 3;
        let ty = y + pad + p(30);
        let names = [("Как в Windows", if light_apps() { "сейчас светлая" } else { "сейчас тёмная" }), ("Светлая", "белый фон"), ("Тёмная", "почти чёрный фон")];
        for (i, (n, sub)) in names.iter().enumerate() {
            let tx = x0 + pad + i as i32 * (tw + tg);
            let sel = theme == i as u8;
            let hot = self.hit(tx, ty, tw, tile_h, Hit::Theme(i as u8));
            let r = p(14) as f32;
            if sel {
                c.glow(tx, ty, tw, tile_h, r, p(10), (self.pal.accent & 0x00FF_FFFF) | 0x3000_0000);
            } else if hot {
                c.round_rect(tx, ty, tw, tile_h, r, self.pal.hover);
            }
            c.round_stroke(tx, ty, tw, tile_h, r, if sel { 1.5 } else { 1.0 }, if sel { self.pal.accent } else { self.pal.border });
            // превью: фон, полоса меню и карточка с «текстом»
            let (px0, py0, pw, ph) = (tx + p(10), ty + p(10), tw - p(20), p(84));
            let half = i == 0;
            for (k, lt) in [(0, i == 1), (1, true)].iter().take(if half { 2 } else { 1 }) {
                let lt = if half { *k == 1 } else { *lt || i == 1 };
                let bp = base_palette(lt);
                let (sx, sw) = if half { (px0 + k * pw / 2, pw / 2) } else { (px0, pw) };
                let mut tile = Canvas::new(pw, ph, 0);
                tile.round_rect(0, 0, pw, ph, p(10) as f32, bp.bg);
                tile.round_rect(p(8), p(8), p(20), ph - p(16), p(5) as f32, bp.side);
                for (j, col) in [0xFFFF5C8Au32, 0xFFFFB547, 0xFF4DD8FF].iter().enumerate() {
                    tile.round_rect(p(12), p(14) + j as i32 * p(14), p(12), p(6), p(3) as f32, neon(*col, lt, bright));
                }
                tile.round_rect(p(36), p(8), pw - p(44), ph - p(16), p(7) as f32, bp.card);
                tile.round_rect(p(46), p(18), (pw - p(64)) * 3 / 5, p(6), p(3) as f32, bp.text);
                tile.round_rect(p(46), p(32), (pw - p(64)) * 4 / 5, p(5), p(3) as f32, bp.sub);
                tile.round_rect(p(46), p(44), (pw - p(64)) * 2 / 5, p(5), p(3) as f32, bp.sub);
                // половинка для «как в Windows»
                for yy in 0..ph {
                    for xx in 0..sw {
                        let v = tile.px[(yy * pw + xx + (sx - px0)) as usize];
                        if v >> 24 != 0 {
                            c.blend(sx + xx, py0 + yy, v | 0xFF00_0000, v >> 24);
                        }
                    }
                }
            }
            let dy = ty + p(84) + p(22);
            let dot = (tx + p(20)) as f32;
            if sel {
                c.ellipse(dot, (dy + p(10)) as f32, p(9) as f32, p(9) as f32, self.pal.accent);
                c.ellipse(dot, (dy + p(10)) as f32, p(4) as f32, p(4) as f32, self.pal.card);
            } else {
                c.ellipse(dot, (dy + p(10)) as f32, p(9) as f32, p(9) as f32, self.pal.border);
                c.ellipse(dot, (dy + p(10)) as f32, p(8) as f32, p(8) as f32, self.pal.card);
            }
            text(c, n, self.fonts.bold, tx + p(36), dy, self.pal.text);
            text(c, sub, self.fonts.small, tx + p(36), dy + p(20), self.pal.sub);
        }
        // яркий неон в светлой теме
        let sy = ty + tile_h + p(14);
        c.fill_rect(x0 + pad, sy, w - 2 * pad, 1, self.pal.border);
        let hit_w = w - 2 * pad;
        self.hit(x0 + pad, sy + p(4), hit_w, p(48), Hit::Accent(if bright { 0 } else { 1 }));
        text(c, "Яркий неон в светлой теме", self.fonts.bold, x0 + pad, sy + p(10), self.pal.text);
        let note = if bright { "цвета вкладок как в тёмной — ярко" } else { "неон на треть темнее — на белом легче читать" };
        text(c, note, self.fonts.small, x0 + pad, sy + p(30), self.pal.sub);
        let sx = x0 + w - pad - p(44);
        for (j, col) in [0xFFFF5C8Au32, 0xFFFFB547, 0xFF4DD8FF, 0xFF8BEA5B, 0xFFC08CFF].iter().enumerate() {
            let cx = sx - p(16) - (4 - j as i32) * p(18);
            c.ellipse(cx as f32, (sy + p(26)) as f32, p(7) as f32, p(7) as f32, neon(*col, self.light, bright));
        }
        self.switch(c, sx, sy + p(14), bright);
        y + h
    }

    /// Цвета вкладок: подсказка вместо выбора цвета.
    fn tab_colors_card(&mut self, c: &mut Canvas, x0: i32, y: i32, w: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let bright = self.look.1 == 1;
        let about = "У каждого раздела свой цвет: он светится в меню и становится цветом кнопок на странице.";
        let tw = w - 2 * pad;
        let ah = para_h(about, self.fonts.small, tw);
        // фишки раскладываем заранее, чтобы знать высоту
        let chip_h = p(28);
        let mut chips = Vec::new();
        let (mut cx, mut cy) = (0, 0);
        for s in SECTIONS.iter().filter(|s| s.0.is_some() && any_on(s.3)) {
            let cw = mask_of(s.1, self.fonts.small, 4000).w + p(34);
            if cx > 0 && cx + cw > tw {
                cx = 0;
                cy += chip_h + p(6);
            }
            chips.push((cx, cy, cw, s.1, s.2));
            cx += cw + p(6);
        }
        let h = pad + p(26) + ah + p(12) + cy + chip_h + pad;
        card(c, &self.pal, x0, y, w, h, dpi);
        text(c, "Цвета вкладок", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        para(c, about, self.fonts.small, x0 + pad, y + pad + p(26), tw, self.pal.sub);
        let by = y + pad + p(26) + ah + p(12);
        for (cx, cy, cw, label, icon) in chips {
            let (xx, yy) = (x0 + pad + cx, by + cy);
            let col = neon(tab_color(icon), self.light, bright);
            c.round_stroke(xx, yy, cw, chip_h, (chip_h / 2) as f32, 1.0, self.pal.border);
            c.glow(xx + p(10), yy + chip_h / 2 - p(4), p(8), p(8), p(4) as f32, p(5), (col & 0x00FF_FFFF) | 0x7000_0000);
            c.ellipse((xx + p(14)) as f32, (yy + chip_h / 2) as f32, p(4) as f32, p(4) as f32, col);
            let m = mask_of(label, self.fonts.small, 4000);
            c.mask(&m, xx + p(24), yy + (chip_h - m.h) / 2, self.pal.text);
        }
        y + h
    }

    /// Разделы слева: порядок стрелками, × выключает игрушку.
    fn sections_card(&mut self, c: &mut Canvas, x0: i32, y: i32, w: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let bright = self.look.1 == 1;
        let order = section_order(&self.look.2);
        let rows: Vec<usize> = order.into_iter().filter(|&i| movable(i) && page_open_idx(i)).collect();
        let rh = p(44);
        let note = "↑↓ — порядок, × — выключить (вернуть — в Магазине)";
        let nh = para_h(note, self.fonts.small, w - 2 * pad);
        let top = pad + p(24) + nh + p(10);
        let h = top + rows.len() as i32 * rh + p(8);
        card(c, &self.pal, x0, y, w, h, dpi);
        text(c, "Разделы слева", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        para(c, note, self.fonts.small, x0 + pad, y + pad + p(24), w - 2 * pad, self.pal.sub);
        let bs = p(28);
        for (k, &i) in rows.iter().enumerate() {
            let (_, label, icon, toy) = SECTIONS[i];
            let ry = y + top + k as i32 * rh;
            c.fill_rect(x0 + pad, ry, w - 2 * pad, 1, self.pal.border);
            let col = neon(tab_color(icon), self.light, bright);
            let cy = (ry + rh / 2) as f32;
            c.glow(x0 + pad + p(1), ry + rh / 2 - p(4), p(8), p(8), p(4) as f32, p(5), (col & 0x00FF_FFFF) | 0x7000_0000);
            c.ellipse((x0 + pad + p(5)) as f32, cy, p(4) as f32, p(4) as f32, col);
            let mut bx = x0 + w - pad - bs;
            let by = ry + (rh - bs) / 2;
            match toy.is_empty() {
                false => self.button(c, bx, by, bs, bs, "×", false, Hit::SecOff(i as u8)),
                true => {
                    let m = mask_of("всегда", self.fonts.small, 4000);
                    c.mask(&m, bx + bs - m.w, ry + (rh - m.h) / 2, self.pal.sub);
                }
            }
            bx -= bs + p(10);
            for (up, glyph) in [(false, "↓"), (true, "↑")] {
                let can = if up { k > 0 } else { k + 1 < rows.len() };
                if can {
                    self.button(c, bx, by, bs, bs, glyph, false, Hit::SecMove(i as u8, up));
                }
                bx -= bs + p(4);
            }
            text_w(c, label, self.fonts.body, x0 + pad + p(18), ry + p(12), bx - x0 - pad - p(18), self.pal.text);
        }
        y + h
    }
}

/// Раздел можно двигать (Магазин и Настройки — всегда внизу).
pub(in crate::home) fn movable(i: usize) -> bool {
    !matches!(SECTIONS[i].0, Some(Page::Shop) | Some(Page::Prefs))
}

fn page_open_idx(i: usize) -> bool {
    any_on(SECTIONS[i].3)
}

/// Порядок разделов: сначала как в настройке, незнакомые — в исходном порядке, Магазин и Настройки — в конце.
pub(in crate::home) fn section_order(order: &[String]) -> Vec<usize> {
    let mut v: Vec<usize> = (0..SECTIONS.len()).filter(|&i| movable(i)).collect();
    v.sort_by_key(|&i| (order.iter().position(|c| c == SECTIONS[i].2).unwrap_or(usize::MAX), i));
    v.extend((0..SECTIONS.len()).filter(|&i| !movable(i)));
    v
}

/// Сдвинуть раздел `i` на одну видимую позицию вверх или вниз. Возвращает новый порядок кодов.
pub(in crate::home) fn moved(order: &[String], i: usize, up: bool) -> Vec<String> {
    let mut all: Vec<usize> = section_order(order).into_iter().filter(|&k| movable(k)).collect();
    let vis: Vec<usize> = (0..all.len()).filter(|&k| page_open_idx(all[k])).collect();
    if let Some(k) = vis.iter().position(|&k| all[k] == i) {
        let j = if up { k.checked_sub(1) } else { (k + 1 < vis.len()).then_some(k + 1) };
        if let Some(j) = j {
            all.swap(vis[k], vis[j]);
        }
    }
    all.into_iter().map(|k| SECTIONS[k].2.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_moves_and_keeps_shop_last() {
        let base = section_order(&[]);
        assert_eq!(SECTIONS[base[base.len() - 2]].0, Some(Page::Shop));
        assert_eq!(SECTIONS[*base.last().unwrap()].0, Some(Page::Prefs));
        // «Будильник» (второй) вверх — становится первым
        let alarm = base[1];
        let o = moved(&[], alarm, true);
        assert_eq!(o[0], "alarm");
        assert_eq!(o[1], "meter");
        // первый вверх — без изменений
        let o2 = moved(&o, alarm, true);
        assert_eq!(o2, o);
        // незнакомые коды не ломают порядок
        let o3 = section_order(&["nope".into(), "paw".into()]);
        assert_eq!(SECTIONS[o3[0]].2, "paw");
    }
}
