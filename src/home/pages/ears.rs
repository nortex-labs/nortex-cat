//! Уши: динамики, микрофоны, громкость программ.

use crate::home::*;
use super::meter::alpha;

impl Home {
    /// Микрофоны открыты и индикаторы живут, только пока страница «Уши» на экране.
    pub(in crate::home) fn sync_ears(&mut self) {
        let want = self.page == Page::Ears && !self.hwnd.is_null() && unsafe { IsIconic(self.hwnd) } == 0;
        if want && self.ears.is_none() {
            self.ears = Ears::new(self.p(24));
            self.ev = self.ears.as_ref().map(|e| e.view.clone()).unwrap_or_default();
            self.ear_tick = 0;
            unsafe { SetTimer(self.hwnd, T_EARS, EARS_MS, None) };
        } else if !want && self.ears.is_some() {
            self.ears = None;
            self.drag = None;
            unsafe { KillTimer(self.hwnd, T_EARS) };
        }
    }

    pub(in crate::home) fn ears_tick(&mut self) {
        let Some(e) = &mut self.ears else { return };
        self.ear_tick = self.ear_tick.wrapping_add(1);
        // раз в секунду — новые устройства и программы (пока тащишь ползунок, строки не двигаем)
        let full = self.ear_tick.is_multiple_of(1000 / EARS_MS) && self.drag.is_none();
        if full {
            e.refresh();
        }
        e.poll();
        // перерисовка, только если полоски сдвинулись хотя бы на процент: в тишине окно не трудится
        let v = &e.view;
        let sig: Vec<u8> = v
            .outs
            .iter()
            .chain(v.ins.iter())
            .map(|d| d.level)
            .chain(v.apps.iter().map(|a| a.level))
            .map(|l| (loud(l) * 100.0) as u8)
            .collect();
        if full || sig != self.ear_sig {
            self.ear_sig = sig;
            self.ev = e.view.clone();
            self.invalidate();
        }
    }

    /// Тащат ползунок: громкость по положению мыши.
    pub(in crate::home) fn slide(&mut self, x: i32) {
        let Some(v) = self.drag else { return };
        let Some(&(_, tx, tw)) = self.tracks.iter().find(|t| t.0 == v) else { return };
        let val = ((x - tx) as f32 / tw.max(1) as f32).clamp(0.0, 1.0);
        if let Some(e) = &mut self.ears {
            e.set_volume(v, (val * 100.0).round() / 100.0);
            self.ev = e.view.clone();
        }
        self.invalidate();
    }

    /// Ползунок громкости; `cy` — середина дорожки.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::home) fn slider(&mut self, c: &mut Canvas, x: i32, cy: i32, w: i32, v: Vol, value: f32, muted: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let k = p(9);
        let hot = self.hit(x - k, cy - p(14), w + 2 * k, p(28), Hit::Slider(v)) || self.drag == Some(v);
        self.tracks.push((v, x, w));
        let col = if muted { self.pal.sub } else { self.pal.accent };
        bar(c, x, cy - p(3), w, p(6), value, col, self.pal.track);
        let kx = (x + (w as f32 * value.clamp(0.0, 1.0)).round() as i32) as f32;
        let r = if hot { p(9) } else { p(8) } as f32;
        c.ellipse(kx, cy as f32, r, r, col);
        c.ellipse(kx, cy as f32, r - p(3) as f32, r - p(3) as f32, self.pal.card);
    }

    /// Кнопка «без звука»: динамик или микрофон, красная, когда звук выключен.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::home) fn mute_btn(&mut self, c: &mut Canvas, x: i32, y: i32, s: i32, v: Vol, muted: bool, mic: bool) {
        let hot = self.hit(x, y, s, s, Hit::Mute(v));
        let r = self.p(8) as f32;
        if muted {
            c.round_rect(x, y, s, s, r, (self.pal.bad & 0x00FF_FFFF) | 0x2E00_0000);
        } else if hot {
            c.round_rect(x, y, s, s, r, self.pal.hover);
        }
        let glyph = match (mic, muted) {
            (true, _) => "\u{E720}",
            (false, true) => "\u{E74F}",
            (false, false) => "\u{E767}",
        };
        text_c(c, glyph, self.fonts.icon, x + s / 2, y + s / 2, if muted { self.pal.bad } else { self.pal.text });
    }

    /// Индикатор из 12 делений: зелёный цвет вкладки, верх — жёлтый и красный.
    fn vu(&self, c: &mut Canvas, x: i32, cy: i32, w: i32, level: f32, dim: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let n = 12;
        let g = p(3);
        let bw = ((w - g * (n - 1)) / n).max(1);
        let h = p(14);
        let lit = (loud(level) * n as f32).round() as i32;
        for k in 0..n {
            let bx = x + k * (bw + g);
            let col = if k < lit && !dim {
                if k >= 11 {
                    self.pal.bad
                } else if k >= 9 {
                    self.pal.warn
                } else {
                    self.pal.accent
                }
            } else {
                self.pal.track
            };
            if k < lit && !dim && k == lit - 1 {
                c.glow(bx, cy - h / 2, bw, h, p(3) as f32, p(5), alpha(col, 0x55));
            }
            c.round_rect(bx, cy - h / 2, bw, h, p(3) as f32, col);
        }
    }

    /// Строка громкости: «без звука», название, индикатор, ползунок, число.
    #[allow(clippy::too_many_arguments)]
    fn vol_row(&mut self, c: &mut Canvas, x: i32, cy: i32, w: i32, name: &str, icon: Option<Rc<Img>>, level: f32, v: Vol, value: f32, muted: bool, mic: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let bs = p(32);
        self.mute_btn(c, x, cy - bs / 2, bs, v, muted, mic);
        let mut nx = x + bs + p(12);
        if let Some(img) = icon {
            c.image(&img, nx, cy - img.h / 2);
            nx += p(24) + p(8);
        }
        let nw = x + bs + p(12) + p(170) - nx;
        let m = mask_of(name, self.fonts.bold, nw);
        c.mask(&m, nx, cy - m.h / 2, if muted { self.pal.sub } else { self.pal.text });
        let vx = x + bs + p(12) + p(170) + p(12);
        let narrow = w < p(560);
        let vw = if narrow { 0 } else { p(120) };
        if !narrow {
            self.vu(c, vx, cy, vw, level, muted);
        }
        let right = x + w;
        let label = if muted { "выкл".to_string() } else { format!("{:.0}", value * 100.0) };
        text_r(c, &label, self.fonts.num, right, cy - p(8), if muted { self.pal.sub } else { self.pal.text });
        let sx = vx + vw + if narrow { 0 } else { p(18) };
        self.slider(c, sx, cy, right - p(46) - sx, v, value, muted);
    }

    /// Строка «Звук идёт в» / «Тебя слышит»: устройства кнопками. Возвращает высоту строки.
    #[allow(clippy::too_many_arguments)]
    fn dev_chips(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, label: &str, list: &[audio::Dev], mic: bool, draw: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let lw = p(150);
        let (cx0, cw) = (x + lw, w - lw);
        let ch = p(32);
        let mut cx = cx0;
        let mut cy = y + p(10);
        let mut places = Vec::new();
        for (i, d) in list.iter().enumerate() {
            let name = if d.calls { format!("{} · звонки", d.name) } else { d.name.clone() };
            let tw = mask_of(&name, self.fonts.small, p(260)).w;
            let bw = tw + p(24) + if mic { p(14) } else { 0 };
            if cx > cx0 && cx + bw > cx0 + cw {
                cx = cx0;
                cy += ch + p(6);
            }
            places.push((i, cx, cy, bw, name));
            cx += bw + p(6);
        }
        let h = (cy + ch + p(10) - y).max(p(52));
        if !draw {
            return h;
        }
        text(c, label, self.fonts.body, x, y + h / 2 - p(9), self.pal.sub);
        if list.is_empty() {
            text(c, if mic { "микрофонов не нашлось" } else { "колонок и наушников не нашлось" }, self.fonts.small, cx0, y + h / 2 - p(8), self.pal.sub);
        }
        for (i, bx, by, bw, name) in places {
            let d = &list[i];
            let what = if mic { Hit::InDev(i) } else { Hit::OutDev(i) };
            let hot = self.hit(bx, by, bw, ch, what);
            let r = p(10) as f32;
            if d.default {
                c.glow(bx, by, bw, ch, r, p(8), alpha(self.pal.accent, 0x26));
                c.round_rect(bx, by, bw, ch, r, alpha(self.pal.accent, 0x1A));
                c.round_stroke(bx, by, bw, ch, r, 1.0, alpha(self.pal.accent, 0x8C));
            } else {
                if hot {
                    c.round_rect(bx, by, bw, ch, r, self.pal.hover);
                }
                c.round_stroke(bx, by, bw, ch, r, 1.0, if hot { alpha(self.pal.accent, 0x80) } else { self.pal.border });
            }
            let mut tx = bx + p(12);
            if mic {
                // огонёк: горит, когда микрофон тебя слышит
                let l = loud(d.level);
                let (dx, dy) = ((bx + p(14)) as f32, (by + ch / 2) as f32);
                c.ellipse(dx, dy, p(4) as f32, p(4) as f32, self.pal.track);
                if l > 0.05 {
                    c.ellipse(dx, dy, p(4) as f32, p(4) as f32, alpha(self.pal.accent, (60.0 + 195.0 * l) as u32));
                }
                tx += p(12);
            }
            let m = mask_of(&name, self.fonts.small, p(260));
            c.mask(&m, tx, by + (ch - m.h) / 2, if d.default { self.pal.text } else { self.pal.sub });
        }
        h
    }

    pub(in crate::home) fn ears_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Уши", "Куда идёт звук, кто тебя слышит и кто сколько шумит");
        let v = self.ev.clone();
        if !v.ok {
            let msg = if self.ears.is_none() && !self.hwnd.is_null() { "Windows не показывает звуковые устройства" } else { "Котик прислушивается…" };
            text(c, msg, self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        }
        let gap = p(12);
        let pad = p(18);
        let inner = cw - 2 * pad;
        let row = p(52);

        // ---- устройства и общая громкость
        let h_out = self.dev_chips(c, 0, 0, inner, "Звук идёт в", &v.outs, false, false);
        let h_in = self.dev_chips(c, 0, 0, inner, "Тебя слышит", &v.ins, true, false);
        let vols = v.out_vol.is_some() as i32 + v.in_vol.is_some() as i32;
        let h1 = h_out + h_in + vols * row + p(4);
        card(c, &self.pal, x0, y, cw, h1, dpi);
        let mut ry = y;
        self.dev_chips(c, x0 + pad, ry, inner, "Звук идёт в", &v.outs, false, true);
        ry += h_out;
        c.fill_rect(x0 + pad, ry, inner, 1, self.pal.border);
        self.dev_chips(c, x0 + pad, ry, inner, "Тебя слышит", &v.ins, true, true);
        ry += h_in;
        let out_dev = v.outs.iter().find(|d| d.default).cloned();
        let in_dev = v.ins.iter().find(|d| d.default).cloned();
        if let Some((val, muted)) = v.out_vol {
            c.fill_rect(x0 + pad, ry, inner, 1, self.pal.border);
            let (name, lv) = out_dev.map_or(("Звук".to_string(), 0.0), |d| (d.name, d.level));
            self.vol_row(c, x0 + pad, ry + row / 2, inner, &name, None, lv, Vol::Out, val, muted, false);
            ry += row;
        }
        if let Some((val, muted)) = v.in_vol {
            c.fill_rect(x0 + pad, ry, inner, 1, self.pal.border);
            let (name, lv) = in_dev.map_or(("Микрофон".to_string(), 0.0), |d| (d.name, d.level));
            self.vol_row(c, x0 + pad, ry + row / 2, inner, &name, None, lv, Vol::In, val, muted, true);
        }
        y += h1 + gap;

        // ---- микшер
        let n = v.apps.len() as i32;
        let hm = p(14) + p(30) + n.max(1) * row + p(4);
        card(c, &self.pal, x0, y, cw, hm, dpi);
        text(c, "Микшер", self.fonts.bold, x0 + pad, y + p(14), self.pal.text);
        text_r(c, "программы со звуком", self.fonts.small, x0 + cw - pad, y + p(15), self.pal.sub);
        if n == 0 {
            text(c, "Сейчас тихо. Включи музыку или видео — программа появится здесь", self.fonts.small, x0 + pad, y + p(44) + row / 2 - p(8), self.pal.sub);
        }
        for (i, a) in v.apps.iter().enumerate() {
            let ry = y + p(44) + i as i32 * row;
            c.fill_rect(x0 + pad, ry, inner, 1, self.pal.border);
            let icon = if a.system { self.icons.get("ears").map(clone_img).map(Rc::new) } else { a.icon.clone() };
            self.vol_row(c, x0 + pad, ry + row / 2, inner, &a.name, icon, a.level, Vol::App(i), a.volume, a.muted, false);
        }
        y += hm + p(10);

        // ---- пояснение и кнопки Windows
        if v.mic_blocked {
            let h = para(c, "Windows не даёт программам слушать микрофон, поэтому огоньки не горят.", self.fonts.small, x0, y, cw - p(200), self.pal.warn);
            self.button(c, x0 + cw - p(190), y - p(4), p(190), p(30), "Открыть настройки", false, Hit::Settings("ms-settings:privacy-microphone"));
            y += h.max(p(26)) + p(8);
        } else {
            y += para(
                c,
                "Скажи что-нибудь — огонёк покажет, какой микрофон тебя слышит. Пока страница открыта, Windows показывает значок микрофона: котик слушает, но ничего не записывает.",
                self.fonts.small,
                x0,
                y,
                cw,
                alpha(self.pal.sub, 0xCC),
            );
        }
        y += p(10);
        let b1 = mask_of("Параметры звука Windows", self.fonts.body, 4000).w + p(32);
        let b2 = mask_of("Звук программ в Windows", self.fonts.body, 4000).w + p(32);
        self.button(c, x0, y, b1, p(34), "Параметры звука Windows", false, Hit::Settings("ms-settings:sound"));
        self.button(c, x0 + b1 + p(8), y, b2, p(34), "Звук программ в Windows", false, Hit::Settings("ms-settings:apps-volume"));
        y + p(34)
    }
}
