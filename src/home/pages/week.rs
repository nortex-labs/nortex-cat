//! Кошачья неделя: газета за неделю и настройки фактов.

use crate::home::*;
use crate::week;

impl Home {
    pub(in crate::home) fn week_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Кошачья неделя", "Только числа: время, нажатия, метры мышкой. Что ты печатаешь, котик не запоминает.");
        let (gap, pad) = (p(14), p(16));
        let r = week::report(self.week_back);

        // какая неделя
        let h = p(72);
        card(c, &self.pal, x0, y, cw, h, dpi);
        let label = match self.week_back {
            0 => "Эта неделя".to_string(),
            1 => "Прошлая неделя".to_string(),
            n => format!("{n} {} назад", if n <= 4 { "недели" } else { "недель" }),
        };
        text(c, &label, self.fonts.mid, x0 + pad, y + p(12), self.pal.text);
        text(c, &r.title, self.fonts.small, x0 + pad, y + p(44), self.pal.sub);
        let bw = p(44);
        self.button(c, x0 + cw - pad - bw, y + p(18), bw, p(36), "→", false, Hit::WeekBack(-1));
        self.button(c, x0 + cw - pad - 2 * bw - p(8), y + p(18), bw, p(36), "←", false, Hit::WeekBack(1));
        y += h + gap;

        if r.days == 0 {
            let msg = if self.week_back == 0 { "Котик только начал считать — загляни через пару дней." } else { "За эту неделю у котика нет записей." };
            let h = p(60);
            card(c, &self.pal, x0, y, cw, h, dpi);
            text_w(c, msg, self.fonts.body, x0 + pad, y + p(20), cw - 2 * pad, self.pal.sub);
            y += h + gap;
        } else {
            for (title, lines) in [("Полезное", &r.useful), ("Забавное", &r.fun), ("По сравнению с прошлой неделей, в среднем за день", &r.compare)] {
                if lines.is_empty() {
                    continue;
                }
                y = self.week_card(c, x0, y, cw, title, lines) + gap;
            }
        }

        // настройки
        let s = week::settings();
        let h = p(148);
        card(c, &self.pal, x0, y, cw, h, dpi);
        text(c, "Факт дня вечером", self.fonts.bold, x0 + pad, y + p(18), self.pal.text);
        text(c, "После 20:00, когда ты за компьютером, — одно облачко", self.fonts.small, x0 + pad, y + p(40), self.pal.sub);
        self.button(c, x0 + cw - pad - p(140), y + p(14), p(140), p(34), if s.facts { "Включено" } else { "Выключено" }, s.facts, Hit::WeekFacts);
        c.fill_rect(x0 + pad, y + p(64), cw - 2 * pad, 1, self.pal.border);
        text(c, "Газета", self.fonts.bold, x0 + pad, y + p(84), self.pal.text);
        let when = format!("{}, {}:00", capital(week::DAY_NAMES[s.news_day as usize % 7]), s.news_hour);
        text(c, &when, self.fonts.body, x0 + pad, y + p(108), self.pal.sub);
        let (bx, sb, by) = (x0 + cw - pad, p(38), y + p(100));
        // день: [←][→]   час: [←][→]
        self.button(c, bx - sb, by, sb, p(34), "→", false, Hit::NewsHour(1));
        self.button(c, bx - 2 * sb - p(4), by, sb, p(34), "←", false, Hit::NewsHour(-1));
        text_c(c, "час", self.fonts.small, bx - sb - p(2), by - p(14), self.pal.sub);
        let dx = bx - 2 * sb - p(24);
        self.button(c, dx - sb, by, sb, p(34), "→", false, Hit::NewsDay(1));
        self.button(c, dx - 2 * sb - p(4), by, sb, p(34), "←", false, Hit::NewsDay(-1));
        text_c(c, "день", self.fonts.small, dx - sb - p(2), by - p(14), self.pal.sub);
        y += h + gap;
        y
    }

    fn week_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, title: &str, lines: &[String]) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let tw = cw - 2 * pad;
        let items: Vec<String> = lines.iter().map(|l| format!("• {l}")).collect();
        let rows: Vec<i32> = items.iter().map(|l| para_h(l, self.fonts.body, tw) + p(8)).collect();
        let h = p(16) + p(30) + rows.iter().sum::<i32>() + p(8);
        card(c, &self.pal, x0, y, cw, h, dpi);
        text(c, title, self.fonts.bold, x0 + pad, y + p(16), self.pal.sub);
        let mut ry = y + p(46);
        for (l, rh) in items.iter().zip(&rows) {
            para(c, l, self.fonts.body, x0 + pad, ry, tw, self.pal.text);
            ry += rh;
        }
        y + h
    }
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}
