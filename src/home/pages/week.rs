//! Кошачья неделя: газета за неделю и настройки фактов.

use crate::home::*;
use crate::week;

use super::meter::alpha;

const DAYS: [&str; 7] = ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"];

impl Home {
    pub(in crate::home) fn week_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Кошачья неделя", "Газета за неделю: время, программы, клавиши и мышка");
        let (gap, pad) = (p(12), p(18));
        let small = self.fonts.small;
        let r = week::report(self.week_back);
        let wide = cw >= p(760);
        let col4 = (cw - 3 * gap) / 4;

        // ---- какая неделя: ‹ название ›
        let label = match self.week_back {
            0 => "Эта неделя".to_string(),
            1 => "Прошлая неделя".to_string(),
            n => format!("{n} {} назад", if n <= 4 { "недели" } else { "недель" }),
        };
        let nw = p(190);
        let sx = x0 + cw - nw - 2 * p(34) - 2 * p(8);
        self.button(c, sx, y + p(4), p(34), p(34), "‹", false, Hit::WeekBack(1));
        text_c(c, &label, self.fonts.bold, sx + p(42) + nw / 2, y + p(12), self.pal.text);
        text_c(c, &r.title, small, sx + p(42) + nw / 2, y + p(32), self.pal.sub);
        let can_next = self.week_back > 0;
        if can_next {
            self.button(c, sx + p(50) + nw, y + p(4), p(34), p(34), "›", false, Hit::WeekBack(-1));
        } else {
            c.round_stroke(sx + p(50) + nw, y + p(4), p(34), p(34), p(17) as f32, 1.0, alpha(self.pal.border, 0x80));
            text_c(c, "›", self.fonts.body, sx + p(50) + nw + p(17), y + p(21), alpha(self.pal.sub, 0x60));
        }
        if wide {
            text_w(c, "Только числа — что ты печатаешь, котик не запоминает", small, x0, y + p(14), sx - x0 - p(16), self.pal.sub);
        }
        y += p(54);

        if r.days == 0 {
            let msg = if self.week_back == 0 { "Котик только начал считать — загляни через пару дней" } else { "За эту неделю у котика нет записей" };
            let h = p(64);
            card(c, &self.pal, x0, y, cw, h, dpi);
            text_w(c, msg, self.fonts.body, x0 + pad, y + p(22), cw - 2 * pad, self.pal.sub);
            y += h + gap;
            return self.week_settings(c, x0, y, if wide { col4 * 2 + gap } else { cw }, 0);
        }

        // ---- большие числа
        let bw = if wide { col4 } else { (cw - gap) / 2 };
        let bh = p(112);
        for (i, (l, v, d)) in r.big.iter().enumerate() {
            let i = i as i32;
            let (bx, by) = if wide { (x0 + i * (col4 + gap), y) } else { (x0 + (i % 2) * (bw + gap), y + (i / 2) * (bh + gap)) };
            card(c, &self.pal, bx, by, bw, bh, dpi);
            text_w(c, l, small, bx + pad, by + pad, bw - 2 * pad, self.pal.sub);
            text_w(c, v, self.fonts.num_big, bx + pad, by + pad + p(22), bw - 2 * pad, self.pal.accent);
            if let Some(d) = d {
                let (t, col) = if d.abs() < 5 { ("как на прошлой".to_string(), self.pal.sub) } else if *d > 0 { (format!("+{d}% к прошлой"), self.pal.accent) } else { (format!("−{}% к прошлой", -d), self.pal.sub) };
                text_w(c, &t, small, bx + pad, by + bh - pad - p(16), bw - 2 * pad, col);
            }
        }
        y += if wide { bh } else { r.big.len().div_ceil(2) as i32 * (bh + gap) - gap } + gap;

        // ---- часы по дням, программы, настройки
        let (cw2, cw1) = if wide { (2 * col4 + gap, col4) } else { (cw, cw) };
        let top_h = pad + p(30) + r.top.len().max(1) as i32 * p(44) + p(4);
        let set_h = self.week_settings(c, 0, 0, cw1, -1);
        let chart_h = p(220);
        let rowh = if wide { chart_h.max(top_h).max(set_h) } else { chart_h };
        // график
        card(c, &self.pal, x0, y, cw2, rowh, dpi);
        text(c, "Часы за компьютером", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let max = r.daily.iter().copied().max().unwrap_or(0).max(1);
        let best = r.daily.iter().enumerate().max_by_key(|x| *x.1).map(|x| x.0).unwrap_or(0);
        let (gx, gw) = (x0 + pad, cw2 - 2 * pad);
        let bwid = (gw - 6 * p(10)) / 7;
        let (gt, gb) = (y + pad + p(48), y + rowh - pad - p(22));
        for (i, &v) in r.daily.iter().enumerate() {
            let bx = gx + i as i32 * (bwid + p(10));
            let h = ((gb - gt) as f64 * v as f64 / max as f64) as i32;
            let col = if i == best { self.pal.accent } else { alpha(self.pal.accent, 0x70) };
            if v > 0 {
                let h = h.max(p(6));
                if i == best {
                    c.glow(bx, gb - h, bwid, h, p(8) as f32, p(8), alpha(self.pal.accent, 0x40));
                }
                c.round_rect(bx, gb - h, bwid, h, p(8).min(h / 2) as f32, col);
                let hrs = format!("{:.1}", v as f64 / 3600.0).replace('.', ",");
                text_c(c, &hrs, self.fonts.num, bx + bwid / 2, gb - h - p(12), if i == best { self.pal.text } else { self.pal.sub });
            } else {
                c.round_rect(bx, gb - p(4), bwid, p(4), p(2) as f32, self.pal.track);
            }
            text_c(c, DAYS[i], small, bx + bwid / 2, gb + p(12), self.pal.sub);
        }
        // программы
        let (tx, ty) = if wide { (x0 + cw2 + gap, y) } else { (x0, y + rowh + gap) };
        let th = if wide { rowh } else { top_h };
        card(c, &self.pal, tx, ty, cw1, th, dpi);
        text(c, "Больше всего времени", self.fonts.bold, tx + pad, ty + pad, self.pal.text);
        let tmax = r.top.first().map_or(1, |t| t.1.max(1));
        if r.top.is_empty() {
            text(c, "пока мало данных", small, tx + pad, ty + pad + p(34), self.pal.sub);
        }
        for (i, (n, v)) in r.top.iter().enumerate() {
            let iy = ty + pad + p(30) + i as i32 * p(44);
            let vt = week::dur(*v);
            let vw = text_r(c, &vt, self.fonts.num, tx + cw1 - pad, iy + p(2), self.pal.text);
            text_w(c, n, self.fonts.body, tx + pad, iy, cw1 - 2 * pad - vw - p(10), self.pal.text);
            bar(c, tx + pad, iy + p(26), cw1 - 2 * pad, p(4), *v as f32 / tmax as f32, self.pal.accent, self.pal.track);
        }
        // настройки
        let (sx2, sy2) = if wide { (x0 + cw2 + gap + cw1 + gap, y) } else { (x0, ty + th + gap) };
        self.week_settings(c, sx2, sy2, cw1, if wide { rowh } else { 0 });
        y = if wide { y + rowh } else { sy2 + set_h };
        y += gap;

        // ---- полезное и забавное
        let lw = if wide { (cw - gap) / 2 } else { cw };
        let lists = [("Полезное", &r.useful), ("Забавное", &r.fun)];
        let hs: Vec<i32> = lists.iter().map(|(_, l)| self.week_card(c, 0, 0, lw, "", l, 0, false)).collect();
        let hh = if wide { hs[0].max(hs[1]) } else { 0 };
        let mut ly = y;
        for (k, (t, l)) in lists.iter().enumerate() {
            let (lx, yy) = if wide { (x0 + k as i32 * (lw + gap), y) } else { (x0, ly) };
            let h = self.week_card(c, lx, yy, lw, t, l, hh, true);
            ly = yy + h + gap;
        }
        if wide { y + hh } else { ly - gap }
    }

    /// Карточка «Факт дня» и «Газета». `min_h < 0` — только измерить.
    fn week_settings(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, min_h: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let inner = w - 2 * pad;
        let h = (pad + p(44) + p(16) + p(24) + p(34) + p(8) + p(34) + pad).max(min_h);
        if min_h < 0 {
            return h;
        }
        let s = week::settings();
        card(c, &self.pal, x, y, w, h, dpi);
        let hot = self.hit(x + p(6), y + p(6), w - p(12), pad + p(40), Hit::WeekFacts);
        if hot {
            c.round_rect(x + p(6), y + p(6), w - p(12), pad + p(40), p(10) as f32, self.pal.hover);
        }
        text_w(c, "Факт дня вечером", self.fonts.bold, x + pad, y + pad, inner - p(54), self.pal.text);
        text_w(c, "после 20:00", self.fonts.small, x + pad, y + pad + p(22), inner - p(54), self.pal.sub);
        self.switch(c, x + w - pad - p(44), y + pad + p(6), s.facts);
        let mut yy = y + pad + p(44) + p(16);
        c.fill_rect(x + pad, yy - p(8), inner, 1, self.pal.border);
        text(c, "Газета", self.fonts.bold, x + pad, yy, self.pal.text);
        yy += p(24);
        self.pill_stepper(c, x + pad, yy, inner, &capital(week::DAY_NAMES[s.news_day as usize % 7]), Hit::NewsDay(-1), Hit::NewsDay(1), true);
        yy += p(42);
        self.pill_stepper(c, x + pad, yy, inner, &format!("{}:00", s.news_hour), Hit::NewsHour(-1), Hit::NewsHour(1), true);
        h
    }

    /// Список с точками. Без `draw` только мерит.
    #[allow(clippy::too_many_arguments)]
    fn week_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, title: &str, lines: &[String], min_h: i32, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let tw = cw - 2 * pad - p(18);
        let rows: Vec<i32> = lines.iter().map(|l| para_h(l, self.fonts.body, tw) + p(16)).collect();
        let h = (pad + p(28) + rows.iter().sum::<i32>() + p(4)).max(min_h);
        if !draw {
            return h;
        }
        card(c, &self.pal, x0, y, cw, h, dpi);
        text(c, title, self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let mut ry = y + pad + p(28);
        for (l, rh) in lines.iter().zip(&rows) {
            c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            c.round_rect(x0 + pad + p(2), ry + p(15), p(6), p(6), p(3) as f32, self.pal.accent);
            para(c, l, self.fonts.body, x0 + pad + p(18), ry + p(8), tw, self.pal.text);
            ry += rh;
        }
        h
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}
