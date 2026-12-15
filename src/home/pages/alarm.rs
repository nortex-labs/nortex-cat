//! Будильник: таймеры, будильники, напоминания, голос и его сочетание.

use crate::home::*;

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
        let mut y = self.header(c, x0, "Будильник", "Таймеры, будильники и напоминания. Напиши фразой — котик поймёт.");
        let gap = p(14);
        let pad = p(16);

        // новая фраза
        let h1 = p(44) + p(36) + p(30) + p(26) + p(8);
        card(c, &self.pal, x0, y, cw, h1, self.dpi);
        text(c, "Что напомнить", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let iy = y + p(44);
        let bw = p(120);
        let fw = cw - 2 * pad - bw - p(8);
        c.round_rect(x0 + pad, iy, fw, p(36), p(9) as f32, self.pal.track);
        let eh = p(22);
        self.edit_want = (x0 + pad + p(12), iy + (p(36) - eh) / 2, fw - p(24), eh);
        self.button(c, x0 + pad + fw + p(8), iy, bw, p(36), "Добавить", true, Hit::AlarmAdd);
        let ny = iy + p(36) + p(8);
        let (note, ok) = self.alarm_note.clone();
        if note.is_empty() {
            text(c, "Например:", self.fonts.small, x0 + pad, ny, self.pal.sub);
        } else {
            text_w(c, &note, self.fonts.small, x0 + pad, ny, cw - 2 * pad, if ok { self.pal.accent } else { self.pal.warn });
        }
        text_w(
            c,
            "через 20 мин чай · в 18:00 созвон · каждый час вода · завтра в 9 позвонить",
            self.fonts.small,
            x0 + pad,
            ny + p(24),
            cw - 2 * pad,
            self.pal.sub,
        );
        y += h1 + gap;

        // голосом
        let note_h = if self.voice_note.0.is_empty() { 0 } else { p(44) };
        let hv = p(132) + note_h;
        card(c, &self.pal, x0, y, cw, hv, self.dpi);
        let hot = self.hit(x0, y, cw, p(60), Hit::VoiceOn);
        if hot {
            c.round_rect(x0 + 1, y + 1, cw - 2, p(60), p(11) as f32, self.pal.hover);
        }
        let combo = self.voice_combo.text();
        text(c, &format!("Голосом: {combo}"), self.fonts.bold, x0 + pad, y + p(12), self.pal.text);
        text_w(c, "Зажми, скажи фразу, отпусти — распознаёт прямо на компьютере", self.fonts.small, x0 + pad, y + p(33), cw - 2 * pad - p(230), self.pal.sub);
        self.switch(c, x0 + cw - pad - p(44), y + p(18), self.voice_on);
        let voice_capture = self.key_capture && self.capture_for == 0;
        let label = if voice_capture { "Жду сочетание…" } else { "Сменить сочетание" };
        self.button(c, x0 + cw - pad - p(44) - p(12) - p(160), y + p(14), p(160), p(32), label, voice_capture, Hit::VoiceKey);
        c.fill_rect(x0 + pad, y + p(62), cw - 2 * pad, 1, self.pal.border);
        let sy = y + p(74);
        if !self.voice_note.0.is_empty() {
            let (n, warn) = self.voice_note.clone();
            para(c, &n, self.fonts.small, x0 + pad, y + hv - p(50), cw - 2 * pad, if warn { self.pal.warn } else { self.pal.accent });
        }
        if self.key_capture {
            c.round_rect(x0 + pad, sy - p(4), cw - 2 * pad, p(46), p(9) as f32, self.pal.accent_soft);
            text(c, "Нажми новое сочетание клавиш, например Ctrl+Alt+Пробел или F8. Esc — отмена.", self.fonts.body, x0 + pad + p(12), sy + p(9), self.pal.accent);
            y += hv + gap;
        } else {
        let mb = |b: u64| (b >> 20).to_string();
        match self.voice_model.clone() {
            crate::voice::Model::Downloading { done, total } => {
                let t = if total > 0 { format!("Скачиваю модель распознавания: {} из {} МБ", mb(done), mb(total)) } else { format!("Скачиваю модель распознавания: {} МБ", mb(done)) };
                text(c, &t, self.fonts.small, x0 + pad, sy, self.pal.text);
                let frac = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                bar(c, x0 + pad, sy + p(24), cw - 2 * pad, p(6), frac, self.pal.accent, self.pal.track);
            }
            crate::voice::Model::Failed(e) => {
                text_w(c, &format!("Модель не скачалась: {e}"), self.fonts.small, x0 + pad, sy + p(8), cw - 2 * pad - p(140), self.pal.warn);
                self.button(c, x0 + cw - pad - p(120), sy, p(120), p(32), "Ещё раз", false, Hit::VoiceRetry);
            }
            crate::voice::Model::Ready if self.voice_on => {
                let (t, col) = match self.voice_key {
                    Some(false) => (format!("{combo} уже занято другой программой — голос не сработает. Выбери другое сочетание."), self.pal.warn),
                    _ => (format!("Готово. Зажми {combo} и говори — котик наденет наушники. Пока распознаёт, берёт ~360 МБ памяти на секунду-две."), self.pal.sub),
                };
                para(c, &t, self.fonts.small, x0 + pad, sy, cw - 2 * pad, col);
            }
            crate::voice::Model::Ready => {
                text(c, "Модель скачана (~142 МБ). Голос выключен.", self.fonts.small, x0 + pad, sy + p(8), self.pal.sub);
                self.button(c, x0 + cw - pad - p(160), sy, p(160), p(32), "Удалить модель", false, Hit::VoiceDelete);
            }
            crate::voice::Model::Missing => {
                para(
                    c,
                    "При включении один раз скачается модель ~142 МБ с huggingface.co. Пока говоришь, котик берёт ~200 МБ памяти на пару секунд, потом отдаёт.",
                    self.fonts.small,
                    x0 + pad,
                    sy,
                    cw - 2 * pad,
                    self.pal.sub,
                );
            }
        }
        y += hv + gap;
        }

        // список
        let now = alarm::local_now();
        let mut list = self.alarms.clone();
        list.sort_by_key(|a| a.at);
        let rows = list.len().max(1) as i32;
        let h2 = p(44) + rows * p(52) + p(8);
        card(c, &self.pal, x0, y, cw, h2, self.dpi);
        text(c, "Скоро", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        if list.is_empty() {
            text(c, "Пока ничего. Котик свободен.", self.fonts.body, x0 + pad, y + p(50), self.pal.sub);
        }
        for (i, it) in list.iter().enumerate() {
            let ry = y + p(42) + i as i32 * p(52);
            if i > 0 {
                c.fill_rect(x0 + pad, ry - p(2), cw - 2 * pad, 1, self.pal.border);
            }
            // цвет вида: таймер — оранжевый, будильник — красный, напоминание — синий
            let col = match it.kind {
                alarm::Kind::Timer => self.pal.accent,
                alarm::Kind::Alarm => self.pal.bad,
                alarm::Kind::Remind => 0xFF5B8DEF,
            };
            let r = p(5) as f32;
            c.ellipse((x0 + pad + p(5)) as f32, (ry + p(24)) as f32, r, r, col);
            let tx = x0 + pad + p(20);
            let tw = cw - 2 * pad - p(20) - p(150);
            text_w(c, &it.label, self.fonts.bold, tx, ry + p(6), tw, self.pal.text);
            text_w(c, &it.when(now), self.fonts.small, tx, ry + p(27), tw, self.pal.sub);
            text_r(c, it.kind.title(), self.fonts.small, x0 + cw - pad - p(44), ry + p(16), self.pal.sub);
            self.button(c, x0 + cw - pad - p(34), ry + p(9), p(34), p(30), "×", false, Hit::AlarmDel(it.id as u32));
        }
        y += h2 + gap;

        // как котик зовёт
        let h3 = p(176);
        card(c, &self.pal, x0, y, cw, h3, self.dpi);
        let hot = self.hit(x0, y, cw, p(60), Hit::AlarmSound);
        if hot {
            c.round_rect(x0 + 1, y + 1, cw - 2, p(60), p(11) as f32, self.pal.hover);
        }
        text(c, "Со звуком", self.fonts.bold, x0 + pad, y + p(12), self.pal.text);
        text(c, "Котик мяукает и ворчит. В игре, во время звонка и кино — всегда без звука.", self.fonts.small, x0 + pad, y + p(33), self.pal.sub);
        self.switch(c, x0 + cw - pad - p(44), y + p(18), self.alarm_sound);
        c.fill_rect(x0 + pad, y + p(62), cw - 2 * pad, 1, self.pal.border);
        para(
            c,
            "Таймер — котик ворчит. Будильник — машет лапой и разбрасывает «!». Напоминание — идёт к курсору и садится рядом. Без звука: яркий пузырь с красной рамкой или полупрозрачное облачко.",
            self.fonts.small,
            x0 + pad,
            y + p(72),
            cw - 2 * pad,
            self.pal.sub,
        );
        let by = y + h3 - pad - p(32);
        let (lw, _) = text(c, "Проба:", self.fonts.small, x0 + pad, by + p(8), self.pal.sub);
        let bw = (cw - 2 * pad - lw - p(10) - 2 * p(8)) / 3;
        let bx = x0 + pad + lw + p(10);
        for (i, (k, label)) in [(0u8, "Таймер"), (1, "Будильник"), (2, "Напоминание")].into_iter().enumerate() {
            self.button(c, bx + i as i32 * (bw + p(8)), by, bw, p(32), label, false, Hit::AlarmTry(k));
        }
        y += h3 + gap;
        let hl = p(56);
        card(c, &self.pal, x0, y, cw, hl, self.dpi);
        let hot = self.hit(x0, y, cw, hl, Hit::Nav(Page::Tg));
        if hot {
            c.round_rect(x0 + 1, y + 1, cw - 2, hl - 2, p(11) as f32, self.pal.hover);
        }
        c.plane((x0 + pad + p(11)) as f32, (y + hl / 2) as f32, p(22) as f32, 0xFF6EC6F5, 0xFF2F8FD0);
        let on = self.tg.1 != 0 && self.tg.3[0];
        let t = if on { "Telegram: звонки дублируются на телефон" } else { "Звонки на телефон — через Telegram" };
        text(c, t, self.fonts.body, x0 + pad + p(32), y + (hl - p(20)) / 2, self.pal.text);
        text_r(c, "Настроить ›", self.fonts.small, x0 + cw - pad, y + (hl - p(18)) / 2, self.pal.accent);
        y + hl
    }
}
