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
        let mut y = self.header(c, x0, "Котик", "Звук, голос, болтливость, запуск вместе с Windows и обновления.");
        let gap = p(14);
        let pad = p(16);
        let st = self.kitty.clone().unwrap_or_default();
        let (notify, voice, auto) = crate::app::cat_prefs().unwrap_or((true, true, false));
        let weather_on = crate::toys::on_any_thread(crate::toys::Toy::Weather);
        let holidays_on = crate::toys::on_any_thread(crate::toys::Toy::Holidays);

        // звук, голос, автозапуск
        let rows: [(&str, &str, bool, bool); 3] = [
            ("Звук и уведомления", "облачка и звуки о важном", notify, true),
            ("Голос котика", "мяукает вместо сигналов Windows", voice, notify),
            ("Запускать вместе с Windows", "котик появится сам после включения ПК", auto, true),
        ];
        let rh = p(54);
        let w2 = (cw - gap) / 2;
        let h0 = pad + rows.len() as i32 * rh + p(52) + pad;
        card(c, &self.pal, x0, y, w2, h0, self.dpi);
        let mut ry = y + pad;
        for (i, (name, sub, on, enabled)) in rows.iter().enumerate() {
            let hot = *enabled && self.hit(x0, ry, w2, rh, Hit::CatPref(i as u8));
            if hot {
                c.round_rect(x0 + p(4), ry, w2 - p(8), rh, p(9) as f32, self.pal.hover);
            }
            let col = if *enabled { self.pal.text } else { self.pal.sub };
            text(c, name, self.fonts.bold, x0 + pad, ry + p(8), col);
            text_w(c, sub, self.fonts.small, x0 + pad, ry + p(29), w2 - 2 * pad - p(56), self.pal.sub);
            self.switch(c, x0 + w2 - pad - p(44), ry + (rh - p(24)) / 2, *on && *enabled);
            ry += rh;
        }
        self.button(c, x0 + pad, ry + p(10), w2 - 2 * pad, p(34), "Показать все анимации", false, Hit::CatPref(3));

        // болтливость
        let x1 = x0 + w2 + gap;
        card(c, &self.pal, x1, y, w2, h0, self.dpi);
        text(c, "Болтливость", self.fonts.head, x1 + pad, y + pad, self.pal.sub);
        let names = [("Молчун", "только важное: диск, интернет, батарея"), ("Иногда", "реагирует, но не надоедает"), ("Болтун", "говорит чаще и сам заводит разговор")];
        // три строки с пояснением сразу: видно, чем отличаются, без пустого места
        let lh = p(48);
        for (i, (n, about)) in names.iter().enumerate() {
            let (lx, ly, lw) = (x1 + p(6), y + p(42) + i as i32 * lh, w2 - p(12));
            let sel = st.chatty.min(2) == i as u8;
            let hot = self.hit(lx, ly, lw, lh - p(4), Hit::Chatty(i as u8));
            if sel {
                c.round_rect(lx, ly, lw, lh - p(4), p(9) as f32, self.pal.accent_soft);
            } else if hot {
                c.round_rect(lx, ly, lw, lh - p(4), p(9) as f32, self.pal.hover);
            }
            let (cx, cy) = ((lx + p(20)) as f32, (ly + (lh - p(4)) / 2) as f32);
            c.ellipse(cx, cy, p(8) as f32, p(8) as f32, if sel { self.pal.accent } else { self.pal.border });
            c.ellipse(cx, cy, p(6) as f32, p(6) as f32, if sel { self.pal.accent } else { self.pal.card });
            if sel {
                c.ellipse(cx, cy, p(3) as f32, p(3) as f32, self.pal.on_accent);
            }
            text(c, n, self.fonts.bold, lx + p(38), ly + p(4), if sel { self.pal.accent } else { self.pal.text });
            text_w(c, about, self.fonts.small, lx + p(38), ly + p(23), lw - p(46), self.pal.sub);
        }
        para(
            c,
            "Пока идёт игра, видео на весь экран или звонок, котик молчит.",
            self.fonts.small,
            x1 + pad,
            y + h0 - pad - p(34),
            w2 - 2 * pad,
            self.pal.sub,
        );
        y += h0;
        y += gap;
        y = self.cat_version(c, x0, y, cw);

        // погода и праздники — болтовня котика, включаются здесь, а не в Магазине
        y += gap;
        let rows = [
            (crate::toys::Toy::Weather, "Погода над котиком", "Тучка, дождь, снег, солнце. Подскажет про зонтик и мороз.", weather_on),
            (crate::toys::Toy::Holidays, "Праздники", "Поздравит с праздниками и днём рождения, вспомнит пятницу.", holidays_on),
        ];
        let rh = p(60);
        card(c, &self.pal, x0, y, cw, rh * 2, self.dpi);
        for (k, (toy, title, sub, on)) in rows.into_iter().enumerate() {
            let ry = y + k as i32 * rh;
            if k > 0 {
                c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            }
            let what = if on { Hit::ToyOff(toy as u8) } else { Hit::Toy(toy as u8) };
            if self.hit(x0, ry, cw, rh, what) {
                c.round_rect(x0 + 1, ry + 1, cw - 2, rh - 2, p(11) as f32, self.pal.hover);
            }
            text(c, title, self.fonts.bold, x0 + pad, ry + p(10), self.pal.text);
            text_w(c, sub, self.fonts.small, x0 + pad, ry + p(32), cw - 2 * pad - p(60), self.pal.sub);
            self.switch(c, x0 + cw - pad - p(44), ry + (rh - p(24)) / 2, on);
        }
        y += rh * 2;
        if weather_on {
            y += gap;
            y = self.cat_weather(c, &st, x0, y, cw);
        }
        if holidays_on {
            y += gap;
            y = self.cat_holidays(c, &st, x0, y, cw);
        }
        y
    }

    /// Версия котика и самообновление.
    fn cat_version(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32) -> i32 {
        use crate::upgrade::Stage;
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let rh = p(54);
        let h = pad + p(52) + rh + p(6);
        card(c, &self.pal, x0, y, cw, h, self.dpi);
        let cur = crate::upgrade::current();
        let installed = crate::upgrade::installed();
        let st = crate::upgrade::stage();
        let (line, col) = match &st {
            Stage::Idle => ("Новые версии котик проверяет сам раз в день".to_string(), self.pal.sub),
            Stage::Checking => ("Спрашиваю GitHub…".to_string(), self.pal.sub),
            Stage::Latest => ("Это последняя версия".to_string(), self.pal.sub),
            Stage::Avail(r) => (format!("Вышла {} — обновление займёт минуту, настройки останутся", r.version), self.pal.accent),
            Stage::Downloading(pc) => (format!("Скачиваю… {pc}%"), self.pal.sub),
            Stage::Installing => ("Ставлю, котик перезапустится…".to_string(), self.pal.sub),
            Stage::Failed(e) => (e.clone(), self.pal.accent),
        };
        text(c, &format!("Nortex Cat {cur}"), self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let bw = p(170);
        text_w(c, &line, self.fonts.small, x0 + pad, y + pad + p(22), cw - 2 * pad - bw - p(12), col);
        let by = y + pad + p(2);
        let bx = x0 + cw - pad - bw;
        match (&st, installed) {
            (Stage::Avail(_), true) => self.button(c, bx, by, bw, p(34), "Обновить", true, Hit::Upgrade(1)),
            (Stage::Avail(_), false) => self.button(c, bx, by, bw, p(34), "Скачать", true, Hit::Upgrade(3)),
            (Stage::Checking | Stage::Downloading(_) | Stage::Installing, _) => {}
            _ => self.button(c, bx, by, bw, p(34), "Проверить сейчас", false, Hit::Upgrade(0)),
        }
        let ry = y + pad + p(52);
        c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
        let on = crate::app::upgrade_auto();
        if self.hit(x0, ry + p(2), cw, rh, Hit::Upgrade(2)) {
            c.round_rect(x0 + p(4), ry + p(2), cw - p(8), rh - p(4), p(9) as f32, self.pal.hover);
        }
        text(c, "Проверять обновления", self.fonts.bold, x0 + pad, ry + p(9), self.pal.text);
        let sub = if installed { "раз в день спрашивает GitHub и предлагает поставить — без твоего «да» ничего не ставит" } else { "котик запущен не из своей папки — новую версию предложит скачать" };
        text_w(c, sub, self.fonts.small, x0 + pad, ry + p(30), cw - 2 * pad - p(56), self.pal.sub);
        self.switch(c, x0 + cw - pad - p(44), ry + (rh - p(24)) / 2, on);
        y + h
    }

    fn cat_weather(&mut self, c: &mut Canvas, st: &crate::app::CatState, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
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
        y + h1
    }

    fn cat_holidays(&mut self, c: &mut Canvas, st: &crate::app::CatState, x0: i32, mut y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let gap = p(14);
        let w2 = cw;
        let h2 = if st.born > 0 { p(160) } else { p(126) };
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
                // «день [−] 14 [+]   месяц [−] марта [+]   — котик поздравит тебя 14 марта»
                let used = self.stepper(c, x0 + pad, by, "день", &d.to_string(), p(40), Hit::BdayDay(-1), Hit::BdayDay(1));
                let x2 = x0 + pad + used + p(24);
                let used2 = self.stepper(c, x2, by, "месяц", MONTHS[m as usize - 1], p(96), Hit::BdayMonth(-1), Hit::BdayMonth(1));
                let note = format!("Котик поздравит тебя {d} {}.", MONTHS[m as usize - 1]);
                let nx = x2 + used2 + p(24);
                text_w(c, &note, self.fonts.small, nx, by + p(6), x0 + w2 - pad - nx, self.pal.sub);
            }
            None => {
                text(c, "Включи и выбери день — котик поздравит.", self.fonts.small, x0 + pad, by + p(6), self.pal.sub);
            }
        }
        if st.born > 0 {
            let (yy, mm, dd) = (st.born / 10000, st.born / 100 % 100, st.born % 100);
            let line = format!("А его день рождения — {dd} {}: живёт у тебя с {yy} года.", MONTHS[(mm as usize).clamp(1, 12) - 1]);
            c.fill_rect(x0 + pad, y + h2 - pad - p(30), w2 - 2 * pad, 1, self.pal.border);
            text_w(c, &line, self.fonts.small, x0 + pad, y + h2 - pad - p(18), w2 - 2 * pad, self.pal.sub);
        }

        y += h2 + gap;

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
