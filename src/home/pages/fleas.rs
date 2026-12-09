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
        text(c, "Прожорливые", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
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
        text(c, "Задания и службы", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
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
        let sus_auto: Vec<&fleas::Auto> = r.autos.iter().filter(|s| s.suspicious).collect();
        let n = (sus.len() + sus_start.len() + sus_auto.len()) as i32;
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
        for s in sus_auto {
            let why = format!("{}: {}", if s.task { "задание" } else { "служба" }, s.reasons.join("; "));
            self.prog_row(c, x0 + p(6), ry, cw - p(12), &s.path, &s.name, &why, self.pal.warn, "Проверить", Vec::new());
            ry += p(50);
        }
        y += hs + gap;

        // прожорливые: вкладки как в «Диспетчере задач»
        y += self.hungry_card(c, &r, x0, y, cw) + gap;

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
                text(c, &tidy(&s.name), self.fonts.bold, x0 + p(48), ry + p(4), self.pal.sub);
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
        y += ha + p(14);
        y += self.autos_card(c, &r, x0, y, cw) + p(10);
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
