//! Мяу-свитчер: раскладка, сочетание для выделенного, исключения.

use crate::home::*;
use super::meter::alpha;

impl Home {
    pub(in crate::home) fn refresh_switch(&mut self) {
        if let Some(st) = crate::app::sw_state() {
            self.sw = st;
            self.sw_opts = crate::app::sw_opts().unwrap_or(self.sw_opts);
            self.sw_seen = crate::switcher::seen();
        }
    }

    /// Сочетание клавиш «как клавиша» и кнопка «Сменить». Возвращает высоту строки.
    #[allow(clippy::too_many_arguments)]
    fn key_row(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, title: &str, sub: &str, combo: &str, capture: bool, what: Hit, note: Option<(String, u32)>, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let bw = mask_of("Сменить", self.fonts.body, 4000).w + p(28);
        let kw = mask_of(combo, self.fonts.num, 4000).w + p(20);
        let tw = w - bw - kw - p(20);
        let nh = note.as_ref().map_or(0, |n| para_h(&n.0, self.fonts.small, w) + p(6));
        let h = p(58) + nh;
        if !draw {
            return h;
        }
        text_w(c, title, self.fonts.bold, x, y + p(10), tw, self.pal.text);
        text_w(c, sub, self.fonts.small, x, y + p(31), tw, self.pal.sub);
        let kx = x + w - bw - p(8) - kw;
        let r = p(8) as f32;
        c.round_rect(kx, y + p(15), kw, p(28), r, self.pal.track);
        c.round_stroke(kx, y + p(15), kw, p(28), r, 1.0, if capture { self.pal.accent } else { self.pal.border });
        text_c(c, combo, self.fonts.num, kx + kw / 2, y + p(29), if capture { self.pal.accent } else { self.pal.text });
        self.button(c, x + w - bw, y + p(14), bw, p(30), if capture { "Жду…" } else { "Сменить" }, capture, what);
        if let Some((n, col)) = note {
            para(c, &n, self.fonts.small, x, y + p(58), w, col);
        }
        h
    }

    pub(in crate::home) fn switch_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let y = self.header(c, x0, "Мяу-свитчер", "Исправляет раскладку и опечатки, пока ты печатаешь");
        let (gap, pad) = (p(12), p(16));
        let small = self.fonts.small;
        let (on, skip, combo) = self.sw.clone();
        let wide = cw >= p(760);
        let half = if wide { (cw - gap) / 2 } else { cw };
        let inner = half - 2 * pad;

        // ---- «Попробуй»
        let how = if self.sw_opts.2 {
            "Напечатай «ghbdtn» — котик сам исправит на «привет». Не то — Backspace сразу после"
        } else {
            "Напечатай «ghbdtn» — у курсора появится лапка с Tab. Нажми Tab — будет «привет»"
        };
        let dict = crate::switcher::dictionaries();
        let dict_msg = "В Windows нет словаря русского или английского — котику нечем проверять слова. Добавь язык в «Параметрах».";
        let dict_h = if dict == Some(false) { para_h(dict_msg, small, inner) + p(46) } else { 0 };
        let h_try = pad + p(28) + p(52) + p(12) + para_h(how, small, inner) + dict_h + pad;

        // ---- правила
        let learned = crate::switcher::learned();
        let rules = [
            (Hit::SwOn, "Раскладка", "русский ↔ английский", "ghbdtn", "привет", on, true),
            (Hit::SwTypos, "Опечатки — сами", "короткие слова и имена не трогает", "приет", "привет", self.sw_opts.0, on),
            (Hit::SwAuto, "Мелочи — сами", "пробел после запятой, заглавная, тире", ",а", ", а", self.sw_opts.1, on),
            (Hit::SwLayoutAuto, "Раскладка без Tab", "проба: сразу, без лапки", "руддщ", "hello", self.sw_opts.2, on),
        ];
        let rr = p(62);
        let h_rules_min = pad + rules.len() as i32 * rr + if learned > 0 { p(64) } else { 0 } + p(4);

        // ---- сочетания
        let capture = self.key_capture && self.capture_for == 1;
        let busy = crate::switcher::hotkey_ok() == Some(false);
        let fix = crate::app::sw_fix_combo().or_else(|| crate::keys::Combo::parse(crate::config::DEFAULT_FIX_KEY));
        let fix_text = fix.map_or_else(String::new, |c| c.text());
        let fcap = self.key_capture && self.capture_for == 4;
        let fbusy = crate::switcher::fix_hotkey_ok() == Some(false);
        let note1 = if capture {
            Some(("Нажми новое сочетание, например Ctrl+Alt+X или Pause. Esc — отмена".to_string(), self.pal.accent))
        } else if busy {
            Some((format!("{} занято другой программой — выбери другое", combo.text()), self.pal.warn))
        } else if !self.sw_note.0.is_empty() {
            Some((self.sw_note.0.clone(), if self.sw_note.1 { self.pal.warn } else { self.pal.accent }))
        } else {
            None
        };
        let note2 = if fcap {
            Some(("Нажми новое сочетание. Esc — отмена".to_string(), self.pal.accent))
        } else if fbusy {
            Some((format!("{fix_text} занято другой программой — выбери другое"), self.pal.warn))
        } else {
            None
        };
        let k1 = self.key_row(c, 0, 0, inner, "Выделенный текст", "в другую раскладку", &combo.text(), capture, Hit::SwKey, note1.clone(), false);
        let k2 = self.key_row(c, 0, 0, inner, "Исправить выделенное", "опечатки, раскладка и мелочи разом", &fix_text, fcap, Hit::SwFixKey, note2.clone(), false);
        let h_keys = p(6) + k1 + k2 + p(6);

        let (h_try, h_keys, h_rules) = if wide {
            let left = h_try + gap + h_keys;
            if left >= h_rules_min { (h_try, h_keys, left) } else { (h_rules_min - gap - h_keys, h_keys, h_rules_min) }
        } else {
            (h_try, h_keys, h_rules_min)
        };

        // «Попробуй»
        card(c, &self.pal, x0, y, half, h_try, dpi);
        text(c, "Попробуй", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let fy = y + pad + p(28);
        let r = p(16) as f32;
        c.glow(x0 + pad, fy, inner, p(52), r, p(10), alpha(self.pal.accent, 0x1F));
        c.round_rect(x0 + pad, fy, inner, p(52), r, self.pal.track);
        c.round_stroke(x0 + pad, fy, inner, p(52), r, 1.0, alpha(self.pal.accent, 0x66));
        // значок клавиатуры
        let (kx, ky) = (x0 + pad + p(16), fy + p(18));
        c.round_stroke(kx, ky, p(20), p(15), p(3) as f32, 1.5, self.pal.accent);
        c.fill_rect(kx + p(5), ky + p(9), p(10), p(2), self.pal.accent);
        let eh = p(24);
        self.edit_want = (x0 + pad + p(48), fy + (p(52) - eh) / 2, inner - p(64), eh);
        let mut yy = fy + p(52) + p(12);
        yy += para(c, how, small, x0 + pad, yy, inner, self.pal.sub);
        if dict == Some(false) {
            yy += p(8);
            yy += para(c, dict_msg, small, x0 + pad, yy, inner, self.pal.warn) + p(6);
            self.button(c, x0 + pad, yy, p(200), p(30), "Языки в Параметрах", false, Hit::SwLang);
        }

        // сочетания
        let ky0 = y + h_try + gap;
        card(c, &self.pal, x0, ky0, half, h_keys, dpi);
        let mut yy = ky0 + p(6);
        self.key_row(c, x0 + pad, yy, inner, "Выделенный текст", "в другую раскладку", &combo.text(), capture, Hit::SwKey, note1, true);
        yy += k1;
        c.fill_rect(x0 + pad, yy, inner, 1, self.pal.border);
        self.key_row(c, x0 + pad, yy, inner, "Исправить выделенное", "опечатки, раскладка и мелочи разом", &fix_text, fcap, Hit::SwFixKey, note2, true);

        // правила
        let (rx, ry) = if wide { (x0 + half + gap, y) } else { (x0, ky0 + h_keys + gap) };
        card(c, &self.pal, rx, ry, half, h_rules, dpi);
        for (i, (hit, title, sub, a, b, val, enabled)) in rules.into_iter().enumerate() {
            let iy = ry + p(6) + i as i32 * rr;
            if i > 0 {
                c.fill_rect(rx + pad, iy, inner, 1, self.pal.border);
            }
            let hot = enabled && self.hit(rx + p(6), iy + p(4), half - p(12), rr - p(8), hit);
            if hot {
                c.round_rect(rx + p(6), iy + p(4), half - p(12), rr - p(8), p(10) as f32, self.pal.hover);
            }
            // пример: «было → стало»
            let ex_b = mask_of(b, self.fonts.num, 4000).w;
            let ex = format!("{a} → ");
            let ex_a = mask_of(&ex, self.fonts.num, 4000).w;
            let ex_x = rx + half - pad - p(56) - ex_b - ex_a;
            let show_ex = inner > p(360);
            let tw = if show_ex { ex_x - rx - pad - p(10) } else { inner - p(60) };
            text_w(c, title, self.fonts.bold, rx + pad, iy + p(12), tw, if enabled { self.pal.text } else { self.pal.sub });
            text_w(c, sub, small, rx + pad, iy + p(33), tw, self.pal.sub);
            if show_ex {
                text(c, &ex, self.fonts.num, ex_x, iy + rr / 2 - p(8), self.pal.sub);
                text(c, b, self.fonts.num, ex_x + ex_a, iy + rr / 2 - p(8), self.pal.accent);
            }
            self.switch(c, rx + half - pad - p(44), iy + (rr - p(24)) / 2, val && enabled);
        }
        if learned > 0 {
            let iy = ry + p(6) + rules.len() as i32 * rr;
            c.fill_rect(rx + pad, iy, inner, 1, self.pal.border);
            let n = learned as u64;
            let word = plural(n, "слово", "слова", "слов");
            let (tw0, _) = text(c, "Запомнил ", self.fonts.bold, rx + pad, iy + p(12), self.pal.text);
            let (nw, _) = text(c, &n.to_string(), self.fonts.num, rx + pad + tw0, iy + p(13), self.pal.accent);
            text(c, &format!(" {word}"), self.fonts.bold, rx + pad + tw0 + nw, iy + p(12), self.pal.text);
            let bw = mask_of("Забыть", self.fonts.body, 4000).w + p(28);
            text_w(c, "ты трижды возвращал — больше не трогает", small, rx + pad, iy + p(33), inner - bw - p(10), self.pal.sub);
            self.button(c, rx + half - pad - bw, iy + p(16), bw, p(30), "Забыть", false, Hit::SwForget);
        }

        // ---- где не работает и что помнит
        let y2 = if wide { y + h_rules + gap } else { ry + h_rules + gap };
        let mut rows: Vec<(String, u32, bool)> = self.sw_seen.iter().map(|(e, n)| (e.clone(), *n, skip.contains(e))).collect();
        for e in &skip {
            if !rows.iter().any(|r| r.0 == *e) {
                rows.push((e.clone(), 0, true));
            }
        }
        rows.retain(|r| !r.0.is_empty());
        self.sw_rows = rows.iter().map(|r| r.0.clone()).collect();
        let rh = p(50);
        let h_apps = pad + p(28) + if rows.is_empty() { p(30) } else { rows.len() as i32 * rh } + p(4);
        let privacy = "Котик держит в памяти только последние слова в текущем поле — до клика мышью, Enter или смены окна. Ничего не записывает на диск и никуда не отправляет. Слова проверяет словарями Windows, без интернета.";
        let h_priv = pad + p(28) + para_h(privacy, small, inner) + pad;
        let hrow = if wide { h_apps.max(h_priv) } else { h_apps };
        card(c, &self.pal, x0, y2, half, hrow, dpi);
        text(c, "Где не работает", self.fonts.bold, x0 + pad, y2 + pad, self.pal.text);
        text_r(c, "пароли, игры и кино — всегда тихо", small, x0 + half - pad, y2 + pad + p(1), self.pal.sub);
        let ly = y2 + pad + p(28);
        if rows.is_empty() {
            text(c, "Лапка пока нигде не появлялась", small, x0 + pad, ly + p(6), self.pal.sub);
        }
        for (i, (exe, n, skipped)) in rows.iter().enumerate() {
            let iy = ly + i as i32 * rh;
            c.fill_rect(x0 + pad, iy, inner, 1, self.pal.border);
            let bw = p(110);
            text_w(c, exe, self.fonts.bold, x0 + pad, iy + p(8), inner - bw - p(10), if *skipped { self.pal.sub } else { self.pal.text });
            let sub = match (*skipped, *n) {
                (true, _) => "исключена — лапки здесь не будет".to_string(),
                (false, n) => format!("лапка появлялась {n} {}", plural(n as u64, "раз", "раза", "раз")),
            };
            text_w(c, &sub, small, x0 + pad, iy + p(28), inner - bw - p(10), self.pal.sub);
            self.button(c, x0 + half - pad - bw, iy + p(10), bw, p(30), if *skipped { "Вернуть" } else { "Исключить" }, false, Hit::SwSkip(i as u16));
        }
        let (px2, py2) = if wide { (x0 + half + gap, y2) } else { (x0, y2 + hrow + gap) };
        let hp = if wide { hrow } else { h_priv };
        card(c, &self.pal, px2, py2, half, hp, dpi);
        text(c, "Что котик помнит", self.fonts.bold, px2 + pad, py2 + pad, self.pal.text);
        para(c, privacy, small, px2 + pad, py2 + pad + p(28), inner, self.pal.sub);
        py2 + hp
    }
}
