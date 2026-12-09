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

        // высота заранее: карточка рисуется первой
        let pgap = p(6);
        let away_h = 0;
        let paras_h: i32 = paras.iter().map(|(s, f, _)| para_h(s, *f, tw) + pgap).sum();
        let after_h: i32 = after.iter().map(|(s, _)| para_h(s, small, tw) + pgap).sum();
        let h = p(74) + away_h + paras_h + p(6) + p(32) + if after.is_empty() { 0 } else { p(12) + after_h } + p(14);
        card(c, &self.pal, x0, y, cw, h, dpi);

        text(c, if ready { "Подключено" } else { "Подключить бота" }, self.fonts.bold, x0 + pad, y + p(12), txt);
        let line = if ready {
            let who = if name.is_empty() { String::new() } else { format!("Чат «{name}» · ") };
            format!("{who}бот {bot}")
        } else {
            "Котик напишет на телефон и будет повторять, пока не нажмёшь «Сделал»".to_string()
        };
        text_w(c, &line, small, x0 + pad, y + p(33), tw - p(60), sub);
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
        let y = self.header(c, x0, "Telegram", "Котик пишет на телефон: звонки, Claude, важное о компьютере. Отвечать можно прямо в чате.");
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
        let gap = p(14);
        let mut y = self.tg_group(c, x0, y, cw, 10, "Напоминания", "Будильник, погода и беды компьютера — на телефон", &easy, prefs);
        y += gap;
        y = self.tg_group(c, x0, y, cw, 11, "Пульт и Claude", "Управлять компьютером из чата и отвечать Claude — для тех, кому это нужно", &power, prefs);
        y += gap;
        let common: [(u8, &str, &str); 1] = [(5, "Только когда тебя нет за компьютером", "Пишет, если минуту не трогал мышь и клавиатуру")];
        let h = p(64);
        card(c, &self.pal, x0, y, cw, h, dpi);
        self.tg_rows(c, x0, y + p(2), cw, &common, prefs, true);
        let _ = pad;
        y + h
    }

    /// Блок настроек Telegram с главным выключателем (`master` — его номер в настройках).
    #[allow(clippy::too_many_arguments)]
    fn tg_group(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, master: u8, title: &str, about: &str, rows: &[(u8, &str, &str)], prefs: [bool; 12]) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let on = prefs[master as usize];
        let head = p(66);
        let rh = p(60);
        let h = head + if on { rows.len() as i32 * rh + p(6) } else { 0 };
        card(c, &self.pal, x0, y, cw, h, dpi);
        if self.hit(x0, y + 1, cw, head - 2, Hit::TgPref(master)) {
            c.round_rect(x0 + 1, y + 1, cw - 2, head - 2, p(9) as f32, self.pal.hover);
        }
        text(c, title, self.fonts.bold, x0 + pad, y + p(14), self.pal.text);
        text_w(c, about, self.fonts.small, x0 + pad, y + p(38), cw - 2 * pad - p(60), self.pal.sub);
        self.switch(c, x0 + cw - pad - p(44), y + (head - p(24)) / 2, on);
        if on {
            self.tg_rows(c, x0, y + head, cw, rows, prefs, false);
        }
        y + h
    }

    #[allow(clippy::too_many_arguments)]
    fn tg_rows(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, rows: &[(u8, &str, &str)], prefs: [bool; 12], first_bare: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let rh = p(60);
        for (n, (i, title, sub)) in rows.iter().enumerate() {
            let ry = y + n as i32 * rh;
            if !(first_bare && n == 0) {
                c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            }
            if self.hit(x0, ry + 1, cw, rh - 2, Hit::TgPref(*i)) {
                c.round_rect(x0 + 1, ry + 1, cw - 2, rh - 2, p(9) as f32, self.pal.hover);
            }
            text(c, title, self.fonts.body, x0 + pad, ry + p(10), self.pal.text);
            text_w(c, sub, self.fonts.small, x0 + pad, ry + p(33), cw - 2 * pad - p(60), self.pal.sub);
            self.switch(c, x0 + cw - pad - p(44), ry + p(18), prefs[*i as usize]);
        }
    }
}
