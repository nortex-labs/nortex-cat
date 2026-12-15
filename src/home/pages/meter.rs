//! Мурометр: кольца процессора, памяти и видеокарт, большой график с пиком
//! («кто грузил»), сеть, диски, батарея и компьютер.

use crate::home::*;
use crate::sensors::{Track, STEPS};

/// Цвет с другой прозрачностью.
pub(in crate::home) fn alpha(c: u32, a: u32) -> u32 {
    (c & 0x00FF_FFFF) | (a << 24)
}

/// Время на часах компьютера для секунд Unix: «14:32:08» или «14:32».
fn clock(unix: u64, secs: bool) -> String {
    let mut t = unsafe { std::mem::zeroed::<windows_sys::Win32::Foundation::SYSTEMTIME>() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let sod = t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64;
    let s = (sod - (now as i64 - unix as i64)).rem_euclid(86400);
    if secs {
        format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 3600, s / 60 % 60)
    }
}

/// Что можно вывести на большой график.
struct Metric {
    name: String,
    /// Ключ ряда в `History::tracks`.
    key: String,
    /// Шкала: 100 для процентов, для сети — по самому большому значению.
    max: f32,
    net: bool,
}

impl Home {
    /// Цвет кольца: тревожный от 80%, красный от 95%.
    fn ring_color(&self, v: f32) -> u32 {
        level_color(&self.pal, v, 80.0, 95.0, self.pal.accent)
    }

    /// Кольцо с неоновым свечением: дорожка, мягкий ореол и сама дуга.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::home) fn ring(&self, c: &mut Canvas, cx: f32, cy: f32, r: f32, t: f32, frac: f32, col: u32) {
        c.arc(cx, cy, r, t, 1.0, self.pal.track);
        if frac > 0.0 {
            c.arc(cx, cy, r, t + self.p(7) as f32, frac, alpha(col, 0x14));
            c.arc(cx, cy, r, t + self.p(3) as f32, frac, alpha(col, 0x2E));
            c.arc(cx, cy, r, t, frac, col);
        }
    }

    /// Карточка-кнопка: под курсором светлее, выбранная — в рамке цвета вкладки и светится.
    pub(in crate::home) fn pick_card(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, what: Hit, on: bool) {
        let hot = self.hit(x, y, w, h, what);
        let r = self.p(16) as f32;
        if on {
            c.glow(x, y, w, h, r, self.p(12), alpha(self.pal.accent, 0x2E));
        }
        c.round_rect(x, y, w, h, r, self.pal.card);
        if hot {
            c.round_rect(x, y, w, h, r, self.pal.hover);
        }
        let line = if on {
            alpha(self.pal.accent, 0x99)
        } else if hot {
            alpha(self.pal.accent, 0x59)
        } else {
            self.pal.border
        };
        c.round_stroke(x, y, w, h, r, 1.0, line);
    }

    /// Плитка с кольцом: значение в кольце, подпись справа, пульс за минуту снизу.
    #[allow(clippy::too_many_arguments)]
    fn meter_tile(
        &mut self,
        c: &mut Canvas,
        (x, y, w, h): (i32, i32, i32, i32),
        k: u8,
        name: &str,
        sub: &str,
        pct: Option<f32>,
        pulse: Option<&std::collections::VecDeque<f32>>,
    ) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        self.pick_card(c, x, y, w, h, Hit::MeterPick(k), self.meter_k == k);
        let pad = p(16);
        let v = pct.unwrap_or(0.0);
        let col = if pct.is_some() { self.ring_color(v) } else { self.pal.sub };
        let (cx, cy) = ((x + pad + p(36)) as f32, (y + pad + p(36)) as f32);
        self.ring(c, cx, cy, p(30) as f32, p(6) as f32, v / 100.0, col);
        let val = pct.map_or("—".into(), |v| format!("{v:.0}%"));
        text_c(c, &val, self.fonts.num_mid, cx as i32, cy as i32, col);
        let tx = x + pad + p(72) + p(14);
        let tw = x + w - pad - tx;
        let (_, nh) = text_w(c, name, self.fonts.bold, tx, y + pad + p(16), tw, self.pal.text);
        text_w(c, sub, self.fonts.small, tx, y + pad + p(16) + nh + p(2), tw, self.pal.sub);
        if let Some(q) = pulse {
            spark(c, x + pad, y + h - pad - p(30), w - 2 * pad, p(30), q, 100.0, alpha(col, 0xD9), false);
        }
    }

    pub(in crate::home) fn meter(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Мурометр", "Нажми на плитку — она появится на большом графике");
        if !self.ready {
            text(c, "Котик меряет…", self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        }
        let s = self.snap.clone();
        let gap = p(12);
        let pad = p(16);
        let wide = cw >= p(720);
        let mut mk: Vec<(&'static str, i32, i32, i32, i32)> = Vec::new();

        // ---- плитки: процессор, память, видеокарты
        let gpus: Vec<&crate::sensors::Gpu> = s.gpus.iter().take(2).collect();
        let n = 2 + gpus.len() as i32;
        let per_row = if wide { n } else { 2 };
        let tw = (cw - gap * (per_row - 1)) / per_row;
        let th = p(146);
        let cell = |i: i32| (x0 + (i % per_row) * (tw + gap), y + (i / per_row) * (th + gap), tw, th);
        let sub = s.cpu_mhz.map_or(format!("{} потоков", s.cores.len()), fmt_mhz);
        let hist = self.hist.clone();
        self.meter_tile(c, cell(0), 0, "Процессор", &sub, Some(s.cpu), Some(&hist.cpu));
        mk.push(("cpu", cell(0).0, cell(0).1, tw, th));
        let mem = format!("{} из {}", fmt_bytes(s.ram_used), fmt_bytes(s.ram_total));
        self.meter_tile(c, cell(1), 1, "Память", &mem, Some(s.ram_pct()), Some(&hist.ram));
        mk.push(("mem", cell(1).0, cell(1).1, tw, th));
        for (i, g) in gpus.iter().enumerate() {
            let kind = if g.nvidia || g.vram_total >= 1 << 30 { "дискретная" } else { "встроенная" };
            let asleep = g.nvidia && g.load < 1.0 && g.temp.is_none();
            let sub = match (asleep, g.temp) {
                (true, _) => "спит, бережёт батарею".to_string(),
                (false, Some(t)) => format!("{kind} · {t:.0} °C"),
                _ => kind.to_string(),
            };
            let at = cell(2 + i as i32);
            self.meter_tile(c, at, 2 + i as u8, &short_gpu_name(&g.name), &sub, (!asleep).then_some(g.load), hist.gpu.get(&g.luid));
            if i == 0 {
                mk.push(("gpu", at.0, at.1, tw, th));
            }
        }
        y += ((n + per_row - 1) / per_row) * (th + gap);

        // ---- большой график и сеть
        let mut k = self.meter_k;
        if k >= 2 && k < 4 && gpus.get(k as usize - 2).is_none() {
            k = 0;
        }
        let net_max = |h: &History| {
            let seg = self.meter_seg.min(2) as usize;
            ["down", "up"]
                .iter()
                .filter_map(|n| h.tracks.get(*n))
                .flat_map(|t| t[seg].vals.iter().copied())
                .fold(64.0 * 1024.0, f32::max)
        };
        let m = match k {
            1 => Metric { name: "Память".into(), key: "ram".into(), max: 100.0, net: false },
            2 | 3 => {
                let g = gpus[k as usize - 2];
                Metric { name: short_gpu_name(&g.name), key: format!("gpu:{}", g.luid), max: 100.0, net: false }
            }
            4 => Metric { name: "Сеть".into(), key: "down".into(), max: net_max(&hist), net: true },
            _ => Metric { name: "Процессор".into(), key: "cpu".into(), max: 100.0, net: false },
        };
        let hch = p(300);
        let (chx, chw, netx, netw) = if wide {
            let col = (cw - 3 * gap) / 4;
            (x0, col * 3 + gap * 2, x0 + col * 3 + gap * 3, cw - col * 3 - gap * 3)
        } else {
            (x0, cw, x0, cw)
        };
        card(c, &self.pal, chx, y, chw, hch, dpi);
        mk.push(("chart", chx, y, chw, hch));
        text(c, &m.name, self.fonts.head, chx + pad, y + pad + p(6), self.pal.text);
        // 1 мин · 5 мин · 1 час
        let mut bx = chx + chw - pad;
        for (i, label) in ["1 час", "5 мин", "1 мин"].iter().enumerate() {
            let seg = 2 - i as u8;
            let bw = mask_of(label, self.fonts.bold, 4000).w + p(24);
            bx -= bw;
            self.button(c, bx, y + pad, bw, p(30), label, self.meter_seg == seg, Hit::MeterSeg(seg));
            bx -= p(4);
        }
        let seg = self.meter_seg.min(2) as usize;
        let (ax, ay, aw, ah) = (chx + pad, y + pad + p(30) + p(16), chw - 2 * pad, p(150));
        for q in 1..4 {
            c.fill_rect(ax, ay + ah * q / 4, aw, 1, alpha(self.pal.border, 0xB3));
        }
        let mut peak_pill = None;
        match hist.tracks.get(&m.key).map(|t| &t[seg]).filter(|t| t.vals.len() >= 2) {
            None => {
                text_c(c, "Котик собирает данные…", self.fonts.body, ax + aw / 2, ay + ah / 2, self.pal.sub);
            }
            Some(tr) => {
                if m.net {
                    if let Some(up) = hist.tracks.get("up") {
                        let _ = self.chart(c, (ax, ay, aw, ah), &up[seg], m.max, self.pal.sub, false);
                    }
                }
                let xs = self.chart(c, (ax, ay, aw, ah), tr, m.max, self.pal.accent, true);
                // пик: пунктир и ярлык со временем
                let (pi, pv) = tr.vals.iter().enumerate().fold((0, f32::MIN), |b, (i, v)| if *v > b.1 { (i, *v) } else { b });
                let pxl = xs(pi);
                let mut yy = ay + p(26);
                while yy < ay + ah {
                    c.fill_rect(pxl, yy, 1, p(3).min(ay + ah - yy), alpha(self.pal.accent, 0xB3));
                    yy += p(6);
                }
                let at = tr.time_of(pi, STEPS[seg]);
                let val = if m.net { fmt_rate(pv as f64) } else { format!("{pv:.0}%") };
                let label = format!("пик {val} · {}", clock(at, seg < 2));
                let lw = mask_of(&label, self.fonts.num, 4000).w + p(34);
                let lx = (pxl - lw / 2).clamp(ax, ax + aw - lw);
                peak_pill = Some((lx, ay, lw, p(22), label, at, pv));
            }
        }
        // подписи оси
        let axis = [["−60 с", "−30 с"], ["−5 мин", "−2,5 мин"], ["−1 ч", "−30 мин"]][seg];
        let ty = ay + ah + p(6);
        text(c, axis[0], self.fonts.num, ax, ty, self.pal.sub);
        text_c(c, axis[1], self.fonts.num, ax + aw / 2, ty + p(7), self.pal.sub);
        text_r(c, "сейчас", self.fonts.num, ax + aw, ty, self.pal.sub);
        // низ карточки: ядра у процессора, подробности у остальных
        let fy = ty + p(26);
        let foot_h = y + hch - pad - fy;
        match k {
            0 if !s.cores.is_empty() => {
                let label = format!("{} потоков", s.cores.len());
                let lw = mask_of(&label, self.fonts.small, 4000).w;
                let bw_all = aw - lw - p(12);
                let n = s.cores.len() as i32;
                let g = p(4);
                let cwid = ((bw_all - g * (n - 1)) / n).max(1);
                for (i, v) in s.cores.iter().enumerate() {
                    let cx = ax + i as i32 * (cwid + g);
                    let r = p(4).min(cwid / 2) as f32;
                    c.round_rect(cx, fy, cwid, foot_h, r, self.pal.track);
                    let fh = (foot_h as f32 * v / 100.0).round() as i32;
                    if fh > 0 {
                        c.round_rect(cx, fy + foot_h - fh, cwid, fh, r, self.ring_color(*v));
                    }
                }
                text_r(c, &label, self.fonts.small, ax + aw, fy + foot_h - p(16), self.pal.sub);
            }
            1 => {
                let free = s.ram_total.saturating_sub(s.ram_used);
                let line = format!("занято {} · свободно {}", fmt_bytes(s.ram_used), fmt_bytes(free));
                text(c, &line, self.fonts.small, ax, fy + foot_h - p(16), self.pal.sub);
            }
            2 | 3 => {
                let g = gpus[k as usize - 2];
                let mut parts = vec![if g.vram_total > 0 {
                    format!("видеопамять {} из {}", fmt_bytes(g.vram_used), fmt_bytes(g.vram_total))
                } else {
                    format!("видеопамять {}", fmt_bytes(g.vram_used))
                }];
                if let Some(t) = g.temp {
                    parts.push(format!("{t:.0} °C"));
                }
                if let Some(w) = g.power {
                    parts.push(format!("{w:.0} Вт"));
                }
                text(c, &parts.join(" · "), self.fonts.small, ax, fy + foot_h - p(16), self.pal.sub);
            }
            4 => {
                let (dw, _) = text(c, "— загрузка", self.fonts.small, ax, fy + foot_h - p(16), self.pal.accent);
                text(c, "— отдача", self.fonts.small, ax + dw + p(16), fy + foot_h - p(16), self.pal.sub);
            }
            _ => {}
        }

        // сеть
        let (ny, nh) = if wide { (y, hch) } else { (y + hch + gap, p(160)) };
        self.pick_card(c, netx, ny, netw, nh, Hit::MeterPick(4), k == 4);
        mk.push(("net", netx, ny, netw, nh));
        text(c, "Сеть", self.fonts.bold, netx + pad, ny + pad, self.pal.text);
        let mut yy = ny + pad + p(30);
        for (label, v, col) in [("загрузка", s.net_down, self.pal.accent), ("отдача", s.net_up, self.pal.text)] {
            text(c, label, self.fonts.small, netx + pad, yy, self.pal.sub);
            let arrow = if label == "отдача" { "↑" } else { "↓" };
            text_w(c, &format!("{arrow} {}", fmt_rate(v)), self.fonts.num_big, netx + pad, yy + p(16), netw - 2 * pad, col);
            yy += p(58);
        }
        // в узком окне график справа от цифр, в широком — внизу
        let (sx, sy, sw, sh) = if wide {
            (netx + pad, yy + p(16), netw - 2 * pad, ny + nh - pad - yy - p(16))
        } else {
            let sx = netx + pad + p(200);
            (sx, ny + pad + p(30), netx + netw - pad - sx, nh - 2 * pad - p(30))
        };
        let smax = hist.down.iter().chain(hist.up.iter()).fold(64.0 * 1024.0, |m: f32, v| m.max(*v));
        spark(c, sx, sy, sw, sh, &hist.up, smax, self.pal.sub, false);
        spark(c, sx, sy, sw, sh, &hist.down, smax, self.pal.accent, false);
        y = ny + nh + gap;

        // ---- диски, батарея, компьютер
        let (dw, bw) = if wide {
            let col = (cw - 3 * gap) / 4;
            (col * 2 + gap, col)
        } else {
            (cw, (cw - gap) / 2)
        };
        // диски в строку, лишние — на следующую
        let note_of = |d: &crate::sensors::Disk| match (d.label.is_empty(), d.removable) {
            (false, _) => format!("свободно из {} · {}", fmt_bytes(d.total), d.label),
            (true, true) => format!("свободно из {} · флешка", fmt_bytes(d.total)),
            _ => format!("свободно из {}", fmt_bytes(d.total)),
        };
        let item_w = |d: &crate::sensors::Disk| {
            let a = mask_of(&fmt_bytes(d.free), self.fonts.num_mid, 4000).w;
            let b = mask_of(&note_of(d), self.fonts.small, 4000).w;
            p(52) + p(12) + a.max(b)
        };
        let mut rows = 1;
        let mut lx = 0;
        for d in &s.disks {
            let iw = item_w(d);
            if lx > 0 && lx + iw > dw - 2 * pad {
                rows += 1;
                lx = 0;
            }
            lx += iw + p(28);
        }
        let row_h = p(52) + p(14);
        let hd = (pad + p(20) + p(14) + rows * row_h - p(14) + pad).max(p(124));
        card(c, &self.pal, x0, y, dw, hd, dpi);
        mk.push(("disk", x0, y, dw, hd));
        text(c, "Диски", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        let io = format!("↓ {} · ↑ {}", fmt_rate(s.disk_read), fmt_rate(s.disk_write));
        text_r(c, &io, self.fonts.num, x0 + dw - pad, y + pad + p(2), self.pal.sub);
        let (mut ix, mut iy) = (x0 + pad, y + pad + p(34));
        for d in &s.disks {
            let iw = item_w(d);
            if ix > x0 + pad && ix + iw > x0 + dw - pad {
                ix = x0 + pad;
                iy += row_h;
            }
            let used = if d.total > 0 { 100.0 - d.free as f32 * 100.0 / d.total as f32 } else { 0.0 };
            let col = self.ring_color(used);
            let (cx, cy) = ((ix + p(26)) as f32, (iy + p(26)) as f32);
            self.ring(c, cx, cy, p(21) as f32, p(5) as f32, used / 100.0, col);
            text_c(c, &d.root, self.fonts.num, cx as i32, cy as i32, self.pal.text);
            let tx = ix + p(52) + p(12);
            text(c, &fmt_bytes(d.free), self.fonts.num_mid, tx, iy + p(6), if col == self.pal.accent { self.pal.text } else { col });
            text(c, &note_of(d), self.fonts.small, tx, iy + p(30), self.pal.sub);
            ix += iw + p(28);
        }
        let (bx, by) = if wide { (x0 + dw + gap, y) } else { (x0, y + hd + gap) };
        let hb = if wide { hd } else { p(124) };
        // батарея
        card(c, &self.pal, bx, by, bw, hb, dpi);
        mk.push(("bat", bx, by, bw, hb));
        text(c, "Батарея", self.fonts.bold, bx + pad, by + pad, self.pal.text);
        let ok = neon(0xFF3D_D68C, self.light, self.look.1 == 1);
        match &s.battery {
            None => {
                text_w(c, "Батареи нет, компьютер работает от сети", self.fonts.small, bx + pad, by + pad + p(34), bw - 2 * pad, self.pal.sub);
            }
            Some(b) => {
                let state = if b.charging {
                    "заряжается"
                } else if b.on_ac {
                    "от сети"
                } else {
                    "от батареи"
                };
                text_r(c, state, self.fonts.small, bx + bw - pad, by + pad + p(2), self.pal.sub);
                let col = if b.on_ac {
                    ok
                } else if b.percent <= 10 {
                    self.pal.bad
                } else if b.percent <= 25 {
                    self.pal.warn
                } else {
                    ok
                };
                let (cx, cy) = ((bx + pad + p(26)) as f32, (by + pad + p(34) + p(26)) as f32);
                self.ring(c, cx, cy, p(21) as f32, p(5) as f32, b.percent as f32 / 100.0, col);
                if b.charging || b.on_ac {
                    // молния
                    let s = p(16) as f32 / 24.0;
                    let pt = |x: f32, y: f32| (cx + (x - 12.0) * s, cy + (y - 12.0) * s);
                    c.poly(&[pt(13.0, 3.0), pt(5.0, 14.0), pt(11.0, 14.0), pt(10.0, 21.0), pt(18.0, 10.0), pt(12.0, 10.0)], col);
                }
                let tx = bx + pad + p(52) + p(12);
                text(c, &format!("{}%", b.percent), self.fonts.num_mid, tx, by + pad + p(38), col);
                let note = match (b.secs_left, b.health) {
                    (Some(sl), _) if !b.on_ac => format!("осталось {}", fmt_uptime(sl)),
                    (_, Some(hl)) => format!("износ {:.0}%", (100.0 - hl).max(0.0)),
                    _ => String::new(),
                };
                let warn = b.health.is_some_and(|h| h < 75.0) && note.starts_with("износ");
                text_w(c, &note, self.fonts.small, tx, by + pad + p(62), bx + bw - pad - tx, if warn { self.pal.warn } else { self.pal.sub });
            }
        }
        // компьютер
        let (px2, py2) = if wide { (bx + bw + gap, y) } else { (bx + bw + gap, by) };
        let pw = if wide { cw - (px2 - x0) } else { cw - bw - gap };
        card(c, &self.pal, px2, py2, pw, hb, dpi);
        mk.push(("pc", px2, py2, pw, hb));
        text(c, "Компьютер", self.fonts.bold, px2 + pad, py2 + pad, self.pal.text);
        let row = |c: &mut Canvas, yy: i32, label: &str, val: &str, col: u32, f: &Fonts, pal: &Pal| {
            text(c, label, f.small, px2 + pad, yy + p(5), pal.sub);
            text_r(c, val, f.num_mid, px2 + pw - pad, yy, col);
        };
        let temp = s.temp.map_or("—".into(), |t| format!("{t:.0} °C"));
        let tcol = s.temp.map_or(self.pal.sub, |t| level_color(&self.pal, t, 80.0, 90.0, self.pal.text));
        row(c, py2 + pad + p(34), "температура", &temp, tcol, &self.fonts, &self.pal);
        let up_col = level_color(&self.pal, s.uptime as f32, 7.0 * 86400.0, 14.0 * 86400.0, self.pal.text);
        row(c, py2 + pad + p(66), "без перезагрузки", &fmt_uptime(s.uptime), up_col, &self.fonts, &self.pal);
        let bottom = if wide { y + hd } else { by + hb };

        // ---- ярлык пика и список «кто грузил» — поверх всего
        if let Some((lx, ly, lw, lh, label, at, _)) = peak_pill {
            let hot = self.hit(lx, ly, lw, lh, Hit::MeterPeak);
            let r = (lh / 2) as f32;
            if hot || self.meter_peak {
                c.glow(lx, ly, lw, lh, r, p(8), alpha(self.pal.accent, 0x40));
            }
            c.round_rect(lx, ly, lw, lh, r, self.pal.track);
            c.round_stroke(lx, ly, lw, lh, r, 1.0, alpha(self.pal.accent, 0x80));
            text(c, &label, self.fonts.num, lx + p(10), ly + (lh - mask_of(&label, self.fonts.num, 4000).h) / 2, self.pal.accent);
            // треугольник «раскрыть»
            let (tx, tcy) = ((lx + lw - p(14)) as f32, (ly + lh / 2) as f32);
            let d = p(4) as f32;
            let tri = if self.meter_peak { [(tx - d, tcy + d / 2.0), (tx + d, tcy + d / 2.0), (tx, tcy - d / 2.0)] } else { [(tx - d, tcy - d / 2.0), (tx + d, tcy - d / 2.0), (tx, tcy + d / 2.0)] };
            c.poly(&tri, self.pal.accent);
            if self.meter_peak {
                self.peak_list(c, lx + lw / 2, ly + lh + p(6), k, at, seg);
            }
        }
        self.marks.extend(mk);
        bottom
    }

    /// Линия графика с заливкой и свечением. Возвращает, где по x лежит точка номер i.
    fn chart(&self, c: &mut Canvas, (x, y, w, h): (i32, i32, i32, i32), tr: &Track, max: f32, col: u32, main: bool) -> impl Fn(usize) -> i32 {
        let n = crate::sensors::HISTORY;
        let len = tr.vals.len();
        let start = n.saturating_sub(len);
        let step = (w - 1) as f32 / (n - 1) as f32;
        let xs = move |i: usize| x + ((start + i) as f32 * step).round() as i32;
        let yv = |v: f32| y + h - ((v / max).clamp(0.0, 1.0) * (h - 4) as f32).round() as i32 - 2;
        let at = |col: i32| -> Option<f32> {
            let t = (col - x) as f32 / step - start as f32;
            if t < 0.0 {
                return None;
            }
            let i = t.floor() as usize;
            let k = t - i as f32;
            let a = tr.vals[i.min(len - 1)];
            let b = tr.vals[(i + 1).min(len - 1)];
            Some(a + (b - a) * k)
        };
        let fill = alpha(col, 0x1A);
        let halo = alpha(col, 0x2E);
        let mut prev: Option<i32> = None;
        for cx in x..x + w {
            let Some(v) = at(cx) else { continue };
            let yy = yv(v);
            if main {
                c.fill_rect(cx, yy, 1, y + h - yy, fill);
            }
            let (top, bot) = match prev {
                Some(p) => (p.min(yy), p.max(yy)),
                None => (yy, yy),
            };
            if main {
                c.fill_rect(cx, top - 3, 1, bot - top + 6, halo);
            }
            let t = if main { 2 } else { 1 };
            c.fill_rect(cx, top - t / 2 - 1, 1, bot - top + t + 1, col);
            prev = Some(yy);
        }
        xs
    }

    /// Всплывающий список у пика: кто больше всех ел в тот момент.
    fn peak_list(&mut self, c: &mut Canvas, cx: i32, y: i32, k: u8, at: u64, seg: usize) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(12);
        let w = p(260);
        let tops = crate::fleas::tops_near(at);
        let rows: Vec<(String, String, f32)> = match &tops {
            None => Vec::new(),
            Some(t) => match k {
                1 => t.mem.iter().map(|(n, v)| (n.clone(), fmt_bytes(*v), *v as f32)).collect(),
                2 | 3 => t.gpu.iter().map(|(n, v)| (n.clone(), format!("{v:.0}%"), *v)).collect(),
                4 => t.net.iter().map(|(n, v)| (n.clone(), format!("{v} соед."), *v as f32)).collect(),
                _ => t.cpu.iter().map(|(n, v)| (n.clone(), format!("{v:.0}%"), *v)).collect(),
            },
        };
        let title = match k {
            1 => "Кто занимал память",
            2 | 3 => "Кто грузил видеокарту",
            4 => "У кого больше соединений",
            _ => "Кто грузил процессор",
        };
        let title = format!("{title} в {}", clock(tops.as_ref().map_or(at, |t| t.at), seg < 2));
        let row_h = p(36);
        let body = if rows.is_empty() { p(40) } else { rows.len() as i32 * row_h };
        let h = pad + p(20) + body + pad;
        let x = (cx - w / 2).clamp(self.p(SIDE) + p(8), c.w - w - p(8));
        // поверх всего: клики внутри никуда не проходят
        self.hit(x, y, w, h, Hit::TourBlock);
        let r = p(14) as f32;
        c.glow(x, y, w, h, r, p(14), alpha(self.pal.accent, 0x26));
        c.round_rect(x, y, w, h, r, self.pal.track);
        c.round_stroke(x, y, w, h, r, 1.0, alpha(self.pal.accent, 0x66));
        text(c, &title, self.fonts.small, x + pad, y + pad, self.pal.sub);
        let mut yy = y + pad + p(24);
        if rows.is_empty() {
            text_w(c, "Котик тогда не смотрел программы", self.fonts.small, x + pad, yy, w - 2 * pad, self.pal.sub);
        }
        let top = rows.first().map_or(1.0, |r| r.2.max(0.001));
        for (name, val, v) in &rows {
            let vw = text_r(c, val, self.fonts.num, x + w - pad, yy, self.pal.accent);
            text_w(c, name, self.fonts.bold, x + pad, yy - p(1), w - 2 * pad - vw - p(10), self.pal.text);
            bar(c, x + pad, yy + p(20), w - 2 * pad, p(3), v / top, self.pal.accent, self.pal.border);
            yy += row_h;
        }
    }
}
