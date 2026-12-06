//! Нейросети за работой: какие нейросети видит котик и подключение одной кнопкой.

use crate::agents::{Agent, ALL};
use crate::home::*;

impl Home {
    pub(in crate::home) fn ai_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Нейросети", "Котик показывает, что делает нейросеть: думает, пишет код, ждёт твоего ответа.");
        let (gap, pad) = (p(14), p(16));
        // двойной клик по котику: Кошкин дом или терминал
        let h = p(64);
        card(c, &self.pal, x0, y, cw, h, dpi);
        text(c, "Двойной клик по котику", self.fonts.bold, x0 + pad, y + p(14), self.pal.text);
        text(c, "что открыть", self.fonts.small, x0 + pad, y + p(36), self.pal.sub);
        let term = crate::app::dbl_term();
        let bw = p(150);
        let bx = x0 + cw - pad - 2 * bw - p(8);
        self.button(c, bx, y + p(15), bw, p(34), "Кошкин дом", !term, Hit::DblTerm(false));
        self.button(c, bx + bw + p(8), y + p(15), bw, p(34), "Терминал", term, Hit::DblTerm(true));
        y += h + gap;
        for a in ALL {
            let (installed, connected) = (a.installed(), a.connected());
            let note = self.ai_note.iter().find(|(x, _)| *x == a).map(|(_, n)| n.clone());
            let tw = cw - 2 * pad - p(190);
            let h = p(76) + note.as_ref().map_or(0, |n| para_h(n, self.fonts.small, tw) + p(8));
            card(c, &self.pal, x0, y, cw, h, dpi);
            if connected {
                c.round_rect(x0 + 1, y + 1, cw - 2, h - 2, p(11) as f32, self.pal.accent_soft);
            }
            text(c, a.title(), self.fonts.bold, x0 + pad, y + pad, self.pal.text);
            let (status, col) = match (installed, connected) {
                (_, true) => ("Подключена — котик видит её работу", self.pal.accent),
                (true, false) => ("Есть на этом компьютере, не подключена", self.pal.sub),
                (false, false) => ("Не найдена на этом компьютере", self.pal.sub),
            };
            text_w(c, status, self.fonts.small, x0 + pad, y + pad + p(24), tw, col);
            if let Some(n) = &note {
                para(c, n, self.fonts.small, x0 + pad, y + p(70), tw, self.pal.text);
            }
            let (bx, by) = (x0 + cw - pad - p(160), y + pad + p(6));
            if connected {
                self.button(c, bx, by, p(160), p(34), "Отключить", false, Hit::AgentOff(a as u8));
            } else if installed {
                self.button(c, bx, by, p(160), p(34), "Подключить", true, Hit::AgentOn(a as u8));
            }
            y += h + gap;
        }
        y = self.ai_browsers(c, x0, y, cw);
        let h = p(72);
        card(c, &self.pal, x0, y, cw, h, dpi);
        para(
            c,
            "Котик прописывает свои хуки в настройки нейросети, чужие не трогает; прежний файл остаётся рядом с припиской «.bak-claudecat». Отключить — убрать только хуки котика.",
            self.fonts.small,
            x0 + pad,
            y + pad,
            cw - 2 * pad,
            self.pal.sub,
        );
        y + h
    }
}

impl Home {
    /// Нейросети в браузере: расширение для каждого установленного браузера.
    fn ai_browsers(&mut self, c: &mut Canvas, x0: i32, mut y: i32, cw: i32) -> i32 {
        use crate::browser::{self, ALL as BROWSERS};
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (gap, pad) = (p(14), p(16));
        y += p(6);
        text(c, "В браузере: ChatGPT, Claude, Gemini", self.fonts.head, x0, y, self.pal.sub);
        y += p(26);
        let list: Vec<_> = BROWSERS.into_iter().filter(|b| b.exe().is_some()).collect();
        if list.is_empty() {
            let h = p(56);
            card(c, &self.pal, x0, y, cw, h, dpi);
            text(c, "Не нашёл ни Firefox, ни Chrome, ни Edge.", self.fonts.body, x0 + pad, y + p(18), self.pal.sub);
            return y + h + gap;
        }
        for b in list {
            let seen = browser::seen(b);
            let guide = self.ext_guide.clone().filter(|g| g.0 == b && !seen);
            let tw = cw - 2 * pad - p(230);
            let steps_h = guide.as_ref().map_or(0, |g| {
                g.1.iter().map(|s| para_h(s, self.fonts.small, cw - 2 * pad - p(28)) + p(6)).sum::<i32>() + p(56)
            });
            let h = p(76) + steps_h;
            card(c, &self.pal, x0, y, cw, h, dpi);
            if seen {
                c.round_rect(x0 + 1, y + 1, cw - 2, h - 2, p(11) as f32, self.pal.accent_soft);
            }
            text(c, b.title(), self.fonts.bold, x0 + pad, y + pad, self.pal.text);
            let (status, col) = if seen {
                ("Расширение работает — котик видит нейросети в этом браузере", self.pal.accent)
            } else if guide.is_some() {
                ("Жду, когда расширение отзовётся…", self.pal.text)
            } else {
                ("Нужно расширение Nortex Cat — котик проведёт по шагам", self.pal.sub)
            };
            text_w(c, status, self.fonts.small, x0 + pad, y + pad + p(24), tw, col);
            let (bx, by) = (x0 + cw - pad - p(210), y + pad + p(6));
            let label = if seen { "Поставить заново" } else if guide.is_some() { "Открыть ещё раз" } else { "Установить расширение" };
            self.button(c, bx, by, p(210), p(34), label, !seen && guide.is_none(), Hit::ExtInstall(b as u8));
            if let Some((_, steps, copied)) = guide {
                let mut sy = y + p(76);
                c.fill_rect(x0 + pad, sy - p(6), cw - 2 * pad, 1, self.pal.border);
                for (i, s) in steps.iter().enumerate() {
                    text(c, &format!("{}.", i + 1), self.fonts.bold, x0 + pad, sy + p(2), self.pal.accent);
                    sy += para(c, s, self.fonts.small, x0 + pad + p(28), sy + p(4), cw - 2 * pad - p(28), self.pal.text) + p(6);
                }
                if !copied.is_empty() {
                    self.button(c, x0 + pad, sy + p(8), p(230), p(32), "Скопировать путь ещё раз", false, Hit::ExtCopy);
                }
            }
            y += h + gap;
        }
        y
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
