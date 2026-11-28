//! Котик: город для погоды, день рождения, болтливость, праздники.

use crate::home::*;

impl Home {
    pub(in crate::home) fn refresh_kitty(&mut self) {
        if !self.hwnd.is_null() {
            self.kitty = crate::app::cat_state();
        }
    }

    pub(in crate::home) fn start_search(&mut self) {
        if self.edit.is_null() || self.searching {
            return;
        }
        let mut buf = [0u16; 128];
        let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
        let q = String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_string();
        if q.is_empty() {
            return;
        }
        self.searching = true;
        self.found.clear();
        self.note = "Ищу…".into();
        let hwnd = self.hwnd as usize;
        std::thread::spawn(move || {
            let r = Box::new(crate::weather::search(&q));
            unsafe { PostMessageW(hwnd as HWND, WM_APP_FOUND, 0, Box::into_raw(r) as isize) };
        });
        self.invalidate();
    }

    pub(in crate::home) fn found(&mut self, r: Result<Vec<City>, String>) {
        self.searching = false;
        match r {
            Ok(list) if list.is_empty() => self.note = "Такого города не нашлось. Попробуй по-другому.".into(),
            Ok(list) => {
                self.note = if list.len() > 1 { "Какой из них?".into() } else { String::new() };
                self.found = list;
            }
            Err(e) => self.note = e,
        }
        self.invalidate();
    }

    pub(in crate::home) fn cat_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Котик", "Погода, праздники и сколько котик болтает.");
        let gap = p(14);
        let pad = p(16);
        let st = self.kitty.clone().unwrap_or_default();

        // погода
        let mut h1 = p(48) + p(40);
        h1 += self.found.len() as i32 * p(42);
        if !self.note.is_empty() {
            h1 += p(24);
        }
        h1 += if st.city.is_some() { p(84) } else { p(56) };
        card(c, &self.pal, x0, y, cw, h1, self.dpi);
        text(c, "Погода", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let mut iy = y + p(44);
        let bw = p(110);
        let fw = cw - 2 * pad - bw - p(8);
        c.round_rect(x0 + pad, iy, fw, p(36), p(9) as f32, self.pal.track);
        let eh = p(22);
        self.edit_want = (x0 + pad + p(12), iy + (p(36) - eh) / 2, fw - p(24), eh);
        let label = if self.searching { "Ищу…" } else { "Найти" };
        self.button(c, x0 + pad + fw + p(8), iy, bw, p(36), label, true, Hit::CitySearch);
        iy += p(36) + p(8);
        if !self.note.is_empty() {
            text(c, &self.note.clone(), self.fonts.small, x0 + pad, iy, self.pal.sub);
            iy += p(24);
        }
        for (i, city) in self.found.clone().iter().enumerate() {
            let hot = self.hit(x0 + pad, iy, cw - 2 * pad, p(38), Hit::CityPick(i));
            c.round_rect(x0 + pad, iy, cw - 2 * pad, p(38), p(9) as f32, if hot { self.pal.accent_soft } else { self.pal.hover });
            let (nw, _) = text(c, &city.name, self.fonts.bold, x0 + pad + p(12), iy + p(9), self.pal.text);
            let rest = city.full.strip_prefix(&city.name).unwrap_or(&city.full).trim_start_matches(", ");
            text_w(c, rest, self.fonts.small, x0 + pad + p(12) + nw + p(10), iy + p(11), cw - 2 * pad - nw - p(40), self.pal.sub);
            iy += p(42);
        }
        match &st.city {
            Some(city) => {
                c.fill_rect(x0 + pad, iy + p(4), cw - 2 * pad, 1, self.pal.border);
                let now = match &st.weather {
                    Some(w) => format!("{}: {}", city.name, w.line()),
                    None => format!("{}: узнаю погоду…", city.name),
                };
                text(c, &now, self.fonts.mid, x0 + pad, iy + p(16), self.pal.text);
                text_w(c, &city.full, self.fonts.small, x0 + pad, iy + p(48), cw - 2 * pad - p(190), self.pal.sub);
                self.button(c, x0 + cw - pad - p(180), iy + p(20), p(180), p(32), "Не следить за погодой", false, Hit::CityOff);
            }
            None => {
                para(
                    c,
                    "Напиши свой город — котик подскажет про зонтик, снег, мороз и хорошую погоду. Погода приходит с open-meteo.com раз в полчаса, без ключей и регистрации.",
                    self.fonts.small,
                    x0 + pad,
                    iy + p(4),
                    cw - 2 * pad,
                    self.pal.sub,
                );
            }
        }
        y += h1 + gap;

        // день рождения и болтливость
        let w2 = (cw - gap) / 2;
        let h2 = p(190);
        card(c, &self.pal, x0, y, w2, h2, self.dpi);
        let hot = self.hit(x0, y, w2, p(56), Hit::BdayOn);
        if hot {
            c.round_rect(x0 + 1, y + 1, w2 - 2, p(56), p(11) as f32, self.pal.hover);
        }
        text(c, "Поздравь меня с днём рождения", self.fonts.bold, x0 + pad, y + p(18), self.pal.text);
        self.switch(c, x0 + w2 - pad - p(44), y + p(16), st.birthday.is_some());
        let by = y + p(66);
        match st.birthday {
            Some((d, m)) => {
                let used = self.stepper(c, x0 + pad - p(10), by, "", &d.to_string(), p(36), Hit::BdayDay(-1), Hit::BdayDay(1));
                self.stepper(c, x0 + pad - p(10) + used + p(6), by, "", MONTHS[m as usize - 1], p(84), Hit::BdayMonth(-1), Hit::BdayMonth(1));
                let note = format!("Котик поздравит тебя {d} {}.", MONTHS[m as usize - 1]);
                text(c, &note, self.fonts.small, x0 + pad, by + p(40), self.pal.sub);
            }
            None => {
                text(c, "Включи и выбери день — котик поздравит.", self.fonts.small, x0 + pad, by + p(6), self.pal.sub);
            }
        }
        if st.born > 0 {
            let (yy, mm, dd) = (st.born / 10000, st.born / 100 % 100, st.born % 100);
            let line = format!("А его день рождения — {dd} {}: живёт у тебя с {yy} года.", MONTHS[(mm as usize).clamp(1, 12) - 1]);
            para(c, &line, self.fonts.small, x0 + pad, y + h2 - pad - p(34), w2 - 2 * pad, self.pal.sub);
        }

        let x1 = x0 + w2 + gap;
        card(c, &self.pal, x1, y, w2, h2, self.dpi);
        text(c, "Болтливость", self.fonts.head, x1 + pad, y + pad, self.pal.sub);
        let names = [("Молчун", "только важное: диск, интернет, батарея"), ("Иногда", "реагирует, но не надоедает"), ("Болтун", "говорит чаще и сам заводит разговор")];
        let bw3 = (w2 - 2 * pad - p(16)) / 3;
        for (i, (n, _)) in names.iter().enumerate() {
            self.button(c, x1 + pad + i as i32 * (bw3 + p(8)), y + p(44), bw3, p(34), n, st.chatty == i as u8, Hit::Chatty(i as u8));
        }
        para(c, names[st.chatty.min(2) as usize].1, self.fonts.small, x1 + pad, y + p(90), w2 - 2 * pad, self.pal.sub);
        para(
            c,
            "Пока идёт игра, видео на весь экран или звонок, котик молчит.",
            self.fonts.small,
            x1 + pad,
            y + h2 - pad - p(34),
            w2 - 2 * pad,
            self.pal.sub,
        );
        y += h2 + gap;

        // праздники
        let h3 = p(96);
        card(c, &self.pal, x0, y, cw, h3, self.dpi);
        text(c, "Праздники", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        para(
            c,
            "Котик знает: Новый год, 14 февраля, день кошек (1 марта и 8 августа), 8 Марта, 1 апреля, день программиста, 1 сентября, Хеллоуин, пятницу 13-е и первый день каждого времени года.",
            self.fonts.small,
            x0 + pad,
            y + p(42),
            cw - 2 * pad,
            self.pal.sub,
        );
        y + h3
    }
}
