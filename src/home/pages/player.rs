//! Плеер: где стоит плашка, стиль, размер, что показывать, колесо, тишина.

use crate::home::*;
use crate::plate::{self, Masks, STYLES};
use crate::viz;

impl Home {
    pub(in crate::home) fn player_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Плеер", "Плашка на панели задач: что играет, кнопки, громкость колесом. Всё меняется сразу.");
        let gap = p(14);
        let pad = p(16);
        let lw = p(330);
        let pl = self.pl.clone();
        let bh = p(34);
        let bw2 = (lw - 2 * pad - p(8)) / 2;
        let top_right = y;

        // где стоит
        let h1 = p(178);
        card(c, &self.pal, x0, y, lw, h1, dpi);
        text(c, "Где стоит", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let names = ["Слева", "Правее значков", "Рядом с котиком", "Своё место"];
        for (i, name) in names.iter().enumerate() {
            let bx = x0 + pad + (i as i32 % 2) * (bw2 + p(8));
            let by = y + p(42) + (i as i32 / 2) * (bh + p(8));
            self.button(c, bx, by, bw2, bh, name, pl.place == i as u8, Hit::PlPlace(i as u8));
        }
        para(c, "Или просто перетащи плашку мышью — встанет, куда поставишь.", self.fonts.small, x0 + pad, y + p(42) + 2 * (bh + p(8)) - p(2), lw - 2 * pad, self.pal.sub);
        y += h1 + gap;

        // размер
        let h2 = p(90);
        card(c, &self.pal, x0, y, lw, h2, dpi);
        text(c, "Ширина", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let bw3 = (lw - 2 * pad - 2 * p(8)) / 3;
        for (i, name) in ["Узкая", "Обычная", "Широкая"].iter().enumerate() {
            self.button(c, x0 + pad + i as i32 * (bw3 + p(8)), y + p(42), bw3, bh, name, pl.size == i as u8, Hit::PlSize(i as u8));
        }
        y += h2 + gap;

        // что показывать
        let flags = [("Кнопки: назад, пауза, вперёд", pl.buttons), ("Бегущая строка, если название длинное", pl.scroll), ("Карточка при наведении: время, перемотка, громкость", pl.card)];
        let h3 = p(48) + flags.len() as i32 * p(32);
        card(c, &self.pal, x0, y, lw, h3, dpi);
        text(c, "Что показывать", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        for (i, (name, on)) in flags.iter().enumerate() {
            let ix = x0 + pad;
            let iy = y + p(42) + i as i32 * p(32);
            let hot = self.hit(ix - p(4), iy - p(4), lw - 2 * pad + p(8), p(28), Hit::PlFlag(i as u8));
            if hot {
                c.round_rect(ix - p(4), iy - p(4), lw - 2 * pad + p(8), p(28), p(8) as f32, self.pal.hover);
            }
            let bs = p(18);
            let by = iy + p(1);
            if *on {
                c.round_rect(ix, by, bs, bs, p(5) as f32, self.pal.accent);
                c.paw((ix + bs / 2) as f32, (by + bs / 2) as f32, p(12) as f32, self.pal.on_accent);
            } else {
                c.round_rect(ix, by, bs, bs, p(5) as f32, self.pal.border);
                c.round_rect(ix + p(2), by + p(2), bs - p(4), bs - p(4), p(3) as f32, self.pal.card);
            }
            let m = mask_of(name, self.fonts.body, lw - 2 * pad - bs - p(10));
            c.mask(&m, ix + bs + p(8), by + (bs - m.h) / 2, self.pal.text);
        }
        y += h3 + gap;

        // визуализатор
        let viz_txt = match pl.viz {
            0 => "Без визуализатора — больше места названию.",
            1 => "Пять полосок пляшут под громкость программы, которая играет. Почти ничего не тратит.",
            2 => "Столбики по частотам: басы слева, высокие справа. Котик слушает то, что звучит в динамиках (не микрофон): около 1% процессора, только пока играет музыка.",
            _ => "Звуковая волна того, что звучит в динамиках (не микрофон): около 1% процессора, только пока играет музыка.",
        };
        let narrow = if pl.viz > 0 && pl.size == 0 && pl.buttons { " На узкой плашке с кнопками ему нет места — выбери обычную или широкую." } else { "" };
        let viz_txt = format!("{viz_txt}{narrow}");
        let vt_h = para_h(&viz_txt, self.fonts.small, lw - 2 * pad);
        let hv = p(42) + 2 * (bh + p(8)) + vt_h + p(14) + p(24) + bh + p(14);
        card(c, &self.pal, x0, y, lw, hv, dpi);
        text(c, "Визуализатор", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        for (i, name) in viz::MODES.iter().enumerate() {
            let bx = x0 + pad + (i as i32 % 2) * (bw2 + p(8));
            let by = y + p(42) + (i as i32 / 2) * (bh + p(8));
            self.button(c, bx, by, bw2, bh, name, pl.viz == i as u8, Hit::PlViz(i as u8));
        }
        let mut vy = y + p(42) + 2 * (bh + p(8));
        para(c, &viz_txt, self.fonts.small, x0 + pad, vy, lw - 2 * pad, self.pal.sub);
        vy += vt_h + p(14);
        text(c, "Цвет", self.fonts.body, x0 + pad, vy, self.pal.sub);
        vy += p(24);
        for (i, name) in viz::COLORS.iter().enumerate() {
            self.button(c, x0 + pad + i as i32 * (bw3 + p(8)), vy, bw3, bh, name, pl.viz_color == i as u8, Hit::PlVizColor(i as u8));
        }
        y += hv + gap;

        // колесо
        let wheel_txt = match pl.wheel {
            0 => "Меняется громкость самой программы в микшере Windows (как ползунок программы в «Громкости»); итоговая громкость — ползунок сайта × громкость программы × громкость компьютера. Если котик живёт в браузере, на музыкальных сайтах колесо двигает ползунок самого сайта.",
            1 => "Меняется громкость всего компьютера — как клавишами громкости.",
            _ => "Колесо над плашкой ничего не делает.",
        };
        let wt_h = para_h(wheel_txt, self.fonts.small, lw - 2 * pad);
        let h4 = p(42) + 3 * (bh + p(8)) + wt_h + p(10);
        card(c, &self.pal, x0, y, lw, h4, dpi);
        text(c, "Колесо мыши над плашкой", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        for (i, name) in ["Громкость плеера", "Громкость компьютера", "Ничего"].iter().enumerate() {
            self.button(c, x0 + pad, y + p(42) + i as i32 * (bh + p(8)), lw - 2 * pad, bh, name, pl.wheel == i as u8, Hit::PlWheel(i as u8));
        }
        para(c, wheel_txt, self.fonts.small, x0 + pad, y + p(42) + 3 * (bh + p(8)), lw - 2 * pad, self.pal.sub);
        y += h4 + gap;

        // тишина
        let h5 = p(42) + 3 * (bh + p(8)) + p(8);
        card(c, &self.pal, x0, y, lw, h5, dpi);
        text(c, "Когда ничего не играет", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        for (i, name) in ["Прятать через 15 минут тишины", "Прятать через минуту без музыки", "Не прятать"].iter().enumerate() {
            self.button(c, x0 + pad, y + p(42) + i as i32 * (bh + p(8)), lw - 2 * pad, bh, name, pl.quiet == i as u8, Hit::PlQuiet(i as u8));
        }
        y += h5 + gap;

        // котик в браузере: точнее песня, перемотка, громкость сайта, лайк
        let about = "Поселить котика в браузер — плеер точнее узнаёт песню с сайта, а с карточки над плашкой можно мотать песню, менять громкость на самом сайте и ставить «Нравится» (Яндекс Музыка, YouTube Music, VK, Spotify, SoundCloud и другие).";
        let list: Vec<_> = crate::browser::ALL.into_iter().filter(|b| b.exe().is_some()).collect();
        let ab_h = para_h(about, self.fonts.small, lw - 2 * pad);
        // шаги установки — под кнопкой того браузера, который ставят
        let guide = self.ext_guide.clone().filter(|g| !crate::browser::seen(g.0));
        let step_w = lw - 2 * pad - p(18);
        let steps_h = guide.as_ref().filter(|g| list.contains(&g.0)).map_or(0, |g| g.1.iter().map(|t| para_h(t, self.fonts.small, step_w) + p(6)).sum::<i32>() + p(4));
        let h6 = p(42) + ab_h + p(8) + list.len() as i32 * (bh + p(8)) + steps_h + p(4);
        card(c, &self.pal, x0, y, lw, h6, dpi);
        text(c, "Котик в браузере", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let mut by = y + p(42);
        by += para(c, about, self.fonts.small, x0 + pad, by, lw - 2 * pad, self.pal.sub) + p(8);
        for b in list {
            let seen = crate::browser::seen(b);
            let label = if seen { format!("{} — живёт ✓", b.title()) } else { format!("Поселить в {}", b.title()) };
            self.button(c, x0 + pad, by, lw - 2 * pad, bh, &label, !seen, Hit::ExtInstall(b as u8));
            by += bh + p(8);
            if let Some(g) = guide.as_ref().filter(|g| g.0 == b) {
                for (i, t) in g.1.iter().enumerate() {
                    text(c, &format!("{}.", i + 1), self.fonts.small, x0 + pad, by, self.pal.accent);
                    by += para(c, t, self.fonts.small, x0 + pad + p(18), by, step_w, self.pal.text) + p(6);
                }
                by += p(4);
            }
        }
        let left_bottom = y + h6;

        // стили с живым предпросмотром
        let rx = x0 + lw + p(24);
        let rw = cw - lw - p(24);
        let mut ry = top_right;
        let (_, hh) = text(c, "Стиль — выбери, что нравится", self.fonts.head, rx, ry, self.pal.sub);
        ry += hh + p(8);
        let light_bar = crate::win::light_taskbar();
        let strip = if light_bar { 0xFFEEEEEE } else { 0xFF1C1C1C };
        let bar_h = p(48);
        let mut masks = Masks::default();
        for (i, (name, about)) in STYLES.iter().enumerate() {
            let on = pl.style == i as u8;
            let item_h = bar_h + p(52);
            let hot = self.hit(rx, ry, rw, item_h, Hit::PlStyle(i as u8));
            card(c, &self.pal, rx, ry, rw, item_h, dpi);
            if on {
                c.round_rect(rx, ry, rw, item_h, p(12) as f32, self.pal.accent);
                c.round_rect(rx + p(2), ry + p(2), rw - p(4), item_h - p(4), p(10) as f32, self.pal.card);
            } else if hot {
                c.round_rect(rx + 1, ry + 1, rw - 2, item_h - 2, p(11) as f32, self.pal.hover);
            }
            // кусочек панели задач с плашкой
            let (sx, sy, sw) = (rx + p(10), ry + p(10), rw - p(20));
            c.round_rect(sx, sy, sw, bar_h, p(6) as f32, strip);
            let demo = crate::config::Player { style: i as u8, scroll: false, ..pl.clone() };
            let w = p(plate::width(&demo)).min(sw - p(16));
            let img = plate::preview(&demo, w, bar_h, dpi, light_bar, &mut masks);
            let clip = RECT { left: sx, top: sy, right: sx + sw, bottom: sy + bar_h };
            blit(c, &img, sx + p(8), sy, clip);
            let ty = sy + bar_h + p(8);
            let (nw, _) = text(c, name, self.fonts.bold, rx + p(14), ty, if on { self.pal.accent } else { self.pal.text });
            let m = mask_of(about, self.fonts.small, rw - nw - p(40));
            c.mask(&m, rx + p(14) + nw + p(10), ty + p(2), self.pal.sub);
            ry += item_h + p(10);
        }
        left_bottom.max(ry)
    }
}

