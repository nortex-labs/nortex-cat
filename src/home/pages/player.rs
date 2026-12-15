//! Плеер: превью плашки на панели задач и три колонки настроек.

use crate::home::*;
use super::meter::alpha;
use crate::plate::{self, Masks, STYLES};
use crate::viz;

impl Home {
    /// Ряд кнопок-вариантов: в строку, если подписи влезают, иначе столбиком. Возвращает высоту.
    #[allow(clippy::too_many_arguments)]
    fn seg_row(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, labels: &[&str], cur: u8, hit: fn(u8) -> Hit, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let n = labels.len() as i32;
        let g = p(6);
        let bh = p(32);
        let widest = labels.iter().map(|l| mask_of(l, self.fonts.bold, 4000).w).max().unwrap_or(0) + p(14);
        // сколько в ряд: все, по два или по одному
        let cols = [n, 2, 1].into_iter().find(|&k| k <= n && (w - g * (k - 1)) / k >= widest).unwrap_or(1);
        let bw = (w - g * (cols - 1)) / cols;
        let rows = (n + cols - 1) / cols;
        if draw {
            for (i, l) in labels.iter().enumerate() {
                let (cx, cy) = (i as i32 % cols, i as i32 / cols);
                self.button(c, x + cx * (bw + g), y + cy * (bh + g), bw, bh, l, cur == i as u8, hit(i as u8));
            }
        }
        rows * (bh + g) - g
    }

    pub(in crate::home) fn player_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Плеер", "Плашка на панели задач: что играет, кнопки, громкость колесом");
        let gap = p(12);
        let pad = p(16);
        let pl = self.pl.clone();

        // ---- превью: экран и панель задач с плашкой на её месте
        let light_bar = crate::win::light_taskbar();
        let (scr_h, bar_h) = (p(150), p(48));
        let hp = pad + scr_h + bar_h + p(28) + pad;
        card(c, &self.pal, x0, y, cw, hp, dpi);
        let (sx, sy, sw) = (x0 + pad, y + pad, cw - 2 * pad);
        let r = p(14) as f32;
        c.round_rect(sx, sy, sw, scr_h + bar_h, r, 0xFF0A0C10);
        let strip = if light_bar { 0xFFEEEEEE } else { 0xFF1C1C1C };
        let by = sy + scr_h;
        c.fill_rect(sx, by, sw, bar_h - p(14), strip);
        c.round_rect(sx, by, sw, bar_h, r, strip);
        c.round_stroke(sx, sy, sw, scr_h + bar_h, r, 1.0, self.pal.border);
        // значки посередине и часы справа
        let isz = p(28);
        for k in 0..5 {
            let ix = sx + sw / 2 - (5 * isz + 4 * p(8)) / 2 + k * (isz + p(8));
            c.round_rect(ix, by + (bar_h - isz) / 2, isz, isz, p(6) as f32, if k == 0 { 0xFF2F6FED } else if light_bar { 0xFFD5D7DB } else { 0xFF2A2D33 });
        }
        let clock = alarm::hm(alarm::local_now());
        let cr = text_r(c, &clock, self.fonts.num, sx + sw - p(14), by + bar_h / 2 - p(8), if light_bar { 0xFF1C1C1C } else { 0xFFC9CBD1 });
        // котик в трее — лапка
        c.paw((sx + sw - p(14) - cr - p(20)) as f32, (by + bar_h / 2) as f32, p(18) as f32, 0xFFFF8A3D);
        let mut masks = Masks::default();
        let w = p(plate::width(&pl)).min(sw - p(16));
        let img = plate::preview(&pl, w, bar_h, dpi, light_bar, &mut masks);
        let px0 = match pl.place {
            0 => sx + p(10),
            1 => sx + sw / 2 + (5 * isz + 4 * p(8)) / 2 + p(16),
            2 => sx + sw - p(140) - w,
            _ => sx + sw * 24 / 100,
        };
        let clip = RECT { left: sx, top: by, right: sx + sw, bottom: by + bar_h };
        blit(c, &img, px0.clamp(sx, sx + sw - w), by, clip);
        text(c, "Так плашка выглядит сейчас. Её можно перетащить мышью прямо на панели задач — встанет, куда поставишь.", self.fonts.small, x0 + pad, by + bar_h + p(10), alpha(self.pal.sub, 0xCC));
        y += hp + gap;

        // ---- три колонки
        let wide = cw >= p(900);
        let colw = if wide { (cw - 2 * gap) / 3 } else { cw };
        let inner = colw - 2 * pad;
        let xs = |i: i32| if wide { x0 + i * (colw + gap) } else { x0 };

        // стиль
        let row = p(54);
        let h_style = pad + p(28) + STYLES.len() as i32 * (row + p(6)) - p(6) + pad;
        // где и что показывать
        let flags = [("Кнопки: назад, пауза, вперёд", pl.buttons), ("Бегущая строка, если название длинное", pl.scroll), ("Карточка при наведении: время, перемотка, громкость", pl.card)];
        let places = ["Слева", "Правее значков", "Рядом с котиком", "Своё место"];
        let sizes = ["Узкая", "Обычная", "Широкая"];
        let flag_h: Vec<i32> = flags.iter().map(|(n, _)| para_h(n, self.fonts.body, inner - p(56)).max(p(24)) + p(12)).collect();
        let hp1 = self.seg_row(c, 0, 0, inner, &places, pl.place, Hit::PlPlace, false);
        let hs1 = self.seg_row(c, 0, 0, inner, &sizes, pl.size, Hit::PlSize, false);
        let h_where = pad + p(26) + hp1 + p(16) + p(26) + hs1 + p(16) + p(26) + flag_h.iter().sum::<i32>() + pad;
        // визуализатор, колесо, тишина
        let viz_txt = match pl.viz {
            0 => "Без визуализатора — больше места названию.",
            1 => "Пять полосок пляшут под громкость. Почти ничего не тратит.",
            2 => "Столбики по частотам. Около 1% процессора, только пока играет музыка.",
            _ => "Волна того, что звучит в динамиках. Около 1% процессора, только пока играет музыка.",
        };
        let narrow_note = if pl.viz > 0 && pl.size == 0 && pl.buttons { " На узкой плашке с кнопками ему нет места." } else { "" };
        let viz_txt = format!("{viz_txt}{narrow_note}");
        let wheels = ["Громкость плеера", "Громкость ПК", "Ничего"];
        let quiets = ["Через 15 мин тишины", "Через минуту", "Не прятать"];
        let hv1 = self.seg_row(c, 0, 0, inner, &viz::MODES, pl.viz, Hit::PlViz, false);
        let hv2 = self.seg_row(c, 0, 0, inner, &viz::COLORS, pl.viz_color, Hit::PlVizColor, false);
        let hw = self.seg_row(c, 0, 0, inner, &wheels, pl.wheel, Hit::PlWheel, false);
        let hq = self.seg_row(c, 0, 0, inner, &quiets, pl.quiet, Hit::PlQuiet, false);
        let vt = para_h(&viz_txt, self.fonts.small, inner);
        let h_viz = pad + p(26) + hv1 + p(6) + hv2 + p(8) + vt + p(16) + p(26) + hw + p(16) + p(26) + hq + pad;
        let hh = if wide { h_style.max(h_where).max(h_viz) } else { 0 };
        let (h_style, h_where, h_viz) = if wide { (hh, hh, hh) } else { (h_style, h_where, h_viz) };

        // стиль
        let (cx, cy) = (xs(0), y);
        card(c, &self.pal, cx, cy, colw, h_style, dpi);
        let (tw, _) = text(c, "Стиль · ", self.fonts.bold, cx + pad, cy + pad, self.pal.text);
        text(c, STYLES[pl.style.min(4) as usize].0, self.fonts.bold, cx + pad + tw, cy + pad, self.pal.accent);
        for (i, (name, about)) in STYLES.iter().enumerate() {
            let (ix, iy) = (cx + pad, cy + pad + p(28) + i as i32 * (row + p(6)));
            let on = pl.style == i as u8;
            let hot = self.hit(ix, iy, inner, row, Hit::PlStyle(i as u8));
            let rr = p(12) as f32;
            if on {
                c.glow(ix, iy, inner, row, rr, p(8), alpha(self.pal.accent, 0x26));
                c.round_rect(ix, iy, inner, row, rr, alpha(self.pal.accent, 0x14));
                c.round_stroke(ix, iy, inner, row, rr, 1.5, self.pal.accent);
            } else {
                if hot {
                    c.round_rect(ix, iy, inner, row, rr, self.pal.hover);
                }
                c.round_stroke(ix, iy, inner, row, rr, 1.0, if hot { alpha(self.pal.accent, 0x80) } else { self.pal.border });
            }
            text(c, name, self.fonts.bold, ix + p(12), iy + p(8), if on { self.pal.accent } else { self.pal.text });
            text_w(c, about, self.fonts.small, ix + p(12), iy + p(29), inner - p(24), self.pal.sub);
        }

        // где стоит, ширина, что показывать
        let (cx, cy) = (xs(1), if wide { y } else { y + h_style + gap });
        card(c, &self.pal, cx, cy, colw, h_where, dpi);
        let mut yy = cy + pad;
        text(c, "Где стоит", self.fonts.bold, cx + pad, yy, self.pal.text);
        yy += p(26);
        yy += self.seg_row(c, cx + pad, yy, inner, &places, pl.place, Hit::PlPlace, true) + p(16);
        text(c, "Ширина", self.fonts.bold, cx + pad, yy, self.pal.text);
        yy += p(26);
        yy += self.seg_row(c, cx + pad, yy, inner, &sizes, pl.size, Hit::PlSize, true) + p(16);
        text(c, "Что показывать", self.fonts.bold, cx + pad, yy, self.pal.text);
        yy += p(26);
        for (i, (name, on)) in flags.iter().enumerate() {
            let fh = flag_h[i];
            let hot = self.hit(cx + p(6), yy - p(6), colw - p(12), fh, Hit::PlFlag(i as u8));
            if hot {
                c.round_rect(cx + p(6), yy - p(6), colw - p(12), fh, p(10) as f32, self.pal.hover);
            }
            para(c, name, self.fonts.body, cx + pad, yy, inner - p(56), self.pal.text);
            self.switch(c, cx + colw - pad - p(44), yy + (fh - p(12) - p(24)) / 2, *on);
            yy += fh;
        }

        // визуализатор, колесо, тишина
        let (cx, cy) = (xs(2), if wide { y } else { cy + h_where + gap });
        card(c, &self.pal, cx, cy, colw, h_viz, dpi);
        let mut yy = cy + pad;
        text(c, "Визуализатор", self.fonts.bold, cx + pad, yy, self.pal.text);
        yy += p(26);
        yy += self.seg_row(c, cx + pad, yy, inner, &viz::MODES, pl.viz, Hit::PlViz, true) + p(6);
        yy += self.seg_row(c, cx + pad, yy, inner, &viz::COLORS, pl.viz_color, Hit::PlVizColor, true) + p(8);
        yy += para(c, &viz_txt, self.fonts.small, cx + pad, yy, inner, self.pal.sub) + p(16);
        text(c, "Колесо мыши над плашкой", self.fonts.bold, cx + pad, yy, self.pal.text);
        yy += p(26);
        yy += self.seg_row(c, cx + pad, yy, inner, &wheels, pl.wheel, Hit::PlWheel, true) + p(16);
        text(c, "Когда ничего не играет — прятать", self.fonts.bold, cx + pad, yy, self.pal.text);
        yy += p(26);
        self.seg_row(c, cx + pad, yy, inner, &quiets, pl.quiet, Hit::PlQuiet, true);
        if wide { y + hh } else { cy + h_viz }
    }
}
