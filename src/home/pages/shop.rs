//! Магазин игрушек: включить или выключить то, что не входит в основу котика.

use crate::home::*;
use crate::toys::ALL;

impl Home {
    pub(in crate::home) fn shop_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let y0 = self.header(c, x0, "Магазин игрушек", "Котик умеет больше. Включи то, что нужно: выключенная игрушка не работает и не тратит ресурсы.");
        let toys = crate::toys::current();
        let pins = crate::app::pins();
        let gap = p(14);
        let pad = p(16);
        let w2 = (cw - gap) / 2;
        let text_w2 = w2 - 2 * pad - p(44);
        // высота ряда — по самому длинному описанию в ряду
        // поиск и категории
        let fw = cw;
        c.round_rect(x0, y0, fw, p(40), p(10) as f32, self.pal.track);
        let eh = p(22);
        self.edit_want = (x0 + p(14), y0 + (p(40) - eh) / 2, fw - p(28), eh);
        let q = if self.edit.is_null() {
            String::new()
        } else {
            let mut buf = [0u16; 128];
            let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
            String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_lowercase()
        };
        let mut tx = x0;
        let mut ty = y0 + p(52);
        let on_n = ALL.iter().filter(|t| toys.has(t.toy)).count();
        let mut chips: Vec<(u8, String)> = vec![(0, "Все".into()), (1, format!("Включённые · {on_n}"))];
        chips.extend(crate::toys::TAGS.iter().enumerate().map(|(i, t)| (i as u8 + 2, t.to_string())));
        for (id, label) in &chips {
            let w = mask_of(label, self.fonts.bold, 4000).w + p(26);
            if tx + w > x0 + cw {
                tx = x0;
                ty += p(40);
            }
            self.button(c, tx, ty, w, p(32), label, self.shop_tag == *id, Hit::ShopTag(*id));
            tx += w + p(8);
        }
        let list: Vec<&crate::toys::Card> = ALL
            .iter()
            .filter(|t| match self.shop_tag {
                0 => true,
                1 => toys.has(t.toy),
                n => t.toy.tag() == (n - 2) as usize,
            })
            .filter(|t| {
                q.is_empty() || {
                    let hay = format!("{} {} {}", t.name, t.about, crate::toys::TAGS[t.toy.tag()]).to_lowercase();
                    q.split_whitespace().all(|w| hay.contains(w))
                }
            })
            .collect();
        let mut y = ty + p(48);
        if list.is_empty() {
            let msg = if q.is_empty() { "Тут пока пусто".to_string() } else { format!("Не нашёл «{q}». Попробуй другое слово или «Все».") };
            text(c, &msg, self.fonts.body, x0, y, self.pal.sub);
            return y + p(30);
        }
        for row in list.chunks(2) {
            let h = row.iter().map(|t| p(56) + para_h(t.about, self.fonts.small, text_w2)).max().unwrap_or(0) + p(54);
            for (i, t) in row.iter().enumerate() {
                let x = x0 + i as i32 * (w2 + gap);
                let on = toys.has(t.toy);
                card(c, &self.pal, x, y, w2, h, self.dpi);
                if on {
                    c.round_rect(x + 1, y + 1, w2 - 2, h - 2, p(11) as f32, self.pal.accent_soft);
                }
                self.toy_icon(c, t.icon, x + pad + p(14), y + pad + p(14));
                text(c, t.name, self.fonts.bold, x + pad + p(40), y + pad + p(4), self.pal.text);
                // включённую игрушку можно закрепить в меню котика (правый клик по нему)
                // у кого есть своя страница — булавка там, в шапке; тут — только у тех, у кого её нет
                let own_page = crate::pins::for_toy(t.toy).is_some_and(|p| crate::pins::has_page(p.code));
                if let (true, false, Some(pin)) = (on, own_page, crate::pins::for_toy(t.toy)) {
                    let pinned = pins.iter().any(|c| c == pin.code);
                    let label = if pinned { "✓ в меню котика" } else { "+ в меню котика" };
                    let m = mask_of(label, self.fonts.small, 4000);
                    let (bw, bh) = (m.w + p(16), p(24));
                    let (bx, by) = (x + w2 - pad - bw + p(6), y + pad);
                    let i = crate::pins::ALL.iter().position(|x| x.code == pin.code).unwrap_or(0);
                    let hot = self.hit(bx, by, bw, bh, Hit::Pin(i as u8));
                    if pinned {
                        c.round_rect(bx, by, bw, bh, p(8) as f32, self.pal.accent_soft);
                    } else if hot {
                        c.round_rect(bx, by, bw, bh, p(8) as f32, self.pal.hover);
                    }
                    let col = if pinned || hot { self.pal.accent } else { self.pal.sub };
                    c.mask(&m, bx + p(8), by + (bh - m.h) / 2, col);
                }
                para(c, t.about, self.fonts.small, x + pad + p(40), y + pad + p(30), text_w2, self.pal.sub);
                // переключатель, как на остальных страницах: нажал — включил, ещё раз — выключил
                let (sx, sy) = (x + pad + p(40), y + h - pad - p(28));
                let what = if on { Hit::ToyOff(t.toy as u8) } else { Hit::Toy(t.toy as u8) };
                let hot = self.hit(sx - p(4), sy - p(6), p(170), p(36), what);
                self.switch(c, sx, sy, on);
                let (label, col) = match (on, hot) {
                    (true, _) => ("Включено", self.pal.accent),
                    (false, true) => ("Включить", self.pal.text),
                    (false, false) => ("Выключено", self.pal.sub),
                };
                text(c, label, if on { self.fonts.bold } else { self.fonts.body }, sx + p(54), sy + p(2), col);
            }
            y += h + gap;
        }
        y - gap
    }

    /// Значок игрушки: из набора котика или нарисованный.
    pub(in crate::home) fn toy_icon(&self, c: &mut Canvas, icon: &str, cx: i32, cy: i32) {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        match self.icons.get(icon) {
            Some(img) => c.image(img, cx - img.w / 2, cy - img.h / 2),
            None if icon == "tg" => c.plane(cx as f32, cy as f32, p(22) as f32, 0xFF6EC6F5, 0xFF2F8FD0),
            None if icon == "tips" => bulb_icon(c, cx, cy, dpi),
            None if icon == "upd" => upd_icon(c, cx, cy, dpi),
            None if icon == "weather" => weather_icon(c, cx, cy, dpi),
            None if icon == "gift" => gift_icon(c, cx, cy, dpi),
            None if icon == "ai" => ai_icon(c, cx, cy, dpi),
            None if icon == "keyboard" => keyboard_icon(c, cx, cy, dpi),
            None if icon == "picker" => picker_icon(c, cx, cy, dpi),
            None if icon == "ocr" => ocr_icon(c, cx, cy, dpi),
            None if icon == "bright" => bright_icon(c, cx, cy, dpi),
            None if icon == "health" => health_icon(c, cx, cy, dpi),
            None if icon == "news" => news_icon(c, cx, cy, dpi),
            None => c.paw(cx as f32, cy as f32, p(13) as f32, self.pal.accent),
        }
    }
}

/// Значок «Кот на клавиатуре»: клавиатура с зелёным огоньком.
fn keyboard_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32 - p(10.0), cy as f32 - p(4.0));
    c.round_rect(x as i32, y as i32, p(20.0) as i32, p(10.0) as i32, p(2.5), 0xFF4B_515B);
    for row in 0..2 {
        for i in 0..5 {
            c.fill_rect((x + p(2.0) + i as f32 * p(3.4)) as i32, (y + p(2.0) + row as f32 * p(3.4)) as i32, p(2.4) as i32, p(2.2) as i32, 0xFFC9_CED6);
        }
    }
    c.ellipse(x + p(17.5), y - p(3.0), p(2.0), p(2.0), 0xFF38_D86A);
}

/// Значок «Кошачья неделя»: газета с заголовком и колонками.
fn news_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32 - p(9.0), cy as f32 - p(10.0));
    c.round_rect((x + p(2.0)) as i32, (y + p(2.0)) as i32, p(18.0) as i32, p(20.0) as i32, p(2.0), 0xFFB8_A890);
    c.round_rect(x as i32, y as i32, p(18.0) as i32, p(20.0) as i32, p(2.0), 0xFFF4_EEE2);
    c.fill_rect((x + p(2.5)) as i32, (y + p(3.0)) as i32, p(13.0) as i32, p(3.0) as i32, 0xFFE0_7434);
    for row in 0..4 {
        let ry = y + p(9.0) + row as f32 * p(2.6);
        c.fill_rect((x + p(2.5)) as i32, ry as i32, p(5.5) as i32, p(1.3).max(1.0) as i32, 0xFF6B_5A4A);
        c.fill_rect((x + p(10.0)) as i32, ry as i32, p(5.5) as i32, p(1.3).max(1.0) as i32, 0xFF6B_5A4A);
    }
}

/// Значок «Здоровье ПК»: красное сердце с белой линией пульса.
fn health_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32, cy as f32);
    let red = 0xFFE5_4B4B;
    c.ellipse(x - p(4.6), y - p(3.0), p(5.4), p(5.2), red);
    c.ellipse(x + p(4.6), y - p(3.0), p(5.4), p(5.2), red);
    c.poly(&[(x - p(9.9), y - p(1.6)), (x + p(9.9), y - p(1.6)), (x, y + p(9.5))], red);
    // пульс
    let w = p(1.0);
    let pts = [(-8.0, 0.0), (-3.5, 0.0), (-1.8, -4.0), (0.6, 4.0), (2.4, -1.5), (3.6, 0.0), (8.0, 0.0)];
    for s in pts.windows(2) {
        let (a, b) = ((x + p(s[0].0), y + p(s[0].1)), (x + p(s[1].0), y + p(s[1].1)));
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = (dx * dx + dy * dy).sqrt().max(0.01);
        let (nx, ny) = (-dy / l * w, dx / l * w);
        c.poly(&[(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)], 0xFFFF_FFFF);
    }
}

/// Значок «Яркость»: солнце-половинка, светлая и тёмная.
fn bright_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32, cy as f32);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::FRAC_PI_4;
        let (s, co) = a.sin_cos();
        let (r0, r1, w) = (p(7.5), p(10.5), p(1.3));
        let (nx, ny) = (-s * w, co * w);
        c.poly(&[(x + co * r0 + nx, y + s * r0 + ny), (x + co * r1 + nx, y + s * r1 + ny), (x + co * r1 - nx, y + s * r1 - ny), (x + co * r0 - nx, y + s * r0 - ny)], 0xFFFF_C83D);
    }
    c.ellipse(x, y, p(5.5), p(5.5), 0xFFFF_C83D);
    // тёмная половинка — «убавить»
    c.poly(&[(x, y - p(5.5)), (x + p(2.2), y - p(5.0)), (x + p(4.2), y - p(3.6)), (x + p(5.4), y - p(1.4)), (x + p(5.4), y + p(1.4)), (x + p(4.2), y + p(3.6)), (x + p(2.2), y + p(5.0)), (x, y + p(5.5))], 0xFFB8_7A1E);
}

/// Значок «Текст с экрана»: уголки рамки и строчки текста.
fn ocr_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| (v * dpi as f32 / 96.0) as i32;
    let (x, y) = (cx - p(10.0), cy - p(9.0));
    let (s, t, l) = (p(20.0), p(2.0).max(1), p(6.0));
    let o = 0xFFFF_B347;
    for (ax, ay) in [(x, y), (x + s - l, y), (x, y + s - t), (x + s - l, y + s - t)] {
        c.fill_rect(ax, ay, l, t, o);
    }
    for (ax, ay) in [(x, y), (x + s - t, y), (x, y + s - l), (x + s - t, y + s - l)] {
        c.fill_rect(ax, ay, t, l, o);
    }
    for (i, w) in [12.0, 9.0, 11.0].iter().enumerate() {
        c.round_rect(x + p(4.0), y + p(5.0) + p(4.0 * i as f32), p(*w), p(2.0).max(1), 1.0, 0xFFC9_CED6);
    }
}

/// Значок «Пипетка»: наклонная пипетка с цветной каплей.
fn picker_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32, cy as f32);
    // стеклянная трубка от правого верхнего угла к левому нижнему
    let (ax, ay, bx, by) = (x + p(6.0), y - p(6.0), x - p(5.0), y + p(5.0));
    let w = p(2.6);
    c.poly(&[(ax - w, ay - w * 0.2), (ax + w * 0.2, ay + w), (bx + w * 0.4, by + w * 0.6), (bx - w * 0.6, by - w * 0.4)], 0xFFC9_D6E4);
    c.poly(&[(bx + w * 0.4, by + w * 0.6), (bx - w * 0.6, by - w * 0.4), (bx - p(3.2), by + p(3.2))], 0xFF8F_9CAD);
    // резиновая груша
    c.ellipse(ax + p(2.2), ay - p(2.2), p(4.0), p(4.0), 0xFF4B_515B);
    // капля цвета
    c.ellipse(bx - p(4.0), by + p(5.5), p(2.6), p(2.6), 0xFFFF_6FA8);
}

/// Значок «Погода»: солнце за тучкой.
fn weather_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32, cy as f32);
    c.ellipse(x + p(3.0), y - p(4.0), p(6.5), p(6.5), 0xFFFF_C83D);
    c.ellipse(x - p(3.5), y + p(2.0), p(5.5), p(5.0), 0xFFE8_EEF4);
    c.ellipse(x + p(2.5), y + p(1.0), p(6.0), p(5.5), 0xFFE8_EEF4);
    c.round_rect((x - p(9.0)) as i32, (y + p(1.5)) as i32, p(18.0) as i32, p(6.0) as i32, p(3.0), 0xFFE8_EEF4);
}

/// Значок «Праздники»: подарок.
fn gift_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32, cy as f32);
    c.round_rect((x - p(8.0)) as i32, (y - p(3.0)) as i32, p(16.0) as i32, p(11.0) as i32, p(2.0), 0xFFE0_5A4E);
    c.round_rect((x - p(9.0)) as i32, (y - p(7.0)) as i32, p(18.0) as i32, p(5.0) as i32, p(2.0), 0xFFF0_7A6A);
    c.fill_rect((x - p(1.5)) as i32, (y - p(7.0)) as i32, p(3.0) as i32, p(15.0) as i32, 0xFFFF_D45C);
    c.ellipse(x - p(3.5), y - p(9.0), p(3.0), p(2.0), 0xFFFF_D45C);
    c.ellipse(x + p(3.5), y - p(9.0), p(3.0), p(2.0), 0xFFFF_D45C);
}

/// Значок «Нейросети»: две звёздочки-искры.
fn ai_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let star = |c: &mut Canvas, x: f32, y: f32, r: f32, col: u32| {
        let k = r * 0.28;
        c.poly(&[(x, y - r), (x + k, y - k), (x + r, y), (x + k, y + k), (x, y + r), (x - k, y + k), (x - r, y), (x - k, y - k)], col);
    };
    let (x, y) = (cx as f32, cy as f32);
    star(c, x - p(2.0), y + p(1.5), p(8.5), 0xFF8B_6CF0);
    star(c, x + p(6.0), y - p(6.0), p(4.5), 0xFFC4_A8FF);
}
