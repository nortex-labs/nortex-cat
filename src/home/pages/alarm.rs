//! Будильник: таймеры, будильники, напоминания, голос и его сочетание.

use crate::home::*;
use super::meter::alpha;

impl Home {
    pub(in crate::home) fn refresh_alarms(&mut self) {
        if let Some((list, sound)) = crate::app::alarm_state() {
            self.alarms = list;
            self.alarm_sound = sound;
        }
        if let Some((on, key, combo)) = crate::app::voice_state() {
            self.voice_on = on;
            self.voice_key = key;
            self.voice_combo = combo;
            self.voice_model = crate::voice::model_state();
        }
        if let Some(t) = crate::app::tg_state() {
            self.tg = t;
            self.tg_wx = crate::app::tg_wx_state().unwrap_or((8 * 60, false));
            self.tg_status = crate::telegram::status();
        }
        if self.tg_confirm.is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
            self.tg_confirm = None;
        }
    }

    /// Enter или «Добавить»: разобрать фразу из поля.
    pub(in crate::home) fn add_alarm(&mut self) {
        if self.edit.is_null() {
            return;
        }
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
        let q = String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_string();
        if q.is_empty() {
            return;
        }
        match crate::app::add_alarm(&q) {
            Ok(it) => {
                let now = alarm::local_now();
                self.alarm_note = (format!("Готово: {} «{}» — {}", it.kind.title().to_lowercase(), it.label, it.when(now)), true);
                unsafe { SetWindowTextW(self.edit, wide("").as_ptr()) };
            }
            Err(e) => self.alarm_note = (e, false),
        }
        self.refresh_alarms();
        self.invalidate();
    }

    /// Начать или отменить ожидание нового сочетания для голоса.
    pub(in crate::home) fn capture_keys(&mut self, on: bool) {
        if self.key_capture == on {
            return;
        }
        self.key_capture = on;
        if on {
            // на «Инструментах» кнопка сама сказала, для чего (2 или 3)
            // на «Мяу-свитчере» и «Инструментах» кнопка сама сказала, для чего
            if !matches!(self.page, Page::Switch | Page::Tools) {
                self.capture_for = 0;
            }
        }
        if self.capture_for == 0 {
            crate::app::voice_capture(on);
        }
        if on {
            self.voice_note = (String::new(), false);
            self.sw_note = (String::new(), false);
            self.tool_note = (String::new(), false);
            // клавиши — окну, а не полю фразы
            unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(self.hwnd) };
        }
        self.invalidate();
    }

    /// Нажали клавишу, пока ждём сочетание.
    pub(in crate::home) fn captured(&mut self, vk: u32) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
        use crate::keys::{check, Combo, Verdict, ALT, CTRL, SHIFT, WIN};
        // одни модификаторы — ждём основную клавишу
        if matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return;
        }
        if vk == 0x1B {
            self.capture_keys(false);
            return;
        }
        if !crate::keys::supported(vk) {
            self.voice_note = ("Эту клавишу не назначить. Подойдут буквы, цифры, F1–F24, Пробел, Pause, Scroll Lock, Insert, Home, End, Page Up/Down.".into(), true);
            self.invalidate();
            return;
        }
        let down = |k: i32| unsafe { GetKeyState(k) } < 0;
        let mut mods = 0;
        if down(0x11) {
            mods |= CTRL;
        }
        if down(0x12) {
            mods |= ALT;
        }
        if down(0x10) {
            mods |= SHIFT;
        }
        if down(0x5B) || down(0x5C) {
            mods |= WIN;
        }
        let combo = Combo { mods, vk };
        let what = self.capture_for;
        // чужие сочетания котика: все, кроме того, что меняем
        let mut taken: Vec<(Combo, &str)> = crate::app::eye_combo().map(|e| (e, "Котоглаза")).into_iter().collect();
        if let Some((_, _, v)) = crate::app::voice_state().filter(|_| what != 0) {
            taken.push((v, "голоса"));
        }
        if let Some((_, _, c)) = crate::app::sw_state().filter(|_| what != 1) {
            taken.push((c, "Мяу-свитчера"));
        }
        if let Some(fx) = crate::app::sw_fix_combo().filter(|_| what != 4) {
            taken.push((fx, "«Исправить выделенное»"));
        }
        if let Some((pk, ok)) = crate::app::tool_keys() {
            if what != 2 {
                taken.push((pk, "Пипетки"));
            }
            if what != 3 {
                taken.push((ok, "Текста с экрана"));
            }
        }
        let verdict = check(combo, &taken);
        let note = |h: &mut Home, n: (String, bool)| match what {
            0 => h.voice_note = n,
            1 | 4 => h.sw_note = n,
            _ => h.tool_note = n,
        };
        if let Verdict::No(m) = &verdict {
            note(self, (format!("Нельзя: {m}. Нажми другое сочетание."), true));
            self.invalidate();
            return;
        }
        let r = match what {
            0 => crate::app::set_voice_hotkey(combo),
            1 => crate::app::set_switch_hotkey(combo),
            4 => crate::app::set_fix_hotkey(combo),
            n => crate::app::set_tool_hotkey(n == 3, combo),
        };
        match r {
            Ok(()) => {
                let n = match verdict {
                    Verdict::Warn(m) => (format!("Поставил {}, но учти: {m}.", combo.text()), true),
                    _ => (format!("Готово: теперь {}", combo.text()), false),
                };
                note(self, n);
                self.capture_keys(false);
                self.refresh_alarms();
                self.refresh_switch();
            }
            Err(e) => note(self, (e, true)),
        }
        self.invalidate();
    }

    pub(in crate::home) fn alarm_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Будильник", "Напиши фразой — котик поймёт");
        let gap = p(12);
        let pad = p(16);
        let wide = cw >= p(720);
        let col4 = (cw - 3 * gap) / 4;
        let half = if wide { col4 * 2 + gap } else { cw };
        let now = alarm::local_now();
        let mut list = self.alarms.clone();
        list.sort_by_key(|a| a.at);

        // ---- высоты правой колонки: фраза и список
        let note = self.alarm_note.clone();
        let chips = self.chip_rows(half - 2 * pad);
        let hq = pad + p(30) + p(40) + p(12) + if note.0.is_empty() { 0 } else { p(24) } + chips.len() as i32 * p(32) - p(6) + pad;
        let mut hs = pad + p(30) + list.len().max(1) as i32 * p(40) + pad - p(4);
        let hero_min = p(360);
        let hh = if wide {
            let h = (hq + gap + hs).max(hero_min);
            hs = h - hq - gap;
            h
        } else {
            hero_min
        };
        let (rx, ry) = if wide { (x0 + half + gap, y) } else { (x0, y + hh + gap) };

        // ---- ближайшее: большое кольцо
        card(c, &self.pal, x0, y, half, hh, dpi);
        text(c, "Ближайшее", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let next = list.first().cloned();
        if let Some(it) = &next {
            text_r(c, &it.kind.title().to_lowercase(), self.fonts.small, x0 + half - pad, y + pad + p(1), self.pal.sub);
        }
        let r = p(86) as f32;
        // кольцо, подпись и кнопки — посередине карточки под заголовком
        let block = r as i32 * 2 + p(26) + p(18) + p(8) + p(36);
        let top = y + pad + p(24);
        let (cx, cy) = (x0 + half / 2, top + (y + hh - pad - top - block).max(0) / 2 + r as i32 + p(6));
        match &next {
            None => {
                self.ring(c, cx as f32, cy as f32, r, p(10) as f32, 0.0, self.pal.accent);
                text_c(c, "—", self.fonts.num_hero, cx, cy - p(10), self.pal.sub);
                text_c(c, "Котик свободен", self.fonts.bold, cx, cy + p(26), self.pal.sub);
                text_c(c, "добавь таймер справа", self.fonts.small, cx, cy + r as i32 + p(34), self.pal.sub);
            }
            Some(it) => {
                let left = (it.at - now).max(0);
                let total = match it.kind {
                    alarm::Kind::Timer if it.span > 0 => it.span,
                    _ if it.every > 0 => it.every,
                    _ => 86400,
                };
                let frac = (left as f32 / total as f32).clamp(0.02, 1.0);
                self.ring(c, cx as f32, cy as f32, r, p(10) as f32, frac, self.pal.accent);
                let big = if it.kind == alarm::Kind::Timer {
                    let (h, m, s) = (left / 3600, left / 60 % 60, left % 60);
                    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
                } else {
                    alarm::hm(it.at)
                };
                text_c(c, &big, self.fonts.num_hero, cx, cy - p(10), self.pal.accent);
                let lw = (r as i32 * 2 - p(40)).max(p(60));
                let lab = mask_of(&it.label, self.fonts.bold, lw);
                c.mask(&lab, cx - lab.w / 2, cy + p(26) - lab.h / 2, self.pal.text);
                let sub = if it.kind == alarm::Kind::Timer { format!("закончится в {}", alarm::hm(it.at)) } else { it.when(now) };
                let sm = mask_of(&sub, self.fonts.small, half - 2 * pad);
                c.mask(&sm, cx - sm.w / 2, cy + r as i32 + p(26), self.pal.sub);
                let (bw1, bw2, bh) = (p(96), p(96), p(36));
                let by = cy + r as i32 + p(52);
                let bx = cx - (bw1 + p(8) + bw2) / 2;
                self.button(c, bx, by, bw1, bh, "+5 мин", true, Hit::AlarmPlus(it.id as u32));
                let stop = if it.kind == alarm::Kind::Timer { "Стоп" } else { "Убрать" };
                self.button(c, bx + bw1 + p(8), by, bw2, bh, stop, false, Hit::AlarmDel(it.id as u32));
            }
        }

        // ---- что напомнить
        card(c, &self.pal, rx, ry, half, hq, dpi);
        text(c, "Что напомнить", self.fonts.bold, rx + pad, ry + pad, self.pal.text);
        let fy = ry + pad + p(30);
        let bw = mask_of("Добавить", self.fonts.bold, 4000).w + p(36);
        let fw = half - 2 * pad - bw - p(8);
        let fr = p(20) as f32;
        c.round_rect(rx + pad, fy, fw, p(40), fr, self.pal.track);
        c.round_stroke(rx + pad, fy, fw, p(40), fr, 1.0, alpha(self.pal.accent, 0x66));
        let eh = p(22);
        self.edit_want = (rx + pad + p(16), fy + (p(40) - eh) / 2, fw - p(32), eh);
        self.button(c, rx + half - pad - bw, fy, bw, p(40), "Добавить", true, Hit::AlarmAdd);
        let mut yy = fy + p(40) + p(12);
        if !note.0.is_empty() {
            text_w(c, &note.0, self.fonts.small, rx + pad, yy, half - 2 * pad, if note.1 { self.pal.accent } else { self.pal.warn });
            yy += p(24);
        }
        for row in &chips {
            let mut cx = rx + pad;
            for &i in row {
                let ex = ALARM_EXAMPLES[i];
                let w = mask_of(ex, self.fonts.small, 4000).w + p(20);
                let hot = self.hit(cx, yy, w, p(26), Hit::AlarmEx(i as u8));
                let rr = p(13) as f32;
                if hot {
                    c.round_rect(cx, yy, w, p(26), rr, self.pal.hover);
                }
                c.round_stroke(cx, yy, w, p(26), rr, 1.0, if hot { alpha(self.pal.accent, 0x99) } else { self.pal.border });
                text_c(c, ex, self.fonts.small, cx + w / 2, yy + p(13), if hot { self.pal.text } else { self.pal.sub });
                cx += w + p(6);
            }
            yy += p(32);
        }

        // ---- скоро
        let sy = ry + hq + gap;
        card(c, &self.pal, rx, sy, half, hs, dpi);
        text(c, "Скоро", self.fonts.bold, rx + pad, sy + pad, self.pal.text);
        text_r(c, &list.len().to_string(), self.fonts.num, rx + half - pad, sy + pad + p(1), self.pal.sub);
        if list.is_empty() {
            text(c, "Пока ничего. Котик свободен.", self.fonts.small, rx + pad, sy + pad + p(32), self.pal.sub);
        }
        for (i, it) in list.iter().enumerate() {
            let iy = sy + pad + p(28) + i as i32 * p(40);
            if iy + p(36) > sy + hs {
                break;
            }
            let mid = iy + p(18);
            self.kind_icon(c, (rx + pad + p(8)) as f32, mid as f32, it.kind, self.pal.accent);
            let left = (it.at - now).max(0);
            let when = match it.kind {
                alarm::Kind::Timer => format!("через {}", alarm::fmt_span(left.max(1))),
                alarm::Kind::Alarm => alarm::day_hm(it.at, now).split(" в ").next().unwrap_or("").to_string(),
                alarm::Kind::Remind => it.when(now).split(" · ").next().unwrap_or("").to_string(),
            };
            let at = alarm::hm(it.at);
            let xr = rx + half - pad - p(28);
            let aw = text_r(c, &at, self.fonts.num, xr - p(8), mid - p(8), self.pal.accent);
            let ww = mask_of(&when, self.fonts.small, 4000).w;
            let wx = xr - p(8) - p(56).max(aw) - p(12) - ww;
            text(c, &when, self.fonts.small, wx, mid - p(9), self.pal.sub);
            let tx = rx + pad + p(26);
            text_w(c, &it.label, self.fonts.bold, tx, mid - p(9), (wx - p(12) - tx).max(p(40)), self.pal.text);
            // ×
            let hot = self.hit(xr, mid - p(13), p(26), p(26), Hit::AlarmDel(it.id as u32));
            if hot {
                c.round_rect(xr, mid - p(13), p(26), p(26), p(8) as f32, self.pal.hover);
            }
            text_c(c, "×", self.fonts.body, xr + p(13), mid, if hot { self.pal.text } else { self.pal.sub });
        }
        y = if wide { y + hh + gap } else { sy + hs + gap };

        // ---- нижний ряд: голос, звук, Telegram, сегодня
        let (sw, per_row) = if wide { (col4, 4) } else { ((cw - gap) / 2, 2) };
        let inner = sw - 2 * pad;
        let voice_text = self.voice_status();
        let vh = pad + p(30) + p(34) + p(10) + para_h(&voice_text.0, self.fonts.small, inner) + voice_text.2 * p(40) + pad;
        let hb = vh.max(p(150));
        let at = |i: i32| (x0 + (i % per_row) * (sw + gap), y + (i / per_row) * (hb + gap));

        // голос
        let (vx, vy) = at(0);
        card(c, &self.pal, vx, vy, sw, hb, dpi);
        self.card_switch(c, vx, vy, sw, "Голосом", self.voice_on, Hit::VoiceOn);
        let capture = self.key_capture && self.capture_for == 0;
        let combo = if capture { "Жду сочетание…".to_string() } else { self.voice_combo.text() };
        let by = vy + pad + p(32);
        let hot = self.hit(vx + pad, by, inner, p(34), Hit::VoiceKey);
        let r = p(10) as f32;
        if hot {
            c.round_rect(vx + pad, by, inner, p(34), r, self.pal.hover);
        }
        c.round_stroke(vx + pad, by, inner, p(34), r, if capture { 1.5 } else { 1.0 }, if capture || hot { self.pal.accent } else { self.pal.border });
        text_c(c, &combo, self.fonts.num, vx + pad + inner / 2, by + p(17), if capture { self.pal.accent } else { self.pal.text });
        let ty = by + p(34) + p(10);
        let th = para(c, &voice_text.0, self.fonts.small, vx + pad, ty, inner, voice_text.1);
        if let Some((label, hit, frac)) = voice_text.3 {
            if let Some(f) = frac {
                bar(c, vx + pad, ty + th + p(8), inner, p(4), f, self.pal.accent, self.pal.track);
            } else {
                self.button(c, vx + pad, ty + th + p(6), inner, p(32), label, false, hit);
            }
        }

        // звук
        let (sx, sy2) = at(1);
        card(c, &self.pal, sx, sy2, sw, hb, dpi);
        self.card_switch(c, sx, sy2, sw, "Со звуком", self.alarm_sound, Hit::AlarmSound);
        let bw3 = (inner - 2 * p(6)) / 3;
        for (i, k) in [alarm::Kind::Timer, alarm::Kind::Alarm, alarm::Kind::Remind].into_iter().enumerate() {
            let bx = sx + pad + i as i32 * (bw3 + p(6));
            let by = sy2 + pad + p(32);
            let hot = self.hit(bx, by, bw3, p(34), Hit::AlarmTry(i as u8));
            if hot {
                c.round_rect(bx, by, bw3, p(34), r, self.pal.hover);
                self.tip = Some((bx + bw3, by + p(40), format!("Проба: {}", k.title().to_lowercase())));
            }
            c.round_stroke(bx, by, bw3, p(34), r, 1.0, if hot { alpha(self.pal.accent, 0x99) } else { self.pal.border });
            self.kind_icon(c, (bx + bw3 / 2) as f32, (by + p(17)) as f32, k, if hot { self.pal.accent } else { self.pal.sub });
        }
        para(c, "проба — как котик позовёт. В игре, звонке и кино — без звука", self.fonts.small, sx + pad, sy2 + pad + p(76), inner, self.pal.sub);

        // Telegram
        let (gx, gy) = at(2);
        card(c, &self.pal, gx, gy, sw, hb, dpi);
        if self.tg.1 != 0 {
            self.card_switch(c, gx, gy, sw, "Telegram", self.tg.3[0], Hit::TgPref(0));
            para(c, "звонок придёт и на телефон", self.fonts.small, gx + pad, gy + pad + p(34), inner, self.pal.sub);
        } else {
            let hot = self.hit(gx, gy, sw, hb, Hit::Nav(Page::Tg));
            if hot {
                c.round_rect(gx, gy, sw, hb, p(16) as f32, self.pal.hover);
            }
            text(c, "Telegram", self.fonts.bold, gx + pad, gy + pad, self.pal.text);
            para(c, "звонки и на телефон — подключи бота", self.fonts.small, gx + pad, gy + pad + p(34), inner, self.pal.sub);
            text(c, "Настроить ›", self.fonts.bold, gx + pad, gy + hb - pad - p(20), self.pal.accent);
        }

        // сегодня
        let (dx, dy) = at(3);
        card(c, &self.pal, dx, dy, sw, hb, dpi);
        text(c, "Сегодня", self.fonts.bold, dx + pad, dy + pad, self.pal.text);
        let midnight = (now.div_euclid(86400) + 1) * 86400;
        let today: i64 = list
            .iter()
            .filter(|it| it.at > now && it.at < midnight)
            .map(|it| if it.every > 0 { 1 + (midnight - 1 - it.at) / it.every } else { 1 })
            .sum();
        text(c, &today.to_string(), self.fonts.num_hero, dx + pad, dy + pad + p(26), if today > 0 { self.pal.accent } else { self.pal.sub });
        para(c, "ещё будет до полуночи", self.fonts.small, dx + pad, dy + pad + p(80), inner, self.pal.sub);

        at(3).1 + hb
    }

    /// Заголовок маленькой карточки с выключателем справа; нажимается вся строка.
    fn card_switch(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, title: &str, on: bool, what: Hit) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let hot = self.hit(x, y, w, pad + p(28), what);
        text(c, title, self.fonts.bold, x + pad, y + pad, if hot { self.pal.accent } else { self.pal.text });
        self.switch(c, x + w - pad - p(44), y + pad - p(3), on);
    }

    /// Значок вида: таймер — неполное кольцо, будильник — циферблат, напоминание — кружок с точкой.
    fn kind_icon(&self, c: &mut Canvas, cx: f32, cy: f32, k: alarm::Kind, col: u32) {
        let r = self.p(7) as f32;
        let t = self.p(2).max(2) as f32 * 0.8;
        match k {
            alarm::Kind::Timer => {
                c.arc(cx, cy, r, t, 0.78, col);
                c.fill_rect(cx as i32 - self.p(2), (cy - r) as i32 - self.p(4), self.p(4), self.p(2), col);
            }
            alarm::Kind::Alarm => {
                c.arc(cx, cy, r, t, 1.0, col);
                c.fill_rect(cx as i32, (cy - r * 0.6) as i32, t as i32, (r * 0.6) as i32 + 1, col);
                c.fill_rect(cx as i32, cy as i32, (r * 0.5) as i32, t as i32, col);
            }
            alarm::Kind::Remind => {
                c.arc(cx, cy, r, t, 1.0, col);
                c.ellipse(cx, cy, r * 0.35, r * 0.35, col);
            }
        }
    }

    /// Примеры фраз, разложенные по строкам под ширину.
    fn chip_rows(&self, w: i32) -> Vec<Vec<usize>> {
        let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
        let mut x = 0;
        for (i, ex) in ALARM_EXAMPLES.iter().enumerate() {
            let cw = mask_of(ex, self.fonts.small, 4000).w + self.p(20);
            if x > 0 && x + cw > w {
                rows.push(Vec::new());
                x = 0;
            }
            rows.last_mut().unwrap().push(i);
            x += cw + self.p(6);
        }
        rows
    }

    /// Что сказать про голос: текст, цвет, сколько строк кнопок, кнопка или полоска загрузки.
    #[allow(clippy::type_complexity)]
    fn voice_status(&self) -> (String, u32, i32, Option<(&'static str, Hit, Option<f32>)>) {
        if self.key_capture && self.capture_for == 0 {
            return ("Нажми новое сочетание, например Ctrl+Alt+Пробел или F8. Esc — отмена".into(), self.pal.accent, 0, None);
        }
        if !self.voice_note.0.is_empty() {
            let (n, warn) = self.voice_note.clone();
            return (n, if warn { self.pal.warn } else { self.pal.accent }, 0, None);
        }
        let mb = |b: u64| (b >> 20).to_string();
        match self.voice_model.clone() {
            crate::voice::Model::Downloading { done, total } => {
                let t = if total > 0 { format!("скачиваю модель: {} из {} МБ", mb(done), mb(total)) } else { format!("скачиваю модель: {} МБ", mb(done)) };
                let f = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                (t, self.pal.sub, 0, Some(("", Hit::VoiceRetry, Some(f))))
            }
            crate::voice::Model::Failed(e) => (format!("модель не скачалась: {e}"), self.pal.warn, 1, Some(("Ещё раз", Hit::VoiceRetry, None))),
            crate::voice::Model::Ready if self.voice_on => match self.voice_key {
                Some(false) => ("сочетание занято другой программой — выбери другое".into(), self.pal.warn, 0, None),
                _ => ("зажми, скажи фразу, отпусти — распознаёт прямо на компьютере".into(), self.pal.sub, 0, None),
            },
            crate::voice::Model::Ready => ("модель скачана (142 МБ), голос выключен".into(), self.pal.sub, 1, Some(("Удалить модель", Hit::VoiceDelete, None))),
            crate::voice::Model::Missing => ("при включении скачается модель 142 МБ".into(), self.pal.sub, 0, None),
        }
    }
}

/// Примеры под полем — нажмёшь, и фраза в поле.
pub(in crate::home) const ALARM_EXAMPLES: [&str; 4] = ["через 20 мин чай", "в 18:00 созвон", "каждый час вода", "завтра в 9 позвонить"];
