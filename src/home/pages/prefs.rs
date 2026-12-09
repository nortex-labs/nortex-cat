//! Настройки «Кошкина дома»: тема, цвет и порядок разделов слева.

use crate::home::*;

impl Home {
    pub(in crate::home) fn prefs_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Настройки", "Как выглядит Кошкин дом. Котик на экране от этого не меняется.");
        let (gap, pad) = (p(14), p(16));
        let (theme, accent) = (self.look.0, self.look.1);

        // тема
        let h1 = p(100);
        card(c, &self.pal, x0, y, cw, h1, self.dpi);
        text(c, "Тема", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let bw = (cw - 2 * pad - 2 * p(8)) / 3;
        for (i, n) in ["Как в Windows", "Светлая", "Тёмная"].iter().enumerate() {
            self.button(c, x0 + pad + i as i32 * (bw + p(8)), y + p(46), bw, p(36), n, theme == i as u8, Hit::Theme(i as u8));
        }
        y += h1 + gap;

        // цвет
        let h2 = p(128);
        card(c, &self.pal, x0, y, cw, h2, self.dpi);
        text(c, "Цвет кнопок и выделения", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let cell = p(92);
        for (i, a) in ACCENTS.iter().enumerate() {
            let (cx, cy) = (x0 + pad + i as i32 * cell + cell / 2 - p(8), y + p(66));
            let hot = self.hit(cx - cell / 2, y + p(42), cell, p(80), Hit::Accent(i as u8));
            let col = if self.light { a.1 } else { a.2 };
            let sel = accent == i as u8;
            if sel || hot {
                let r = p(24) as f32;
                c.ellipse(cx as f32, cy as f32, r, r, if sel { col } else { self.pal.border });
                c.ellipse(cx as f32, cy as f32, r - p(3) as f32, r - p(3) as f32, self.pal.card);
            }
            c.ellipse(cx as f32, cy as f32, p(18) as f32, p(18) as f32, col);
            let f = if sel { self.fonts.bold } else { self.fonts.small };
            text_c(c, a.0, f, cx, cy + p(38), if sel { self.pal.text } else { self.pal.sub });
        }
        y += h2 + gap;

        // разделы слева
        let order = section_order(&self.look.2);
        let rows: Vec<usize> = order.into_iter().filter(|&i| movable(i) && page_open_idx(i)).collect();
        let rh = p(44);
        let h3 = p(72) + rows.len() as i32 * rh + p(8);
        card(c, &self.pal, x0, y, cw, h3, self.dpi);
        text(c, "Разделы слева", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        text_w(c, "Стрелки меняют порядок. × выключает игрушку — вернуть можно в Магазине.", self.fonts.small, x0 + pad, y + p(42), cw - 2 * pad, self.pal.sub);
        for (k, &i) in rows.iter().enumerate() {
            let (_, label, icon, toy) = SECTIONS[i];
            let ry = y + p(68) + k as i32 * rh;
            if k > 0 {
                c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            }
            self.toy_icon(c, icon, x0 + pad + p(12), ry + rh / 2);
            text(c, label, self.fonts.body, x0 + pad + p(34), ry + p(12), self.pal.text);
            let bs = p(32);
            let mut bx = x0 + cw - pad - bs;
            match toy {
                Some(t) => self.button(c, bx, ry + (rh - bs) / 2, bs, bs, "×", false, Hit::ToyOff(t as u8)),
                None => {
                    let m = mask_of("всегда", self.fonts.small, 4000);
                    c.mask(&m, bx + bs - m.w, ry + (rh - m.h) / 2, self.pal.sub);
                }
            }
            bx -= bs + p(14);
            for (up, glyph) in [(false, "↓"), (true, "↑")] {
                let can = if up { k > 0 } else { k + 1 < rows.len() };
                if can {
                    self.button(c, bx, ry + (rh - bs) / 2, bs, bs, glyph, false, Hit::SecMove(i as u8, up));
                }
                bx -= bs + p(6);
            }
        }
        y + h3
    }
}

/// Раздел можно двигать (Магазин и Настройки — всегда внизу).
pub(in crate::home) fn movable(i: usize) -> bool {
    !matches!(SECTIONS[i].0, Some(Page::Shop) | Some(Page::Prefs))
}

fn page_open_idx(i: usize) -> bool {
    SECTIONS[i].3.is_none_or(crate::toys::on_any_thread)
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
