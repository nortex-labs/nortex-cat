//! Telegram: свой бот, о чём писать, карточка на странице Будильника.

use crate::home::*;

impl Home {
    /// «Вставить токен»: берём из буфера обмена (можно всё сообщение @BotFather).
    pub(in crate::home) fn tg_paste(&mut self) {
        let clip = crate::telegram::clipboard_text().unwrap_or_default();
        match crate::telegram::find_token(&clip) {
            Some(t) => {
                crate::app::tg_connect(&t);
                self.tg_note = (String::new(), false);
            }
            None => {
                self.tg_note = ("В буфере обмена нет токена. В @BotFather скопируй строку вида 123456789:AAE… и нажми ещё раз.".into(), true);
            }
        }
        self.refresh_alarms();
        self.invalidate();
    }

    /// Карточка «Telegram». Возвращает низ карточки.
    pub(in crate::home) fn tg_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let tw = cw - 2 * pad;
        let (has_token, chat, name, _) = self.tg.clone();
        let st = self.tg_status.clone();
        let bot = format!("@{}", st.bot);
        let confirm = self.tg_confirm.is_some();
        let off = (if confirm { "Точно?" } else { "Отключить" }, p(130), confirm, Hit::TgOff);
        let ready = has_token && chat != 0 && !st.bot.is_empty() && st.bad.is_none();
        // не подключено — пошаговый мастер с картинками
        if !ready {
            return self.tg_wizard(c, x0, y, cw);
        }
        let (small, body) = (self.fonts.small, self.fonts.body);
        let (txt, sub, warn, accent) = (self.pal.text, self.pal.sub, self.pal.warn, self.pal.accent);

        // что под шапкой: абзацы (текст, шрифт, цвет), строка «только когда нет», кнопки
        let mut paras: Vec<(String, HFONT, u32)> = Vec::new();
        let mut buttons: Vec<(&str, i32, bool, Hit)> = Vec::new();
        let open_bot = format!("Открыть {bot}");
        if !has_token {
            for s in [
                "1. В Telegram открой @BotFather, отправь /newbot, придумай имя и адрес бота (на «bot»). Бесплатно, 1 минута.",
                "2. Он пришлёт токен — длинную строку вида 123456789:AAE… Скопируй её (можно всё сообщение) и нажми «Вставить токен».",
                "3. Напиши своему новому боту /start и нажми «Да, это я» у котика.",
            ] {
                paras.push((s.into(), small, txt));
            }
            buttons.push(("Открыть @BotFather", p(190), false, Hit::TgBotFather));
            buttons.push(("Вставить токен", p(170), true, Hit::TgPaste));
        } else if st.checking {
            paras.push(("Проверяю токен…".into(), body, sub));
            buttons.push(off);
        } else if let Some(bad) = st.bad.clone() {
            paras.push((bad, small, warn));
            buttons.push(("Вставить токен", p(170), true, Hit::TgPaste));
            buttons.push(off);
        } else if chat == 0 {
            paras.push((format!("Бот {bot} готов. Напиши ему /start и нажми «Да, это я» у котика."), body, accent));
            buttons.push((&open_bot, p(220), true, Hit::TgOpenBot));
            buttons.push(off);
        } else {
            paras.push((
                "Звонки повторяет каждые 5 минут, до 6 раз. Боту можно написать фразу — «через 20 мин чай» — и она встанет в Будильник; /list — что стоит. Ответ на сообщение от Claude уходит в его терминал.".into(),
                small,
                sub,
            ));
            buttons.push(("Проверить", p(130), false, Hit::TgTest));
            buttons.push(off);
        }
        let mut after: Vec<(String, u32)> = Vec::new();
        if let Some(n) = st.net.clone() {
            after.push((format!("Нет связи с Telegram: {n}"), warn));
        }
        if !self.tg_note.0.is_empty() {
            after.push((self.tg_note.0.clone(), if self.tg_note.1 { warn } else { accent }));
        }

        // подключено и всё хорошо — одна строка: огонёк, бот, кнопки справа
        if ready && !st.checking && after.is_empty() {
            let h = p(72);
            card(c, &self.pal, x0, y, cw, h, dpi);
            let ok = neon(0xFF3D_D68C, self.light, self.look.1 == 1);
            c.glow(x0 + pad, y + p(20), p(12), p(12), p(6) as f32, p(6), super::meter::alpha(ok, 0x80));
            c.round_rect(x0 + pad, y + p(20), p(12), p(12), p(6) as f32, ok);
            let mut bx = x0 + cw - pad;
            for (label, w, main, what) in buttons.into_iter().rev() {
                bx -= w;
                self.button(c, bx, y + p(19), w, p(34), label, main, what);
                bx -= p(8);
            }
            let tw2 = bx - x0 - pad - p(30);
            text_w(c, "Подключено", self.fonts.bold, x0 + pad + p(22), y + p(14), tw2, txt);
            let who = if name.is_empty() { String::new() } else { format!("Чат «{name}» · ") };
            text_w(c, &format!("{who}бот {bot}"), small, x0 + pad + p(22), y + p(36), tw2, sub);
            return y + h;
        }
        // высота заранее: карточка рисуется первой
        let pgap = p(6);
        let away_h = 0;
        let paras_h: i32 = paras.iter().map(|(s, f, _)| para_h(s, *f, tw) + pgap).sum();
        let after_h: i32 = after.iter().map(|(s, _)| para_h(s, small, tw) + pgap).sum();
        let h = p(74) + away_h + paras_h + p(6) + p(32) + if after.is_empty() { 0 } else { p(12) + after_h } + p(14);
        card(c, &self.pal, x0, y, cw, h, dpi);

        let ok = neon(0xFF3D_D68C, self.light, self.look.1 == 1);
        c.glow(x0 + pad, y + p(17), p(12), p(12), p(6) as f32, p(6), super::meter::alpha(ok, 0x80));
        c.round_rect(x0 + pad, y + p(17), p(12), p(12), p(6) as f32, ok);
        text(c, if ready { "Подключено" } else { "Подключить бота" }, self.fonts.bold, x0 + pad + p(22), y + p(12), txt);
        let line = if ready {
            let who = if name.is_empty() { String::new() } else { format!("Чат «{name}» · ") };
            format!("{who}бот {bot}")
        } else {
            "Котик напишет на телефон и будет повторять, пока не нажмёшь «Сделал»".to_string()
        };
        text_w(c, &line, small, x0 + pad + p(22), y + p(33), tw - p(80), sub);
        c.fill_rect(x0 + pad, y + p(62), tw, 1, self.pal.border);
        let mut yy = y + p(74);

        yy += away_h;
        for (s, f, col) in &paras {
            yy += para(c, s, *f, x0 + pad, yy, tw, *col) + pgap;
        }
        yy += p(6);
        let mut bx = x0 + pad;
        for (label, w, main, what) in buttons {
            self.button(c, bx, yy, w, p(32), label, main, what);
            bx += w + p(10);
        }
        yy += p(32) + p(12);
        for (s, col) in &after {
            yy += para(c, s, small, x0 + pad, yy, tw, *col) + pgap;
        }
        y + h
    }

    pub(in crate::home) fn tg_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let y = self.header(c, x0, "Telegram", "Котик пишет на телефон: звонки, Claude, важное о компьютере");
        let y = self.tg_card(c, x0, y, cw);
        let (has_token, chat) = (self.tg.0, self.tg.1);
        if !has_token || chat == 0 {
            return y;
        }
        let y = y + p(14);
        self.tg_prefs(c, x0, y, cw)
    }

    /// Карточка «О чём писать».
    pub(in crate::home) fn tg_prefs(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let prefs = self.tg.3;
        let morning = if self.tg_wx.1 {
            format!("В {}: температура, осадки, нужен ли зонт. Другое время — напиши боту «погода в 7:30»", crate::tgweather::fmt_at(self.tg_wx.0))
        } else {
            "Сначала выбери город на странице «Котик»".to_string()
        };
        let rain = if self.tg_wx.1 { "«Дождь примерно через 40 мин» — днём, по прогнозу на 2 часа вперёд" } else { "Сначала выбери город на странице «Котик»" };
        let topics = match self.tg_status.topics.clone() {
            Some(why) => why,
            None => "У каждого проекта своя ветка в чате с ботом: пиши в ветку — текст уйдёт в терминал этого Claude".into(),
        };
        // два блока, у каждого главный выключатель: обычному человеку хватает первого
        let easy: [(u8, &str, &str); 4] = [
            (0, "Будильник", "Таймеры, будильники, напоминания — с кнопками «Сделал» и «Отложить»"),
            (7, "Погода утром", &morning),
            (8, "Скоро дождь", rain),
            (3, "Важное о компьютере", "Только беда: батарея села до 7%, на диске меньше 2 ГБ"),
        ];
        let power: [(u8, &str, &str); 5] = [
            (6, "Пульт", "/menu в чате: скриншот, звук, буфер, ссылки, «Почему тормозит?», выключить"),
            (1, "Claude закончил", "Проект, сколько работал и его последний ответ"),
            (2, "Claude ждёт тебя", "Нужно разрешение, задал вопрос или ждёт одобрения плана"),
            (4, "Claude из Telegram", "Ответ на его сообщение уходит в тот терминал; /claude <проект> <задача> — новая задача"),
            (9, "Claude по веткам", &topics),
        ];
        let gap = p(12);
        let common: [(u8, &str, &str); 1] = [(5, "Только когда тебя нет", "Пишет, если минуту не трогал мышь и клавиатуру")];
        let wide = cw >= p(860);
        let hint = "Боту можно написать «через 20 мин чай» — встанет в Будильник; /list — что стоит. Звонки повторяет каждые 5 минут, до 6 раз.";
        if !wide {
            let mut y = self.tg_group(c, x0, y, cw, 0, 10, "Напоминания", "Будильник, погода и беды компьютера", &easy, prefs);
            y += gap;
            y = self.tg_group(c, x0, y, cw, 0, 11, "Пульт и Claude", "Управлять компьютером из чата и отвечать Claude", &power, prefs);
            y += gap;
            let h = self.tg_rows(c, 0, 0, cw, &common, prefs, true, false) + p(4);
            card(c, &self.pal, x0, y, cw, h, dpi);
            self.tg_rows(c, x0, y + p(2), cw, &common, prefs, true, true);
            let y = y + h + gap;
            let hh = pad + para_h(hint, self.fonts.small, cw - 2 * pad) + pad;
            card(c, &self.pal, x0, y, cw, hh, dpi);
            para(c, hint, self.fonts.small, x0 + pad, y + pad, cw - 2 * pad, self.pal.sub);
            return y + hh;
        }
        let colw = (cw - 2 * gap) / 3;
        let h1 = self.tg_group_h(colw, prefs[10], &easy);
        let h2 = self.tg_group_h(colw, prefs[11], &power);
        let away_h = self.tg_rows(c, 0, 0, colw, &common, prefs, true, false) + p(4);
        let count_h = p(110);
        let hint_h = pad + para_h(hint, self.fonts.small, colw - 2 * pad) + pad;
        let h3 = count_h + gap + away_h + gap + hint_h;
        let hh = h1.max(h2).max(h3);
        self.tg_group(c, x0, y, colw, hh, 10, "Напоминания", "Будильник, погода и беды компьютера", &easy, prefs);
        self.tg_group(c, x0 + colw + gap, y, colw, hh, 11, "Пульт и Claude", "Управлять компьютером и отвечать Claude", &power, prefs);
        let rx = x0 + 2 * (colw + gap);
        // сколько включено
        let all: Vec<u8> = easy.iter().filter(|_| prefs[10]).map(|r| r.0).chain(power.iter().filter(|_| prefs[11]).map(|r| r.0)).collect();
        let n_on = all.iter().filter(|&&i| prefs[i as usize]).count();
        card(c, &self.pal, rx, y, colw, count_h, dpi);
        text(c, "включено", self.fonts.small, rx + pad, y + pad, self.pal.sub);
        let nw = text(c, &n_on.to_string(), self.fonts.num_hero, rx + pad, y + pad + p(20), self.pal.accent).0;
        text(c, &format!(" / {}", easy.len() + power.len()), self.fonts.num_mid, rx + pad + nw, y + pad + p(36), self.pal.sub);
        let ay = y + count_h + gap;
        card(c, &self.pal, rx, ay, colw, away_h, dpi);
        self.tg_rows(c, rx, ay + p(2), colw, &common, prefs, true, true);
        let hy = ay + away_h + gap;
        card(c, &self.pal, rx, hy, colw, hh - (hy - y), dpi);
        para(c, hint, self.fonts.small, rx + pad, hy + pad, colw - 2 * pad, self.pal.sub);
        y + hh
    }

    fn tg_group_h(&self, cw: i32, on: bool, rows: &[(u8, &str, &str)]) -> i32 {
        let p = |v: i32| px(v, self.dpi);
        p(66) + if on { rows.iter().map(|r| self.tg_row_h(cw, r.2)).sum::<i32>() + p(6) } else { 0 }
    }

    fn tg_row_h(&self, cw: i32, sub: &str) -> i32 {
        let p = |v: i32| px(v, self.dpi);
        p(34) + para_h(sub, self.fonts.small, cw - 2 * p(16) - p(60)) + p(12)
    }

    /// Блок настроек Telegram с главным выключателем (`master` — его номер в настройках).
    #[allow(clippy::too_many_arguments)]
    fn tg_group(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, min_h: i32, master: u8, title: &str, about: &str, rows: &[(u8, &str, &str)], prefs: [bool; 12]) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let on = prefs[master as usize];
        let head = p(66);
        let h = self.tg_group_h(cw, on, rows).max(min_h);
        card(c, &self.pal, x0, y, cw, h, dpi);
        if self.hit(x0, y + 1, cw, head - 2, Hit::TgPref(master)) {
            c.round_rect(x0 + 1, y + 1, cw - 2, head - 2, p(9) as f32, self.pal.hover);
        }
        text(c, title, self.fonts.bold, x0 + pad, y + p(14), self.pal.text);
        text_w(c, about, self.fonts.small, x0 + pad, y + p(38), cw - 2 * pad - p(60), self.pal.sub);
        self.switch(c, x0 + cw - pad - p(44), y + (head - p(24)) / 2, on);
        if on {
            self.tg_rows(c, x0, y + head, cw, rows, prefs, false, true);
        }
        y + h
    }

    /// Строки с выключателями. Возвращает высоту; без `draw` только мерит.
    #[allow(clippy::too_many_arguments)]
    fn tg_rows(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, rows: &[(u8, &str, &str)], prefs: [bool; 12], first_bare: bool, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let mut ry = y;
        for (n, (i, title, sub)) in rows.iter().enumerate() {
            let rh = self.tg_row_h(cw, sub);
            if draw {
                if !(first_bare && n == 0) {
                    c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
                }
                if self.hit(x0, ry + 1, cw, rh - 2, Hit::TgPref(*i)) {
                    c.round_rect(x0 + 1, ry + 1, cw - 2, rh - 2, p(9) as f32, self.pal.hover);
                }
                text_w(c, title, self.fonts.bold, x0 + pad, ry + p(11), cw - 2 * pad - p(60), self.pal.text);
                para(c, sub, self.fonts.small, x0 + pad, ry + p(34), cw - 2 * pad - p(60), self.pal.sub);
                self.switch(c, x0 + cw - pad - p(44), ry + (rh - p(24)) / 2, prefs[*i as usize]);
            }
            ry += rh;
        }
        ry - y
    }
}
