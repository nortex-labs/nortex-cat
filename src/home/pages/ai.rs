//! Нейросети за работой: какие нейросети видит котик и подключение одной кнопкой.

use crate::agents::{Agent, ALL};
use crate::home::*;

use super::meter::alpha;

const HOOKS: &str = "Котик прописывает свои хуки в настройки нейросети, чужие не трогает. Прежний файл остаётся рядом с припиской «.bak-claudecat». Отключить — убрать только хуки котика.";

impl Home {
    fn dot(&self, c: &mut Canvas, cx: i32, cy: i32, col: u32, lit: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        if lit {
            c.glow(cx - p(5), cy - p(5), p(10), p(10), p(5) as f32, p(6), alpha(col, 0x80));
        }
        c.round_rect(cx - p(5), cy - p(5), p(10), p(10), p(5) as f32, col);
    }

    pub(in crate::home) fn ai_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let y = self.header(c, x0, "Нейросети", "Котик показывает, что делает нейросеть: думает, пишет код, ждёт ответа");
        let (gap, pad) = (p(12), p(18));
        let small = self.fonts.small;
        let cols = if cw >= p(720) { 3 } else { 1 };
        let tw = (cw - gap * (cols - 1)) / cols;
        let inner = tw - 2 * pad;

        // ---- плитки нейросетей
        struct A { a: Agent, inst: bool, conn: bool, note: Option<String> }
        let list: Vec<A> = ALL.iter().map(|&a| A { a, inst: a.installed(), conn: a.connected(), note: self.ai_note.iter().find(|(x, _)| *x == a).map(|(_, n)| n.clone()) }).collect();
        let base = pad + p(24) + p(10) + p(40) + p(16) + p(34) + pad;
        let hs: Vec<i32> = list.iter().map(|x| base + x.note.as_ref().map_or(0, |n| para_h(n, small, inner) + p(10))).collect();
        let mut yy = y;
        for row in 0..list.len().div_ceil(cols as usize) {
            let idx: Vec<usize> = (row * cols as usize..((row + 1) * cols as usize).min(list.len())).collect();
            let rh = idx.iter().map(|&i| hs[i]).max().unwrap_or(0);
            for (k, &i) in idx.iter().enumerate() {
                let x = &list[i];
                let tx = x0 + k as i32 * (tw + gap);
                card(c, &self.pal, tx, yy, tw, rh, dpi);
                let r = p(14) as f32;
                if x.conn {
                    c.glow(tx, yy, tw, rh, r, p(12), alpha(self.pal.accent, 0x18));
                    c.round_stroke(tx, yy, tw, rh, r, 1.0, alpha(self.pal.accent, 0x80));
                }
                let (st, sub, col) = match (x.inst, x.conn) {
                    (_, true) => ("Подключена", "котик видит её работу", self.pal.accent),
                    (true, false) => ("Не подключена", "есть на этом компьютере", self.pal.text),
                    (false, false) => ("Не найдена", "на этом компьютере", self.pal.sub),
                };
                self.dot(c, tx + pad + p(5), yy + pad + p(11), if x.conn { self.pal.accent } else if x.inst { self.pal.sub } else { self.pal.border }, x.conn);
                text_w(c, x.a.title(), self.fonts.head, tx + pad + p(20), yy + pad, inner - p(20), self.pal.text);
                let mut ty = yy + pad + p(34);
                text_w(c, st, self.fonts.bold, tx + pad, ty, inner, col);
                ty += p(20);
                text_w(c, sub, small, tx + pad, ty, inner, self.pal.sub);
                ty += p(30);
                if let Some(n) = &x.note {
                    para(c, n, small, tx + pad, ty, inner, self.pal.text);
                }
                let by = yy + rh - pad - p(34);
                if x.conn {
                    let bw = mask_of("Отключить", self.fonts.bold, 4000).w + p(36);
                    self.button(c, tx + pad, by, bw, p(34), "Отключить", false, Hit::AgentOff(x.a as u8));
                } else if x.inst {
                    let bw = mask_of("Подключить", self.fonts.bold, 4000).w + p(36);
                    self.button(c, tx + pad, by, bw, p(34), "Подключить", true, Hit::AgentOn(x.a as u8));
                } else {
                    text_w(c, "поставь её — котик увидит сам", small, tx + pad, by + p(9), inner, alpha(self.pal.sub, 0xB0));
                }
            }
            yy += rh + gap;
        }

        // ---- браузеры слева, двойной клик и хуки справа
        let wide = cols > 1;
        let lw = if wide { 2 * tw + gap } else { cw };
        let rw = if wide { tw } else { cw };
        let hb = self.ai_browsers(c, x0, yy, lw, 0, false);
        let hd = pad + p(28) + p(32) + pad;
        let hh = pad + p(28) + para_h(HOOKS, small, rw - 2 * pad) + pad;
        let (hb, hh) = if wide { let m = hb.max(hd + gap + hh); (m, m - hd - gap) } else { (hb, hh) };
        self.ai_browsers(c, x0, yy, lw, hb, true);
        let (rx, mut ry) = if wide { (x0 + lw + gap, yy) } else { (x0, yy + hb + gap) };
        card(c, &self.pal, rx, ry, rw, hd, dpi);
        text(c, "Двойной клик по котику", self.fonts.bold, rx + pad, ry + pad, self.pal.text);
        let term = crate::app::dbl_term();
        let bw = (rw - 2 * pad - p(6)) / 2;
        self.button(c, rx + pad, ry + pad + p(28), bw, p(32), "Кошкин дом", !term, Hit::DblTerm(false));
        self.button(c, rx + pad + bw + p(6), ry + pad + p(28), bw, p(32), "Терминал", term, Hit::DblTerm(true));
        ry += hd + gap;
        card(c, &self.pal, rx, ry, rw, hh, dpi);
        text(c, "Как подключается", self.fonts.bold, rx + pad, ry + pad, self.pal.text);
        para(c, HOOKS, small, rx + pad, ry + pad + p(28), rw - 2 * pad, self.pal.sub);
        if wide { yy + hb } else { ry + hh }
    }

    /// Нейросети в браузере: карточка со строкой на каждый установленный браузер. Возвращает высоту.
    fn ai_browsers(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, min_h: i32, draw: bool) -> i32 {
        use crate::browser::{self, ALL as BROWSERS};
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let small = self.fonts.small;
        let inner = cw - 2 * pad;
        let list: Vec<_> = BROWSERS.into_iter().filter(|b| b.exe().is_some()).collect();
        let bw = p(200);
        let rows: Vec<(crate::browser::Browser, bool, Option<(crate::browser::Browser, Vec<String>, String)>)> = list
            .into_iter()
            .map(|b| {
                let seen = browser::seen(b);
                let g = self.ext_guide.clone().filter(|g| g.0 == b && !seen);
                (b, seen, g)
            })
            .collect();
        let row_h = |g: &Option<(crate::browser::Browser, Vec<String>, String)>| {
            p(60) + g.as_ref().map_or(0, |g| g.1.iter().map(|s| para_h(s, small, inner - p(50)) + p(8)).sum::<i32>() + p(6) + if g.2.is_empty() { 0 } else { p(42) })
        };
        let body: i32 = if rows.is_empty() { p(40) } else { rows.iter().map(|r| row_h(&r.2)).sum() };
        let h = (pad + p(26) + body + p(4)).max(min_h);
        if !draw {
            return h;
        }
        card(c, &self.pal, x0, y, cw, h, dpi);
        text(c, "В браузере: ChatGPT, Claude, Gemini", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        if cw > p(520) {
            text_r(c, "через расширение Nortex Cat", small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        }
        let mut ry = y + pad + p(26);
        if rows.is_empty() {
            text(c, "Не нашёл ни Firefox, ни Chrome, ни Edge", small, x0 + pad, ry + p(12), self.pal.sub);
        }
        for (b, seen, guide) in rows {
            let rh = row_h(&guide);
            c.fill_rect(x0 + pad, ry, inner, 1, self.pal.border);
            self.dot(c, x0 + pad + p(5), ry + p(30), if seen { self.pal.accent } else { self.pal.sub }, seen);
            let tw = inner - bw - p(32);
            text_w(c, b.title(), self.fonts.bold, x0 + pad + p(22), ry + p(11), tw, self.pal.text);
            let (status, col) = if seen {
                ("Расширение работает — котик видит нейросети", self.pal.accent)
            } else if guide.is_some() {
                ("Жду, когда расширение отзовётся…", self.pal.text)
            } else {
                ("Нужно расширение — котик проведёт по шагам", self.pal.sub)
            };
            text_w(c, status, small, x0 + pad + p(22), ry + p(32), tw, col);
            let label = if seen { "Поставить заново" } else if guide.is_some() { "Открыть ещё раз" } else { "Установить расширение" };
            self.button(c, x0 + cw - pad - bw, ry + p(13), bw, p(34), label, !seen && guide.is_none(), Hit::ExtInstall(b as u8));
            if let Some((_, steps, copied)) = guide {
                let mut sy = ry + p(60);
                for (i, s) in steps.iter().enumerate() {
                    text(c, &(i + 1).to_string(), self.fonts.num, x0 + pad + p(22), sy, self.pal.accent);
                    sy += para(c, s, small, x0 + pad + p(44), sy + p(1), inner - p(50), self.pal.text) + p(8);
                }
                if !copied.is_empty() {
                    self.button(c, x0 + pad + p(22), sy + p(4), p(230), p(32), "Скопировать путь ещё раз", false, Hit::ExtCopy);
                }
            }
            ry += rh;
        }
        h
    }
}

/// Подключить или отключить нейросеть. Возвращает, что сказать под ней.
pub(in crate::home) fn toggle_agent(a: Agent, on: bool) -> String {
    let installed = crate::install::install_dir().join("claudecat.exe");
    let exe = if installed.exists() { installed } else { std::env::current_exe().unwrap_or(installed) };
    let r = if on { a.connect(&exe) } else { a.disconnect() };
    crate::mood::note(&format!("нейросети: {} {}", a.code(), if on { "подключена" } else { "отключена" }));
    match r {
        Ok(()) if on => a.after_connect().to_string(),
        Ok(()) => "Хуки котика убраны.".to_string(),
        Err(e) => e,
    }
}
