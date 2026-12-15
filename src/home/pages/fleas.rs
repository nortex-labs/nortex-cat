//! Блохи: прожорливые и подозрительные программы, автозагрузка, проверка файла.

use crate::home::*;

impl Home {
    pub(in crate::home) fn exe_icon(&mut self, path: &str) -> Option<Rc<Img>> {
        let size = self.p(22);
        self.exe_icons.entry(path.to_lowercase()).or_insert_with(|| audio::exe_icon(path, size).map(Rc::new)).clone()
    }

    /// Значок типа файла по расширению (pdf, iso, папка…) — как в Проводнике.
    pub(in crate::home) fn type_icon(&mut self, name: &str, dir: bool) -> Option<Rc<Img>> {
        let size = self.p(22);
        let key = if dir { "<dir>".to_string() } else { format!("<ext>{}", name.rsplit_once('.').map(|x| x.1).unwrap_or("").to_lowercase()) };
        self.exe_icons.entry(key).or_insert_with(|| audio::file_icon(name, dir, size).map(Rc::new)).clone()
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
        let name = &tidy(name);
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

    /// Карточка «Прожорливые»: вкладки, топ по выбранному, по кнопке — все программы с поиском.
    fn hungry_card(&mut self, c: &mut Canvas, r: &fleas::Report, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let tab = Tab::ALL.get(self.flea_tab as usize).copied().unwrap_or(Tab::Cpu);
        let mut list: Vec<&fleas::Prog> = r.progs.iter().collect();
        list.sort_by(|a, b| tab.of(b).total_cmp(&tab.of(a)));
        let busy: Vec<&fleas::Prog> = list.iter().copied().filter(|p| tab.of(p) >= tab.least()).collect();
        let top = busy.len().min(8) as i32;
        // полный список: поиск по имени программы и её файла
        let q = if self.flea_all && !self.edit.is_null() {
            let mut buf = [0u16; 128];
            let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
            String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_lowercase()
        } else {
            String::new()
        };
        let all: Vec<&fleas::Prog> = if self.flea_all {
            list.iter().copied().filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.path.rsplit('\\').next().unwrap_or("").to_lowercase().contains(&q)).collect()
        } else {
            Vec::new()
        };
        // топ или все программы (с поиском)
        let rows = if self.flea_all { all.len().max(1) as i32 + 1 } else { top.max(1) };
        let h = p(96) + rows * p(48) + p(10);
        card(c, &self.pal, x0, y, cw, h, self.dpi);
        text(c, "Прожорливые", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let note = match tab {
            Tab::Net => "сколько соединений держит · трафик Windows показывает только администратору",
            Tab::Disk => "чтение и запись файлов",
            _ => "",
        };
        text_r(c, note, self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        // вкладки, справа — «Все программы»
        let mut tx = x0 + pad;
        for (i, t) in Tab::ALL.iter().enumerate() {
            let w = mask_of(t.title(), self.fonts.bold, 4000).w + p(28);
            self.button(c, tx, y + p(42), w, p(32), t.title(), i as u8 == self.flea_tab, Hit::FleaTab(i as u8));
            tx += w + p(8);
        }
        let label = if self.flea_all { "Только самые".to_string() } else { format!("Все программы ({})", r.progs.len()) };
        let bw = mask_of(&label, self.fonts.body, 4000).w + p(28);
        self.button(c, x0 + cw - pad - bw, y + p(42), bw, p(32), &label, false, Hit::FleaAll);
        let mut ry = y + p(86);
        if self.flea_all {
            let fw = cw - 2 * pad;
            c.round_rect(x0 + pad, ry + p(4), fw, p(36), p(9) as f32, self.pal.track);
            let eh = p(22);
            self.edit_want = (x0 + pad + p(12), ry + p(4) + (p(36) - eh) / 2, fw - p(24), eh);
            ry += p(48);
            if all.is_empty() {
                text(c, "Такой программы сейчас нет", self.fonts.body, x0 + pad, ry + p(12), self.pal.sub);
            }
            for pr in all {
                let sub = summary(pr);
                self.prog_row(c, x0 + p(6), ry, cw - p(12), &pr.path, &pr.name, &sub, self.pal.sub, &tab.value(pr), pr.pids.clone());
                ry += p(48);
            }
            return h;
        }
        if busy.is_empty() {
            text(c, tab.quiet(), self.fonts.body, x0 + pad, ry + p(12), self.pal.sub);
        }
        for pr in busy.iter().take(8) {
            let count = if pr.pids.len() > 1 { format!("{} процессов", pr.pids.len()) } else { String::new() };
            self.prog_row(c, x0 + p(6), ry, cw - p(12), &pr.path, &pr.name, &count, self.pal.sub, &tab.value(pr), pr.pids.clone());
            ry += p(48);
        }
        h
    }

    /// Задания Планировщика и службы: что ещё запускается само.
    fn autos_card(&mut self, c: &mut Canvas, r: &fleas::Report, x0: i32, y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        self.auto_rows = r.autos.clone();
        // обычные службы прячем: их много, и они пугают; задания и подозрительное — всегда
        let quiet = |a: &fleas::Auto| !a.task && !a.suspicious && a.reasons.is_empty();
        let hidden = r.autos.iter().filter(|a| quiet(a)).count();
        let rows: Vec<(usize, &fleas::Auto)> = r.autos.iter().enumerate().filter(|(_, a)| self.autos_all || !quiet(a)).collect();
        let n = rows.len() as i32;
        let note_h = if self.auto_note.is_empty() { 0 } else { p(40) };
        let h = p(44) + n.max(1) * p(50) + note_h + p(54);
        card(c, &self.pal, x0, y, cw, h, self.dpi);
        text(c, "Задания и службы", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        text_r(c, "запускаются сами: по расписанию или вместе с Windows", self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        if n == 0 {
            text(c, "Ничего чужого — только Windows", self.fonts.body, x0 + pad, y + p(50), self.pal.sub);
        }
        let ctl = p(70);
        for (row, &(i, a)) in rows.iter().enumerate() {
            let ry = y + p(42) + row as i32 * p(50);
            let mut parts: Vec<String> = Vec::new();
            parts.push(if a.task { "задание".into() } else { "служба".into() });
            if a.running {
                parts.push("работает сейчас".into());
            } else if a.task && !a.on {
                parts.push("выключено".into());
            }
            if !a.when.is_empty() {
                parts.push(a.when.clone());
            }
            let mut col = self.pal.sub;
            if !a.reasons.is_empty() {
                parts.insert(0, a.reasons.join("; "));
                if a.suspicious {
                    col = self.pal.warn;
                }
            } else if let fleas::Sign::Signed(pb) = &a.sign {
                parts.push(pb.clone());
            }
            let sub = parts.join(" · ");
            let row_w = if a.task { cw - p(12) - ctl } else { cw - p(12) };
            if a.exists {
                self.prog_row(c, x0 + p(6), ry, row_w, &a.path, &a.name, &sub, col, "", Vec::new());
            } else {
                text_w(c, &tidy(&a.name), self.fonts.bold, x0 + p(48), ry + p(4), row_w - p(60), self.pal.sub);
                text_w(c, &sub, self.fonts.small, x0 + p(48), ry + p(24), row_w - p(60), self.pal.sub);
            }
            if a.running {
                c.ellipse((x0 + p(36)) as f32, (ry + p(34)) as f32, p(5) as f32, p(5) as f32, self.pal.card);
                c.ellipse((x0 + p(36)) as f32, (ry + p(34)) as f32, p(4) as f32, p(4) as f32, 0xFF3FB950);
            }
            if a.task {
                let sx = x0 + cw - pad - p(44);
                let hot = self.hit(sx - p(4), ry + p(8), p(52), p(32), Hit::TaskToggle(i as u16));
                if hot {
                    c.round_rect(sx - p(4), ry + p(8), p(52), p(32), p(16) as f32, self.pal.hover);
                }
                self.switch(c, sx, ry + p(12), a.on);
            }
        }
        let by = y + p(42) + n.max(1) * p(50);
        if !self.auto_note.is_empty() {
            text_w(c, &self.auto_note.clone(), self.fonts.small, x0 + pad, by + p(10), cw - 2 * pad, self.pal.warn);
        }
        self.button(c, x0 + pad, y + h - p(46), p(210), p(32), "Планировщик заданий", false, Hit::Settings("taskschd.msc"));
        self.button(c, x0 + pad + p(220), y + h - p(46), p(110), p(32), "Службы", false, Hit::Settings("services.msc"));
        if hidden > 0 {
            let label = if self.autos_all { "Спрятать службы".to_string() } else { format!("Показать службы ({hidden})") };
            let bw = p(220);
            self.button(c, x0 + cw - pad - bw, y + h - p(46), bw, p(32), &label, false, Hit::AutosAll);
        }
        h
    }

    pub(in crate::home) fn flea_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Блохи", "Кто ест память и процессор, кто подозрителен и что запускается с Windows");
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

        // три колонки, как в макете: прожорливые, подозрительные, автозапуск
        let wide = cw >= p(860);
        let colw = if wide { (cw - 2 * gap) / 3 } else { cw };
        let hh = if wide {
            let a = self.flea_hungry(c, &r, 0, 0, colw, 0, false);
            let b = self.flea_sus(c, &r, 0, 0, colw, 0, false);
            let d = self.flea_start(c, &r, 0, 0, colw, 0, false);
            a.max(b).max(d)
        } else {
            0
        };
        if wide {
            self.flea_hungry(c, &r, x0, y, colw, hh, true);
            self.flea_sus(c, &r, x0 + colw + gap, y, colw, hh, true);
            self.flea_start(c, &r, x0 + 2 * (colw + gap), y, colw, hh, true);
            y += hh + gap;
        } else {
            y += self.flea_hungry(c, &r, x0, y, cw, 0, true) + gap;
            y += self.flea_sus(c, &r, x0, y, cw, 0, true) + gap;
            y += self.flea_start(c, &r, x0, y, cw, 0, true) + gap;
        }
        // «Все программы» — полный список с поиском
        if self.flea_all {
            y += self.hungry_card(c, &r, x0, y, cw) + gap;
        }
        y += self.autos_card(c, &r, x0, y, cw) + p(10);
        let _ = pad;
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

    /// Запомнить программу для клика «проверить»; возвращает её номер.
    fn target(&mut self, path: &str, name: &str, pids: Vec<u32>) -> u16 {
        self.targets.push((path.to_string(), name.to_string(), pids));
        (self.targets.len() - 1) as u16
    }

    /// «Прожорливые»: вкладки и самые жадные с полоской. Без `draw` только мерит.
    #[allow(clippy::too_many_arguments)]
    fn flea_hungry(&mut self, c: &mut Canvas, r: &fleas::Report, x: i32, y: i32, w: i32, min_h: i32, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let inner = w - 2 * pad;
        let tab = Tab::ALL.get(self.flea_tab as usize).copied().unwrap_or(Tab::Cpu);
        let mut list: Vec<&fleas::Prog> = r.progs.iter().filter(|p| tab.of(p) >= tab.least()).collect();
        list.sort_by(|a, b| tab.of(b).total_cmp(&tab.of(a)));
        list.truncate(6);
        // вкладки-кнопки переносятся по строкам
        let mut chips: Vec<(i32, i32, i32)> = Vec::new();
        let (mut cx, mut cy) = (0, 0);
        for t in Tab::ALL {
            let bw = mask_of(t.title(), self.fonts.bold, 4000).w + p(22);
            if cx > 0 && cx + bw > inner {
                cx = 0;
                cy += p(38);
            }
            chips.push((cx, cy, bw));
            cx += bw + p(6);
        }
        let chips_h = cy + p(32);
        let rh = p(46);
        let rows_h = if list.is_empty() { p(30) } else { list.len() as i32 * rh };
        let h = (pad + p(28) + chips_h + p(14) + rows_h + p(10) + p(32) + pad).max(min_h);
        if !draw {
            return h;
        }
        card(c, &self.pal, x, y, w, h, dpi);
        text(c, "Прожорливые", self.fonts.bold, x + pad, y + pad, self.pal.text);
        let ty = y + pad + p(28);
        for (i, (t, (cx, cy, bw))) in Tab::ALL.iter().zip(chips).enumerate() {
            self.button(c, x + pad + cx, ty + cy, bw, p(32), t.title(), i as u8 == self.flea_tab, Hit::FleaTab(i as u8));
        }
        let mut ry = ty + chips_h + p(14);
        if list.is_empty() {
            text_w(c, tab.quiet(), self.fonts.body, x + pad, ry + p(4), inner, self.pal.sub);
        }
        let max = list.first().map_or(1.0, |p| tab.of(p).max(1e-9));
        for pr in &list {
            let i = self.target(&pr.path, &pr.name, pr.pids.clone());
            let hot = self.hit(x + p(8), ry, w - p(16), rh - p(2), Hit::Inspect(i));
            if hot {
                c.round_rect(x + p(8), ry, w - p(16), rh - p(2), p(10) as f32, self.pal.hover);
            }
            let v = tab.value(pr);
            let vw = text_r(c, &v, self.fonts.num, x + w - pad, ry + p(7), self.pal.text);
            text_w(c, &tidy(&pr.name), self.fonts.bold, x + pad, ry + p(6), inner - vw - p(10), self.pal.text);
            bar(c, x + pad, ry + p(30), inner, p(4), (tab.of(pr) / max) as f32, self.pal.accent, self.pal.track);
            ry += rh;
        }
        let label = if self.flea_all { "Скрыть все программы".to_string() } else { format!("Все программы ({})", r.progs.len()) };
        let bw = (mask_of(&label, self.fonts.bold, 4000).w + p(28)).min(inner);
        self.button(c, x + pad, y + h - pad - p(32), bw, p(32), &label, false, Hit::FleaAll);
        h
    }

    /// «Подозрительные»: огонёк, имя, почему, «Проверить».
    #[allow(clippy::too_many_arguments)]
    fn flea_sus(&mut self, c: &mut Canvas, r: &fleas::Report, x: i32, y: i32, w: i32, min_h: i32, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let inner = w - 2 * pad;
        let mut rows: Vec<(String, String, String, Vec<u32>)> = Vec::new();
        for pr in r.progs.iter().filter(|p| p.suspicious) {
            rows.push((pr.path.clone(), pr.name.clone(), pr.reasons.join("; "), pr.pids.clone()));
        }
        for s in r.startup.iter().filter(|s| s.suspicious) {
            rows.push((s.path.clone(), s.name.clone(), format!("автозагрузка: {}", s.reasons.join("; ")), Vec::new()));
        }
        for s in r.autos.iter().filter(|s| s.suspicious) {
            rows.push((s.path.clone(), s.name.clone(), format!("{}: {}", if s.task { "задание" } else { "служба" }, s.reasons.join("; ")), Vec::new()));
        }
        let empty = format!("Блох не нашлось. Котик посмотрел {} программ.", r.progs.len());
        let bw = mask_of("Проверить", self.fonts.bold, 4000).w + p(28);
        let tw = inner - p(18) - bw - p(10);
        let row_h: Vec<i32> = rows.iter().map(|(_, _, why, _)| p(30) + para_h(why, self.fonts.small, tw) + p(12)).collect();
        let body = if rows.is_empty() { para_h(&empty, self.fonts.body, inner) + p(10) } else { row_h.iter().sum() };
        let h = (pad + p(28) + body + p(6)).max(min_h);
        if !draw {
            return h;
        }
        card(c, &self.pal, x, y, w, h, dpi);
        let warn = self.pal.warn;
        let (_, th) = text(c, "Подозрительные", self.fonts.bold, x + pad, y + pad, self.pal.text);
        if !rows.is_empty() {
            let n = rows.len().to_string();
            let nw = mask_of(&n, self.fonts.num, 4000).w + p(14);
            let nx = x + pad + mask_of("Подозрительные", self.fonts.bold, 4000).w + p(10);
            c.round_rect(nx, y + pad + (th - p(20)) / 2, nw, p(20), p(10) as f32, (warn & 0x00FF_FFFF) | 0x2600_0000);
            text_c(c, &n, self.fonts.num, nx + nw / 2, y + pad + th / 2, warn);
        }
        let mut ry = y + pad + p(28);
        if rows.is_empty() {
            para(c, &empty, self.fonts.body, x + pad, ry + p(4), inner, self.pal.sub);
        }
        for ((path, name, why, pids), rh) in rows.into_iter().zip(row_h) {
            c.fill_rect(x + pad, ry, inner, 1, self.pal.border);
            let (dx, dy) = (x + pad, ry + p(16));
            c.glow(dx, dy, p(8), p(8), p(4) as f32, p(5), (warn & 0x00FF_FFFF) | 0x8000_0000);
            c.round_rect(dx, dy, p(8), p(8), p(4) as f32, warn);
            text_w(c, &tidy(&name), self.fonts.bold, x + pad + p(18), ry + p(9), tw, self.pal.text);
            para(c, &why, self.fonts.small, x + pad + p(18), ry + p(30), tw, self.pal.sub);
            let i = self.target(&path, &name, pids);
            self.button(c, x + w - pad - bw, ry + (rh - p(32)) / 2, bw, p(32), "Проверить", true, Hit::Inspect(i));
            ry += rh;
        }
        h
    }

    /// «Автозапуск»: что стартует с Windows — выключатель и «убрать».
    #[allow(clippy::too_many_arguments)]
    fn flea_start(&mut self, c: &mut Canvas, r: &fleas::Report, x: i32, y: i32, w: i32, min_h: i32, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(18);
        let inner = w - 2 * pad;
        if draw {
            self.start_rows = r.startup.clone();
        }
        let removed = self.removed.clone();
        let rh = p(52);
        let ctl = p(44) + p(8) + p(30);
        let note_h = if self.start_note.is_empty() { 0 } else { para_h(&self.start_note, self.fonts.small, inner) + p(8) };
        let rem_h = if removed.is_empty() { 0 } else { p(34) + removed.len() as i32 * p(46) };
        let list_h = if r.startup.is_empty() { p(30) } else { r.startup.len() as i32 * rh };
        let h = (pad + p(28) + list_h + rem_h + note_h + p(12) + p(32) + pad).max(min_h);
        if !draw {
            return h;
        }
        card(c, &self.pal, x, y, w, h, dpi);
        text(c, "Автозапуск", self.fonts.bold, x + pad, y + pad, self.pal.text);
        let mut ry = y + pad + p(28);
        if r.startup.is_empty() {
            text(c, "Ничего не запускается — чисто!", self.fonts.body, x + pad, ry + p(4), self.pal.sub);
        }
        let ok = neon(0xFF3D_D68C, self.light, self.look.1 == 1);
        for (i, s) in r.startup.iter().enumerate() {
            c.fill_rect(x + pad, ry, inner, 1, self.pal.border);
            let running = s.exists && r.progs.iter().any(|pr| pr.path.eq_ignore_ascii_case(&s.path));
            let mut parts: Vec<String> = Vec::new();
            if running {
                parts.push("запущена сейчас".into());
            } else if !s.on {
                parts.push("выключено".into());
            }
            if !s.exists {
                parts.push("нет файла".into());
            }
            let mut col = self.pal.sub;
            if !s.reasons.is_empty() {
                parts.insert(0, s.reasons.join("; "));
                if s.suspicious {
                    col = self.pal.warn;
                }
            } else if let fleas::Sign::Signed(pb) = &s.sign {
                parts.push(pb.clone());
            }
            parts.push(s.source.to_string());
            let tw = inner - ctl - p(10);
            let name_x = x + pad + if running { p(14) } else { 0 };
            if running {
                c.round_rect(x + pad, ry + p(15), p(7), p(7), p(3) as f32, ok);
            }
            // имя — клик «проверить»
            if s.exists {
                let ti = self.target(&s.path, &s.name, Vec::new());
                let hot = self.hit(x + p(8), ry + p(2), tw + pad - p(8), rh - p(4), Hit::Inspect(ti));
                if hot {
                    c.round_rect(x + p(8), ry + p(2), tw + pad - p(8), rh - p(4), p(10) as f32, self.pal.hover);
                }
            }
            text_w(c, &tidy(&s.name), self.fonts.bold, name_x, ry + p(8), tw - (name_x - x - pad), if s.exists { self.pal.text } else { self.pal.sub });
            text_w(c, &parts.join(" · "), self.fonts.small, x + pad, ry + p(29), tw, col);
            let sx = x + w - pad - ctl;
            let hot = self.hit(sx - p(4), ry + p(10), p(52), p(32), Hit::StartToggle(i as u16));
            if hot {
                c.round_rect(sx - p(4), ry + p(10), p(52), p(32), p(16) as f32, self.pal.hover);
            }
            self.switch(c, sx, ry + p(14), s.on);
            let key = format!("{}|{}", s.source, s.name);
            let sure = self.start_confirm.as_ref().is_some_and(|(k, t)| *k == key && t.elapsed() < Duration::from_secs(5));
            if sure {
                let bw = p(90);
                let bx = x + w - pad - bw;
                let hot = self.hit(bx, ry + p(11), bw, p(30), Hit::StartDel(i as u16));
                c.round_rect(bx, ry + p(11), bw, p(30), p(15) as f32, if hot { self.pal.bad } else { (self.pal.bad & 0x00FF_FFFF) | 0xD800_0000 });
                text_c(c, "Убрать?", self.fonts.bold, bx + bw / 2, ry + p(26), self.pal.on_accent);
            } else {
                self.button(c, x + w - pad - p(30), ry + p(11), p(30), p(30), "×", false, Hit::StartDel(i as u16));
            }
            ry += rh;
        }
        if !removed.is_empty() {
            c.fill_rect(x + pad, ry, inner, 1, self.pal.border);
            text(c, "Убрано котиком — можно вернуть", self.fonts.small, x + pad, ry + p(10), self.pal.sub);
            ry += p(34);
            for (i, rm) in removed.iter().enumerate() {
                let bw = mask_of("Вернуть", self.fonts.bold, 4000).w + p(28);
                text_w(c, &rm.name, self.fonts.bold, x + pad, ry + p(4), inner - bw - p(10), self.pal.text);
                text_w(c, &rm.source, self.fonts.small, x + pad, ry + p(23), inner - bw - p(10), self.pal.sub);
                self.button(c, x + w - pad - bw, ry + p(4), bw, p(32), "Вернуть", false, Hit::StartBack(i as u16));
                ry += p(46);
            }
        }
        if !self.start_note.is_empty() {
            let n = self.start_note.clone();
            para(c, &n, self.fonts.small, x + pad, ry + p(8), inner, self.pal.warn);
        }
        let label = "Автозагрузка в Windows";
        let bw = (mask_of(label, self.fonts.bold, 4000).w + p(28)).min(inner);
        self.button(c, x + pad, y + h - pad - p(32), bw, p(32), label, false, Hit::Settings("ms-settings:startupapps"));
        h
    }
}

/// Вкладки «Прожорливых».
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Cpu,
    Mem,
    Gpu,
    Disk,
    Net,
}

impl Tab {
    const ALL: [Tab; 5] = [Tab::Cpu, Tab::Mem, Tab::Gpu, Tab::Disk, Tab::Net];

    fn title(self) -> &'static str {
        match self {
            Tab::Cpu => "Процессор",
            Tab::Mem => "Память",
            Tab::Gpu => "Видеокарта",
            Tab::Disk => "Диск",
            Tab::Net => "Сеть",
        }
    }

    /// По чему сортировать.
    fn of(self, p: &fleas::Prog) -> f64 {
        match self {
            Tab::Cpu => p.cpu as f64,
            Tab::Mem => p.mem as f64,
            Tab::Gpu => p.gpu as f64,
            Tab::Disk => p.disk,
            Tab::Net => p.net as f64,
        }
    }

    /// Меньше этого — «отдыхает», в топ не попадает.
    fn least(self) -> f64 {
        match self {
            Tab::Cpu | Tab::Gpu => 0.1,
            Tab::Mem => 1.0,
            Tab::Disk => 1024.0,
            Tab::Net => 1.0,
        }
    }

    fn value(self, p: &fleas::Prog) -> String {
        match self {
            Tab::Cpu => pct(p.cpu),
            Tab::Mem => fmt_bytes(p.mem),
            Tab::Gpu => pct(p.gpu),
            Tab::Disk if p.disk < 1024.0 => "0".into(),
            Tab::Disk => fmt_rate(p.disk),
            Tab::Net => connections(p.net),
        }
    }

    fn quiet(self) -> &'static str {
        match self {
            Tab::Cpu => "Сейчас все отдыхают",
            Tab::Mem => "Котик ещё считает память",
            Tab::Gpu => "Видеокарту сейчас никто не грузит",
            Tab::Disk => "С диском сейчас никто не работает",
            Tab::Net => "Сейчас никто не на связи",
        }
    }
}

fn pct(v: f32) -> String {
    format!("{:.1}%", v).replace('.', ",")
}

/// «3 соединения».
fn connections(n: u32) -> String {
    let w = match (n % 10, n % 100) {
        (1, x) if x != 11 => "соединение",
        (2..=4, x) if !(12..=14).contains(&x) => "соединения",
        _ => "соединений",
    };
    format!("{n} {w}")
}

/// Всё о программе одной строкой — для полного списка.
fn summary(p: &fleas::Prog) -> String {
    let mut v = vec![format!("ЦП {}", pct(p.cpu)), fmt_bytes(p.mem)];
    if p.gpu >= 0.1 {
        v.push(format!("видеокарта {}", pct(p.gpu)));
    }
    if p.disk >= 1024.0 {
        v.push(format!("диск {}", fmt_rate(p.disk)));
    }
    if p.net > 0 {
        v.push(connections(p.net));
    }
    if p.pids.len() > 1 {
        v.push(format!("{} процессов", p.pids.len()));
    }
    v.join(" · ")
}

/// Имя без служебного хвоста: «NvDriverUpdateCheckDaily_{B2FE…}» → «NvDriverUpdateCheckDaily»,
/// «MicrosoftEdgeAutoLaunch_5EFC…A2B» → «MicrosoftEdgeAutoLaunch».
fn tidy(name: &str) -> String {
    let mut s = name.trim();
    loop {
        let before = s;
        // {GUID} в конце
        if let Some(i) = s.rfind('{').filter(|_| s.ends_with('}')) {
            s = s[..i].trim_end_matches(['_', ' ', '-']);
        }
        // длинный шестнадцатеричный хвост после _ или пробела
        if let Some(i) = s.rfind(['_', ' ']) {
            let tail = &s[i + 1..];
            if tail.len() >= 12 && tail.chars().all(|c| c.is_ascii_hexdigit()) && tail.chars().any(|c| c.is_ascii_digit()) {
                s = s[..i].trim_end();
            }
        }
        if s == before {
            break;
        }
    }
    if s.is_empty() { name.to_string() } else { s.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_names() {
        assert_eq!(tidy("NvDriverUpdateCheckDaily_{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}"), "NvDriverUpdateCheckDaily");
        assert_eq!(tidy("MicrosoftEdgeAutoLaunch_5EFC0ECB77A7585FE9DCDD0B2E946A2B"), "MicrosoftEdgeAutoLaunch");
        assert_eq!(tidy("Firefox Default Browser Agent 308046B0AF4A39CB"), "Firefox Default Browser Agent");
        assert_eq!(tidy("Steam"), "Steam");
        assert_eq!(tidy("ASUS Update Service (asus)"), "ASUS Update Service (asus)");
        assert_eq!(tidy("{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}"), "{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}");
    }

    #[test]
    fn words() {
        assert_eq!(connections(1), "1 соединение");
        assert_eq!(connections(3), "3 соединения");
        assert_eq!(connections(11), "11 соединений");
        assert_eq!(connections(22), "22 соединения");
        assert_eq!(connections(25), "25 соединений");
        assert_eq!(pct(12.34), "12,3%");
    }
}
