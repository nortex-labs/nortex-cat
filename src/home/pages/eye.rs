//! Котоглаз: плашка с цифрами поверх окон.

use crate::home::*;

impl Home {
    pub(in crate::home) fn eye_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Котоглаз", "Плашка с цифрами поверх всех окон. Клики проходят сквозь неё.");
        let gap = p(14);
        let pad = p(16);
        let lw = p(330);
        let eye = self.eye.clone();

        // включатель
        let h1 = p(76);
        card(c, &self.pal, x0, y, lw, h1, self.dpi);
        let hot = self.hit(x0, y, lw, h1, Hit::EyeOn);
        if hot {
            c.round_rect(x0 + 1, y + 1, lw - 2, h1 - 2, p(11) as f32, self.pal.hover);
        }
        text(c, "Показывать Котоглаз", self.fonts.bold, x0 + pad, y + p(18), self.pal.text);
        let hint = if self.hotkey_ok {
            format!("{} — включить или выключить", eye.hotkey)
        } else {
            format!("{} занято другой программой", eye.hotkey)
        };
        text(c, &hint, self.fonts.small, x0 + pad, y + p(40), if self.hotkey_ok { self.pal.sub } else { self.pal.warn });
        let (tw, th) = (p(44), p(24));
        let (tx, ty) = (x0 + lw - pad - tw, y + (h1 - th) / 2);
        c.round_rect(tx, ty, tw, th, th as f32 / 2.0, if eye.on { self.pal.accent } else { self.pal.track });
        let kx = if eye.on { tx + tw - th / 2 } else { tx + th / 2 };
        c.ellipse(kx as f32, (ty + th / 2) as f32, (th / 2 - p(3)) as f32, (th / 2 - p(3)) as f32, if eye.on { self.pal.on_accent } else { self.pal.sub });
        let top_right = y;
        y += h1 + gap;

        // угол и отступ
        let h2 = p(170);
        card(c, &self.pal, x0, y, lw, h2, self.dpi);
        text(c, "Угол экрана", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let bw = (lw - 2 * pad - p(8)) / 2;
        let bh = p(34);
        let names = ["Слева сверху", "Справа сверху", "Слева снизу", "Справа снизу"];
        for (i, name) in names.iter().enumerate() {
            let bx = x0 + pad + (i as i32 % 2) * (bw + p(8));
            let by = y + p(42) + (i as i32 / 2) * (bh + p(8));
            self.button(c, bx, by, bw, bh, name, eye.corner == i as u8, Hit::Corner(i as u8));
        }
        let sy = y + p(42) + 2 * (bh + p(8)) + p(6);
        let used = self.stepper(c, x0 + pad, sy, "сбоку", &eye.dx.to_string(), p(38), Hit::Dx(-8), Hit::Dx(8));
        let top = if eye.corner < 2 { "сверху" } else { "снизу" };
        self.stepper(c, x0 + pad + used + p(14), sy, top, &eye.dy.to_string(), p(38), Hit::Dy(-8), Hit::Dy(8));
        y += h2 + gap;

        // вид
        let h3 = p(128);
        card(c, &self.pal, x0, y, lw, h3, self.dpi);
        text(c, "Вид", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let by = y + p(42);
        self.button(c, x0 + pad, by, bw, bh, "Столбиком", !eye.row, Hit::Row(false));
        self.button(c, x0 + pad + bw + p(8), by, bw, bh, "В строку", eye.row, Hit::Row(true));
        self.button(c, x0 + pad, by + bh + p(8), bw, bh, "Обычный", !eye.big, Hit::Big(false));
        self.button(c, x0 + pad + bw + p(8), by + bh + p(8), bw, bh, "Крупный", eye.big, Hit::Big(true));
        y += h3 + gap;

        // что показывать
        let rows = (OVERLAY_ITEMS.len() as i32 + 1) / 2;
        let h4 = p(48) + rows * p(34);
        card(c, &self.pal, x0, y, lw, h4, self.dpi);
        text(c, "Что показывать", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let colw = (lw - 2 * pad) / 2;
        for (i, (key, name)) in OVERLAY_ITEMS.iter().enumerate() {
            let ix = x0 + pad + (i as i32 % 2) * colw;
            let iy = y + p(42) + (i as i32 / 2) * p(34);
            let hot = self.hit(ix - p(4), iy - p(4), colw, p(30), Hit::Item(i));
            if hot {
                c.round_rect(ix - p(4), iy - p(4), colw - p(4), p(30), p(8) as f32, self.pal.hover);
            }
            let on = eye.has(key);
            let bs = p(18);
            let by = iy + p(1);
            if on {
                c.round_rect(ix, by, bs, bs, p(5) as f32, self.pal.accent);
                c.paw((ix + bs / 2) as f32, (by + bs / 2) as f32, p(12) as f32, self.pal.on_accent);
            } else {
                c.round_rect(ix, by, bs, bs, p(5) as f32, self.pal.border);
                c.round_rect(ix + p(2), by + p(2), bs - p(4), bs - p(4), p(3) as f32, self.pal.card);
            }
            let short = name.replace("Температура ", "t° ");
            let m = mask_of(&short, self.fonts.body, colw - bs - p(14));
            c.mask(&m, ix + bs + p(8), by + (bs - m.h) / 2, self.pal.text);
        }
        let left_bottom = y + h4;

        // предпросмотр
        let rx = x0 + lw + p(24);
        let rw = cw - lw - p(24);
        let mut ry = top_right;
        let (_, hh) = text(c, "Так он выглядит", self.fonts.head, rx, ry, self.pal.sub);
        ry += hh + p(8);
        let sh = rw * 10 / 16;
        c.round_rect(rx, ry, rw, sh, p(10) as f32, self.pal.screen);
        // окно на «экране» для масштаба
        c.round_rect(rx + rw / 6, ry + sh / 5, rw * 2 / 3, sh * 3 / 5, p(6) as f32, 0x22FFFFFF);
        if self.ready {
            let mut demo = eye.clone();
            demo.dx /= 3;
            demo.dy /= 3;
            let img = overlay::paint(&demo, &self.snap, self.dpi);
            if img.w > 1 {
                let scr = RECT { left: rx, top: ry, right: rx + rw, bottom: ry + sh };
                let (ox, oy) = overlay::place(&demo, scr, img.w, img.h, self.dpi);
                blit(c, &img, ox, oy, scr);
            }
        }
        ry += sh + p(10);
        let state = if eye.on { "Сейчас включён." } else { "Сейчас выключен." };
        let (_, st) = text(c, state, self.fonts.bold, rx, ry, if eye.on { self.pal.accent } else { self.pal.sub });
        ry += st + p(4);
        ry += para(
            c,
            "Поверх игр в эксклюзивном полноэкранном режиме Windows его не покажет. В оконном режиме без рамки он виден.",
            self.fonts.small,
            rx,
            ry,
            rw,
            self.pal.sub,
        );
        left_bottom.max(ry)
    }
}
