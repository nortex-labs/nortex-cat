//! Уши: динамики, микрофоны, громкость программ.

use crate::home::*;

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

    /// Строка устройства: кружок «основное», название, живой уровень.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::home) fn dev_row(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, d: &audio::Dev, what: Hit, mic: bool) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let h = p(58);
        let hot = self.hit(x, y, w, h, what);
        let r = p(10) as f32;
        if d.default {
            c.round_rect(x, y, w, h, r, self.pal.accent_soft);
        } else if hot {
            c.round_rect(x, y, w, h, r, self.pal.hover);
        }
        let (cx, cy) = ((x + p(20)) as f32, (y + p(20)) as f32);
        let rr = p(8) as f32;
        if d.default {
            c.ellipse(cx, cy, rr, rr, self.pal.accent);
            c.ellipse(cx, cy, p(3) as f32, p(3) as f32, self.pal.on_accent);
        } else {
            c.ellipse(cx, cy, rr, rr, self.pal.sub);
            c.ellipse(cx, cy, rr - p(2) as f32, rr - p(2) as f32, self.pal.card);
            if hot {
                c.ellipse(cx, cy, rr - p(2) as f32, rr - p(2) as f32, self.pal.hover);
            }
        }
        let tx = x + p(38);
        let tw = w - p(38) - p(12);
        let (_, nh) = text_w(c, &d.name, self.fonts.bold, tx, y + p(10), tw, self.pal.text);
        let mut sub = d.sub.clone();
        if d.calls {
            sub = if sub.is_empty() { "для звонков".into() } else { format!("{sub} · для звонков") };
        }
        if !sub.is_empty() {
            text_w(c, &sub, self.fonts.small, tx, y + p(10) + nh, tw, self.pal.sub);
        }
        let on = d.level > 0.003;
        let col = if on { self.pal.accent } else { self.pal.border };
        let track = if mic { self.pal.track } else { (self.pal.track & 0x00FF_FFFF) | 0x9900_0000 };
        bar(c, tx, y + h - p(11), tw, p(4), loud(d.level), col, track);
    }

    /// Карточка устройств. Возвращает её высоту.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::home) fn dev_card(&mut self, c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, mic: bool, v: &audio::View) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        card(c, &self.pal, x, y, w, h, self.dpi);
        let (title, empty) = if mic {
            ("Тебя слышит", "Микрофонов не нашлось")
        } else {
            ("Звук идёт в", "Колонок и наушников не нашлось")
        };
        text(c, title, self.fonts.head, x + pad, y + pad, self.pal.sub);
        let list = if mic { &v.ins } else { &v.outs };
        if list.is_empty() {
            text(c, empty, self.fonts.body, x + pad, y + p(48), self.pal.sub);
        }
        for (i, d) in list.iter().enumerate() {
            let hit = if mic { Hit::InDev(i) } else { Hit::OutDev(i) };
            self.dev_row(c, x + p(6), y + p(40) + i as i32 * p(60), w - p(12), d, hit, mic);
        }
        let (vol, which) = if mic { (v.in_vol, Vol::In) } else { (v.out_vol, Vol::Out) };
        if let Some((val, muted)) = vol {
            let ry = y + h - p(52);
            c.fill_rect(x + pad, ry, w - 2 * pad, 1, self.pal.border);
            let bs = p(32);
            let by = ry + p(10);
            self.mute_btn(c, x + p(10), by, bs, which, muted, mic);
            let sx = x + p(10) + bs + p(14);
            let right = x + w - pad;
            let pw = p(40);
            self.slider(c, sx, by + bs / 2, right - pw - sx - p(10), which, val, muted);
            let label = if muted { "выкл".to_string() } else { format!("{:.0}", val * 100.0) };
            text_r(c, &label, self.fonts.bold, right, by + p(6), if muted { self.pal.sub } else { self.pal.text });
        }
    }

    pub(in crate::home) fn ears_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Уши", "Куда идёт звук, какой микрофон тебя слышит и кто сколько шумит.");
        let v = self.ev.clone();
        if !v.ok {
            let msg = if self.ears.is_none() && !self.hwnd.is_null() { "Windows не показывает звуковые устройства" } else { "Котик прислушивается…" };
            text(c, msg, self.fonts.body, x0, y, self.pal.sub);
            return y + p(20);
        }
        let gap = p(14);
        let pad = p(16);
        let w2 = (cw - gap) / 2;

        // устройства: вывод слева, микрофоны справа, одной высоты
        let rows = v.outs.len().max(v.ins.len()).max(1) as i32;
        let has_vol = v.out_vol.is_some() || v.in_vol.is_some();
        let hd = p(44) + rows * p(60) + if has_vol { p(56) } else { p(8) };
        self.dev_card(c, x0, y, w2, hd, false, &v);
        self.dev_card(c, x0 + w2 + gap, y, w2, hd, true, &v);
        y += hd + p(10);
        if v.mic_blocked {
            let h = para(
                c,
                "Windows не даёт программам слушать микрофон, поэтому полоски стоят на месте.",
                self.fonts.small,
                x0,
                y,
                cw - p(200),
                self.pal.warn,
            );
            self.button(c, x0 + cw - p(190), y - p(4), p(190), p(30), "Открыть настройки", false, Hit::Settings("ms-settings:privacy-microphone"));
            y += h.max(p(26)) + p(8);
        } else {
            y += para(
                c,
                "Скажи что-нибудь — полоска покажет, какой микрофон тебя слышит. Пока открыта эта страница, Windows показывает значок микрофона: котик слушает, но ничего не записывает.",
                self.fonts.small,
                x0,
                y,
                cw,
                self.pal.sub,
            );
        }
        y += gap;

        // микшер
        let n = v.apps.len() as i32;
        let row = p(52);
        let hm = p(48) + n.max(1) * row + p(6);
        card(c, &self.pal, x0, y, cw, hm, self.dpi);
        text(c, "Микшер", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        text_r(c, "программы, которые играют звук", self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        if n == 0 {
            text(c, "Сейчас тихо. Включи музыку или видео — программа появится здесь.", self.fonts.body, x0 + pad, y + p(50), self.pal.sub);
        }
        let right = x0 + cw - pad;
        for (i, a) in v.apps.iter().enumerate() {
            let ry = y + p(44) + i as i32 * row;
            if i > 0 {
                c.fill_rect(x0 + pad, ry, cw - 2 * pad, 1, self.pal.border);
            }
            let cy = ry + row / 2;
            let is = p(24);
            let icon = if a.system { self.icons.get("ears").map(clone_img).map(Rc::new) } else { a.icon.clone() };
            match icon {
                Some(img) => c.image(&img, x0 + pad + (is - img.w) / 2, cy - img.h / 2),
                None => {
                    let r = is as f32 / 2.0;
                    c.ellipse((x0 + pad) as f32 + r, cy as f32, r, r, self.pal.track);
                    let first: String = a.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    text_c(c, &first, self.fonts.bold, x0 + pad + is / 2, cy, self.pal.text);
                }
            }
            let nx = x0 + pad + is + p(12);
            let nw = p(190);
            let m = mask_of(&a.name, self.fonts.bold, nw);
            let col = if a.level > 0.003 && !a.muted { self.pal.text } else { self.pal.sub };
            c.mask(&m, nx, cy - m.h / 2 - p(3), col);
            // живой уровень под названием
            bar(c, nx, cy + m.h / 2 + p(1), p(80), p(3), loud(a.level), self.pal.accent, self.pal.track);
            let bs = p(32);
            self.mute_btn(c, right - bs + p(6), cy - bs / 2, bs, Vol::App(i), a.muted, false);
            let pr = right - bs - p(4);
            let label = if a.muted { "выкл".to_string() } else { format!("{:.0}", a.volume * 100.0) };
            text_r(c, &label, self.fonts.bold, pr, cy - p(9), if a.muted { self.pal.sub } else { self.pal.text });
            let sx = nx + nw + p(18);
            self.slider(c, sx, cy, pr - p(46) - sx, Vol::App(i), a.volume, a.muted);
        }
        y += hm + gap;

        let bw = p(210);
        self.button(c, x0, y, bw, p(34), "Параметры звука Windows", false, Hit::Settings("ms-settings:sound"));
        self.button(c, x0 + bw + p(8), y, p(240), p(34), "Звук программ в Windows", false, Hit::Settings("ms-settings:apps-volume"));
        y + p(34)
    }
}
