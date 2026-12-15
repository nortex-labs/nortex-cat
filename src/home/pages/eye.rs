//! Котоглаз: плашка с цифрами поверх окон.

use crate::home::*;
use super::meter::alpha;

impl Home {
    pub(in crate::home) fn eye_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let y = self.header(c, x0, "Котоглаз", "Плашка с цифрами поверх всех окон");
        let gap = p(12);
        let pad = p(16);
        let eye = self.eye.clone();
        let wide = cw >= p(860);
        let sw = if wide { p(370) } else { cw };
        let lw = if wide { cw - sw - gap } else { cw };

        // ---- предпросмотр: экран, углы нажимаются
        let sh = (lw - 2 * pad) * 9 / 16;
        let note = "Клики проходят сквозь плашку. В полноэкранной игре Windows её не покажет, в оконной без рамки — покажет.";
        let nh = para_h(note, self.fonts.small, lw - 2 * pad);
        let lh = pad + p(30) + sh + p(12) + nh + pad;
        card(c, &self.pal, x0, y, lw, lh, dpi);
        text(c, "Так он выглядит", self.fonts.bold, x0 + pad, y + pad, self.pal.text);
        text_r(c, "клик по углу — переставить", self.fonts.small, x0 + lw - pad, y + pad + p(1), self.pal.sub);
        let (sx, sy, sww) = (x0 + pad, y + pad + p(30), lw - 2 * pad);
        let r = p(14) as f32;
        c.round_rect(sx, sy, sww, sh, r, 0xFF0A0C10);
        c.round_stroke(sx, sy, sww, sh, r, 1.0, self.pal.border);
        // окно и панель задач для масштаба
        let (wx, wy, ww, wh) = (sx + sww * 16 / 100, sy + sh * 14 / 100, sww * 58 / 100, sh * 62 / 100);
        c.round_rect(wx, wy, ww, wh, p(8) as f32, 0xFF1A1D24);
        c.round_stroke(wx, wy, ww, wh, p(8) as f32, 1.0, 0xFF262A33);
        c.fill_rect(wx + 1, wy + p(14), ww - 2, 1, 0xFF262A33);
        let tb = sh * 7 / 100;
        c.fill_rect(sx + 1, sy + sh - tb, sww - 2, tb - 1, 0xFF14161B);
        c.fill_rect(sx + 1, sy + sh - tb, sww - 2, 1, 0xFF22252C);
        // углы
        let names = ["Слева сверху", "Справа сверху", "Слева снизу", "Справа снизу"];
        let (zw, zh) = (sww * 34 / 100, sh * 34 / 100);
        for (i, name) in names.iter().enumerate() {
            let zx = if i % 2 == 1 { sx + sww - p(6) - zw } else { sx + p(6) };
            let zy = if i >= 2 { sy + sh - p(6) - zh } else { sy + p(6) };
            let sel = eye.corner == i as u8;
            let hot = self.hit(zx, zy, zw, zh, Hit::Corner(i as u8));
            let zr = p(12) as f32;
            if sel {
                c.round_rect(zx, zy, zw, zh, zr, alpha(self.pal.accent, 0x1F));
                c.round_stroke(zx, zy, zw, zh, zr, 1.5, self.pal.accent);
            } else if hot {
                c.round_rect(zx, zy, zw, zh, zr, alpha(self.pal.accent, 0x10));
                c.round_stroke(zx, zy, zw, zh, zr, 1.0, alpha(self.pal.accent, 0x80));
                self.tip = Some((zx + zw, zy + zh + p(6), (*name).to_string()));
            } else {
                c.round_stroke(zx, zy, zw, zh, zr, 1.0, alpha(self.pal.accent, 0x33));
            }
        }
        if self.ready && eye.on {
            let mut demo = eye.clone();
            demo.dx /= 2;
            demo.dy /= 2;
            let img = overlay::paint(&demo, &self.snap, self.dpi);
            if img.w > 1 {
                let scr = RECT { left: sx, top: sy, right: sx + sww, bottom: sy + sh - tb };
                let (ox, oy) = overlay::place(&demo, scr, img.w, img.h, self.dpi);
                blit(c, &img, ox, oy, scr);
            }
        } else if !eye.on {
            text_c(c, "Котоглаз выключен", self.fonts.bold, sx + sww / 2, sy + sh / 2, self.pal.sub);
        }
        para(c, note, self.fonts.small, x0 + pad, sy + sh + p(12), lw - 2 * pad, self.pal.sub);

        // ---- правая колонка
        let (rx, mut ry) = if wide { (x0 + lw + gap, y) } else { (x0, y + lh + gap) };
        // включатель
        let h1 = p(72);
        card(c, &self.pal, rx, ry, sw, h1, dpi);
        let hot = self.hit(rx, ry, sw, h1, Hit::EyeOn);
        if hot {
            c.round_rect(rx, ry, sw, h1, p(16) as f32, self.pal.hover);
        }
        let title = if eye.on { "Котоглаз включён" } else { "Котоглаз выключен" };
        text(c, title, self.fonts.bold, rx + pad, ry + p(16), self.pal.text);
        let (kw, _) = text(c, &eye.hotkey, self.fonts.num, rx + pad, ry + p(40), if self.hotkey_ok { self.pal.accent } else { self.pal.warn });
        let rest = if self.hotkey_ok { "— показать или спрятать" } else { "— занято другой программой" };
        text_w(c, rest, self.fonts.small, rx + pad + kw + p(6), ry + p(40), sw - 2 * pad - kw - p(60), if self.hotkey_ok { self.pal.sub } else { self.pal.warn });
        self.switch(c, rx + sw - pad - p(44), ry + (h1 - p(24)) / 2, eye.on);
        ry += h1 + gap;

        // вид
        let inner = sw - 2 * pad;
        let bw = (inner - p(6)) / 2;
        let bh = p(32);
        let h2 = pad + p(28) + 2 * bh + p(6) + p(12) + p(34) + pad;
        card(c, &self.pal, rx, ry, sw, h2, dpi);
        text(c, "Вид", self.fonts.bold, rx + pad, ry + pad, self.pal.text);
        let by = ry + pad + p(28);
        self.button(c, rx + pad, by, bw, bh, "Столбиком", !eye.row, Hit::Row(false));
        self.button(c, rx + pad + bw + p(6), by, bw, bh, "В строку", eye.row, Hit::Row(true));
        self.button(c, rx + pad, by + bh + p(6), bw, bh, "Обычный", !eye.big, Hit::Big(false));
        self.button(c, rx + pad + bw + p(6), by + bh + p(6), bw, bh, "Крупный", eye.big, Hit::Big(true));
        let sty = by + 2 * bh + p(6) + p(12);
        let lab_w = mask_of("от края", self.fonts.small, 4000).w.max(mask_of("сбоку", self.fonts.small, 4000).w) + p(6);
        let pw = (inner - 2 * lab_w - p(12)) / 2;
        text(c, "сбоку", self.fonts.small, rx + pad, sty + p(9), self.pal.sub);
        self.pill_stepper(c, rx + pad + lab_w, sty, pw, &eye.dx.to_string(), Hit::Dx(-8), Hit::Dx(8), true);
        let x2 = rx + pad + lab_w + pw + p(12);
        text(c, "от края", self.fonts.small, x2, sty + p(9), self.pal.sub);
        self.pill_stepper(c, x2 + lab_w, sty, pw, &eye.dy.to_string(), Hit::Dy(-8), Hit::Dy(8), true);
        ry += h2 + gap;

        // что показывать
        let rows = (OVERLAY_ITEMS.len() as i32 + 1) / 2;
        let ch = p(36);
        let h3 = pad + p(28) + rows * (ch + p(8)) - p(8) + pad;
        card(c, &self.pal, rx, ry, sw, h3, dpi);
        text(c, "Что показывать", self.fonts.bold, rx + pad, ry + pad, self.pal.text);
        let colw = (inner - p(8)) / 2;
        for (i, (key, name)) in OVERLAY_ITEMS.iter().enumerate() {
            let ix = rx + pad + (i as i32 % 2) * (colw + p(8));
            let iy = ry + pad + p(28) + (i as i32 / 2) * (ch + p(8));
            let on = eye.has(key);
            let hot = self.hit(ix, iy, colw, ch, Hit::Item(i));
            let rr = p(12) as f32;
            if on {
                c.round_rect(ix, iy, colw, ch, rr, alpha(self.pal.accent, 0x14));
                c.round_stroke(ix, iy, colw, ch, rr, 1.0, alpha(self.pal.accent, if hot { 0xB3 } else { 0x73 }));
            } else {
                if hot {
                    c.round_rect(ix, iy, colw, ch, rr, self.pal.hover);
                }
                c.round_stroke(ix, iy, colw, ch, rr, 1.0, if hot { alpha(self.pal.accent, 0x80) } else { self.pal.border });
            }
            let bs = p(16);
            let (bx, by) = (ix + p(12), iy + (ch - bs) / 2);
            if on {
                c.glow(bx, by, bs, bs, p(5) as f32, p(6), alpha(self.pal.accent, 0x50));
                c.round_rect(bx, by, bs, bs, p(5) as f32, self.pal.accent);
                text_c(c, "✓", self.fonts.small, bx + bs / 2, by + bs / 2, self.pal.on_accent);
            } else {
                c.round_stroke(bx, by, bs, bs, p(5) as f32, 1.5, self.pal.border);
            }
            let short = name.replace("Температура ", "t° ");
            // длинное название — шрифтом помельче, чтобы не обрезалось
            let room = colw - bs - p(30);
            let f = if mask_of(&short, self.fonts.body, 4000).w > room { self.fonts.small } else { self.fonts.body };
            let m = mask_of(&short, f, room);
            c.mask(&m, bx + bs + p(10), iy + (ch - m.h) / 2, if on { self.pal.text } else { self.pal.sub });
        }
        (y + lh).max(ry + h3)
    }
}
