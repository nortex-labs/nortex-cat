//! Советы кота: что поменять в настройках, программах и железе — и вернуть.

use crate::home::*;
use crate::tips::{self, Group, Kind};

impl Home {
    pub(in crate::home) fn tips_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Советы кота", "Что поменять в компьютере. Без твоей кнопки ничего не меняется");
        let (gap, pad) = (p(12), p(18));
        y = self.care_hero(c, x0, y, cw) + gap;
        let v = tips::view();
        let undo_n = tips::applied_count();
        let pending = v.tips.iter().filter(|t| !t.applied && matches!(t.kind, Kind::Tweak | Kind::Startup(_))).count();

        // проверка и общие кнопки
        let h = p(92);
        card(c, &self.pal, x0, y, cw, h, dpi);
        let (status, sub) = if v.scanning {
            ("Смотрю компьютер…".to_string(), "Настройки, автозагрузка, программы, диск и память — пара секунд.".to_string())
        } else if v.scanned.is_none() {
            ("Котик ещё не смотрел".to_string(), "Нажми «Проверить». Ничего не поменяется, пока не нажмёшь «Сделать».".to_string())
        } else if v.tips.iter().all(|t| t.applied) && !v.tips.is_empty() {
            ("Всё сделано".to_string(), format!("Сделано: {}. Всё можно вернуть.", undo_n))
        } else if v.tips.is_empty() {
            ("Советовать нечего".to_string(), "Компьютер настроен хорошо. Мур!".to_string())
        } else {
            let n = v.tips.iter().filter(|t| !t.applied).count();
            (count(n as u64, "совет", "совета", "советов"), if undo_n > 0 { format!("Сделано котиком: {undo_n} — можно вернуть.") } else { "Всё по кнопке, всё возвращается.".to_string() })
        };
        text(c, &status, self.fonts.mid, x0 + pad, y + p(18), self.pal.text);
        text_w(c, &sub, self.fonts.small, x0 + pad, y + p(52), cw / 2 - pad, self.pal.sub);
        let mut bx = x0 + cw - pad;
        let scan_label = if v.scanning { "Смотрю…" } else if v.scanned.is_none() { "Проверить" } else { "Проверить ещё" };
        bx -= p(150);
        self.button(c, bx, y + p(26), p(150), p(38), scan_label, v.scanned.is_none() && !v.scanning, Hit::TipScan);
        if undo_n > 0 {
            let w = p(150);
            bx -= w + p(8);
            self.button(c, bx, y + p(26), w, p(38), &format!("Вернуть всё ({undo_n})"), false, Hit::TipUndoAll);
        }
        if pending > 1 {
            let w = p(180);
            bx -= w + p(8);
            self.button(c, bx, y + p(26), w, p(38), "Сделать все настройки", true, Hit::TipAll);
        }
        y += h + gap;

        // что котик проверил — чтобы было видно, что он делает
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

        for g in Group::ALL {
            let list: Vec<(usize, &tips::Tip)> = v.tips.iter().enumerate().filter(|(_, t)| t.group == g).collect();
            if list.is_empty() {
                continue;
            }
            text(c, g.title(), self.fonts.bold, x0 + p(4), y, self.pal.text);
            y += p(30);
            for (i, t) in list {
                y = self.tip_card(c, x0, y, cw, i as u16, t, &v) + p(10);
            }
            y += p(8);
        }
        y
    }

    /// Карточка совета. Возвращает низ.
    #[allow(clippy::too_many_arguments)]
    fn tip_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, i: u16, t: &tips::Tip, v: &tips::View) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let bw = p(170);
        let tw = cw - 2 * pad - bw - p(12);
        let busy = v.busy.contains(&t.id);
        let note = v.notes.iter().find(|n| n.0 == t.id);
        let two = matches!(&t.kind, Kind::Replace { uninstall: Some(_), .. });
        let why_h = para_h(&t.why, self.fonts.small, tw);
        let note_h = note.map_or(0, |n| para_h(&n.1, self.fonts.small, tw) + p(6));
        let h = (p(14) + p(24) + why_h + note_h + p(14)).max(if two { p(104) } else { p(64) });
        card(c, &self.pal, x0, y, cw, h, dpi);
        if t.applied {
            c.round_rect(x0, y + p(12), p(4), h - p(24), p(2) as f32, self.pal.accent);
        }
        text_w(c, &t.title, self.fonts.bold, x0 + pad, y + p(14), tw, self.pal.text);
        let wy = y + p(38);
        para(c, &t.why, self.fonts.small, x0 + pad, wy, tw, self.pal.sub);
        if let Some(n) = note {
            para(c, &n.1, self.fonts.small, x0 + pad, wy + why_h + p(6), tw, if n.2 { self.pal.accent } else { self.pal.warn });
        }
        let (bx, by) = (x0 + cw - pad - bw, y + p(14));
        let bh = p(34);
        let sure = self.tip_confirm.is_some_and(|(k, at)| k == i && at.elapsed() < Duration::from_secs(5));
        match &t.kind {
            Kind::Tweak | Kind::Startup(_) => {
                if t.applied {
                    self.button(c, bx, by, bw, bh, "Вернуть", false, Hit::TipUndo(i));
                } else {
                    self.button(c, bx, by, bw, bh, "Сделать", true, Hit::TipDo(i));
                }
            }
            Kind::Replace { alt, uninstall, .. } => {
                let label = if busy { "Ставлю…".to_string() } else if t.applied { format!("Убрать {alt}") } else { format!("Поставить {alt}") };
                if t.applied {
                    self.button(c, bx, by, bw, bh, &label, false, Hit::TipUndo(i));
                } else {
                    self.button(c, bx, by, bw, bh, &label, !busy, Hit::TipInstall(i));
                }
                if uninstall.is_some() {
                    self.button(c, bx, by + bh + p(8), bw, bh, if sure { "Точно? Не вернуть" } else { "Удалить старую…" }, false, Hit::TipRemove(i));
                }
            }
            Kind::Remove { .. } => {
                self.button(c, bx, by, bw, bh, if sure { "Точно? Не вернуть" } else { "Удалить…" }, false, Hit::TipRemove(i));
            }
            Kind::Info { uri } => {
                if uri.is_some() {
                    self.button(c, bx, by, bw, bh, "Открыть", false, Hit::TipRemove(i));
                }
            }
        }
        y + h
    }
}
