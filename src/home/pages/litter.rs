//! Лоток: уборка временных файлов и Корзина.

use crate::home::*;

impl Home {
    pub(in crate::home) fn refresh_litter(&mut self) {
        self.litter = litter::latest().or(self.litter.take());
        self.litter_busy = litter::busy();
        self.litter_done = litter::last_cleaned().or(self.litter_done);
        if let Some(t) = crate::app::litter_total() {
            self.litter_total = t;
        }
    }

    pub(in crate::home) fn litter_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Лоток", "Мусор, который Windows и программы забыли за собой. Нужное котик не трогает.");
        let gap = p(14);
        let pad = p(16);
        let Some(r) = self.litter.clone() else {
            text(c, "Котик считает мусор… Это несколько секунд.", self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        };

        // сколько можно убрать и кнопка
        let junk = r.junk();
        let done = self.litter_done.filter(|d| !d.bin);
        let note_h = if done.is_some() { p(26) } else { 0 };
        let hh = p(112) + note_h + 3 * p(48);
        card(c, &self.pal, x0, y, cw, hh, self.dpi);
        text(c, "Можно убрать", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let big = if junk == 0 { "Чисто!".to_string() } else { fmt_bytes(junk) };
        let (_, bh) = text(c, &big, self.fonts.title, x0 + pad, y + p(36), self.pal.text);
        let total = if self.litter_total > 0 {
            format!("убрано за всё время: {}", fmt_bytes(self.litter_total))
        } else {
            "котик ещё ни разу не убирал".into()
        };
        text(c, &total, self.fonts.small, x0 + pad, y + p(36) + bh, self.pal.sub);
        let (bw, bh2) = (p(190), p(40));
        let label = if self.litter_busy { "Котик занят…" } else { "Убрать" };
        self.button(c, x0 + cw - pad - bw, y + p(40), bw, bh2, label, junk > 0 && !self.litter_busy, Hit::Clean);
        let mut ry = y + p(104);
        if let Some(d) = done {
            let mut s = if d.bytes > 0 { format!("Убрано {}.", fmt_bytes(d.bytes)) } else { "Убирать было нечего.".into() };
            if d.stuck > 0 {
                s += &format!(" {} не удалось: файлы заняты программами. Котик попробует в другой раз.", fmt_bytes(d.stuck_bytes));
            }
            text_w(c, &s, self.fonts.small, x0 + pad, ry, cw - 2 * pad, if d.stuck > 0 { self.pal.warn } else { self.pal.accent });
            ry += note_h;
        }
        for k in litter::Kind::ALL {
            let pl = r.pile(k);
            c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            text(c, k.title(), self.fonts.bold, x0 + pad, ry + p(7), self.pal.text);
            text_w(c, k.about(), self.fonts.small, x0 + pad, ry + p(27), cw - 2 * pad - p(140), self.pal.sub);
            let v = if pl.files == 0 { "пусто".to_string() } else { fmt_bytes(pl.bytes) };
            text_r(c, &v, self.fonts.bold, x0 + cw - pad, ry + p(7), if pl.files == 0 { self.pal.sub } else { self.pal.text });
            if pl.files > 0 {
                text_r(c, &count(pl.files as u64, "файл", "файла", "файлов"), self.fonts.small, x0 + cw - pad, ry + p(27), self.pal.sub);
            }
            ry += p(48);
        }
        y += hh + gap;

        // Корзина
        let hb = p(96);
        card(c, &self.pal, x0, y, cw, hb, self.dpi);
        text(c, "Корзина", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        text_r(c, "только по кнопке", self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        let bin_done = self.litter_done.filter(|d| d.bin);
        let (s, has) = match r.bin {
            None => ("Котик не смог заглянуть в Корзину".to_string(), false),
            Some((_, 0)) => (bin_done.map_or("Корзина пуста".into(), |d| format!("Корзина очищена: {}", fmt_bytes(d.bytes))), false),
            Some((b, n)) => (format!("{} · {}", fmt_bytes(b), count(n, "вещь", "вещи", "вещей")), true),
        };
        text(c, &s, self.fonts.mid, x0 + pad, y + p(44), if has { self.pal.text } else { self.pal.sub });
        if has {
            let sure = self.bin_confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
            let label = if self.litter_busy { "Котик занят…" } else if sure { "Точно? Не вернуть" } else { "Очистить корзину" };
            let bw = p(220);
            let (bx, by) = (x0 + cw - pad - bw, y + p(44));
            let hot = self.hit(bx, by, bw, p(36), Hit::EmptyBin);
            c.round_rect(bx, by, bw, p(36), p(9) as f32, (self.pal.bad & 0x00FF_FFFF) | 0x2E00_0000);
            if sure || hot {
                c.round_rect(bx, by, bw, p(36), p(9) as f32, if sure { self.pal.bad } else { self.pal.hover });
            }
            text_c(c, label, self.fonts.bold, bx + bw / 2, by + p(18), if sure { self.pal.on_accent } else { self.pal.bad });
        }
        y += hb + gap;

        // что занимает место
        y = self.space_cards(c, x0, y, cw);

        // старое в «Загрузках»
        let top = r.downloads.len().min(8);
        let hd = p(44) + (top.max(1) as i32) * p(48) + p(56);
        card(c, &self.pal, x0, y, cw, hd, self.dpi);
        text(c, "Старое в «Загрузках»", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let sum: u64 = r.downloads.iter().map(|o| o.bytes).sum();
        let right = if r.downloads.is_empty() {
            "не трогали 3+ месяца".to_string()
        } else {
            format!("{} · {}", count(r.downloads.len() as u64, "вещь", "вещи", "вещей"), fmt_bytes(sum))
        };
        text_r(c, &right, self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        if r.downloads.is_empty() {
            text(c, "Ничего старого: всё в «Загрузках» трогали за последние 3 месяца.", self.fonts.body, x0 + pad, y + p(50), self.pal.sub);
        }
        for (i, o) in r.downloads.iter().take(top).enumerate() {
            let ry = y + p(42) + i as i32 * p(48);
            let (rx, rw, rh) = (x0 + p(6), cw - p(12), p(46));
            if self.hit(rx, ry, rw - p(140), rh, Hit::OldFile(i as u16)) {
                c.round_rect(rx, ry, rw - p(140), rh, p(9) as f32, self.pal.hover);
            }
            let id = (2u8, i as u16, 0u16);
            let sure = self.space_confirm.is_some_and(|(k, at)| k == id && at.elapsed() < Duration::from_secs(5));
            self.button(c, x0 + cw - pad - p(130), ry + p(7), p(130), p(32), if sure { "Точно?" } else { "В Корзину" }, sure, Hit::SpaceTrash(2, i as u16, 0));
            let rw = rw - p(140);
            let is = p(22);
            let exe = !o.dir && o.name.to_lowercase().ends_with(".exe");
            match if exe { self.exe_icon(&o.path) } else { None } {
                Some(img) => c.image(&img, rx + p(10), ry + (rh - img.h) / 2),
                None => {
                    // папка — с «ушком», файл — просто листок
                    let (ix, iy) = (rx + p(10), ry + (rh - is) / 2);
                    if o.dir {
                        c.round_rect(ix, iy + p(2), is / 2, p(5), p(2) as f32, self.pal.warn);
                        c.round_rect(ix, iy + p(4), is, is - p(6), p(3) as f32, self.pal.warn);
                    } else {
                        c.round_rect(ix + p(3), iy, is - p(6), is, p(3) as f32, self.pal.track);
                    }
                }
            }
            let tx = rx + p(10) + is + p(10);
            let v = fmt_bytes(o.bytes);
            let tw = rw - (tx - rx) - mask_of(&v, self.fonts.bold, 4000).w - p(24);
            text_w(c, &o.name, self.fonts.bold, tx, ry + p(4), tw, self.pal.text);
            let sub = format!("{}{}", ago(o.days), if o.dir { " · папка" } else { "" });
            text(c, &sub, self.fonts.small, tx, ry + p(24), self.pal.sub);
            text_r(c, &v, self.fonts.bold, rx + rw - p(10), ry + p(13), self.pal.text);
        }
        let by = y + hd - p(46);
        self.button(c, x0 + pad, by, p(200), p(32), "Открыть «Загрузки»", false, Hit::OpenDownloads);
        text_w(c, "Нажми на файл — покажу его в папке. Убранное лежит в Корзине.", self.fonts.small, x0 + pad + p(214), by + p(8), cw - 2 * pad - p(214), self.pal.sub);
        y += hd + gap;

        // что не трогаем
        let hn = p(140);
        card(c, &self.pal, x0, y, cw, hn, self.dpi);
        text(c, "Что котик не трогает", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        para(
            c,
            "Кэш шейдеров (иначе игры подтормаживают, пока не соберут его заново), кэш браузеров (иначе слетят входы на сайты) и «Загрузки». Обновления Windows и старую Windows.old убирает сама Windows: там нужны права администратора.",
            self.fonts.small,
            x0 + pad,
            y + p(40),
            cw - 2 * pad,
            self.pal.sub,
        );
        self.button(c, x0 + pad, y + hn - p(44), p(230), p(30), "Очистка диска в Windows", false, Hit::Settings("ms-settings:storagesense"));
        y + hn
    }
}
