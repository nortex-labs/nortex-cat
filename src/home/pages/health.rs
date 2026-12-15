//! Здоровье ПК: только то, что реально не так, — с доказательствами.

use crate::health::{self, Fix};
use crate::home::*;
use super::meter::alpha;

impl Home {
    pub(in crate::home) fn health_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Здоровье ПК", "Только то, что реально не так, — с доказательствами");
        let (gap, pad) = (p(12), p(20));
        let v = health::view();
        let ok = neon(0xFF3D_D68C, self.light, self.look.1 == 1);
        let small = self.fonts.small;
        let wide = cw >= p(720);

        // ---- кольцо здоровья: оценка из найденных бед
        let (score, cats) = score_of(&v.problems);
        let done = v.scanned.is_some() && !v.scanning;
        let (status, sub) = if v.scanning {
            ("Смотрю компьютер…".to_string(), "журнал Windows, диски, антивирус, обновления".to_string())
        } else if v.scanned.is_none() {
            ("Котик ещё не смотрел".to_string(), "нажми «Проверить»".to_string())
        } else if v.problems.is_empty() {
            ("Ничего тревожного".to_string(), "что смотрел — ниже".to_string())
        } else {
            (format!("Нашёл: {}", count(v.problems.len() as u64, "беда", "беды", "бед")), "сначала самое срочное".to_string())
        };
        let col_of = |v: i32| if v < 65 { self.pal.bad } else if v < 80 { self.pal.warn } else { ok };
        let scol = if !done { self.pal.sub } else if v.problems.is_empty() { ok } else { self.pal.accent };
        let rd = p(80);
        let ring_w = 2 * rd + p(24);
        let bw = mask_of("Проверить ещё", self.fonts.bold, 4000).w + p(36);
        let h = if wide { (2 * rd + p(14) + 2 * pad).max(pad + p(96) + 4 * p(32) + pad) } else { 2 * rd + p(14) + 2 * pad + p(96) + 4 * p(32) + p(14) };
        card(c, &self.pal, x0, y, cw, h, dpi);
        let (rcx, rcy) = if wide { (x0 + pad + ring_w / 2, y + h / 2) } else { (x0 + cw / 2, y + pad + rd + p(7)) };
        self.ring(c, rcx as f32, rcy as f32, rd as f32, p(12) as f32, if done { score as f32 / 100.0 } else { 0.0 }, scol);
        let st = if done { score.to_string() } else { "—".into() };
        text_c(c, &st, self.fonts.num_hero, rcx, rcy - p(6), self.pal.text);
        text_c(c, "из 100", small, rcx, rcy + p(26), self.pal.sub);
        let (tx, ty, tw) = if wide { (x0 + pad + ring_w + p(16), y + pad, cw - 2 * pad - ring_w - p(16) - bw - p(16)) } else { (x0 + pad, y + pad + 2 * rd + p(28), cw - 2 * pad) };
        text_w(c, &status, self.fonts.mid, tx, ty, tw, scol);
        text_w(c, &sub, self.fonts.body, tx, ty + p(30), tw, self.pal.sub);
        let when = match v.scanned {
            Some(t) => format!("проверял {} · сам — раз в 6 часов", ago_secs(t.elapsed().as_secs())),
            None => "сам — раз в 6 часов".into(),
        };
        text_w(c, &when, small, tx, ty + p(54), tw, alpha(self.pal.sub, 0xB0));
        let mut cy = ty + p(96);
        for (name, val) in cats {
            let vt = if done { val.to_string() } else { "—".into() };
            let col = if done { col_of(val) } else { self.pal.sub };
            text(c, name, self.fonts.body, tx, cy, self.pal.text);
            text_r(c, &vt, self.fonts.num, tx + tw, cy + p(1), col);
            bar(c, tx, cy + p(22), tw, p(5), if done { val as f32 / 100.0 } else { 0.0 }, col, self.pal.track);
            cy += p(32);
        }
        let label = if v.scanning { "Смотрю…" } else if v.scanned.is_none() { "Проверить" } else { "Проверить ещё" };
        let (bx, by) = if wide { (x0 + cw - pad - bw, y + pad) } else { (x0 + cw - pad - bw, ty) };
        self.button(c, bx, by, bw, p(34), label, v.scanned.is_none() && !v.scanning, Hit::HealthScan);
        y += h + gap;

        // ---- беды в две колонки
        if !v.scanning && !v.problems.is_empty() {
            let cols = if wide { 2 } else { 1 };
            let pw = (cw - gap * (cols - 1)) / cols;
            let mut col_y = vec![y; cols as usize];
            for (i, pr) in v.problems.iter().enumerate() {
                let k = (0..cols as usize).min_by_key(|&k| col_y[k]).unwrap_or(0);
                let px0 = x0 + k as i32 * (pw + gap);
                col_y[k] = self.problem_card(c, px0, col_y[k], pw, i as u16, pr, &v) + gap;
            }
            y = col_y.into_iter().max().unwrap_or(y);
        }

        // ---- что проверил: сетка с галочками, подробности — подсказкой
        if !v.checked.is_empty() && !v.scanning {
            let cols = if cw >= p(900) { 3 } else if cw >= p(560) { 2 } else { 1 };
            let colw = (cw - 2 * pad) / cols;
            let rows = (v.checked.len() as i32 + cols - 1) / cols;
            let rh = p(50);
            let hc = pad + p(30) + rows * rh + p(6);
            card(c, &self.pal, x0, y, cw, hc, dpi);
            text(c, "Что котик проверил", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
            for (i, (what, detail)) in v.checked.iter().enumerate() {
                let (cx, ry) = (x0 + pad + (i as i32 % cols) * colw, y + pad + p(30) + (i as i32 / cols) * rh);
                let hot = self.hit(cx - p(6), ry, colw - p(6), rh - p(4), Hit::Tip(i as u16 + 3000));
                if hot {
                    c.round_rect(cx - p(6), ry, colw - p(6), rh - p(4), p(10) as f32, self.pal.hover);
                    self.tip = Some((cx + colw - p(12), ry + rh / 2, detail.clone()));
                }
                text(c, "✓", self.fonts.bold, cx, ry + p(6), ok);
                text_w(c, what, self.fonts.bold, cx + p(22), ry + p(6), colw - p(34), self.pal.text);
                text_w(c, detail, small, cx + p(22), ry + p(26), colw - p(34), self.pal.sub);
            }
            y += hc + gap;
        }
        y - gap
    }

    /// Карточка беды. Возвращает низ.
    #[allow(clippy::too_many_arguments)]
    fn problem_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, i: u16, pr: &health::Problem, v: &health::View) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let small = self.fonts.small;
        let has_btn = pr.fix != Fix::None;
        let tw = cw - 2 * pad - p(4);
        let note = v.note.as_ref().filter(|n| pr.id.starts_with(&n.0));
        let sev = if pr.urgent { "срочно" } else { "важно" };
        let sevw = mask_of(sev, small, 4000).w + p(18);
        let title_h = para_h(&pr.title, self.fonts.bold, tw - sevw - p(10)).max(p(22));
        let proof_h: i32 = pr.proof.iter().map(|s| para_h(s, small, tw) + p(4)).sum();
        let risk = format!("Чем грозит: {}", pr.risk);
        let todo = format!("Что сделать: {}", pr.todo);
        let risk_h = para_h(&risk, small, tw);
        let todo_h = para_h(&todo, small, tw);
        let note_h = note.map_or(0, |n| para_h(&n.1, small, tw) + p(8));
        let h = pad + title_h + p(10) + proof_h + p(6) + risk_h + p(6) + todo_h + note_h + if has_btn { p(14) + p(34) } else { 0 } + pad;
        card(c, &self.pal, x0, y, cw, h, dpi);
        let stripe = if pr.urgent { self.pal.bad } else { self.pal.warn };
        c.round_rect(x0, y + p(14), p(3), h - p(28), p(2) as f32, stripe);
        let (sx, sy) = (x0 + pad + p(4), y + pad);
        c.round_rect(sx, sy, sevw, p(22), p(11) as f32, alpha(stripe, 0x26));
        text_c(c, sev, small, sx + sevw / 2, sy + p(11), stripe);
        para(c, &pr.title, self.fonts.bold, sx + sevw + p(10), sy + p(1), tw - sevw - p(10), self.pal.text);
        let mut ty = sy + title_h + p(10);
        for s in &pr.proof {
            ty += para(c, s, small, sx, ty, tw, self.pal.text) + p(4);
        }
        ty += p(6);
        ty += para(c, &risk, small, sx, ty, tw, self.pal.sub) + p(6);
        ty += para(c, &todo, small, sx, ty, tw, self.pal.sub);
        if let Some(n) = note {
            ty += p(8) + para(c, &n.1, small, sx, ty + p(8), tw, if n.2 { self.pal.accent } else { self.pal.warn });
        }
        if has_btn {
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
            let bw = (mask_of(&label, self.fonts.bold, 4000).w + p(36)).min(tw);
            let main = matches!(pr.fix, Fix::DefenderUpdate | Fix::Litter) && !v.busy;
            self.button(c, sx, ty + p(14), bw, p(34), &label, main, Hit::HealthFix(i));
        }
        y + h
    }
}

/// Оценка 0–100 и разделы: место, защита, система, железо.
fn score_of(probs: &[health::Problem]) -> (i32, [(&'static str, i32); 4]) {
    let mut cats = [("Место на дисках", 100), ("Защита", 100), ("Система", 100), ("Железо", 100)];
    let mut score = 100;
    for pr in probs {
        let k = match pr.id.split(':').next().unwrap_or("") {
            "full" => 0,
            "av" | "wu" => 1,
            "crash" | "bsod" | "tdr" | "uptime" => 2,
            _ => 3,
        };
        cats[k].1 -= if pr.urgent { 45 } else { 25 };
        score -= if pr.urgent { 18 } else { 9 };
    }
    for c in &mut cats {
        c.1 = c.1.max(5);
    }
    (score.max(5), cats)
}

/// «12 минут назад».
fn ago_secs(s: u64) -> String {
    match s {
        0..=59 => "только что".into(),
        60..=3599 => format!("{} назад", count(s / 60, "минуту", "минуты", "минут")),
        _ => format!("{} назад", count(s / 3600, "час", "часа", "часов")),
    }
}
