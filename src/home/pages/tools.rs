//! Инструменты: мелочи без своей страницы — у каждой выключатель,
//! у пипетки и «Текста с экрана» ещё и своё сочетание клавиш.

use crate::home::*;
use crate::toys::{Toy, TOOLS};

use super::meter::alpha;

/// Коротко, в одну-две строки плитки.
fn short(t: Toy) -> &'static str {
    match t {
        Toy::Picker => "Щёлкни по точке — код цвета в буфере, котик скажет его",
        Toy::Ocr => "Обведи рамкой — текст в буфере, без интернета",
        Toy::Keyboard => "Котик ляжет на клавиатуру — компьютер не уснёт",
        Toy::Bright => "Колесо над котиком — яркость всех экранов",
        Toy::Drop => "Брось файл — сжать, другой формат, в Telegram",
        Toy::InUse => "Скажет, кто держит файл, и закроет программу",
        _ => "",
    }
}

impl Home {
    pub(in crate::home) fn tools_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let y = self.header(c, x0, "Инструменты", "Мелкие помощники. Выключенный не работает и ничего не тратит");
        let (pad, gap) = (p(18), p(12));
        let small = self.fonts.small;
        let toys = crate::toys::current();
        let keys = crate::app::tool_keys();
        let pins = crate::app::pins();
        let key_text = |ocr: bool| match keys {
            Some((pk, ok)) => if ocr { ok.text() } else { pk.text() },
            None => (if ocr { crate::config::DEFAULT_OCR_KEY } else { crate::config::DEFAULT_PICK_KEY }).to_string(),
        };
        let cols = if cw >= p(760) { 3 } else if cw >= p(480) { 2 } else { 1 };
        let tw = (cw - gap * (cols - 1)) / cols;
        let inner = tw - 2 * pad;
        let ib = p(56);
        // помещается ли «в меню котика» рядом с кнопкой сочетания
        let bold = self.fonts.bold;
        let pin_rows = |slot: u8| {
            let kw = mask_of(&format!("{} · сменить", key_text(slot == 1)), bold, 4000).w + p(24);
            let pw = mask_of("+ в меню котика", bold, 4000).w + p(24);
            kw + p(8) + pw > inner
        };

        // высоты плиток
        struct T { on: bool, slot: Option<u8>, capture: bool, note: Option<(String, bool)>, about: String }
        let items: Vec<T> = TOOLS.iter().map(|&t| {
            let on = toys.picked(t);
            let slot = match t { Toy::Picker => Some(0u8), Toy::Ocr => Some(1u8), _ => None };
            let capture = slot.is_some_and(|k| self.key_capture && self.capture_for == 2 + k);
            let note = slot.filter(|k| self.capture_for == 2 + k).map(|_| self.tool_note.clone()).filter(|n| !n.0.is_empty());
            let about = match t {
                Toy::Picker => "Экран замирает, у курсора лупа. Щёлкни по точке: код цвета скопирован. Стрелки — на пиксель, Esc — отмена.".to_string(),
                Toy::Ocr => "Обведи рамкой картинку, видео, кнопку, скан: котик прочитает текст и положит в буфер обмена. Языки — из Windows.".to_string(),
                _ => t.card().about.to_string(),
            };
            T { on, slot, capture, note, about }
        }).collect();
        let hs: Vec<i32> = TOOLS.iter().zip(&items).map(|(&t, it)| {
            let mut h = pad + ib + p(14) + p(24) + para_h(short(t), small, inner) + pad;
            if let (Some(slot), true) = (it.slot, it.on) {
                h += p(14) + p(30) + if pin_rows(slot) { p(38) } else { 0 };
                if let Some(n) = &it.note {
                    h += p(6) + para_h(&n.0, small, inner);
                }
            }
            h.max(if cols > 1 { p(200) } else { 0 })
        }).collect();

        let mut yy = y;
        for row in 0..TOOLS.len().div_ceil(cols as usize) {
            let idx: Vec<usize> = (row * cols as usize..((row + 1) * cols as usize).min(TOOLS.len())).collect();
            let rh = idx.iter().map(|&i| hs[i]).max().unwrap_or(0);
            for (k, &i) in idx.iter().enumerate() {
                let t = TOOLS[i];
                let it = &items[i];
                let info = t.card();
                let tx = x0 + k as i32 * (tw + gap);
                let hot = self.hit(tx, yy, tw, rh, Hit::ToolOn(i as u8));
                card(c, &self.pal, tx, yy, tw, rh, dpi);
                let r = p(14) as f32;
                if hot {
                    c.round_rect(tx + 1, yy + 1, tw - 2, rh - 2, r, self.pal.hover);
                }
                if it.on {
                    c.round_stroke(tx, yy, tw, rh, r, 1.0, alpha(self.pal.accent, 0x73));
                } else if hot {
                    c.round_stroke(tx, yy, tw, rh, r, 1.0, alpha(self.pal.accent, 0x50));
                }
                // значок в квадрате
                let (bx, by) = (tx + pad, yy + pad);
                if it.on {
                    c.glow(bx, by, ib, ib, r, p(10), alpha(self.pal.accent, 0x30));
                    c.round_rect(bx, by, ib, ib, r, alpha(self.pal.accent, 0x24));
                    c.round_stroke(bx, by, ib, ib, r, 1.0, alpha(self.pal.accent, 0x80));
                } else {
                    c.round_rect(bx, by, ib, ib, r, self.pal.track);
                    c.round_stroke(bx, by, ib, ib, r, 1.0, self.pal.border);
                }
                self.line_icon(c, info.icon, bx + ib / 2, by + ib / 2, p(26), if it.on { self.pal.accent } else { self.pal.sub });
                self.switch(c, tx + tw - pad - p(44), by, it.on);
                let mut ty = by + ib + p(14);
                text_w(c, info.name, self.fonts.bold, tx + pad, ty, inner, if it.on { self.pal.text } else { self.pal.sub });
                ty += p(24);
                para(c, short(t), small, tx + pad, ty, inner, self.pal.sub);
                if hot {
                    self.tip = Some((tx + tw, yy + rh / 2, it.about.clone()));
                }
                if let (Some(slot), true) = (it.slot, it.on) {
                    let nh = it.note.as_ref().map_or(0, |n| p(6) + para_h(&n.0, small, inner));
                    let two = pin_rows(slot);
                    let ky = yy + rh - pad - nh - p(30) - if two { p(38) } else { 0 };
                    let label = if it.capture { "Жду… Esc — отмена".to_string() } else { format!("{} · сменить", key_text(slot == 1)) };
                    let bw = (mask_of(&label, self.fonts.bold, 4000).w + p(24)).min(inner);
                    self.button(c, tx + pad, ky, bw, p(30), &label, it.capture, Hit::ToolKey(slot));
                    if let Some(pin) = crate::pins::for_toy(t) {
                        let pinned = pins.iter().any(|c| c == pin.code);
                        let pl = if pinned { "✓ в меню котика" } else { "+ в меню котика" };
                        let pw = mask_of(pl, self.fonts.bold, 4000).w + p(24);
                        let pi = crate::pins::ALL.iter().position(|x| x.code == pin.code).unwrap_or(0);
                        let (bx2, by2) = if bw + p(8) + pw <= inner { (tx + pad + bw + p(8), ky) } else { (tx + pad, ky + p(38)) };
                        self.button(c, bx2, by2, pw.min(inner), p(30), pl, pinned, Hit::Pin(pi as u8));
                    }
                    if let Some(n) = &it.note {
                        para(c, &n.0, small, tx + pad, ky + p(36), inner, if n.1 { self.pal.warn } else { self.pal.accent });
                    }
                }
            }
            yy += rh + gap;
        }
        yy - gap
    }
}
