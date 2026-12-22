//! Мяу-свитчер: раскладка, сочетание для выделенного, исключения.

use crate::home::*;
use super::meter::alpha;

impl Home {
    pub(in crate::home) fn refresh_switch(&mut self) {
        if let Some(st) = crate::app::sw_state() {
            self.sw = st;
            self.sw_opts = crate::app::sw_opts().unwrap_or(self.sw_opts);
            self.sw_seen = crate::switcher::seen();
            self.sw_words = crate::switcher::kept_words();
            self.sw_fixes = crate::switcher::fixes();
        }
    }

    /// Enter или «Добавить»: вписать слова в «Не исправлять».
    pub(in crate::home) fn add_word(&mut self) {
        if self.edit2.is_null() {
            return;
        }
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(self.edit2, buf.as_mut_ptr(), buf.len() as i32) };
        let q = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        if crate::switcher::keep_add(&q) > 0 {
            unsafe { SetWindowTextW(self.edit2, wide("").as_ptr()) };
            self.refresh_switch();
            self.invalidate();
        }
    }

    /// Слова плашками с крестиком; `own` — вписанные руками. Возвращает высоту.
    fn word_chips(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, own: bool, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (h, gap) = (p(30), p(8));
        let (mut cx, mut cy) = (x, y);
        for (i, (word, _)) in self.sw_words.clone().iter().enumerate().filter(|(_, s)| s.1 == own) {
            let tw = mask_of(word, self.fonts.body, w - p(44)).w;
            let cw = tw + p(44);
            if cx > x && cx + cw > x + w {
                cx = x;
                cy += h + gap;
            }
            if draw {
                let hot = self.hit(cx, cy, cw, h, Hit::SwWordDel(i as u16));
                let r = h as f32 / 2.0;
                c.round_rect(cx, cy, cw, h, r, if hot { self.pal.hover } else { self.pal.track });
                c.round_stroke(cx, cy, cw, h, r, 1.0, if hot { self.pal.accent } else { self.pal.border });
                text_w(c, word, self.fonts.body, cx + p(14), cy + p(6), w - p(44), self.pal.text);
                text_c(c, "×", self.fonts.bold, cx + cw - p(17), cy + h / 2, if hot { self.pal.accent } else { self.pal.sub });
            }
            cx += cw + gap;
        }
        cy + h - y
    }

    /// «Что исправил»: последние правки «было → стало» и кто их сделал; нажатие — больше
    /// не трогать слово. Правок нет — карточки нет. Возвращает высоту.
    fn fixes_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, wide: bool) -> i32 {
        use crate::switcher::How;
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let list: Vec<(usize, crate::switcher::Fixed)> = self.sw_fixes.iter().cloned().enumerate().take(if wide { 12 } else { 8 }).collect();
        if list.is_empty() {
            return 0;
        }
        let (pad, gap, rh, small) = (p(16), p(20), p(34), self.fonts.small);
        let cols = if wide { 2 } else { 1 };
        let rows = (list.len() as i32 + cols - 1) / cols;
        let h = pad + p(30) + rows * rh + p(10);
        card(c, &self.pal, x0, y, cw, h, dpi);
        text(c, "Что исправил", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        text_r(c, "нажми — больше не тронет это слово", small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        let w = (cw - 2 * pad - (cols - 1) * gap) / cols;
        for (k, (i, f)) in list.iter().enumerate() {
            let (col, row) = (k as i32 / rows, k as i32 % rows);
            let (x, ry) = (x0 + pad + col * (w + gap), y + pad + p(30) + row * rh);
            if row > 0 {
                c.fill_rect(x, ry, w, 1, self.pal.border);
            }
            let can = crate::switcher::can_keep(f);
            let hot = can && self.hit(x - p(8), ry + p(2), w + p(16), rh - p(4), Hit::SwFixKeep(*i as u16));
            if hot {
                c.round_rect(x - p(8), ry + p(2), w + p(16), rh - p(4), p(8) as f32, self.pal.hover);
            }
            let who = match f.how {
                _ if hot => "не исправлять",
                How::Typo => "опечатка",
                How::Layout => "раскладка",
                How::Net => "нейросеть",
                How::You => "выбрал ты",
            };
            let ww = mask_of(who, small, 4000).w;
            text(c, who, small, x + w - ww, ry + p(9), if hot || f.how == How::Net { self.pal.accent } else { self.pal.sub });
            let room = w - ww - p(14);
            let was = format!("{} → ", f.was);
            let aw = mask_of(&was, self.fonts.body, room * 3 / 5).w;
            text_w(c, &was, self.fonts.body, x, ry + p(8), room * 3 / 5, self.pal.sub);
            text_w(c, &f.now, self.fonts.bold, x + aw, ry + p(8), room - aw, self.pal.text);
        }
        h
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
        let [typos, tidy, no_tab, ask, net] = self.sw_opts;
        let how = if no_tab {
            "Напечатай «ghbdtn» — котик сам исправит на «привет». Не то — Backspace два раза"
        } else {
            "Напечатай «ghbdtn» — у курсора появится лапка с Tab. Нажми Tab — будет «привет»"
        };
        let dict = crate::switcher::dictionaries();
        let dict_msg = "В Windows нет словаря русского или английского — котику нечем проверять слова. Добавь язык в «Параметрах».";
        let dict_h = if dict == Some(false) { para_h(dict_msg, small, inner) + p(46) } else { 0 };
        let h_try = pad + p(28) + p(52) + p(12) + para_h(how, small, inner) + dict_h + pad;

        // ---- правила
        use crate::voice::Model;
        let net_sub = match crate::brain::state() {
            Model::Downloading { done, total } if net => format!("скачивается: {} из {} МБ", done >> 20, total >> 20),
            Model::Failed(e) if net => format!("не скачалась: {e}. Выключи и включи ещё раз"),
            Model::Ready => "не ответил за 5 секунд — решит сама, без интернета".into(),
            _ => "за тебя через 5 секунд; скачать раз — 137 МБ".into(),
        };
        let rules = [
            (Hit::SwOn, "Раскладка", "русский ↔ английский", "ghbdtn", "привет", on, true),
            (Hit::SwTypos, "Опечатки — сами", "короткие слова и имена не трогает", "приет", "привет", typos, on),
            (Hit::SwAsk, "Не уверен — спросит", "жёлтая цифра на котике, щелчок — варианты", "етеб", "тебе?", ask, on && typos),
            (Hit::SwNet, "Нейросеть решит", net_sub.as_str(), "как етеб", "тебе", net, on && typos),
            (Hit::SwAuto, "Мелочи — сами", "пробел после запятой, заглавная, тире", ",а", ", а", tidy, on),
            (Hit::SwLayoutAuto, "Раскладка без Tab", "проба: сразу, без лапки", "руддщ", "hello", no_tab, on),
        ];
        let rr = p(62);
        let h_rules_min = pad + rules.len() as i32 * rr + p(4);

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
        // ---- где не работает и что помнит
        let yf = if wide { y + h_rules + gap } else { ry + h_rules + gap };
        let h_fixes = self.fixes_card(c, x0, yf, cw, wide);
        let yw = if h_fixes > 0 { yf + h_fixes + gap } else { yf };

        // ---- «Не исправлять»: вписанные слова и те, что котик запомнил сам
        let full = cw - 2 * pad;
        let own = self.sw_words.iter().any(|w| w.1);
        let auto = self.sw_words.iter().any(|w| !w.1);
        let about = "Эти слова котик оставит как есть, в любом падеже. Нажми на слово — уберёт из списка";
        let h_own = if own { self.word_chips(c, 0, 0, full, true, false) + p(14) } else { 0 };
        let h_auto = p(40) + if auto { self.word_chips(c, 0, 0, full, false, false) } else { p(16) };
        let h_words = pad + p(28) + para_h(about, small, full) + p(12) + p(40) + p(14) + h_own + h_auto + pad;
        card(c, &self.pal, x0, yw, cw, h_words, dpi);
        text(c, "Не исправлять", self.fonts.bold, x0 + pad, yw + pad, self.pal.text);
        let mut yy = yw + pad + p(28);
        yy += para(c, about, small, x0 + pad, yy, full, self.pal.sub) + p(12);
        let bw = mask_of("Добавить", self.fonts.body, 4000).w + p(32);
        let fw = (full - bw - p(10)).min(p(420));
        c.round_rect(x0 + pad, yy, fw, p(40), p(12) as f32, self.pal.track);
        c.round_stroke(x0 + pad, yy, fw, p(40), p(12) as f32, 1.0, self.pal.border);
        self.edit2_want = (x0 + pad + p(14), yy + (p(40) - eh) / 2, fw - p(28), eh);
        self.button(c, x0 + pad + fw + p(10), yy + p(3), bw, p(34), "Добавить", true, Hit::SwWordAdd);
        yy += p(40) + p(14);
        if own {
            yy += self.word_chips(c, x0 + pad, yy, full, true, true) + p(14);
        }
        c.fill_rect(x0 + pad, yy, full, 1, self.pal.border);
        text(c, "Запомнил сам — 3 раза вернул или нажал крестик", self.fonts.bold, x0 + pad, yy + p(12), self.pal.text);
        if auto {
            let bw = mask_of("Забыть все", self.fonts.body, 4000).w + p(28);
            self.button(c, x0 + cw - pad - bw, yy + p(7), bw, p(28), "Забыть все", false, Hit::SwForget);
            self.word_chips(c, x0 + pad, yy + p(40), full, false, true);
        } else {
            text_w(c, "Пока пусто. Вернуть слово — Backspace два раза сразу после исправления", small, x0 + pad, yy + p(36), full, self.pal.sub);
        }
        let y2 = yw + h_words + gap;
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
        let privacy = "Котик держит в памяти только последние слова в текущем поле — до клика мышью, Enter или смены окна — и последние 40 правок, пока включён. На диск пишет только слова, которые ты вернул, отметил крестиком или вписал в «Не исправлять». Никуда не отправляет: и словари, и нейросеть работают на этом компьютере, без интернета.";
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
