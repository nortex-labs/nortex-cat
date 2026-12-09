//! Обновления программ через winget.

use crate::home::*;
use crate::updates;

impl Home {
    pub(in crate::home) fn updates_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Обновления", "Новые версии программ через winget — он уже встроен в Windows. Котик обновляет тихо, по кнопке.");
        let (gap, pad) = (p(14), p(16));
        let v = updates::view();
        let list = v.list.clone().unwrap_or_default();
        let working = v.busy.is_some() || !v.queue.is_empty();

        // сводка и кнопки
        let h = p(92);
        card(c, &self.pal, x0, y, cw, h, dpi);
        let (status, sub) = if let Some(e) = &v.err {
            ("Не получилось проверить".to_string(), e.clone())
        } else if v.list.is_none() {
            ("Смотрю, что устарело…".to_string(), "winget сверяется с каталогом — до минуты.".to_string())
        } else if list.is_empty() {
            ("Всё свежее".to_string(), "Новых версий нет. Мур!".to_string())
        } else {
            let n = list.len() as u64;
            let sub = if v.stopping {
                format!("Доставлю «{}» и остановлюсь: обрывать установку опасно.", updates::busy_name(&v).unwrap_or_default())
            } else if working {
                "Котик обновляет — занимайся своими делами.".into()
            } else {
                "Открытые программы лучше закрыть перед обновлением.".to_string()
            };
            (format!("Можно обновить: {n}"), sub)
        };
        let lw = cw - 2 * pad - p(345);
        text_w(c, &status, self.fonts.mid, x0 + pad, y + p(18), lw, self.pal.text);
        let sub_h = para_h(&sub, self.fonts.small, lw);
        para(c, &sub, self.fonts.small, x0 + pad, y + p(52), lw, self.pal.sub);
        let _ = sub_h;
        let mut bx = x0 + cw - pad - p(150);
        let check = if v.scanning { "Проверяю…" } else { "Проверить" };
        self.button(c, bx, y + p(26), p(150), p(38), check, false, Hit::UpdCheck);
        if v.err.as_deref().is_some_and(|e| e.contains("Store")) {
            bx -= p(170) + p(8);
            self.button(c, bx, y + p(26), p(170), p(38), "Открыть Store", true, Hit::UpdStore);
        } else if !list.is_empty() {
            bx -= p(170) + p(8);
            if v.stopping {
                text_r(c, "Останавливаю…", self.fonts.bold, bx + p(170), y + p(36), self.pal.accent);
            } else if working {
                self.button(c, bx, y + p(26), p(170), p(38), "Остановить", false, Hit::UpdStop);
            } else {
                self.button(c, bx, y + p(26), p(170), p(38), "Обновить всё", true, Hit::UpdAll);
            }
        }
        y += h + gap;

        // чем кончилось
        if !v.done.is_empty() {
            let shown: Vec<&updates::Done> = v.done.iter().rev().take(6).collect();
            let hd = p(20) + shown.len() as i32 * p(24) + p(12);
            card(c, &self.pal, x0, y, cw, hd, dpi);
            for (k, d) in shown.iter().enumerate() {
                let s = if d.ok { format!("✓ {} — {}", d.name, d.note) } else { format!("✗ {} — {}", d.name, d.note) };
                text_w(c, &s, self.fonts.small, x0 + pad, y + p(14) + k as i32 * p(24), cw - 2 * pad, if d.ok { self.pal.accent } else { self.pal.warn });
            }
            y += hd + gap;
        }

        if list.is_empty() {
            return y;
        }
        let rh = p(52);
        let foot = "Обновление ставит новую версию поверх старой — настройки, файлы и сохранения остаются, как при обычном обновлении программы. Страшно — обновляй по одной и сразу проверяй её. Иногда Windows спросит разрешение со щитом — это установщик самой программы.";
        let foot_h = para_h(foot, self.fonts.small, cw - 2 * pad);
        let hl = p(12) + list.len() as i32 * rh + p(20) + foot_h + p(16);
        card(c, &self.pal, x0, y, cw, hl, dpi);
        for (i, pk) in list.iter().enumerate() {
            let ry = y + p(8) + i as i32 * rh;
            if i > 0 {
                c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            }
            let tw = cw - 2 * pad - p(150);
            text_w(c, &pk.name, self.fonts.bold, x0 + pad, ry + p(7), tw, self.pal.text);
            text_w(c, &format!("{}  →  {}", pk.version, pk.available), self.fonts.small, x0 + pad, ry + p(28), tw, self.pal.sub);
            let (bw, bh) = (p(130), p(32));
            let (bx, by) = (x0 + cw - pad - bw, ry + (rh - bh) / 2);
            if v.busy.as_deref() == Some(pk.id.as_str()) {
                text_r(c, "Обновляю…", self.fonts.bold, bx + bw, by + p(7), self.pal.accent);
            } else if v.queue.contains(&pk.id) {
                text_r(c, "в очереди", self.fonts.small, bx + bw, by + p(8), self.pal.sub);
            } else {
                self.button(c, bx, by, bw, bh, "Обновить", false, Hit::UpdOne(i as u16));
            }
        }
        para(c, foot, self.fonts.small, x0 + pad, y + hl - p(16) - foot_h, cw - 2 * pad, self.pal.sub);
        y + hl
    }
}
