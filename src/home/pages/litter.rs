//! Лоток: уборка временных файлов и Корзина.

use crate::home::*;
use super::meter::alpha;

impl Home {
    pub(in crate::home) fn refresh_litter(&mut self) {
        self.litter = litter::latest().or(self.litter.take());
        self.litter_busy = litter::busy();
        self.litter_done = litter::last_cleaned().or(self.litter_done);
        if let Some(t) = crate::app::litter_total() {
            self.litter_total = t;
        }
    }

    /// Карточка «Убирать само»: как часто, «Загрузки» в Корзину, итог в Telegram. Возвращает высоту, если рисовать не надо — только мерит.
    fn litter_sched_card(&mut self, c: &mut Canvas, (x0, y, cw, hh): (i32, i32, i32, i32), r: &litter::Report, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let Some((every, old_dl, tg, at, got, tg_ok)) = crate::app::litter_sched() else { return 0 };
        let mut rows: Vec<(u8, &str, String, bool)> = Vec::new();
        if every != 0 {
            let sub = if r.downloads.is_empty() {
                "не трогали 3+ месяца; сейчас такого нет".to_string()
            } else {
                format!("не трогали 3+ месяца; сейчас {}", fmt_bytes(r.downloads.iter().map(|o| o.bytes).sum()))
            };
            rows.push((0u8, "Старое из «Загрузок» — в Корзину", sub, old_dl));
            if tg_ok {
                rows.push((1u8, "Итог в Telegram", "когда было что убрать".to_string(), tg));
            }
        }
        let rh = p(46);
        let h = pad + p(28) + p(32) + p(10) + p(18) + rows.len() as i32 * rh + pad;
        if !draw {
            return h;
        }
        card(c, &self.pal, x0, y, cw, hh, dpi);
        text(c, "Убирать само", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let inner = cw - 2 * pad;
        let bw = (inner - 2 * p(6)) / 3;
        for (n, (d, label)) in [(0u8, "Нет"), (1, "Раз в день"), (7, "Раз в неделю")].into_iter().enumerate() {
            self.button(c, x0 + pad + n as i32 * (bw + p(6)), y + pad + p(28), bw, p(32), label, every == d, Hit::LitterEvery(d));
        }
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let status = if every == 0 {
            "только когда нажмёшь «Убрать»".to_string()
        } else if at == 0 {
            "первая уборка — через пару минут".to_string()
        } else {
            let days = (unix.saturating_sub(at) / 86400) as u32;
            let left = (at + every as u64 * 86400).saturating_sub(unix);
            let next = if left < 3600 { "скоро".to_string() } else if left < 86400 { format!("через {} ч", left / 3600) } else { format!("через {}", count(left.div_ceil(86400), "день", "дня", "дней")) };
            let last = if days == 0 { "сегодня".to_string() } else { ago(days) };
            format!("прошлый раз {last}: {} · следующий {next}", if got > 0 { format!("убрано {}", fmt_bytes(got)) } else { "было чисто".into() })
        };
        let sy = y + pad + p(28) + p(32) + p(10);
        text_w(c, &status, self.fonts.small, x0 + pad, sy, inner, self.pal.sub);
        for (n, (i, title, sub, on)) in rows.into_iter().enumerate() {
            let ry = sy + p(26) + n as i32 * rh;
            let hot = self.hit(x0 + p(6), ry - p(4), cw - p(12), rh, Hit::LitterPref(i));
            if hot {
                c.round_rect(x0 + p(6), ry - p(4), cw - p(12), rh, p(10) as f32, self.pal.hover);
            }
            text_w(c, title, self.fonts.bold, x0 + pad, ry, inner - p(56), self.pal.text);
            text_w(c, &sub, self.fonts.small, x0 + pad, ry + p(20), inner - p(56), self.pal.sub);
            self.switch(c, x0 + cw - pad - p(44), ry + (rh - p(24)) / 2 - p(4), on);
        }
        h
    }

    /// «Что внутри»: виды мусора с полосками; раскрыто — с пояснениями.
    fn litter_inside(&mut self, c: &mut Canvas, (x, y, w, h): (i32, i32, i32, i32), r: &litter::Report, cols: &[u32; 4], draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let more = self.litter_more;
        let inner = w - 2 * pad;
        let row = if more { p(62) } else { p(40) };
        let why = "Всё это старше суток: свежее не трогаем, вдруг идёт установка. Занятые файлы пропускаем. Кэш игр, открытые браузеры и «Загрузки» не трогаем.";
        let extra = if more { para_h(why, self.fonts.small, inner) + p(12) + p(32) + p(8) } else { 0 };
        let need = pad + p(28) + 4 * row + extra + pad - p(4);
        if !draw {
            return need;
        }
        card(c, &self.pal, x, y, w, h, dpi);
        text(c, "Что внутри", self.fonts.bold, x + pad, y + pad, self.pal.text);
        let link = if more { "Скрыть ▴" } else { "Что убирается? ▾" };
        let m = mask_of(link, self.fonts.small, 4000);
        let (lx, ly) = (x + w - pad - m.w, y + pad - p(4));
        let hot = self.hit(lx - p(8), ly, m.w + p(16), p(26), Hit::LitterMore);
        if hot {
            c.round_rect(lx - p(8), ly, m.w + p(16), p(26), p(8) as f32, self.pal.hover);
        }
        c.mask(&m, lx, ly + (p(26) - m.h) / 2, self.pal.accent);
        let junk = r.junk().max(1);
        let mut ry = y + pad + p(28);
        for (i, k) in litter::Kind::ALL.into_iter().enumerate() {
            let pl = r.pile(k);
            text(c, k.title(), self.fonts.bold, x + pad, ry, self.pal.text);
            let v = if pl.files == 0 { "пусто".to_string() } else { fmt_bytes(pl.bytes) };
            text_r(c, &v, self.fonts.num, x + w - pad, ry + p(1), if pl.files == 0 { self.pal.sub } else { self.pal.text });
            let mut by = ry + p(22);
            if more {
                let files = if pl.files > 0 { format!(" · {}", count(pl.files as u64, "файл", "файла", "файлов")) } else { String::new() };
                text_w(c, &format!("{}{files}", k.about()), self.fonts.small, x + pad, by - p(2), inner, self.pal.sub);
                by += p(20);
            }
            bar(c, x + pad, by, inner, p(4), pl.bytes as f32 / junk as f32, cols[i], self.pal.track);
            ry += row;
        }
        if more {
            let th = para(c, why, self.fonts.small, x + pad, ry, inner, self.pal.sub);
            self.button(c, x + pad, ry + th + p(12), p(230), p(32), "Очистка диска в Windows", false, Hit::Settings("ms-settings:storagesense"));
        }
        need
    }

    pub(in crate::home) fn litter_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Лоток", "Временное и ненужное, что забыли Windows и программы");
        let gap = p(12);
        let pad = p(16);
        let Some(r) = self.litter.clone() else {
            text(c, "Котик считает мусор… Это несколько секунд.", self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        };
        let wide = cw >= p(720);
        let col4 = (cw - 3 * gap) / 4;
        let half = if wide { col4 * 2 + gap } else { cw };
        // цвета кусков кольца: цвет вкладки, всё бледнее
        let mix = |k: u32| {
            let (a, b) = (self.pal.accent, self.pal.card);
            let ch = |s: u32| ((((a >> s) & 0xFF) * (100 - k) + ((b >> s) & 0xFF) * k) / 100) << s;
            0xFF00_0000 | ch(16) | ch(8) | ch(0)
        };
        let cols = [mix(0), mix(25), mix(45), mix(62)];

        // ---- высоты
        let hi = self.litter_inside(c, (0, 0, half, 0), &r, &cols, false);
        let hs = self.litter_sched_card(c, (0, 0, half, 0), &r, false);
        let hero_min = p(380);
        let (hh, hi, hs) = if wide {
            let right = hi + gap + hs;
            if right < hero_min {
                (hero_min, hero_min - gap - hs, hs)
            } else {
                (right, hi, hs)
            }
        } else {
            (hero_min, hi, hs)
        };
        let (rx, ry) = if wide { (x0 + half + gap, y) } else { (x0, y + hh + gap) };

        // ---- кольцо: сколько можно убрать и одна кнопка
        card(c, &self.pal, x0, y, half, hh, dpi);
        let junk = r.junk();
        let done = self.litter_done.filter(|d| !d.bin);
        let rr = p(80) as f32;
        let t = p(12) as f32;
        let block = rr as i32 * 2 + p(20) + p(42) + p(14) + p(18) + p(6) + p(18) + if done.is_some() { p(22) } else { 0 };
        let cy = y + (hh - block).max(0) / 2 + rr as i32 + p(6);
        let cx = x0 + half / 2;
        c.arc(cx as f32, cy as f32, rr, t, 1.0, self.pal.track);
        if junk > 0 {
            c.arc(cx as f32, cy as f32, rr, t + p(8) as f32, 1.0, alpha(self.pal.accent, 0x12));
            let mut at = 0.0;
            for (i, k) in litter::Kind::ALL.into_iter().enumerate() {
                let f = r.pile(k).bytes as f32 / junk as f32;
                c.arc_seg(cx as f32, cy as f32, rr, t, at, f, cols[i]);
                at += f;
            }
        }
        let big = if junk == 0 { "Чисто!".to_string() } else { fmt_bytes(junk) };
        text_c(c, &big, self.fonts.num_big, cx, cy - p(8), if junk == 0 { self.pal.sub } else { self.pal.accent });
        text_c(c, if junk == 0 { "мусора нет" } else { "можно убрать" }, self.fonts.small, cx, cy + p(18), self.pal.sub);
        let mut yy = cy + rr as i32 + p(20);
        let label = if self.litter_busy { "Котик занят…" } else if junk == 0 { "Нечего убирать" } else { "Убрать" };
        let bw = p(170);
        self.button(c, cx - bw / 2, yy, bw, p(42), label, junk > 0 && !self.litter_busy, Hit::Clean);
        yy += p(42) + p(14);
        if let Some(d) = done {
            let mut s = if d.bytes > 0 { format!("Убрано {}", fmt_bytes(d.bytes)) } else { "Убирать было нечего".into() };
            if d.stuck > 0 {
                s += &format!(", {} заняты — уберу в другой раз", fmt_bytes(d.stuck_bytes));
            }
            let m = mask_of(&s, self.fonts.small, half - 2 * pad);
            c.mask(&m, cx - m.w / 2, yy, self.pal.accent);
            yy += p(22);
        }
        let total = if self.litter_total > 0 { format!("убрано за всё время: {}", fmt_bytes(self.litter_total)) } else { "котик ещё ни разу не убирал".into() };
        text_c(c, &total, self.fonts.small, cx, yy + p(8), self.pal.sub);
        text_c(c, "Документы, фото, игры и пароли котик не трогает", self.fonts.small, cx, yy + p(32), alpha(self.pal.sub, 0xB3));

        // ---- справа: что внутри, убирать само
        self.litter_inside(c, (rx, ry, half, hi), &r, &cols, true);
        if hs > 0 {
            self.litter_sched_card(c, (rx, ry + hi + gap, half, hs), &r, true);
        }
        y = if wide { y + hh + gap } else { ry + hi + gap + if hs > 0 { hs + gap } else { 0 } };

        // ---- Корзина и «Загрузки»
        let top = r.downloads.len().min(6);
        let hd = if r.downloads.is_empty() { p(96) } else { pad + p(28) + top as i32 * p(44) + p(10) + p(32) + pad };
        let hb = p(150);
        let (bw4, dw) = if wide { (col4, cw - col4 - gap) } else { (cw, cw) };
        let row_h = if wide { hd.max(hb) } else { hb };
        card(c, &self.pal, x0, y, bw4, row_h, dpi);
        text(c, "Корзина", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let auto = crate::app::litter_sched().is_some_and(|s| s.0 > 0);
        let bin_done = self.litter_done.filter(|d| d.bin);
        let sure = self.bin_confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
        let (s, has) = match r.bin {
            None => ("не видно".to_string(), false),
            Some((_, 0)) => (bin_done.map_or("пуста".into(), |d| format!("очищено {}", fmt_bytes(d.bytes))), false),
            Some((b, _)) => (fmt_bytes(b), true),
        };
        text(c, &s, self.fonts.num_big, x0 + pad, y + pad + p(28), if has { self.pal.text } else { self.pal.sub });
        let sub = if sure {
            "нажми ещё раз — вернуть будет нельзя".to_string()
        } else if let Some((_, n)) = r.bin.filter(|b| b.1 > 0) {
            let base = count(n, "вещь", "вещи", "вещей");
            if auto && r.bin_old.files > 0 {
                format!("{base}; старше месяца уберу сам")
            } else {
                format!("{base}; можно вернуть, пока не очистишь")
            }
        } else {
            String::new()
        };
        para(c, &sub, self.fonts.small, x0 + pad, y + pad + p(62), bw4 - 2 * pad, if sure { self.pal.warn } else { self.pal.sub });
        if has {
            let label = if self.litter_busy { "Котик занят…" } else if sure { "Да, очистить" } else { "Очистить" };
            self.button(c, x0 + pad, y + row_h - pad - p(34), bw4 - 2 * pad, p(34), label, sure, Hit::EmptyBin);
        }
        let (dx, dy) = if wide { (x0 + bw4 + gap, y) } else { (x0, y + hb + gap) };
        let dh = if wide { row_h } else { hd };
        self.downloads_card(c, (dx, dy, dw, dh), &r);
        y = dy + dh + gap;

        // что занимает место
        self.space_cards(c, x0, y, cw)
    }

    /// Старое в «Загрузках»: список, «В Корзину» — при наведении.
    fn downloads_card(&mut self, c: &mut Canvas, (x0, y, cw, hd): (i32, i32, i32, i32), r: &litter::Report) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        card(c, &self.pal, x0, y, cw, hd, dpi);
        text(c, "Давно не открывал в «Загрузках»", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let sum: u64 = r.downloads.iter().map(|o| o.bytes).sum();
        if !r.downloads.is_empty() {
            let right = format!("{} · {}", count(r.downloads.len() as u64, "вещь", "вещи", "вещей"), fmt_bytes(sum));
            text_r(c, &right, self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        } else {
            text(c, "Всё в «Загрузках» открывали за последние 3 месяца", self.fonts.small, x0 + pad, y + pad + p(32), self.pal.sub);
        }
        let top = r.downloads.len().min(6);
        for (i, o) in r.downloads.iter().take(top).enumerate() {
            let ry = y + pad + p(26) + i as i32 * p(44);
            let (rx, rw, rh) = (x0 + p(6), cw - p(12), p(42));
            c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            let j = i as u16;
            let row_hot = matches!(self.hover, Some(Hit::OldFile(k)) | Some(Hit::SpaceTrash(2, k, 0)) if k == j);
            let id = (2u8, j, 0u16);
            let sure = self.space_confirm.is_some_and(|(k, at)| k == id && at.elapsed() < Duration::from_secs(5));
            self.hit(rx, ry + 1, rw, rh, Hit::OldFile(j));
            if row_hot || sure {
                c.round_rect(rx, ry + 1, rw, rh, p(10) as f32, self.pal.hover);
            }
            let is = p(20);
            let exe = !o.dir && o.name.to_lowercase().ends_with(".exe");
            let own = if exe { self.exe_icon(&o.path) } else { None };
            match own.or_else(|| self.type_icon(&o.name, o.dir)) {
                Some(img) => c.image(&img, rx + p(10), ry + 1 + (rh - img.h) / 2),
                None => {
                    let (ix, iy) = (rx + p(10), ry + 1 + (rh - is) / 2);
                    c.round_stroke(ix + p(3), iy, is - p(6), is, p(3) as f32, 1.5, self.pal.sub);
                }
            }
            let tx = rx + p(10) + is + p(12);
            let v = fmt_bytes(o.bytes);
            let age = format!("{}{}", ago(o.days), if o.dir { " · папка" } else { "" });
            let mid = ry + 1 + rh / 2;
            let right = if row_hot || sure {
                self.button(c, rx + rw - p(120), mid - p(15), p(112), p(30), if sure { "Точно?" } else { "В Корзину" }, sure, Hit::SpaceTrash(2, j, 0));
                p(130)
            } else {
                let vw = text_r(c, &v, self.fonts.num, rx + rw - p(10), mid - p(8), self.pal.text);
                vw + p(20)
            };
            let aw = mask_of(&age, self.fonts.small, 4000).w;
            let ax = rx + rw - right - p(10) - aw;
            text(c, &age, self.fonts.small, ax, mid - p(8), self.pal.sub);
            text_w(c, &o.name, self.fonts.bold, tx, mid - p(9), (ax - p(12) - tx).max(p(40)), self.pal.text);
        }
        if !r.downloads.is_empty() {
            let by = y + hd - pad - p(32);
            let bw = mask_of("Открыть «Загрузки»", self.fonts.body, 4000).w + p(32);
            self.button(c, x0 + pad, by, bw, p(32), "Открыть «Загрузки»", false, Hit::OpenDownloads);
            text_w(c, "нажми на файл — покажу в папке", self.fonts.small, x0 + pad + bw + p(12), by + p(8), cw - 2 * pad - bw - p(12), self.pal.sub);
        }
    }
}
