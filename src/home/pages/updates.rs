//! Обновления программ через winget.

use crate::home::*;
use crate::updates;

use super::meter::alpha;

impl Home {
    /// Кольцо «ухожен на N%» над обеими вкладками и две плитки-счётчика. Возвращает низ.
    pub(in crate::home) fn care_hero(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32) -> i32 {
        use crate::toys::{on_any_thread, Toy};
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(20);
        let u = updates::view();
        let t = crate::tips::view();
        let upd_on = on_any_thread(Toy::Updates) || self.page == Page::Updates;
        let tips_on = on_any_thread(Toy::Tips) || self.page == Page::Tips;
        let left = if upd_on { u.list.as_ref().map(|l| l.len()) } else { None };
        let ok_done = u.done.iter().filter(|d| d.ok).count();
        let tleft = if tips_on && t.scanned.is_some() { Some(t.tips.iter().filter(|x| !x.applied).count()) } else { None };
        let tdone = if tips_on { t.tips.iter().filter(|x| x.applied).count() } else { 0 };
        let total = left.unwrap_or(0) + ok_done + tleft.unwrap_or(0) + tdone;
        let known = left.is_some() || tleft.is_some();
        let pct = if total == 0 { 100 } else { ((ok_done + tdone) * 100 / total) as i32 };
        let pct = if known && total > 0 && left.unwrap_or(0) + tleft.unwrap_or(0) > 0 { pct.min(95) } else { pct };
        let wide = cw >= p(620);
        let rd = p(70);
        let h = if wide { 2 * rd + p(14) + 2 * pad } else { 2 * rd + p(14) + 2 * pad + p(60) + p(96) };
        card(c, &self.pal, x0, y, cw, h, dpi);
        let (rcx, rcy) = if wide { (x0 + pad + rd + p(7), y + h / 2) } else { (x0 + cw / 2, y + pad + rd + p(7)) };
        self.ring(c, rcx as f32, rcy as f32, rd as f32, p(12) as f32, if known { pct as f32 / 100.0 } else { 0.0 }, self.pal.accent);
        let pt = if known { format!("{pct}%") } else { "—".into() };
        text_c(c, &pt, self.fonts.num_big, rcx, rcy - p(6), self.pal.text);
        text_c(c, "ухожен", self.fonts.small, rcx, rcy + p(20), self.pal.sub);
        let (tx, ty, tw) = if wide { (x0 + pad + 2 * rd + p(14) + p(28), y + pad, cw - 2 * pad - 2 * rd - p(14) - p(28)) } else { (x0 + pad, y + pad + 2 * rd + p(28), cw - 2 * pad) };
        text_w(c, "Уход за ПК", self.fonts.mid, tx, ty, tw, self.pal.text);
        text_w(c, "обновления и сделанные советы наполняют кольцо", self.fonts.small, tx, ty + p(30), tw, self.pal.sub);
        let by = if wide { y + h - pad - p(84) } else { ty + p(60) };
        let tiles = [
            (left.map_or("—".to_string(), |n| n.to_string()), "программ можно обновить", Page::Updates, upd_on),
            (tleft.map_or("—".to_string(), |n| n.to_string()), "советов не сделано", Page::Tips, tips_on),
        ];
        let n = tiles.iter().filter(|t| t.3).count().max(1) as i32;
        let bw = (tw - p(10) * (n - 1)) / n;
        let mut bx = tx;
        for (v, label, pg, on) in tiles {
            if !on {
                continue;
            }
            let cur = self.page == pg;
            let hot = !cur && self.hit(bx, by, bw, p(84), Hit::Nav(pg));
            let r = p(14) as f32;
            if cur {
                c.round_rect(bx, by, bw, p(84), r, alpha(self.pal.accent, 0x14));
                c.round_stroke(bx, by, bw, p(84), r, 1.0, alpha(self.pal.accent, 0x80));
            } else {
                if hot {
                    c.round_rect(bx, by, bw, p(84), r, self.pal.hover);
                }
                c.round_stroke(bx, by, bw, p(84), r, 1.0, if hot { alpha(self.pal.accent, 0x80) } else { self.pal.border });
            }
            text(c, &v, self.fonts.num_big, bx + p(16), by + p(12), self.pal.accent);
            text_w(c, label, self.fonts.small, bx + p(16), by + p(52), bw - p(32), self.pal.sub);
            bx += bw + p(10);
        }
        y + h
    }

    pub(in crate::home) fn updates_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Обновления", "Новые версии программ через winget — он уже есть в Windows");
        let (gap, pad) = (p(12), p(18));
        y = self.care_hero(c, x0, y, cw) + gap;
        let v = updates::view();
        let list = v.list.clone().unwrap_or_default();
        let working = v.busy.is_some() || !v.queue.is_empty();
        let small = self.fonts.small;

        // чем кончилось
        if !v.done.is_empty() {
            let shown: Vec<&updates::Done> = v.done.iter().rev().take(6).collect();
            let hd = pad + shown.len() as i32 * p(24) + p(8);
            card(c, &self.pal, x0, y, cw, hd, dpi);
            for (k, d) in shown.iter().enumerate() {
                let s = if d.ok { format!("✓ {} — {}", d.name, d.note) } else { format!("✗ {} — {}", d.name, d.note) };
                text_w(c, &s, small, x0 + pad, y + pad - p(2) + k as i32 * p(24), cw - 2 * pad, if d.ok { self.pal.accent } else { self.pal.warn });
            }
            y += hd + gap;
        }

        // заголовок списка: итог и кнопки
        let (status, sub) = if let Some(e) = &v.err {
            ("Не получилось проверить".to_string(), e.clone())
        } else if v.list.is_none() {
            ("Смотрю, что устарело…".to_string(), "winget сверяется с каталогом — до минуты".to_string())
        } else if list.is_empty() {
            ("Всё свежее".to_string(), "новых версий нет. Мур!".to_string())
        } else {
            let sub = if v.stopping {
                format!("доставлю «{}» и остановлюсь: обрывать установку опасно", updates::busy_name(&v).unwrap_or_default())
            } else if working {
                "котик обновляет — занимайся своими делами".into()
            } else {
                "открытые программы лучше закрыть перед обновлением".to_string()
            };
            (format!("Можно обновить: {}", list.len()), sub)
        };
        let rh = p(60);
        let foot = "Новая версия встаёт поверх старой — настройки, файлы и сохранения остаются. Иногда Windows спросит разрешение со щитом — это установщик самой программы.";
        let check = if v.scanning { "Проверяю…" } else { "Проверить" };
        let cbw = mask_of("Проверить", self.fonts.bold, 4000).w + p(36);
        let abw = mask_of("Обновить всё", self.fonts.bold, 4000).w + p(36);
        let lw = cw - 2 * pad - cbw - abw - p(20);
        let sub_h = para_h(&sub, small, lw);
        let head_h = p(30) + sub_h.max(p(18)) + p(14);
        let foot_h = if list.is_empty() { 0 } else { p(14) + para_h(foot, small, cw - 2 * pad) };
        let hl = pad + head_h + list.len() as i32 * rh + foot_h + pad;
        card(c, &self.pal, x0, y, cw, hl, dpi);
        text_w(c, &status, self.fonts.mid, x0 + pad, y + pad, lw, self.pal.text);
        para(c, &sub, small, x0 + pad, y + pad + p(30), lw, self.pal.sub);
        let mut bx = x0 + cw - pad - cbw;
        self.button(c, bx, y + pad, cbw, p(34), check, false, Hit::UpdCheck);
        if v.err.as_deref().is_some_and(|e| e.contains("Store")) {
            let w = mask_of("Открыть Store", self.fonts.bold, 4000).w + p(36);
            bx -= w + p(8);
            self.button(c, bx, y + pad, w, p(34), "Открыть Store", true, Hit::UpdStore);
        } else if !list.is_empty() {
            bx -= abw + p(8);
            if v.stopping {
                text_r(c, "Останавливаю…", self.fonts.bold, bx + abw, y + pad + p(8), self.pal.accent);
            } else if working {
                self.button(c, bx, y + pad, abw, p(34), "Остановить", false, Hit::UpdStop);
            } else {
                self.button(c, bx, y + pad, abw, p(34), "Обновить всё", true, Hit::UpdAll);
            }
        }
        let mut ry = y + pad + head_h;
        for (i, pk) in list.iter().enumerate() {
            c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            // буква вместо значка
            let ib = p(38);
            let (ix, iy) = (x0 + pad, ry + (rh - ib) / 2);
            c.round_rect(ix, iy, ib, ib, p(11) as f32, self.pal.track);
            c.round_stroke(ix, iy, ib, ib, p(11) as f32, 1.0, self.pal.border);
            let letter: String = pk.name.chars().next().map(|ch| ch.to_uppercase().collect()).unwrap_or_default();
            text_c(c, &letter, self.fonts.bold, ix + ib / 2, iy + ib / 2, self.pal.sub);
            let tx = ix + ib + p(12);
            let bw = p(130);
            let tw = x0 + cw - pad - bw - p(12) - tx;
            text_w(c, &pk.name, self.fonts.bold, tx, ry + p(10), tw, self.pal.text);
            let from = format!("{}  →  ", pk.version);
            let fw = text_w(c, &from, self.fonts.num, tx, ry + p(33), tw, self.pal.sub).0;
            text_w(c, &pk.available, self.fonts.num, tx + fw, ry + p(33), (tw - fw).max(0), self.pal.accent);
            let (bx, by) = (x0 + cw - pad - bw, ry + (rh - p(32)) / 2);
            if v.busy.as_deref() == Some(pk.id.as_str()) {
                text_r(c, "Обновляю…", self.fonts.bold, bx + bw, by + p(7), self.pal.accent);
            } else if v.queue.contains(&pk.id) {
                text_r(c, "в очереди", small, bx + bw, by + p(8), self.pal.sub);
            } else {
                self.button(c, bx, by, bw, p(32), "Обновить", false, Hit::UpdOne(i as u16));
            }
            ry += rh;
        }
        if !list.is_empty() {
            para(c, foot, small, x0 + pad, ry + p(14), cw - 2 * pad, alpha(self.pal.sub, 0xC0));
        }
        y + hl
    }
}
