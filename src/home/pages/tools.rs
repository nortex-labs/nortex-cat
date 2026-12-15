//! Инструменты: мелочи без своей страницы — у каждой выключатель,
//! у пипетки и «Текста с экрана» ещё и своё сочетание клавиш.

use crate::home::*;
use crate::toys::{Toy, TOOLS};

impl Home {
    pub(in crate::home) fn tools_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let mut y = self.header(c, x0, "Инструменты", "Мелкие помощники. Включи только нужные: выключенный не работает и ничего не тратит.");
        let pad = p(16);
        let gap = p(14);
        let tw = cw - 2 * pad - p(40);
        let small = self.fonts.small;
        let toys = crate::toys::current();
        let keys = crate::app::tool_keys();
        let pins = crate::app::pins();
        let key_text = |ocr: bool| match keys {
            Some((pk, ok)) => if ocr { ok.text() } else { pk.text() },
            None => (if ocr { crate::config::DEFAULT_OCR_KEY } else { crate::config::DEFAULT_PICK_KEY }).to_string(),
        };

        for (i, &t) in TOOLS.iter().enumerate() {
            let card_info = t.card();
            let on = toys.picked(t);
            let about = match t {
                Toy::Picker => format!("{} — экран замирает, у курсора лупа. Щёлкни по точке: код цвета скопирован, котик скажет его. Стрелки — на пиксель, Esc — отмена.", key_text(false)),
                Toy::Ocr => format!("{} — обведи рамкой картинку, видео, кнопку, скан: котик прочитает текст и положит в буфер обмена. Без интернета, языки — из Windows.", key_text(true)),
                _ => card_info.about.to_string(),
            };
            // у пипетки и текста — своё сочетание
            let key_slot = match t {
                Toy::Picker => Some(0u8),
                Toy::Ocr => Some(1u8),
                _ => None,
            };
            let capture = key_slot.is_some_and(|k| self.key_capture && self.capture_for == 2 + k);
            let note = key_slot.filter(|k| self.capture_for == 2 + k).map(|_| self.tool_note.clone()).filter(|n| !n.0.is_empty());
            let note_h = note.as_ref().map_or(0, |n| para_h(&n.0, small, tw) + p(6));
            let extra = if key_slot.is_some() && on { p(46) + note_h } else { 0 };
            let h = p(46) + para_h(&about, small, tw) + extra + p(12);
            card(c, &self.pal, x0, y, cw, h, dpi);
            if on {
                c.round_rect(x0 + 1, y + 1, cw - 2, h - 2, p(11) as f32, self.pal.accent_soft);
            }
            self.toy_icon(c, card_info.icon, x0 + pad + p(12), y + pad + p(10));
            // выключатель: по названию или по самому переключателю
            if self.hit(x0, y, cw, p(44), Hit::ToolOn(i as u8)) && !on {
                c.round_rect(x0 + 1, y + 1, cw - 2, p(44), p(11) as f32, self.pal.hover);
            }
            text(c, card_info.name, self.fonts.bold, x0 + pad + p(40), y + p(14), self.pal.text);
            self.switch(c, x0 + cw - pad - p(44), y + p(14), on);
            let mut yy = y + p(44);
            yy += para(c, &about, small, x0 + pad + p(40), yy, tw, self.pal.sub) + p(8);
            if let (Some(k), true) = (key_slot, on) {
                let label = if capture { "Жду сочетание… Esc — отмена".to_string() } else { format!("{} · сменить", key_text(k == 1)) };
                let bw = mask_of(&label, self.fonts.bold, 4000).w + p(28);
                self.button(c, x0 + pad + p(40), yy, bw, p(32), &label, capture, Hit::ToolKey(k));
                // закрепить в меню котика
                if let Some(pin) = crate::pins::for_toy(t) {
                    let pinned = pins.iter().any(|c| c == pin.code);
                    let pl = if pinned { "✓ в меню котика" } else { "+ в меню котика" };
                    let pw = mask_of(pl, self.fonts.bold, 4000).w + p(28);
                    let pi = crate::pins::ALL.iter().position(|x| x.code == pin.code).unwrap_or(0);
                    self.button(c, x0 + pad + p(40) + bw + p(8), yy, pw, p(32), pl, pinned, Hit::Pin(pi as u8));
                }
                yy += p(40);
                if let Some(n) = &note {
                    para(c, &n.0, small, x0 + pad + p(40), yy, tw, if n.1 { self.pal.warn } else { self.pal.accent });
                }
            }
            y += h + gap;
        }
        y - gap
    }
}
