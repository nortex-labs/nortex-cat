//! Блохи: прожорливые и подозрительные программы, автозагрузка, проверка файла.

use crate::home::*;

impl Home {
    pub(in crate::home) fn exe_icon(&mut self, path: &str) -> Option<Rc<Img>> {
        let size = self.p(22);
        self.exe_icons.entry(path.to_lowercase()).or_insert_with(|| audio::exe_icon(path, size).map(Rc::new)).clone()
    }

    /// Открыть проверку файла: подпись, описание, отпечаток — сразу, Защитник — следом.
    pub(in crate::home) fn inspect(&mut self, i: usize) {
        let Some((path, name, pids)) = self.targets.get(i).cloned() else { return };
        self.check = Some(Check { path: path.clone(), name, pids, ..Default::default() });
        self.scroll = 0;
        let hwnd = self.hwnd as usize;
        std::thread::spawn(move || {
            let post = |m: CheckMsg| unsafe {
                PostMessageW(hwnd as HWND, WM_APP_CHECK, 0, Box::into_raw(Box::new(m)) as isize);
            };
            let sign = fleas::signature(&path);
            let desc = audio::file_description(&path).unwrap_or_default();
            let sha = fleas::sha256(&path);
            post(CheckMsg::Info { path: path.clone(), sign, desc, sha });
            post(CheckMsg::Defender { path: path.clone(), res: fleas::defender_scan(&path) });
        });
        self.invalidate();
    }

    pub(in crate::home) fn checked(&mut self, m: CheckMsg) {
        let Some(c) = self.check.as_mut() else { return };
        match m {
            CheckMsg::Info { path, sign, desc, sha } if path == c.path => {
                c.sign = Some(sign);
                c.desc = desc;
                c.sha = sha;
                c.hashed = true;
            }
            CheckMsg::Defender { path, res } if path == c.path => c.defender = Some(res),
            _ => {}
        }
        self.invalidate();
    }

    /// Строка «подпись — значение» в карточке проверки.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::home) fn kv(&self, c: &mut Canvas, x: i32, y: i32, w: i32, k: &str, v: &str, col: u32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        text(c, k, self.fonts.small, x, y + p(2), self.pal.sub);
        text_w(c, v, self.fonts.body, x + p(96), y, w - p(96), col);
        p(26)
    }

    pub(in crate::home) fn check_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let Some(ch) = self.check.clone() else { return 0 };
        let h = p(318) + if ch.pids.is_empty() { 0 } else { p(46) };
        card(c, &self.pal, x0, y, cw, h, self.dpi);
        let icon = self.exe_icon(&ch.path);
        let mut tx = x0 + pad;
        if let Some(img) = icon {
            c.image(&img, tx, y + pad);
            tx += img.w + p(10);
        }
        text_w(c, &format!("Проверка: {}", ch.name), self.fonts.mid, tx, y + p(12), cw - p(120), self.pal.text);
        self.button(c, x0 + cw - pad - p(34), y + p(12), p(34), p(30), "×", false, Hit::CheckClose);
        let mut ry = y + p(54);
        let vw = cw - 2 * pad - p(170);
        ry += self.kv(c, x0 + pad, ry, vw, "Файл", &ch.path, self.pal.text);
        self.button(c, x0 + cw - pad - p(160), ry - p(30), p(160), p(30), "Показать в папке", false, Hit::Reveal);
        let desc = if !ch.hashed { "…" } else if ch.desc.is_empty() { "описания нет" } else { &ch.desc };
        ry += self.kv(c, x0 + pad, ry, vw, "Что это", desc, self.pal.text);
        let (sign, col) = match &ch.sign {
            None => ("проверяю…".to_string(), self.pal.sub),
            Some(s @ fleas::Sign::Signed(_)) => (format!("{} — подпись в порядке", s.text()), self.pal.text),
            Some(s) => (s.text(), self.pal.warn),
        };
        ry += self.kv(c, x0 + pad, ry, vw, "Издатель", &sign, col);
        let (def, col) = match &ch.defender {
            None => ("проверяет файл на этом компьютере…".to_string(), self.pal.sub),
            Some(fleas::Defender::Clean) => ("угроз не нашёл".to_string(), self.pal.text),
            Some(fleas::Defender::Threat) => ("нашёл угрозу! Открой «Безопасность Windows»".to_string(), self.pal.bad),
            Some(fleas::Defender::Unavailable(m)) => (m.clone(), self.pal.sub),
        };
        ry += self.kv(c, x0 + pad, ry, cw - 2 * pad, "Защитник", &def, col);
        let sha = match &ch.sha {
            Some(s) => format!("отпечаток SHA-256 {}…{}", &s[..12], &s[s.len() - 8..]),
            None if ch.hashed => "файл не прочитался".into(),
            None => "считаю отпечаток…".into(),
        };
        ry += self.kv(c, x0 + pad, ry, cw - 2 * pad, "VirusTotal", &sha, self.pal.sub);
        ry += p(6);
        let bw = (cw - 2 * pad - p(8)) / 2;
        self.button(c, x0 + pad, ry, bw, p(34), "Открыть на VirusTotal", ch.sha.is_some(), Hit::VtOpen);
        self.button(c, x0 + pad + bw + p(8), ry, bw, p(34), "Нет в базе? Загрузить", false, Hit::VtUpload);
        ry += p(42);
        ry += para(
            c,
            "VirusTotal откроется в браузере. Если файла там нет — откроется загрузка и папка с файлом: перетащи его мышкой.",
            self.fonts.small,
            x0 + pad,
            ry,
            cw - 2 * pad,
            self.pal.sub,
        );
        if !ch.pids.is_empty() {
            ry += p(12);
            let sure = ch.kill_confirm.is_some_and(|t| t.elapsed() < Duration::from_secs(5));
            let label = match ch.killed {
                Some(n) => format!("Закрыто процессов: {n}"),
                None if sure => "Точно закрыть? Несохранённое пропадёт".into(),
                None => format!("Закрыть программу ({} проц.)", ch.pids.len()),
            };
            let bw = p(320);
            let hot = self.hit(x0 + pad, ry, bw, p(34), Hit::Kill);
            let bg = if sure { self.pal.bad } else if hot { self.pal.hover } else { self.pal.track };
            c.round_rect(x0 + pad, ry, bw, p(34), p(9) as f32, (self.pal.bad & 0x00FF_FFFF) | 0x2E00_0000);
            if sure || hot {
                c.round_rect(x0 + pad, ry, bw, p(34), p(9) as f32, bg);
            }
            text_c(c, &label, self.fonts.bold, x0 + pad + bw / 2, ry + p(17), if sure { self.pal.on_accent } else { self.pal.bad });
        }
        h
    }

    /// Строка программы: значок, имя, подпись под ним, значение справа. Клик — проверка.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::home) fn prog_row(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, path: &str, name: &str, sub: &str, sub_col: u32, value: &str, pids: Vec<u32>) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let h = p(46);
        let idx = self.targets.len();
        self.targets.push((path.to_string(), name.to_string(), pids));
        let hot = self.hit(x, y, w, h, Hit::Inspect(idx as u16));
        if hot {
            c.round_rect(x, y, w, h, p(9) as f32, self.pal.hover);
        }
        let is = p(22);
        match self.exe_icon(path) {
            Some(img) => c.image(&img, x + p(10), y + (h - img.h) / 2),
            None => {
                let r = is as f32 / 2.0;
                c.ellipse((x + p(10)) as f32 + r, (y + h / 2) as f32, r, r, self.pal.track);
            }
        }
        let tx = x + p(10) + is + p(10);
        let vw = if value.is_empty() { 0 } else { mask_of(value, self.fonts.bold, 4000).w + p(12) };
        let tw = w - (tx - x) - vw - p(10);
        if sub.is_empty() {
            text_w(c, name, self.fonts.bold, tx, y + p(13), tw, self.pal.text);
        } else {
            text_w(c, name, self.fonts.bold, tx, y + p(4), tw, self.pal.text);
            text_w(c, sub, self.fonts.small, tx, y + p(24), tw, sub_col);
        }
        if !value.is_empty() {
            text_r(c, value, self.fonts.bold, x + w - p(10), y + p(13), self.pal.text);
        }
    }

    pub(in crate::home) fn flea_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Блохи", "Кто ест память и процессор, кто ведёт себя подозрительно и что запускается с Windows.");
        self.targets.clear();
        let gap = p(14);
        let pad = p(16);
        if self.check.is_some() {
            y += self.check_card(c, x0, y, cw) + gap;
        }
        let Some(r) = self.fleas.clone() else {
            text(c, "Котик ищет блох… Первый раз это занимает несколько секунд.", self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        };

        // подозрительные
        let sus: Vec<&fleas::Prog> = r.progs.iter().filter(|p| p.suspicious).collect();
        let sus_start: Vec<&fleas::Startup> = r.startup.iter().filter(|s| s.suspicious).collect();
        let n = (sus.len() + sus_start.len()) as i32;
        let hs = p(44) + n.max(1) * p(50) + if n == 0 { p(18) } else { p(6) };
        card(c, &self.pal, x0, y, cw, hs, self.dpi);
        text(c, "Подозрительные", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        if n == 0 {
            let note = format!(
                "Блох не нашлось. Котик посмотрел {} программ; системные службы Windows обычной программе не показывает.",
                r.progs.len()
            );
            para(c, &note, self.fonts.body, x0 + pad, y + p(46), cw - 2 * pad, self.pal.sub);
        }
        let mut ry = y + p(42);
        for pr in sus {
            let why = pr.reasons.join("; ");
            self.prog_row(c, x0 + p(6), ry, cw - p(12), &pr.path, &pr.name, &why, self.pal.warn, "Проверить", pr.pids.clone());
            ry += p(50);
        }
        for s in sus_start {
            let why = format!("автозагрузка: {}", s.reasons.join("; "));
            self.prog_row(c, x0 + p(6), ry, cw - p(12), &s.path, &s.name, &why, self.pal.warn, "Проверить", Vec::new());
            ry += p(50);
        }
        y += hs + gap;

        // прожорливые
        let w2 = (cw - gap) / 2;
        let top = 7usize;
        let rows = r.progs.len().min(top) as i32;
        let hh = p(44) + rows.max(1) * p(48) + p(8);
        card(c, &self.pal, x0, y, w2, hh, self.dpi);
        text(c, "Больше всего памяти", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let mem: Vec<fleas::Prog> = r.progs.iter().take(top).cloned().collect();
        for (i, pr) in mem.iter().enumerate() {
            let count = if pr.pids.len() > 1 { format!("{} процессов", pr.pids.len()) } else { String::new() };
            self.prog_row(c, x0 + p(6), y + p(42) + i as i32 * p(48), w2 - p(12), &pr.path, &pr.name, &count, self.pal.sub, &fmt_bytes(pr.mem), pr.pids.clone());
        }
        let x1 = x0 + w2 + gap;
        card(c, &self.pal, x1, y, w2, hh, self.dpi);
        text(c, "Больше всего процессора", self.fonts.head, x1 + pad, y + pad, self.pal.sub);
        let mut cpu: Vec<fleas::Prog> = r.progs.iter().filter(|p| p.cpu >= 0.1).cloned().collect();
        cpu.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        if cpu.is_empty() {
            text(c, "Сейчас все отдыхают", self.fonts.body, x1 + pad, y + p(50), self.pal.sub);
        }
        for (i, pr) in cpu.iter().take(top).enumerate() {
            let v = format!("{:.1}%", pr.cpu).replace('.', ",");
            self.prog_row(c, x1 + p(6), y + p(42) + i as i32 * p(48), w2 - p(12), &pr.path, &pr.name, "", self.pal.sub, &v, pr.pids.clone());
        }
        y += hh + gap;

        // автозагрузка
        self.start_rows = r.startup.clone();
        let ns = r.startup.len() as i32;
        let removed = self.removed.clone();
        let nr = removed.len() as i32;
        let note_h = if self.start_note.is_empty() { 0 } else { p(40) };
        let rem_h = if nr > 0 { p(36) + nr * p(44) } else { 0 };
        let ha = p(44) + ns.max(1) * p(50) + rem_h + note_h + p(54);
        card(c, &self.pal, x0, y, cw, ha, self.dpi);
        text(c, "Автозагрузка", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        text_r(c, "переключатель — запускать ли, × — убрать из списка", self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        if ns == 0 {
            text(c, "Ничего не запускается — чисто!", self.fonts.body, x0 + pad, y + p(50), self.pal.sub);
        }
        let ctl = p(100);
        for (i, s) in r.startup.clone().iter().enumerate() {
            let ry = y + p(42) + i as i32 * p(50);
            let mut sub = s.source.to_string();
            let mut col = self.pal.sub;
            let running = s.exists && r.progs.iter().any(|pr| pr.path.eq_ignore_ascii_case(&s.path));
            if !s.on {
                sub = format!("выключено · {sub}");
            }
            if !s.reasons.is_empty() {
                sub = format!("{} · {sub}", s.reasons.join("; "));
                if s.suspicious {
                    col = self.pal.warn;
                }
            } else if let fleas::Sign::Signed(pb) = &s.sign {
                sub = format!("{pb} · {sub}");
            }
            if running {
                sub = format!("запущена сейчас · {sub}");
            }
            let value = if s.exists { "" } else { "нет файла" };
            if s.exists {
                self.prog_row(c, x0 + p(6), ry, cw - p(12) - ctl, &s.path, &s.name, &sub, col, value, Vec::new());
            } else {
                text(c, &s.name, self.fonts.bold, x0 + p(48), ry + p(4), self.pal.sub);
                text_w(c, &sub, self.fonts.small, x0 + p(48), ry + p(24), cw - p(60) - ctl - p(90), self.pal.sub);
                text_r(c, value, self.fonts.small, x0 + cw - pad - ctl, ry + p(14), self.pal.sub);
            }
            if running {
                // зелёная точка у значка: программа работает
                c.ellipse((x0 + p(36)) as f32, (ry + p(34)) as f32, p(5) as f32, p(5) as f32, self.pal.card);
                c.ellipse((x0 + p(36)) as f32, (ry + p(34)) as f32, p(4) as f32, p(4) as f32, 0xFF3FB950);
            }
            // переключатель и «убрать»
            let sx = x0 + cw - pad - ctl + p(6);
            let hot = self.hit(sx - p(4), ry + p(8), p(52), p(32), Hit::StartToggle(i as u16));
            if hot {
                c.round_rect(sx - p(4), ry + p(8), p(52), p(32), p(16) as f32, self.pal.hover);
            }
            self.switch(c, sx, ry + p(12), s.on);
            let key = format!("{}|{}", s.source, s.name);
            let sure = self.start_confirm.as_ref().is_some_and(|(k, t)| *k == key && t.elapsed() < Duration::from_secs(5));
            let (bw, bx) = if sure { (p(96), x0 + cw - pad - p(96)) } else { (p(34), x0 + cw - pad - p(34)) };
            if sure {
                // второй клик — убрать: кнопка становится красной и шире, поверх переключателя
                let hot = self.hit(bx, ry + p(9), bw, p(30), Hit::StartDel(i as u16));
                c.round_rect(bx, ry + p(9), bw, p(30), p(9) as f32, if hot { self.pal.bad } else { (self.pal.bad & 0x00FF_FFFF) | 0xD800_0000 });
                text_c(c, "Убрать?", self.fonts.bold, bx + bw / 2, ry + p(24), self.pal.on_accent);
            } else {
                self.button(c, bx, ry + p(9), bw, p(30), "×", false, Hit::StartDel(i as u16));
            }
        }
        let mut by = y + p(42) + ns.max(1) * p(50);
        if nr > 0 {
            c.fill_rect(x0 + pad, by + p(4), cw - 2 * pad, 1, self.pal.border);
            text(c, "Убрано котиком — можно вернуть", self.fonts.head, x0 + pad, by + p(12), self.pal.sub);
            by += p(36);
            for (i, rm) in removed.iter().enumerate() {
                let ry = by + i as i32 * p(44);
                text_w(c, &rm.name, self.fonts.bold, x0 + pad, ry + p(4), cw - 2 * pad - p(140), self.pal.text);
                text_w(c, &rm.source, self.fonts.small, x0 + pad, ry + p(23), cw - 2 * pad - p(140), self.pal.sub);
                self.button(c, x0 + cw - pad - p(120), ry + p(4), p(120), p(32), "Вернуть", false, Hit::StartBack(i as u16));
            }
            by += nr * p(44);
        }
        if !self.start_note.is_empty() {
            text_w(c, &self.start_note.clone(), self.fonts.small, x0 + pad, by + p(10), cw - 2 * pad, self.pal.warn);
        }
        self.button(c, x0 + pad, y + ha - p(46), p(270), p(32), "Автозагрузка в настройках Windows", false, Hit::Settings("ms-settings:startupapps"));
        y += ha + p(10);
        y + para(
            c,
            "Нажми на программу, чтобы проверить её: подпись и издатель, Защитник Windows на этом компьютере и VirusTotal в браузере. Котик пишет «подозрительный», а не «вирус», и ничего не удаляет и не закрывает сам.",
            self.fonts.small,
            x0,
            y,
            cw,
            self.pal.sub,
        )
    }
}
