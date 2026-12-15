//! Магазин игрушек: включить или выключить то, что не входит в основу котика.

use crate::home::*;
use crate::toys::{Shelf, SHELVES};
use super::meter::alpha;

/// Коротко для плитки; целиком — подсказкой при наведении.
fn short(t: &Shelf) -> &'static str {
    match t.code {
        "litter" => "Чистит мусор: корзина, временные файлы, старое в «Загрузках»",
        "health" => "Ищет беды с доказательствами и прожорливые программы",
        "care" => "Обновляет программы и советует, что поменять в Windows",
        "eye" => "Окошко поверх игр: кадры, температура, загрузка",
        "week" => "Статистика за неделю: время, нажатия, километры мышкой",
        "switch" => "Сам исправляет «ghbdtn» на «привет»",
        "tools" => "Пипетка, текст с экрана, яркость и другие мелочи",
        "player" => "Что играет — на панели задач, с визуализатором",
        "ears" => "Громкость каждой программы и быстрый выбор наушников",
        "tg" => "Котик пишет на телефон: звонки, Claude, беды компьютера",
        "claude" => "Показывает, что делает Claude, Codex, Gemini",
        _ => t.about,
    }
}

impl Home {
    pub(in crate::home) fn shop_page(&mut self, c: &mut Canvas) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (x0, cw) = self.area(c.w);
        let y0 = self.header(c, x0, "Магазин игрушек", "Включи то, что нужно: выключенная игрушка не работает и не тратит ресурсы");
        let toys = crate::toys::current();
        let gap = p(12);
        let pad = p(18);
        // высота ряда — по самому длинному описанию в ряду
        // поиск и категории
        let fw = cw;
        c.round_rect(x0, y0, fw, p(40), p(12) as f32, self.pal.track);
        c.round_stroke(x0, y0, fw, p(40), p(12) as f32, 1.0, self.pal.border);
        // лупа
        let (mx, my) = (x0 + p(20), y0 + p(18));
        c.arc(mx as f32, my as f32, p(6) as f32, p(2) as f32, 1.0, self.pal.sub);
        let (a0, a1, d) = ((mx + p(4)) as f32, (mx + p(10)) as f32, p(1) as f32);
        c.poly(&[(a0 - d, a0 - d + (my - mx) as f32 + d * 2.0), (a0 + d, a0 - d + (my - mx) as f32), (a1 + d, a1 - d + (my - mx) as f32 + d * 2.0), (a1 - d, a1 + d + (my - mx) as f32)], self.pal.sub);
        let eh = p(22);
        self.edit_want = (x0 + p(38), y0 + (p(40) - eh) / 2, fw - p(52), eh);
        let q = if self.edit.is_null() {
            String::new()
        } else {
            let mut buf = [0u16; 128];
            let n = unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
            String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_lowercase()
        };
        let mut tx = x0;
        let mut ty = y0 + p(52);
        let on_n = SHELVES.iter().filter(|t| t.on(&toys)).count();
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
        let list: Vec<(usize, &crate::toys::Shelf)> = SHELVES
            .iter()
            .enumerate()
            .filter(|(_, t)| match self.shop_tag {
                0 => true,
                1 => t.on(&toys),
                n => t.tag == (n - 2) as usize,
            })
            .filter(|(_, t)| {
                q.is_empty() || {
                    let hay = format!("{} {} {}", t.name, t.about, crate::toys::TAGS[t.tag]).to_lowercase();
                    q.split_whitespace().all(|w| hay.contains(w))
                }
            })
            .collect();
        let mut y = ty + p(48);
        if list.is_empty() {
            let msg = if q.is_empty() { "Тут пока пусто".to_string() } else { format!("Не нашёл «{q}». Попробуй другое слово или «Все».") };
            let h = p(60);
            card(c, &self.pal, x0, y, cw, h, dpi);
            text_w(c, &msg, self.fonts.body, x0 + pad, y + p(20), cw - 2 * pad, self.pal.sub);
            return y + h;
        }
        // плитки: 4 в ряд, уже — по 3 или 2
        let cols = if cw >= p(900) { 4 } else if cw >= p(640) { 3 } else { 2 };
        let tw = (cw - gap * (cols - 1)) / cols;
        let inner = tw - 2 * pad;
        let ib = p(48);
        let small = self.fonts.small;
        for row in list.chunks(cols as usize) {
            let h = row.iter().map(|t| pad + ib + p(14) + p(24) + para_h(short(t.1), small, inner) + p(14) + p(16) + pad).max().unwrap_or(0).max(p(190));
            for (i, &(n, t)) in row.iter().enumerate() {
                let x = x0 + i as i32 * (tw + gap);
                let on = t.on(&toys);
                let col = neon(tab_color(t.icon), self.light, self.look.1 == 1);
                let what = Hit::Shelf(n as u8, !on);
                let hot = self.hit(x, y, tw, h, what);
                card(c, &self.pal, x, y, tw, h, dpi);
                let r = p(14) as f32;
                if hot {
                    c.round_rect(x + 1, y + 1, tw - 2, h - 2, r, self.pal.hover);
                }
                if on {
                    c.round_stroke(x, y, tw, h, r, 1.0, alpha(col, 0x73));
                } else if hot {
                    c.round_stroke(x, y, tw, h, r, 1.0, alpha(self.pal.accent, 0x50));
                }
                let (bx, by) = (x + pad, y + pad);
                if on {
                    c.glow(bx, by, ib, ib, r, p(10), alpha(col, 0x30));
                    c.round_rect(bx, by, ib, ib, r, alpha(col, 0x24));
                    c.round_stroke(bx, by, ib, ib, r, 1.0, alpha(col, 0x80));
                } else {
                    c.round_rect(bx, by, ib, ib, r, self.pal.track);
                    c.round_stroke(bx, by, ib, ib, r, 1.0, self.pal.border);
                }
                self.line_icon(c, t.icon, bx + ib / 2, by + ib / 2, p(24), if on { col } else { self.pal.sub });
                self.switch(c, x + tw - pad - p(44), by, on);
                let mut ty2 = by + ib + p(14);
                text_w(c, t.name, self.fonts.bold, x + pad, ty2, inner, self.pal.text);
                ty2 += p(24);
                para(c, short(t), small, x + pad, ty2, inner, self.pal.sub);
                let tag = crate::toys::TAGS[t.tag];
                text_w(c, tag, small, x + pad, y + h - pad - p(16), inner, if on { col } else { alpha(self.pal.sub, 0xA0) });
                if hot {
                    self.tip = Some((x + tw, y + h / 2, t.about.to_string()));
                }
            }
            y += h + gap;
        }
        y - gap
    }

    /// Контурный значок (как в меню) в цвете `col`, по центру `cx, cy`; нет контура — старый значок.
    pub(in crate::home) fn line_icon(&self, c: &mut Canvas, icon: &str, cx: i32, cy: i32, size: i32, col: u32) {
        let d = crate::icons::path(icon);
        if d.is_empty() {
            self.toy_icon(c, icon, cx, cy);
            return;
        }
        let (x, y) = ((cx - size / 2) as f32, (cy - size / 2) as f32);
        crate::icons::draw(c, d, x, y, size as f32, 4.5, (col & 0x00FF_FFFF) | 0x2C00_0000);
        crate::icons::draw(c, d, x, y, size as f32, 1.8, col);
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
            None if icon == "music" => music_icon(c, cx, cy, dpi),
            None => c.paw(cx as f32, cy as f32, p(13) as f32, self.pal.accent),
        }
    }
}

/// Значок «Плеер»: пластинка с оранжевой серединкой и нотка.
fn music_icon(c: &mut Canvas, cx: i32, cy: i32, dpi: u32) {
    let p = |v: f32| v * dpi as f32 / 96.0;
    let (x, y) = (cx as f32 - p(2.0), cy as f32 + p(1.0));
    // пластинка с бороздками
    c.ellipse(x, y, p(9.5), p(9.5), 0xFF2E_2A33);
    c.ellipse(x, y, p(7.2), p(7.2), 0xFF45_3F4C);
    c.ellipse(x, y, p(6.2), p(6.2), 0xFF2E_2A33);
    c.ellipse(x, y, p(3.6), p(3.6), 0xFFD9_7757);
    c.ellipse(x, y, p(1.0), p(1.0), 0xFFF4_EEE2);
    c.ellipse(x - p(3.0), y - p(4.5), p(1.6), p(1.0), 0x55FF_FFFF);
    // нотка справа сверху
    let (nx, ny) = (cx as f32 + p(7.0), cy as f32 - p(1.0));
    c.ellipse(nx, ny + p(5.0), p(2.6), p(2.1), 0xFFFF_B26B);
    c.round_rect((nx + p(1.4)) as i32, (ny - p(8.0)) as i32, p(1.6).max(1.0) as i32, p(13.0) as i32, p(0.8), 0xFFFF_B26B);
    c.poly(&[(nx + p(3.0), ny - p(8.0)), (nx + p(7.0), ny - p(5.0)), (nx + p(3.0), ny - p(3.5))], 0xFFFF_B26B);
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
