//! Мяу-свитчер: раскладка, сочетание для выделенного, исключения.

use crate::home::*;

impl Home {
    pub(in crate::home) fn refresh_switch(&mut self) {
        if let Some(st) = crate::app::sw_state() {
            self.sw = st;
            self.sw_opts = crate::app::sw_opts().unwrap_or(self.sw_opts);
            self.sw_seen = crate::switcher::seen();
        }
    }

    pub(in crate::home) fn switch_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Мяу-свитчер", "Котик исправляет опечатки и неправильную раскладку, пока ты печатаешь.");
        let (gap, pad) = (p(14), p(16));
        let tw = cw - 2 * pad;
        let (small, body) = (self.fonts.small, self.fonts.body);
        let (on, skip, combo) = self.sw.clone();

        // включатель, как работает, поле для пробы
        let how = if self.sw_opts.2 {
            "Пишешь «ghbdtn» вместо «привет» — котик сам сотрёт неправильные слова, напечатает правильные и переключит раскладку. Не то — нажми Backspace сразу после: вернёт как было."
        } else {
            "Пишешь «ghbdtn» вместо «привет» — у курсора появляется лапка с «Tab». Нажми Tab: котик сотрёт неправильные слова, напечатает правильные и переключит раскладку. Без лапки Tab работает как обычно."
        };
        let dict = crate::switcher::dictionaries();
        let dict_msg = "В Windows нет словаря русского или английского языка — котику нечем проверять слова. Добавь язык в «Параметрах».";
        let dict_h = if dict == Some(false) { para_h(dict_msg, small, tw) + p(48) } else { 0 };
        let h1 = p(74) + para_h(how, small, tw) + p(12) + p(24) + p(40) + dict_h + p(12);
        card(c, &self.pal, x0, y, cw, h1, dpi);
        if self.hit(x0, y, cw, p(60), Hit::SwOn) {
            c.round_rect(x0 + 1, y + 1, cw - 2, p(60), p(11) as f32, self.pal.hover);
        }
        text(c, "Исправлять раскладку", self.fonts.bold, x0 + pad, y + p(12), self.pal.text);
        text_w(c, "Русский ↔ английский: «ghbdtn» → «привет», «руддщ» → «hello»", small, x0 + pad, y + p(33), tw - p(60), self.pal.sub);
        self.switch(c, x0 + cw - pad - p(44), y + p(18), on);
        c.fill_rect(x0 + pad, y + p(62), tw, 1, self.pal.border);
        let mut yy = y + p(74);
        yy += para(c, how, small, x0 + pad, yy, tw, self.pal.sub) + p(12);
        text(c, "Попробуй здесь:", small, x0 + pad, yy, self.pal.sub);
        yy += p(24);
        c.round_rect(x0 + pad, yy, tw, p(36), p(9) as f32, self.pal.track);
        let eh = p(22);
        self.edit_want = (x0 + pad + p(12), yy + (p(36) - eh) / 2, tw - p(24), eh);
        yy += p(40);
        if dict == Some(false) {
            yy += p(8);
            yy += para(c, dict_msg, small, x0 + pad, yy, tw, self.pal.warn) + p(6);
            self.button(c, x0 + pad, yy, p(200), p(30), "Языки в Параметрах", false, Hit::SwLang);
        }
        y += h1 + gap;

        // опечатки и мелочи
        let rows = [
            (Hit::SwTypos, "Опечатки — сами", "Пока печатаешь: «приет» → «привет», «зделать» → «сделать», «Приве т» → «Привет», «ес ли» → «если». Короткие слова и имена с заглавной не трогает. Не то — Backspace сразу после: вернёт как было. Вернул одно слово три раза — котик запомнит и больше его не тронет.", self.sw_opts.0),
            (Hit::SwAuto, "Мелочи — сами", "Пробел после запятой, заглавная после точки, «i» → «I», тире вместо дефиса.", self.sw_opts.1),
            (Hit::SwLayoutAuto, "Раскладка — сама, без Tab (проба)", "«ghbdtn» сразу станет «привет», без лапки. Не то — Backspace сразу после вернёт как было.", self.sw_opts.2),
        ];
        let sw_w = tw - p(60);
        let hs: Vec<i32> = rows.iter().map(|r| p(44) + para_h(r.2, small, sw_w)).collect();
        let h_t: i32 = hs.iter().sum();
        card(c, &self.pal, x0, y, cw, h_t, dpi);
        let mut ry = y;
        for (i, (hit, title, sub, val)) in rows.into_iter().enumerate() {
            let rh = hs[i];
            if i > 0 {
                c.fill_rect(x0 + pad, ry, tw, 1, self.pal.border);
            }
            if self.hit(x0, ry, cw, rh, hit) {
                c.round_rect(x0 + 1, ry + 1, cw - 2, rh - 2, p(11) as f32, self.pal.hover);
            }
            text(c, title, self.fonts.bold, x0 + pad, ry + p(12), if on { self.pal.text } else { self.pal.sub });
            para(c, sub, small, x0 + pad, ry + p(34), sw_w, self.pal.sub);
            self.switch(c, x0 + cw - pad - p(44), ry + (rh - p(24)) / 2, val && on);
            ry += rh;
        }
        y += h_t + gap;

        // что котик запомнил
        let learned = crate::switcher::learned();
        if learned > 0 {
            let hl = p(60);
            card(c, &self.pal, x0, y, cw, hl, dpi);
            let n = learned as u64;
            let word = if n % 10 == 1 && n % 100 != 11 {
                "слово"
            } else if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) {
                "слова"
            } else {
                "слов"
            };
            text(c, &format!("Котик запомнил {n} {word}"), self.fonts.bold, x0 + pad, y + p(10), self.pal.text);
            text_w(c, "Ты трижды возвращал их исправление — больше не трогает", small, x0 + pad, y + p(31), tw - p(140), self.pal.sub);
            self.button(c, x0 + cw - pad - p(120), y + p(14), p(120), p(32), "Забыть", false, Hit::SwForget);
            y += hl + gap;
        }

        // выделенный текст
        let capture = self.key_capture && self.capture_for == 1;
        let busy = crate::switcher::hotkey_ok() == Some(false);
        let line = if capture {
            "Нажми новое сочетание, например Ctrl+Alt+X или Pause. Esc — отмена.".to_string()
        } else if busy {
            format!("{} уже занято другой программой — выбери другое сочетание.", combo.text())
        } else {
            "Выдели текст в любой программе и нажми — котик перепечатает его в другой раскладке. Буфер обмена вернёт как было.".to_string()
        };
        let note = self.sw_note.clone();
        let note_h = if note.0.is_empty() { 0 } else { para_h(&note.0, small, tw) + p(8) };
        let h2 = p(74) + para_h(&line, small, tw) + note_h + p(14);
        card(c, &self.pal, x0, y, cw, h2, dpi);
        text(c, &format!("Выделенный текст: {}", combo.text()), self.fonts.bold, x0 + pad, y + p(12), self.pal.text);
        text_w(c, "Перевести выделенное в другую раскладку", small, x0 + pad, y + p(33), tw - p(180), self.pal.sub);
        let label = if capture { "Жду сочетание…" } else { "Сменить сочетание" };
        self.button(c, x0 + cw - pad - p(160), y + p(14), p(160), p(32), label, capture, Hit::SwKey);
        c.fill_rect(x0 + pad, y + p(62), tw, 1, self.pal.border);
        let mut yy = y + p(74);
        let col = if capture { self.pal.accent } else if busy { self.pal.warn } else { self.pal.sub };
        yy += para(c, &line, small, x0 + pad, yy, tw, col) + p(8);
        if !note.0.is_empty() {
            para(c, &note.0, small, x0 + pad, yy, tw, if note.1 { self.pal.warn } else { self.pal.accent });
        }
        y += h2 + gap;

        // исправить выделенное
        let fix = crate::app::sw_fix_combo().or_else(|| crate::keys::Combo::parse(crate::config::DEFAULT_FIX_KEY));
        let fix_text = fix.map_or_else(String::new, |c| c.text());
        let fcap = self.key_capture && self.capture_for == 4;
        let fbusy = crate::switcher::fix_hotkey_ok() == Some(false);
        let fline = if fcap {
            "Нажми новое сочетание. Esc — отмена.".to_string()
        } else if fbusy {
            format!("{fix_text} уже занято другой программой — выбери другое сочетание.")
        } else {
            "Выдели готовый текст и нажми — котик исправит в нём опечатки, раскладку и мелочи разом.".to_string()
        };
        let hf = p(74) + para_h(&fline, small, tw) + p(14);
        card(c, &self.pal, x0, y, cw, hf, dpi);
        text(c, &format!("Исправить выделенное: {fix_text}"), self.fonts.bold, x0 + pad, y + p(12), self.pal.text);
        text_w(c, "Опечатки, раскладка и мелочи в готовом тексте", small, x0 + pad, y + p(33), tw - p(180), self.pal.sub);
        let flabel = if fcap { "Жду сочетание…" } else { "Сменить сочетание" };
        self.button(c, x0 + cw - pad - p(160), y + p(14), p(160), p(32), flabel, fcap, Hit::SwFixKey);
        c.fill_rect(x0 + pad, y + p(62), tw, 1, self.pal.border);
        para(c, &fline, small, x0 + pad, y + p(74), tw, if fcap { self.pal.accent } else if fbusy { self.pal.warn } else { self.pal.sub });
        y += hf + gap;

        // где не работает
        let mut rows: Vec<(String, u32, bool)> = self.sw_seen.iter().map(|(e, n)| (e.clone(), *n, skip.contains(e))).collect();
        for e in &skip {
            if !rows.iter().any(|r| r.0 == *e) {
                rows.push((e.clone(), 0, true));
            }
        }
        rows.retain(|r| !r.0.is_empty());
        self.sw_rows = rows.iter().map(|r| r.0.clone()).collect();
        let intro = "Всегда молчит в полях паролей, в играх и видео на весь экран. Ещё — в программах, которые ты исключишь:";
        let rh = p(48);
        let list_h = if rows.is_empty() { p(30) } else { rows.len() as i32 * rh };
        let h3 = p(44) + para_h(intro, small, tw) + p(8) + list_h + p(8);
        card(c, &self.pal, x0, y, cw, h3, dpi);
        text(c, "Где не работает", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let mut yy = y + p(44);
        yy += para(c, intro, small, x0 + pad, yy, tw, self.pal.sub) + p(8);
        if rows.is_empty() {
            text(c, "Лапка пока нигде не появлялась.", body, x0 + pad, yy + p(4), self.pal.sub);
        }
        for (i, (exe, n, skipped)) in rows.iter().enumerate() {
            let ry = yy + i as i32 * rh;
            if i > 0 {
                c.fill_rect(x0 + pad, ry, tw, 1, self.pal.border);
            }
            text(c, exe, body, x0 + pad, ry + p(6), if *skipped { self.pal.sub } else { self.pal.text });
            let sub = match (*skipped, *n) {
                (true, _) => "исключена — лапки здесь не будет".to_string(),
                (false, n) => format!("лапка появлялась {n} {}", plural(n as u64, "раз", "раза", "раз")),
            };
            text(c, &sub, small, x0 + pad, ry + p(26), self.pal.sub);
            let label = if *skipped { "Вернуть" } else { "Исключить" };
            self.button(c, x0 + cw - pad - p(120), ry + p(8), p(120), p(32), label, false, Hit::SwSkip(i as u16));
        }
        y += h3 + gap;

        // что помнит
        let privacy = "Котик держит в памяти только последние слова в текущем поле — до клика мышью, Enter или смены окна. Ничего не записывает на диск и никуда не отправляет. Слова проверяет словарями самой Windows, без интернета.";
        let h4 = p(44) + para_h(privacy, small, tw) + p(14);
        card(c, &self.pal, x0, y, cw, h4, dpi);
        text(c, "Что котик помнит", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        para(c, privacy, small, x0 + pad, y + p(44), tw, self.pal.sub);
        y + h4
    }
}
