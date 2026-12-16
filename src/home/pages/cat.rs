//! Котик: город для погоды, день рождения, болтливость, праздники.

use crate::home::*;
use super::meter::alpha;

impl Home {
    /// Котик в кружке: кольцо мягко «дышит», котик раз в 5 секунд моргает (пока открыт Кошкин дом).
    pub(in crate::home) fn cat_hero(&self, c: &mut Canvas, ccx: i32, ccy: i32, cr: i32) {
        let p = |v: i32| px(v, self.dpi);
        let life = self.anim.born.map(|b| b.elapsed().as_millis()).unwrap_or(0);
        let breath = 0.5 - 0.5 * (life as f32 / BREATHE_MS * std::f32::consts::TAU).cos();
        let glow_a = if self.anim.born.is_some() { 0x18 + (0x60 as f32 * breath) as u32 } else { 0x30 };
        c.glow(ccx - cr, ccy - cr, cr * 2, cr * 2, cr as f32, p(9) + (p(5) as f32 * breath) as i32, alpha(self.pal.accent, glow_a));
        c.ellipse(ccx as f32, ccy as f32, cr as f32, cr as f32, self.pal.card);
        c.arc(ccx as f32, ccy as f32, cr as f32 - 1.0, 2.0, 1.0, self.pal.accent);
        let blink = self.anim.born.is_some() && life % BLINK_EVERY > BLINK_EVERY - BLINK_MS;
        let img = if blink { self.cat_blink.as_ref().or(self.cat.as_ref()) } else { self.cat.as_ref() };
        if let Some(img) = img {
            c.image(img, ccx - img.w / 2, ccy - img.h / 2);
        }
    }

    /// Кадр «дыхания»: перерисовать только кружок с котиком, а не всё окно.
    pub(in crate::home) fn paint_cat(&mut self) {
        let Some((ccx, ccy, cr, (kx, ky, kw, kh))) = self.anim.cat_at else { return };
        if self.page != Page::Cat || self.tour.is_some() || self.tip.is_some() {
            return self.invalidate();
        }
        // свечение не дальше p(14) от кольца, подпись ниже на p(16) — её не задеваем
        let half = cr + self.p(15);
        let (x0, y0, s) = (ccx - half, ccy - half, half * 2);
        let mut c = Canvas::new(s, s, self.pal.bg);
        card(&mut c, &self.pal, kx - x0, ky - y0, kw, kh, self.dpi);
        self.cat_hero(&mut c, half, half, cr);
        // не залезть на боковую панель
        let sw = self.p(SIDE);
        let cut = (sw - x0).max(0);
        if cut >= s {
            return;
        }
        unsafe {
            let dc = GetDC(self.hwnd);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = s;
            bi.bmiHeader.biHeight = -s;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB as _;
            SetDIBitsToDevice(dc, x0 + cut, y0, (s - cut) as u32, s as u32, cut, 0, 0, s as u32, c.px.as_ptr() as _, &bi, DIB_RGB_COLORS);
            ReleaseDC(self.hwnd, dc);
        }
    }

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
        let mut y = self.header(c, x0, "Котик", "Характер, погода, праздники и обновления");
        let gap = p(12);
        let pad = p(16);
        let wide = cw >= p(720);
        let col4 = (cw - 3 * gap) / 4;
        let st = self.kitty.clone().unwrap_or_default();
        let (notify, voice, auto) = crate::app::cat_prefs().unwrap_or((true, true, false));
        let weather_on = crate::toys::on_any_thread(crate::toys::Toy::Weather);
        let holidays_on = crate::toys::on_any_thread(crate::toys::Toy::Holidays);

        // ---- болтливость и выключатели: справа от котика (или под ним в узком окне)
        let h1 = pad + p(28) + p(100) + pad;
        let h2 = if wide { p(72) } else { p(88) };
        let (rx, rw) = if wide { (x0 + col4 + gap, cw - col4 - gap) } else { (x0, cw) };
        let hero_h = if wide { h1 + gap + h2 } else { p(150) };
        let ry = if wide { y } else { y + hero_h + gap };

        // ---- котик
        let hw = if wide { col4 } else { cw };
        card(c, &self.pal, x0, y, hw, hero_h, dpi);
        let born = (st.born > 0).then(|| {
            let (yy, mm, dd) = (st.born / 10000, st.born / 100 % 100, st.born % 100);
            (format!("с нами с {dd} {}", MONTHS[(mm as usize).clamp(1, 12) - 1]), yy)
        });
        let cr = p(52);
        let (ccx, ccy, tx, ty, center) = if wide {
            let top = y + (hero_h - (cr * 2 + p(16) + p(24) + p(20) + p(16) + p(36))) / 2;
            (x0 + hw / 2, top + cr, x0 + hw / 2, top + cr * 2 + p(16), true)
        } else {
            (x0 + pad + cr + p(6), y + hero_h / 2, x0 + pad + cr * 2 + p(30), y + (hero_h - p(24) - p(20) - p(12) - p(34)) / 2, false)
        };
        self.anim.cat_at = Some((ccx, ccy, cr, (x0, y, hw, hero_h)));
        self.cat_hero(c, ccx, ccy, cr);
        let lines: Vec<(String, HFONT, u32)> = [
            Some(("Котик".to_string(), self.fonts.mid, self.pal.text)),
            born.as_ref().map(|b| (b.0.clone(), self.fonts.small, self.pal.sub)),
        ]
        .into_iter()
        .flatten()
        .collect();
        let mut yy = ty;
        for (t, f, col) in &lines {
            let m = mask_of(t, *f, hw - 2 * pad);
            let x = if center { tx - m.w / 2 } else { tx };
            c.mask(&m, x, yy, *col);
            yy += m.h + p(4);
        }
        let bw = mask_of("Все анимации", self.fonts.bold, 4000).w + p(36);
        let bx = if center { tx - bw / 2 } else { tx };
        self.button(c, bx, yy + p(10), bw, p(36), "Все анимации", true, Hit::CatPref(3));

        // болтливость: три карточки-варианта
        card(c, &self.pal, rx, ry, rw, h1, dpi);
        text(c, "Болтливость", self.fonts.bold, rx + pad, ry + pad, self.pal.text);
        text_r(c, "в игре, кино и звонке молчит", self.fonts.small, rx + rw - pad, ry + pad + p(1), self.pal.sub);
        let names = [("Молчун", "только важное: диск, интернет, батарея"), ("Иногда", "реагирует, но не надоедает"), ("Болтун", "говорит чаще и сам заводит разговор")];
        let ow = (rw - 2 * pad - 2 * p(10)) / 3;
        for (i, (n, about)) in names.iter().enumerate() {
            let (ox, oy, oh) = (rx + pad + i as i32 * (ow + p(10)), ry + pad + p(28), p(100));
            let sel = st.chatty.min(2) == i as u8;
            let hot = self.hit(ox, oy, ow, oh, Hit::Chatty(i as u8));
            let r = p(14) as f32;
            if sel {
                c.glow(ox, oy, ow, oh, r, p(10), alpha(self.pal.accent, 0x2A));
                c.round_rect(ox, oy, ow, oh, r, self.pal.accent_soft);
                c.round_stroke(ox, oy, ow, oh, r, 1.5, self.pal.accent);
            } else {
                if hot {
                    c.round_rect(ox, oy, ow, oh, r, self.pal.hover);
                }
                c.round_stroke(ox, oy, ow, oh, r, 1.0, if hot { alpha(self.pal.accent, 0x99) } else { self.pal.border });
            }
            let ic = if sel { self.pal.accent } else { self.pal.sub };
            self.chat_icon(c, ox + p(14), oy + p(14), i, ic);
            text(c, n, self.fonts.bold, ox + p(14), oy + p(38), if sel { self.pal.accent } else { self.pal.text });
            para(c, about, self.fonts.small, ox + p(14), oy + p(58), ow - p(24), self.pal.sub);
        }

        // звук, голос, автозапуск — три колонки в одной карточке
        let sy = ry + h1 + gap;
        card(c, &self.pal, rx, sy, rw, h2, dpi);
        let rows: [(&str, &str, bool, bool); 3] = [
            ("Звук и уведомления", "облачка и звуки", notify, true),
            ("Голос котика", "мяукает вместо Windows", voice, notify),
            ("Запуск с Windows", "сам после включения ПК", auto, true),
        ];
        let cwid = (rw - 2 * pad) / 3;
        for (i, (name, sub, on, enabled)) in rows.iter().enumerate() {
            let cx = rx + pad + i as i32 * cwid;
            let hot = *enabled && self.hit(cx - p(6), sy + p(6), cwid, h2 - p(12), Hit::CatPref(i as u8));
            if hot {
                c.round_rect(cx - p(6), sy + p(6), cwid, h2 - p(12), p(10) as f32, self.pal.hover);
            }
            let sw_x = cx + cwid - p(20) - p(44);
            let col = if *enabled { self.pal.text } else { self.pal.sub };
            text_w(c, name, self.fonts.bold, cx, sy + p(16), sw_x - cx - p(8), col);
            para(c, sub, self.fonts.small, cx, sy + p(37), sw_x - cx - p(8), self.pal.sub);
            self.switch(c, sw_x, sy + (h2 - p(24)) / 2, *on && *enabled);
        }
        y = sy + h2 + gap;

        // ---- погода, день рождения, версия
        let (ww, qw) = if wide { (col4 * 2 + gap, col4) } else { (cw, (cw - gap) / 2) };
        let wh = self.weather_card_h(&st, ww, weather_on);
        let bh = p(170);
        let row_h = if wide { wh.max(bh) } else { wh };
        self.weather_card(c, &st, x0, y, ww, row_h, weather_on);
        let (bx, by) = if wide { (x0 + ww + gap, y) } else { (x0, y + row_h + gap) };
        let qh = if wide { row_h } else { bh };
        self.bday_card(c, &st, bx, by, qw, qh, holidays_on);
        self.version_card(c, bx + qw + gap, by, qw, qh);
        y = by + qh + gap;

        // ---- праздники
        let hh = p(64);
        card(c, &self.pal, x0, y, cw, hh, dpi);
        let what = if holidays_on { Hit::ToyOff(crate::toys::Toy::Holidays as u8) } else { Hit::Toy(crate::toys::Toy::Holidays as u8) };
        if self.hit(x0, y, cw, hh, what) {
            c.round_rect(x0, y, cw, hh, p(16) as f32, self.pal.hover);
        }
        let (tw, _) = text(c, "Праздники", self.fonts.bold, x0 + pad, y + (hh - p(18)) / 2, self.pal.text);
        text_w(
            c,
            "Новый год, 14 февраля, день кошек, 8 Марта, 1 апреля, день программиста, Хеллоуин, пятница 13-е",
            self.fonts.small,
            x0 + pad + tw + p(16),
            y + (hh - p(16)) / 2,
            cw - 2 * pad - tw - p(16) - p(60),
            self.pal.sub,
        );
        self.switch(c, x0 + cw - pad - p(44), y + (hh - p(24)) / 2, holidays_on);
        y + hh
    }

    /// Значки болтливости: черта, столбики, облачко.
    fn chat_icon(&self, c: &mut Canvas, x: i32, y: i32, i: usize, col: u32) {
        let p = |v: i32| self.p(v);
        let t = p(2);
        match i {
            0 => c.round_rect(x, y + p(9), p(18), t, 1.0, col),
            1 => {
                for (k, h) in [4, 10, 16, 7].into_iter().enumerate() {
                    let hh = p(h);
                    c.round_rect(x + k as i32 * p(5), y + p(10) - hh / 2, t, hh, 1.0, col);
                }
            }
            _ => {
                c.round_stroke(x, y + p(1), p(20), p(13), p(3) as f32, 1.6, col);
                c.poly(&[((x + p(3)) as f32, (y + p(13)) as f32), ((x + p(8)) as f32, (y + p(13)) as f32), ((x + p(3)) as f32, (y + p(18)) as f32)], col);
                c.fill_rect(x + p(5), y + p(6), p(10), t / 2 + 1, col);
                c.fill_rect(x + p(5), y + p(9), p(6), t / 2 + 1, col);
            }
        }
    }

    fn weather_card_h(&self, st: &crate::app::CatState, w: i32, on: bool) -> i32 {
        let p = |v: i32| self.p(v);
        let pad = p(16);
        if !on {
            return pad + p(30) + p(40) + pad;
        }
        let mut h = pad + p(30) + p(38) + p(10);
        if !self.note.is_empty() {
            h += p(22);
        }
        h += self.found.len() as i32 * p(40);
        h += if st.city.is_some() { p(54) } else { para_h("Напиши город — котик подскажет про зонтик, снег и мороз", self.fonts.small, w - 2 * pad) };
        h + pad
    }

    #[allow(clippy::too_many_arguments)]
    fn weather_card(&mut self, c: &mut Canvas, st: &crate::app::CatState, x: i32, y: i32, w: i32, h: i32, on: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        card(c, &self.pal, x, y, w, h, dpi);
        let what = if on { Hit::ToyOff(crate::toys::Toy::Weather as u8) } else { Hit::Toy(crate::toys::Toy::Weather as u8) };
        let hot = self.hit(x, y, w, pad + p(26), what);
        text(c, "Погода над котиком", self.fonts.bold, x + pad, y + pad, if hot { self.pal.accent } else { self.pal.text });
        self.switch(c, x + w - pad - p(44), y + pad - p(3), on);
        let inner = w - 2 * pad;
        if !on {
            para(c, "Тучка, дождь, снег или солнце над котиком. Подскажет про зонтик и мороз.", self.fonts.small, x + pad, y + pad + p(32), inner, self.pal.sub);
            return;
        }
        let fy = y + pad + p(30);
        let bw = mask_of("Найти", self.fonts.bold, 4000).w + p(32);
        let fw = inner - bw - p(8);
        let r = p(19) as f32;
        c.round_rect(x + pad, fy, fw, p(38), r, self.pal.track);
        c.round_stroke(x + pad, fy, fw, p(38), r, 1.0, self.pal.border);
        // значок места
        let (mx, my) = ((x + pad + p(16)) as f32, (fy + p(17)) as f32);
        c.arc(mx, my - p(2) as f32, p(5) as f32, 1.6, 1.0, self.pal.sub);
        c.poly(&[(mx - p(3) as f32, my + p(2) as f32), (mx + p(3) as f32, my + p(2) as f32), (mx, my + p(8) as f32)], self.pal.sub);
        let eh = p(22);
        self.edit_want = (x + pad + p(30), fy + (p(38) - eh) / 2, fw - p(44), eh);
        let label = if self.searching { "Ищу…" } else { "Найти" };
        self.button(c, x + pad + fw + p(8), fy, bw, p(38), label, true, Hit::CitySearch);
        let mut iy = fy + p(38) + p(10);
        if !self.note.is_empty() {
            text_w(c, &self.note.clone(), self.fonts.small, x + pad, iy, inner, self.pal.sub);
            iy += p(22);
        }
        for (i, city) in self.found.clone().iter().enumerate() {
            let hot = self.hit(x + pad, iy, inner, p(34), Hit::CityPick(i));
            let rr = p(10) as f32;
            if hot {
                c.round_rect(x + pad, iy, inner, p(34), rr, self.pal.accent_soft);
            }
            c.round_stroke(x + pad, iy, inner, p(34), rr, 1.0, if hot { self.pal.accent } else { self.pal.border });
            let (nw, _) = text(c, &city.name, self.fonts.bold, x + pad + p(12), iy + p(8), self.pal.text);
            let rest = city.full.strip_prefix(&city.name).unwrap_or(&city.full).trim_start_matches(", ");
            text_w(c, rest, self.fonts.small, x + pad + p(12) + nw + p(10), iy + p(10), inner - nw - p(34), self.pal.sub);
            iy += p(40);
        }
        match &st.city {
            Some(city) => {
                let now = st.weather.as_ref().map_or("узнаю погоду…".to_string(), |w| w.line());
                let (cw2, _) = text(c, &city.name, self.fonts.bold, x + pad, iy + p(2), self.pal.text);
                text_w(c, &now, self.fonts.bold, x + pad + cw2 + p(10), iy + p(2), inner - cw2 - p(10), self.pal.accent);
                text_w(c, &city.full, self.fonts.small, x + pad, iy + p(28), inner - p(110), self.pal.sub);
                let ow = mask_of("убрать город", self.fonts.small, 4000).w;
                let (ox, oy) = (x + w - pad - ow, iy + p(28));
                let hot = self.hit(ox - p(6), oy - p(4), ow + p(12), p(24), Hit::CityOff);
                text(c, "убрать город", self.fonts.small, ox, oy, if hot { self.pal.accent } else { self.pal.sub });
            }
            None => {
                para(c, "Напиши город — котик подскажет про зонтик, снег и мороз", self.fonts.small, x + pad, iy, inner, self.pal.sub);
            }
        }
    }

    /// Кнопка-пилюля «− значение +».
    #[allow(clippy::too_many_arguments)]
    pub(in crate::home) fn pill_stepper(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, value: &str, minus: Hit, plus: Hit, enabled: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let h = p(34);
        let r = (h / 2) as f32;
        c.round_stroke(x, y, w, h, r, 1.0, self.pal.border);
        let col = if enabled { self.pal.text } else { self.pal.sub };
        for (bx, label, hit) in [(x + p(4), "−", minus), (x + w - p(4) - p(26), "+", plus)] {
            let hot = enabled && self.hit(bx, y + p(4), p(26), p(26), hit);
            if hot {
                c.ellipse((bx + p(13)) as f32, (y + h / 2) as f32, p(13) as f32, p(13) as f32, self.pal.hover);
            }
            text_c(c, label, self.fonts.body, bx + p(13), y + h / 2, if hot { self.pal.accent } else { self.pal.sub });
        }
        let f = if value.chars().all(|ch| ch.is_ascii_digit()) { self.fonts.num } else { self.fonts.bold };
        text_c(c, value, f, x + w / 2, y + h / 2, col);
    }

    #[allow(clippy::too_many_arguments)]
    fn bday_card(&mut self, c: &mut Canvas, st: &crate::app::CatState, x: i32, y: i32, w: i32, h: i32, holidays: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        card(c, &self.pal, x, y, w, h, dpi);
        let on = holidays && st.birthday.is_some();
        let hot = holidays && self.hit(x, y, w, pad + p(26), Hit::BdayOn);
        text(c, "Мой день рождения", self.fonts.bold, x + pad, y + pad, if hot { self.pal.accent } else { self.pal.text });
        self.switch(c, x + w - pad - p(44), y + pad - p(3), on);
        let inner = w - 2 * pad;
        if !holidays {
            para(c, "Работает вместе с праздниками — включи их ниже", self.fonts.small, x + pad, y + pad + p(34), inner, self.pal.sub);
            return;
        }
        let (d, m) = st.birthday.unwrap_or((1, 1));
        let sy = y + pad + p(34);
        self.pill_stepper(c, x + pad, sy, inner, &d.to_string(), Hit::BdayDay(-1), Hit::BdayDay(1), on);
        self.pill_stepper(c, x + pad, sy + p(40), inner, MONTHS[(m as usize).clamp(1, 12) - 1], Hit::BdayMonth(-1), Hit::BdayMonth(1), on);
        let note = if on { "котик поздравит" } else { "включи — котик поздравит" };
        text_w(c, note, self.fonts.small, x + pad, sy + p(82), inner, self.pal.sub);
    }

    /// Версия котика и самообновление.
    fn version_card(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
        use crate::upgrade::Stage;
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        card(c, &self.pal, x, y, w, h, dpi);
        let on = crate::app::upgrade_auto();
        let hot = self.hit(x, y, w, pad + p(26), Hit::Upgrade(2));
        text(c, "Версия", self.fonts.bold, x + pad, y + pad, if hot { self.pal.accent } else { self.pal.text });
        self.switch(c, x + w - pad - p(44), y + pad - p(3), on);
        let inner = w - 2 * pad;
        text_w(c, &crate::upgrade::current(), self.fonts.num_big, x + pad, y + pad + p(32), inner, self.pal.accent);
        let installed = crate::upgrade::installed();
        let st = crate::upgrade::stage();
        let (line, col) = match &st {
            Stage::Idle if on => ("проверяю сам раз в день".to_string(), self.pal.sub),
            Stage::Idle => ("сам не проверяю".to_string(), self.pal.sub),
            Stage::Checking => ("спрашиваю GitHub…".to_string(), self.pal.sub),
            Stage::Latest => ("это последняя версия".to_string(), self.pal.sub),
            Stage::Avail(r) => (format!("вышла {}", r.version), self.pal.accent),
            Stage::Downloading(pc) => (format!("скачиваю… {pc}%"), self.pal.sub),
            Stage::Installing => ("ставлю, котик перезапустится…".to_string(), self.pal.sub),
            Stage::Failed(e) => (e.clone(), self.pal.warn),
        };
        let lh = para(c, &line, self.fonts.small, x + pad, y + pad + p(64), inner, col);
        let by = (y + pad + p(64) + lh + p(10)).max(y + h - pad - p(32));
        match (&st, installed) {
            (Stage::Avail(_), true) => self.button(c, x + pad, by, inner, p(32), "Обновить", true, Hit::Upgrade(1)),
            (Stage::Avail(_), false) => self.button(c, x + pad, by, inner, p(32), "Скачать", true, Hit::Upgrade(3)),
            (Stage::Checking | Stage::Downloading(_) | Stage::Installing, _) => {}
            _ => self.button(c, x + pad, by, inner, p(32), "Проверить", false, Hit::Upgrade(0)),
        }
    }
}
