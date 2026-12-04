//! Здоровье ПК: только то, что реально не так, — с доказательствами.

use crate::health::{self, Fix};
use crate::home::*;

impl Home {
    pub(in crate::home) fn health_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Здоровье ПК", "Только то, что реально не так, — с доказательствами. Проверяет раз в 6 часов.");
        let (gap, pad) = (p(14), p(16));
        let v = health::view();

        // итог и кнопка
        let h = p(92);
        card(c, &self.pal, x0, y, cw, h, dpi);
        let (status, sub) = if v.scanning {
            ("Смотрю компьютер…".to_string(), "Журнал Windows, диски, антивирус, обновления — пара секунд.".to_string())
        } else if v.scanned.is_none() {
            ("Котик ещё не смотрел".to_string(), "Нажми «Проверить».".to_string())
        } else if v.problems.is_empty() {
            ("Ничего тревожного".to_string(), "Котик не нашёл бед. Что именно смотрел — ниже.".to_string())
        } else {
            let n = v.problems.len() as u64;
            (format!("Нашёл: {}", count(n, "беда", "беды", "бед")), "Сначала самое срочное.".to_string())
        };
        let lw = cw - 2 * pad - p(170);
        text_w(c, &status, self.fonts.mid, x0 + pad, y + p(18), lw, self.pal.text);
        text_w(c, &sub, self.fonts.small, x0 + pad, y + p(52), lw, self.pal.sub);
        let label = if v.scanning { "Смотрю…" } else if v.scanned.is_none() { "Проверить" } else { "Проверить ещё" };
        self.button(c, x0 + cw - pad - p(150), y + p(26), p(150), p(38), label, v.scanned.is_none() && !v.scanning, Hit::HealthScan);
        y += h + gap;

        if !v.scanning {
            for (i, pr) in v.problems.iter().enumerate() {
                y = self.problem_card(c, x0, y, cw, i as u16, pr, &v) + p(10);
            }
            if !v.problems.is_empty() {
                y += gap - p(10);
            }
        }

        // что котик проверил
        if !v.checked.is_empty() && !v.scanning {
            let tw = cw - 2 * pad;
            let rows: Vec<i32> = v.checked.iter().map(|(_, d)| p(24) + para_h(d, self.fonts.small, tw) + p(10)).collect();
            let hc = p(16) + p(30) + rows.iter().sum::<i32>() + p(6);
            card(c, &self.pal, x0, y, cw, hc, dpi);
            text(c, "Что котик проверил", self.fonts.bold, x0 + pad, y + p(16), self.pal.text);
            let mut ry = y + p(46);
            for ((what, detail), rh) in v.checked.iter().zip(&rows) {
                text_w(c, what, self.fonts.bold, x0 + pad, ry, tw, self.pal.text);
                para(c, detail, self.fonts.small, x0 + pad, ry + p(22), tw, self.pal.sub);
                ry += rh;
            }
            y += hc + gap;
        }
        y
    }

    /// Карточка беды. Возвращает низ.
    #[allow(clippy::too_many_arguments)]
    fn problem_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, i: u16, pr: &health::Problem, v: &health::View) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let bw = p(190);
        let has_btn = pr.fix != Fix::None;
        let tw = cw - 2 * pad - if has_btn { bw + p(12) } else { 0 };
        let note = v.note.as_ref().filter(|n| pr.id.starts_with(&n.0));
        let proof = pr.proof.iter().map(|s| format!("• {s}")).collect::<Vec<_>>();
        let risk = format!("Чем грозит: {}", pr.risk);
        let todo = format!("Что сделать: {}", pr.todo);
        let proof_h: i32 = proof.iter().map(|s| para_h(s, self.fonts.small, tw) + p(2)).sum();
        let risk_h = para_h(&risk, self.fonts.small, tw);
        let todo_h = para_h(&todo, self.fonts.small, tw);
        let note_h = note.map_or(0, |n| para_h(&n.1, self.fonts.small, tw) + p(8));
        let h = p(14) + p(28) + proof_h + p(8) + risk_h + p(6) + todo_h + note_h + p(16);
        card(c, &self.pal, x0, y, cw, h, dpi);
        let stripe = if pr.urgent { self.pal.bad } else { self.pal.warn };
        c.round_rect(x0, y + p(12), p(4), h - p(24), p(2) as f32, stripe);
        text_w(c, &pr.title, self.fonts.bold, x0 + pad, y + p(14), tw, if pr.urgent { self.pal.bad } else { self.pal.text });
        let mut ty = y + p(42);
        for s in &proof {
            ty += para(c, s, self.fonts.small, x0 + pad, ty, tw, self.pal.text) + p(2);
        }
        ty += p(8);
        ty += para(c, &risk, self.fonts.small, x0 + pad, ty, tw, self.pal.sub) + p(6);
        ty += para(c, &todo, self.fonts.small, x0 + pad, ty, tw, self.pal.sub);
        if let Some(n) = note {
            para(c, &n.1, self.fonts.small, x0 + pad, ty + p(8), tw, if n.2 { self.pal.accent } else { self.pal.warn });
        }
        if has_btn {
            let (bx, by, bh) = (x0 + cw - pad - bw, y + p(14), p(34));
            let sure = self.tip_confirm.is_some_and(|(k, at)| k == 1000 + i && at.elapsed() < Duration::from_secs(5));
            let label = match &pr.fix {
                Fix::Restart if sure => "Точно? Сохрани всё".to_string(),
                Fix::Restart => "Перезагрузить".to_string(),
                Fix::DefenderUpdate if v.busy => "Обновляю…".to_string(),
                Fix::DefenderUpdate => "Обновить базы".to_string(),
                Fix::Open { label, .. } => label.to_string(),
                Fix::Litter => "Открыть Лоток".to_string(),
                Fix::Fleas => "Открыть Блохи".to_string(),
                Fix::None => String::new(),
            };
            let main = matches!(pr.fix, Fix::DefenderUpdate | Fix::Litter) && !v.busy;
            self.button(c, bx, by, bw, bh, &label, main, Hit::HealthFix(i));
        }
        y + h
    }
}
