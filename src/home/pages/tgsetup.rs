//! Подключение Telegram для новичка: четыре шага, у каждого — нарисованный
//! экран телефона: что открыть, что написать, куда нажать.

use crate::home::*;

/// Шагов в мастере.
pub(in crate::home) const STEPS: u8 = 4;

// цвета «телефона» — одни в светлой и тёмной теме: это картинка экрана
const FRAME: u32 = 0xFF22201F;
const CHAT: u32 = 0xFFDCE6EE;
const BAR: u32 = 0xFF4A8FCF;
const IN: u32 = 0xFFFFFFFF;
const OUT: u32 = 0xFFDDF5C8;
const INK: u32 = 0xFF1E2A33;
const GREY: u32 = 0xFF7A8792;

/// Сообщение в нарисованном чате.
enum Line<'a> {
    /// От бота.
    In(&'a str),
    /// От тебя.
    Out(&'a str),
    /// От бота, со строкой токена, которую надо скопировать.
    Token(&'a str, &'a str),
}

impl Home {
    /// Мастер подключения. Возвращает низ карточки.
    pub(in crate::home) fn tg_wizard(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let st = self.tg_status.clone();
        let has_token = self.tg.0;
        // токен принят — сразу последний шаг
        let token_ok = has_token && !st.bot.is_empty() && st.bad.is_none() && !st.checking;
        let step = if token_ok { STEPS - 1 } else { self.tg_step.min(STEPS - 2) };
        let bot = if st.bot.is_empty() { "твой_бот".to_string() } else { st.bot.clone() };

        let (title, paras, tip): (&str, Vec<String>, &str) = match step {
            0 => (
                "Открой BotFather",
                vec![
                    "BotFather — официальный помощник Telegram: он создаёт ботов. Это бесплатно и займёт пару минут.".into(),
                    "Нажми «Открыть @BotFather» — откроется Telegram на этом компьютере (или его сайт).".into(),
                    "В чате с ним нажми «Запустить» внизу экрана.".into(),
                ],
                "Удобнее всё делать в Telegram на компьютере: тогда токен из шага 3 не придётся пересылать с телефона.",
            ),
            1 => (
                "Создай бота",
                vec![
                    "Напиши BotFather: /newbot".into(),
                    "Он спросит имя — напиши любое, например «Мой котик».".into(),
                    "Потом спросит адрес: латинскими буквами, а в конце обязательно «bot». Например: kotik_masha_bot".into(),
                ],
                "Ответил «Sorry, this username is already taken» — адрес занят: добавь цифры, например kotik_masha_2026_bot.",
            ),
            2 => (
                "Скопируй токен",
                vec![
                    "BotFather ответит «Done! Congratulations…» и пришлёт токен — длинную строку вида 123456789:AAE…".into(),
                    "Нажми на эту строку — Telegram скопирует её сам. Можно скопировать и всё сообщение целиком.".into(),
                    "Вернись сюда и нажми «Вставить токен».".into(),
                ],
                "Токен — как ключ от бота. Никому его не показывай.",
            ),
            _ => (
                "Напиши своему боту",
                vec![
                    format!("Бот @{bot} готов!"),
                    "Нажми «Открыть бота», а в Telegram — «Запустить» (или напиши ему /start).".into(),
                    "Котик спросит здесь, на компьютере: «Telegram: это ты?» — нажми «Да, это я».".into(),
                ],
                "Так к твоему компьютеру не подключится чужой, даже если найдёт бота.",
            ),
        };

        // что сказать под кнопками: проверка токена, ошибка, подсказка
        let mut notes: Vec<(String, u32)> = Vec::new();
        if st.checking {
            notes.push(("Проверяю токен…".into(), self.pal.sub));
        } else if let Some(bad) = st.bad.clone().filter(|_| has_token) {
            notes.push((bad, self.pal.warn));
        }
        if let Some(n) = st.net.clone() {
            notes.push((format!("Нет связи с Telegram: {n}"), self.pal.warn));
        }
        if !self.tg_note.0.is_empty() {
            notes.push((self.tg_note.0.clone(), if self.tg_note.1 { self.pal.warn } else { self.pal.accent }));
        }

        // слева текст, справа телефон
        let phone_w = p(210);
        let phone_h = p(380);
        let tx = x0 + pad;
        let tw = cw - 2 * pad - phone_w - p(24);
        let small = self.fonts.small;
        let body = self.fonts.body;
        let pg = p(10);
        let text_h = p(30) + p(34) + paras.iter().map(|s| para_h(s, body, tw - p(30)) + pg).sum::<i32>() + p(8) + para_h(tip, small, tw) + p(18) + p(36) + notes.iter().map(|(s, _)| p(8) + para_h(s, small, tw)).sum::<i32>() + if step == STEPS - 1 { p(150) } else { 0 };
        let h = p(56) + text_h.max(phone_h) + p(20);
        card(c, &self.pal, x0, y, cw, h, dpi);

        // шапка: «Подключить бота» и точки шагов
        text(c, "Подключить бота", self.fonts.bold, tx, y + p(16), self.pal.text);
        let label = format!("Шаг {} из {STEPS}", step + 1);
        text(c, &label, small, x0 + cw - pad - p(90), y + p(19), self.pal.sub);
        for i in 0..STEPS {
            let cx = x0 + cw - pad - p(90) - p(16) - (STEPS - 1 - i) as i32 * p(14);
            let col = if i <= step { self.pal.accent } else { self.pal.track };
            c.ellipse(cx as f32, (y + p(26)) as f32, p(4) as f32, p(4) as f32, col);
        }
        c.fill_rect(x0 + pad, y + p(48), cw - 2 * pad, 1, self.pal.border);

        // текст шага
        let mut yy = y + p(64);
        let num = format!("{}", step + 1);
        c.ellipse((tx + p(13)) as f32, (yy + p(13)) as f32, p(13) as f32, p(13) as f32, self.pal.accent);
        text_c(c, &num, self.fonts.bold, tx + p(13), yy + p(13), self.pal.on_accent);
        text(c, title, self.fonts.head, tx + p(36), yy + p(2), self.pal.text);
        yy += p(40);
        for s in &paras {
            c.ellipse((tx + p(6)) as f32, (yy + p(9)) as f32, p(3) as f32, p(3) as f32, self.pal.accent);
            yy += para(c, s, body, tx + p(18), yy, tw - p(30), self.pal.text) + pg;
        }
        yy += p(8);
        yy += para(c, tip, small, tx, yy, tw, self.pal.sub) + p(18);

        // кнопки: «Назад», главное действие, «Далее»
        let mut bx = tx;
        if step > 0 && !token_ok {
            self.button(c, bx, yy, p(92), p(36), "← Назад", false, Hit::TgBack);
            bx += p(92) + p(10);
        }
        match step {
            0 => {
                self.button(c, bx, yy, p(190), p(36), "Открыть @BotFather", true, Hit::TgBotFather);
                bx += p(190) + p(10);
                self.button(c, bx, yy, p(100), p(36), "Далее →", false, Hit::TgNext);
            }
            1 => {
                self.button(c, bx, yy, p(100), p(36), "Далее →", true, Hit::TgNext);
            }
            2 => {
                self.button(c, bx, yy, p(170), p(36), "Вставить токен", true, Hit::TgPaste);
            }
            _ => {
                self.button(c, bx, yy, p(160), p(36), "Открыть бота", true, Hit::TgOpenBot);
                bx += p(160) + p(10);
                let confirm = self.tg_confirm.is_some();
                self.button(c, bx, yy, p(150), p(36), if confirm { "Точно?" } else { "Другой токен" }, confirm, Hit::TgOff);
            }
        }
        yy += p(36);
        for (s, col) in &notes {
            yy += p(8);
            yy += para(c, s, small, tx, yy, tw, *col);
        }
        // последний шаг: как выглядит вопрос котика на компьютере
        if step == STEPS - 1 {
            yy += p(20);
            text(c, "Так спросит котик на компьютере:", small, tx, yy, self.pal.sub);
            yy += p(24);
            let (mx, mw, mh) = (tx, p(250), p(104));
            c.round_rect(mx, yy, mw, mh, p(12) as f32, self.pal.border);
            c.round_rect(mx + 1, yy + 1, mw - 2, mh - 2, p(11) as f32, self.pal.bg);
            text(c, "Telegram: это ты?", self.fonts.bold, mx + p(14), yy + p(10), self.pal.text);
            text(c, "Боту написал «Маша»", small, mx + p(14), yy + p(32), self.pal.sub);
            let r = (mx + p(8), yy + p(58), mw - p(16), p(34));
            c.round_rect(r.0, r.1, r.2, r.3, p(8) as f32, self.pal.accent_soft);
            text(c, "Да, это я", self.fonts.body, r.0 + p(8), r.1 + p(7), self.pal.text);
            ring(c, r.0, r.1, r.2, r.3, p(8) as f32, p(3), self.pal.accent);
            let (px_, py_) = ((r.0 + r.2 - p(8)) as f32, (r.1 + r.3 + p(2)) as f32);
            c.ellipse(px_, py_, p(15) as f32, p(15) as f32, 0xFFFFFFFF);
            c.paw(px_, py_ + p(1) as f32, p(20) as f32, self.pal.accent);
        }

        // телефон
        let fx = x0 + cw - pad - phone_w;
        let fy = y + p(62);
        let (name, lines): (String, Vec<Line>) = match step {
            0 => ("BotFather".into(), vec![Line::In("Я помогу создать новых ботов и настроить их.")]),
            1 => (
                "BotFather".into(),
                vec![
                    Line::Out("/newbot"),
                    Line::In("Хорошо. Как назовём бота?"),
                    Line::Out("Мой котик"),
                    Line::In("Теперь адрес. Он должен кончаться на «bot»."),
                    Line::Out("kotik_masha_bot"),
                ],
            ),
            2 => ("BotFather".into(), vec![Line::Out("kotik_masha_bot"), Line::Token("Done! Congratulations on your new bot. Use this token:", "123456789:AAE…")]),
            _ => (bot.clone(), vec![Line::Out("/start"), Line::In("Подтверди на компьютере: нажми «Да, это я».")]),
        };
        self.tg_phone(c, fx, fy, phone_w, phone_h, &name, &lines, step);
        y + h
    }

    /// Нарисованный экран Telegram: шапка чата, сообщения, низ (поле или «Запустить»).
    #[allow(clippy::too_many_arguments)]
    fn tg_phone(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, name: &str, lines: &[Line], step: u8) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let small = self.fonts.small;
        let accent = self.pal.accent;
        c.round_rect(x, y, w, h, p(26) as f32, FRAME);
        let (sx, sy, sw, sh) = (x + p(7), y + p(7), w - p(14), h - p(14));
        c.round_rect(sx, sy, sw, sh, p(20) as f32, CHAT);
        // шапка чата
        c.round_rect(sx, sy, sw, p(52), p(20) as f32, BAR);
        c.fill_rect(sx, sy + p(30), sw, p(22), BAR);
        c.ellipse((sx + p(24)) as f32, (sy + p(28)) as f32, p(13) as f32, p(13) as f32, 0xFFFFFFFF);
        c.paw((sx + p(24)) as f32, (sy + p(29)) as f32, p(15) as f32, BAR);
        let shown: String = name.chars().take(18).collect();
        text(c, &shown, self.fonts.bold, sx + p(44), sy + p(12), 0xFFFFFFFF);
        text(c, "бот", small, sx + p(44), sy + p(31), 0xFFD6E6F5);

        // сообщения сверху вниз
        let maxw = sw - p(44);
        let mut yy = sy + p(64);
        let mut target: Option<(i32, i32, i32, i32)> = None;
        let last = lines.len().saturating_sub(1);
        for (i, l) in lines.iter().enumerate() {
            let (s, out, token) = match l {
                Line::In(s) => (*s, false, None),
                Line::Out(s) => (*s, true, None),
                Line::Token(s, t) => (*s, false, Some(*t)),
            };
            let rows = wrap(s, small, maxw - p(16));
            let lh: i32 = rows.iter().map(|r| para_h(r, small, 4000)).sum();
            let wid = |s: &str, f| mask_of(s, f, 4000).w;
            let bw = rows.iter().map(|r| wid(r, small)).max().unwrap_or(0).max(token.map_or(0, |t| wid(t, self.fonts.bold) + p(16))) + p(16);
            let th = token.map_or(0, |_| p(26));
            let bh = lh + th + p(12);
            let bx = if out { sx + sw - p(8) - bw } else { sx + p(8) };
            c.round_rect(bx, yy, bw, bh, p(10) as f32, if out { OUT } else { IN });
            let mut ty = yy + p(6);
            for r in &rows {
                let (_, rh) = text(c, r, small, bx + p(8), ty, INK);
                ty += rh;
            }
            if let Some(t) = token {
                let tr = (bx + p(4), ty + p(2), mask_of(t, self.fonts.bold, 4000).w + p(20), p(22));
                c.round_rect(tr.0, tr.1, tr.2, tr.3, p(5) as f32, 0x22E07434);
                text(c, t, self.fonts.bold, bx + p(8), ty + p(4), 0xFF2F6FB0);
                target = Some(tr);
            }
            // шаг 2: подсветить адрес, который надо придумать
            if step == 1 && i == last {
                target = Some((bx, yy, bw, bh));
            }
            yy += bh + p(8);
        }

        // низ экрана
        let by = sy + sh - p(48);
        if step == 0 {
            let r = (sx + p(10), by + p(4), sw - p(20), p(36));
            c.round_rect(r.0, r.1, r.2, r.3, p(10) as f32, 0xFFFFFFFF);
            text_c(c, "ЗАПУСТИТЬ", self.fonts.bold, r.0 + r.2 / 2, r.1 + r.3 / 2, BAR);
            target = Some(r);
        } else {
            c.round_rect(sx + p(8), by + p(6), sw - p(16), p(32), p(16) as f32, 0xFFFFFFFF);
            text(c, if step == 1 { "Сообщение" } else { "" }, small, sx + p(20), by + p(14), GREY);
        }

        // куда нажать: рамка и лапка
        if let Some((tx, ty, tw, th)) = target {
            ring(c, tx, ty, tw, th, p(10) as f32, p(3), accent);
            let (px_, py_) = ((tx + tw - p(6)) as f32, (ty + th + p(4)) as f32);
            c.ellipse(px_, py_, p(15) as f32, p(15) as f32, 0xFFFFFFFF);
            c.paw(px_, py_ + p(1) as f32, p(20) as f32, accent);
        }
    }
}

/// Рамка вокруг прямоугольника (толщиной `t`).
pub(in crate::home) fn ring(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, r: f32, t: i32, col: u32) {
    let (x, y, w, h) = (x - t, y - t, w + 2 * t, h + 2 * t);
    c.fill_rect(x + r as i32, y, w - 2 * r as i32, t, col);
    c.fill_rect(x + r as i32, y + h - t, w - 2 * r as i32, t, col);
    c.fill_rect(x, y + r as i32, t, h - 2 * r as i32, col);
    c.fill_rect(x + w - t, y + r as i32, t, h - 2 * r as i32, col);
    // углы — дугами из точек
    let steps = 24;
    for (cx, cy, a0) in [(x as f32 + r, y as f32 + r, 180.0f32), (x as f32 + w as f32 - r, y as f32 + r, 270.0), (x as f32 + w as f32 - r, y as f32 + h as f32 - r, 0.0), (x as f32 + r, y as f32 + h as f32 - r, 90.0)] {
        for s in 0..=steps {
            let a = (a0 + 90.0 * s as f32 / steps as f32).to_radians();
            let rr = r - t as f32 / 2.0;
            c.ellipse(cx + rr * a.cos(), cy + rr * a.sin(), t as f32 / 2.0 + 0.4, t as f32 / 2.0 + 0.4, col);
        }
    }
}
