//! Мурометр: процессор, память, видеокарты, диски, сеть, батарея.

use crate::home::*;

impl Home {
    pub(in crate::home) fn meter(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Мурометр", "Что происходит с компьютером. Цифры обновляются каждую секунду.");
        if !self.ready {
            text(c, "Котик меряет…", self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        }
        let (pal, f) = (&self.pal, &self.fonts);
        let s = &self.snap;
        let gap = p(14);
        let w2 = (cw - gap) / 2;
        let pad = p(16);
        // где что — для подсказки «?»
        let mut mk: Vec<(&'static str, i32, i32, i32, i32)> = Vec::new();

        // процессор
        let hc = p(160);
        card(c, pal, x0, y, w2, hc, self.dpi);
        mk.push(("cpu", x0, y, w2, hc));
        text(c, "Процессор", f.head, x0 + pad, y + pad, pal.sub);
        if let Some(m) = s.cpu_mhz {
            text_r(c, &fmt_mhz(m), f.small, x0 + w2 - pad, y + pad, pal.sub);
        }
        let col = level_color(pal, s.cpu, 70.0, 90.0, pal.text);
        let (bw, _) = text(c, &format!("{:.0}%", s.cpu), f.big, x0 + pad, y + p(36), col);
        let sx = x0 + pad + bw.max(p(70)) + p(14);
        spark(c, sx, y + p(42), x0 + w2 - pad - sx, p(36), &self.hist.cpu, 100.0, pal.accent, true);
        let n = s.cores.len() as i32;
        if n > 0 {
            let (ax, aw, ay, ah) = (x0 + pad, w2 - 2 * pad, y + p(94), p(30));
            let g = p(3);
            let cwid = ((aw - g * (n - 1)) / n).max(1);
            for (i, v) in s.cores.iter().enumerate() {
                let cx = ax + i as i32 * (cwid + g);
                c.round_rect(cx, ay, cwid, ah, p(2) as f32, pal.track);
                let fh = (ah as f32 * v / 100.0).round() as i32;
                if fh > 0 {
                    c.round_rect(cx, ay + ah - fh, cwid, fh, p(2) as f32, level_color(pal, *v, 85.0, 97.0, pal.accent));
                }
            }
            text(c, &format!("{} потоков", n), f.small, ax, ay + ah + p(6), pal.sub);
        }

        // память
        let x1 = x0 + w2 + gap;
        card(c, pal, x1, y, w2, hc, self.dpi);
        mk.push(("mem", x1, y, w2, hc));
        text(c, "Память", f.head, x1 + pad, y + pad, pal.sub);
        text_r(c, &format!("всего {}", fmt_bytes(s.ram_total)), f.small, x1 + w2 - pad, y + pad, pal.sub);
        let pct = s.ram_pct();
        let col = level_color(pal, pct, 80.0, 92.0, pal.text);
        let (bw, _) = text(c, &format!("{:.0}%", pct), f.big, x1 + pad, y + p(36), col);
        let sx = x1 + pad + bw.max(p(70)) + p(14);
        spark(c, sx, y + p(42), x1 + w2 - pad - sx, p(36), &self.hist.ram, 100.0, pal.accent, true);
        bar(c, x1 + pad, y + p(100), w2 - 2 * pad, p(8), pct / 100.0, level_color(pal, pct, 80.0, 92.0, pal.accent), pal.track);
        let free = s.ram_total.saturating_sub(s.ram_used);
        text(
            c,
            &format!("занято {} · свободно {}", fmt_bytes(s.ram_used), fmt_bytes(free)),
            f.small,
            x1 + pad,
            y + p(118),
            pal.sub,
        );
        y += hc + gap;

        // видеокарты
        let rows = s.gpus.len().max(1) as i32;
        let hg = p(48) + rows * p(52);
        card(c, pal, x0, y, cw, hg, self.dpi);
        mk.push(("gpu", x0, y, cw, hg));
        text(c, "Видеокарты", f.head, x0 + pad, y + pad, pal.sub);
        if s.gpus.is_empty() {
            text(c, "Windows не рассказала о видеокартах", f.body, x0 + pad, y + p(48), pal.sub);
        }
        for (i, g) in s.gpus.iter().enumerate() {
            let ry = y + p(46) + i as i32 * p(52);
            if i > 0 {
                c.fill_rect(x0 + pad, ry - p(6), cw - 2 * pad, 1, pal.border);
            }
            text(c, &short_gpu_name(&g.name), f.bold, x0 + pad, ry + p(2), pal.text);
            let kind = if g.nvidia || g.vram_total >= 1 << 30 { "дискретная" } else { "встроенная" };
            text(c, kind, f.small, x0 + pad, ry + p(22), pal.sub);
            let sx = x0 + pad + p(170);
            let right = x0 + cw - pad;
            let vram = if g.vram_total > 0 {
                format!("{} из {}", fmt_bytes(g.vram_used), fmt_bytes(g.vram_total))
            } else {
                fmt_bytes(g.vram_used)
            };
            // справа у NVIDIA — температура или «спит»: не наезжать на неё
            let reserve = if g.nvidia { p(130) } else { 0 };
            let vw = mask_of(&vram, f.body, 4000).w.max(mask_of("видеопамять", f.small, 4000).w);
            // узкое окно — без графика, цифры ближе
            let wide = sx + p(230) + vw + reserve + p(12) <= right;
            let (lx, vx) = if wide { (sx + p(156), sx + p(230)) } else { (sx, sx + p(74)) };
            if wide {
                if let Some(hh) = self.hist.gpu.get(&g.luid) {
                    spark(c, sx, ry + p(4), p(140), p(34), hh, 100.0, pal.accent, true);
                }
            }
            let col = level_color(pal, g.load, 80.0, 95.0, pal.text);
            text(c, &format!("{:.0}%", g.load), f.mid, lx, ry + p(6), col);
            text(c, "видеопамять", f.small, vx, ry + p(2), pal.sub);
            text_w(c, &vram, f.body, vx, ry + p(20), (right - reserve - vx).max(p(60)), pal.text);
            if g.nvidia {
                match g.temp {
                    Some(t) => {
                        text_r(c, &format!("{:.0} °C", t), f.mid, right, ry + p(2), level_color(pal, t, 80.0, 87.0, pal.text));
                        if let Some(pw) = g.power {
                            text_r(c, &format!("{:.0} Вт", pw), f.small, right, ry + p(30), pal.sub);
                        }
                    }
                    None => {
                        text_r(c, "спит", f.bold, right, ry + p(2), pal.sub);
                        text_r(c, "бережём батарею", f.small, right, ry + p(22), pal.sub);
                    }
                }
            }
        }
        y += hg + gap;

        // диски и сеть
        let nd = s.disks.len().max(1) as i32;
        let hd = (p(48) + nd * p(48) + p(26)).max(p(168));
        card(c, pal, x0, y, w2, hd, self.dpi);
        mk.push(("disk", x0, y, w2, hd));
        text(c, "Диски", f.head, x0 + pad, y + pad, pal.sub);
        for (i, d) in s.disks.iter().enumerate() {
            let ry = y + p(44) + i as i32 * p(48);
            let name = if !d.label.is_empty() {
                d.label.clone()
            } else if d.removable {
                "флешка".into()
            } else {
                String::new()
            };
            let (rw, _) = text(c, &d.root, f.bold, x0 + pad, ry, pal.text);
            if !name.is_empty() {
                text(c, &name, f.small, x0 + pad + rw + p(8), ry + p(2), pal.sub);
            }
            text_r(c, &format!("свободно {} из {}", fmt_bytes(d.free), fmt_bytes(d.total)), f.small, x0 + w2 - pad, ry + p(2), pal.sub);
            let used = 100.0 - d.free as f32 * 100.0 / d.total as f32;
            bar(c, x0 + pad, ry + p(24), w2 - 2 * pad, p(8), used / 100.0, level_color(pal, used, 85.0, 95.0, pal.accent), pal.track);
        }
        text(
            c,
            &format!("чтение {} · запись {} · занят {:.0}%", fmt_rate(s.disk_read), fmt_rate(s.disk_write), s.disk_active),
            f.small,
            x0 + pad,
            y + hd - pad - p(14),
            pal.sub,
        );
        card(c, pal, x1, y, w2, hd, self.dpi);
        mk.push(("net", x1, y, w2, hd));
        text(c, "Сеть", f.head, x1 + pad, y + pad, pal.sub);
        let (dw, dh) = text(c, &format!("↓ {}", fmt_rate(s.net_down)), f.mid, x1 + pad, y + p(38), pal.text);
        text(c, "загрузка", f.small, x1 + pad + dw + p(8), y + p(38) + dh - p(20), pal.sub);
        let (uw, uh) = text(c, &format!("↑ {}", fmt_rate(s.net_up)), f.bold, x1 + pad, y + p(72), pal.sub);
        text(c, "отдача", f.small, x1 + pad + uw + p(8), y + p(72) + uh - p(17), pal.sub);
        let max = self.hist.down.iter().chain(self.hist.up.iter()).fold(64.0 * 1024.0, |m: f32, v| m.max(*v));
        let (gy, gh) = (y + p(100), hd - p(100) - pad);
        spark(c, x1 + pad, gy, w2 - 2 * pad, gh, &self.hist.up, max, pal.sub, false);
        spark(c, x1 + pad, gy, w2 - 2 * pad, gh, &self.hist.down, max, pal.accent, true);
        y += hd + gap;

        // батарея и компьютер
        let hb = p(150);
        card(c, pal, x0, y, w2, hb, self.dpi);
        mk.push(("bat", x0, y, w2, hb));
        text(c, "Батарея", f.head, x0 + pad, y + pad, pal.sub);
        match &s.battery {
            None => {
                text(c, "Батареи нет, компьютер работает от сети", f.body, x0 + pad, y + p(44), pal.sub);
            }
            Some(b) => {
                let low = if b.on_ac { 0.0 } else { 100.0 - b.percent as f32 };
                let col = level_color(pal, low, 70.0, 85.0, pal.text);
                let (bw, _) = text(c, &format!("{}%", b.percent), f.big, x0 + pad, y + p(36), col);
                let tx = x0 + pad + bw + p(16);
                let state = if b.charging {
                    "Заряжается"
                } else if b.on_ac {
                    "От сети"
                } else {
                    "От батареи"
                };
                text(c, state, f.bold, tx, y + p(42), pal.text);
                let mut detail = Vec::new();
                if let Some(r) = b.rate_w.filter(|r| r.abs() >= 0.1) {
                    detail.push(format!("{}{:.1} Вт", if r > 0.0 { "+" } else { "−" }, r.abs()).replace('.', ","));
                }
                if let Some(sl) = b.secs_left {
                    detail.push(format!("осталось {}", fmt_uptime(sl)));
                }
                if detail.is_empty() && b.on_ac && !b.charging {
                    detail.push("заряжена".into());
                }
                text(c, &detail.join(" · "), f.small, tx, y + p(62), pal.sub);
                let bc = if col == pal.text { pal.accent } else { col };
                bar(c, x0 + pad, y + p(96), w2 - 2 * pad, p(8), b.percent as f32 / 100.0, bc, pal.track);
                if let Some(hl) = b.health {
                    let note = format!("износ: держит {:.0}% от новой ёмкости", hl);
                    text(c, &note, f.small, x0 + pad, y + p(116), if hl < 75.0 { pal.warn } else { pal.sub });
                }
            }
        }
        card(c, pal, x1, y, w2, hb, self.dpi);
        mk.push(("pc", x1, y, w2, hb));
        text(c, "Компьютер", f.head, x1 + pad, y + pad, pal.sub);
        text(c, "температура ноутбука", f.small, x1 + pad, y + p(42), pal.sub);
        match s.temp {
            Some(t) => {
                text(c, &format!("{:.0} °C", t), f.mid, x1 + pad, y + p(58), level_color(pal, t, 80.0, 90.0, pal.text));
            }
            None => {
                text(c, "Windows не сообщает", f.body, x1 + pad, y + p(62), pal.sub);
            }
        }
        text(c, "без перезагрузки", f.small, x1 + pad, y + p(96), pal.sub);
        let up_col = level_color(pal, s.uptime as f32, 7.0 * 86400.0, 14.0 * 86400.0, pal.text);
        text(c, &fmt_uptime(s.uptime), f.mid, x1 + pad, y + p(112), up_col);
        self.marks.extend(mk);
        y + hb
    }
}
