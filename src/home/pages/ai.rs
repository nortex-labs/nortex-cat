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
