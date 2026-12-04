//! Лоток: что занимает место — большие папки, большие и одинаковые файлы.

use crate::home::*;
use crate::space;

impl Home {
    /// Карточки «Что занимает место». Возвращает низ.
    pub(in crate::home) fn space_cards(&mut self, c: &mut Canvas, x0: i32, mut y: i32, cw: i32) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let (gap, pad) = (p(14), p(16));
        let v = space::view();

        let Some(r) = v.report.as_ref().filter(|_| !v.scanning) else {
            let h = p(96);
            card(c, &self.pal, x0, y, cw, h, dpi);
            text(c, "Что занимает место", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
            let s = if v.scanning {
                format!("{}… просмотрено {} файлов", if v.stage.is_empty() { "Смотрю" } else { &v.stage }, fmt_num(v.seen))
            } else {
                "Самые большие папки на всех дисках, большие файлы и одинаковые копии. Минута-другая.".to_string()
            };
            text_w(c, &s, self.fonts.small, x0 + pad, y + p(48), cw - 2 * pad - p(180), self.pal.sub);
            self.button(c, x0 + cw - pad - p(160), y + p(40), p(160), p(36), if v.scanning { "Смотрю…" } else { "Посмотреть" }, !v.scanning, Hit::SpaceScan);
            return y + h + gap;
        };

        // большие папки: где мы сейчас и что внутри
        let cur = self.space_node.min(r.nodes.len().saturating_sub(1));
        let node = &r.nodes[cur];
        let kids: Vec<usize> = node.kids.iter().copied().take(8).collect();
        let rh = p(44);
        let h = p(92) + kids.len().max(1) as i32 * rh + p(10);
        card(c, &self.pal, x0, y, cw, h, dpi);
        text(c, "Что занимает место", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        let right = format!("просмотрено {} файлов за {}", fmt_num(r.files), fmt_secs_short(r.secs));
        text_r(c, &right, self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        let mut bx = x0 + pad;
        if node.parent.is_some() {
            self.button(c, bx, y + p(42), p(90), p(32), "← Назад", false, Hit::SpaceUp);
            bx += p(100);
        }
        let title = format!("{} — {}", if node.path.is_empty() { node.name.clone() } else { node.path.trim_end_matches('\\').to_string() }, fmt_bytes(node.size));
        let bw_open = if node.path.is_empty() { 0 } else { p(110) };
        text_w(c, &title, self.fonts.bold, bx, y + p(48), x0 + cw - pad - bx - bw_open - p(130) - p(12), self.pal.text);
        if !node.path.is_empty() {
            self.button(c, x0 + cw - pad - p(130) - p(8) - bw_open, y + p(42), bw_open, p(32), "Открыть", false, Hit::SpaceOpen);
        }
        self.button(c, x0 + cw - pad - p(130), y + p(42), p(130), p(32), "Заново", false, Hit::SpaceScan);
        let ly = y + p(86);
        if kids.is_empty() {
            text(c, "Внутри нет папок больше 50 МБ.", self.fonts.body, x0 + pad, ly + p(10), self.pal.sub);
        }
        let max = kids.first().map_or(1, |&k| r.nodes[k].size.max(1));
        for (i, &k) in kids.iter().enumerate() {
            let n = &r.nodes[k];
            let ry = ly + i as i32 * rh;
            let (rx, rw) = (x0 + p(6), cw - p(12));
            if self.hit(rx, ry, rw, rh - p(4), Hit::SpaceInto(k as u32)) {
                c.round_rect(rx, ry, rw, rh - p(4), p(9) as f32, self.pal.hover);
            }
            let bar_w = ((cw - 2 * pad - p(240) - p(100)) as f64 * n.size as f64 / max as f64) as i32;
            text_w(c, &n.name, self.fonts.bold, x0 + pad, ry + p(4), p(230), self.pal.text);
            let share = if node.size > 0 { n.size as f64 / node.size as f64 * 100.0 } else { 0.0 };
            text(c, &format!("{share:.0}% · внутри {}", if n.kids.is_empty() { "мелочь".to_string() } else { count(n.kids.len() as u64, "большая папка", "большие папки", "больших папок") }), self.fonts.small, x0 + pad, ry + p(22), self.pal.sub);
            c.round_rect(x0 + pad + p(240), ry + p(14), bar_w.max(p(3)), p(10), p(5) as f32, self.pal.accent);
            text_r(c, &fmt_bytes(n.size), self.fonts.bold, x0 + cw - pad, ry + p(10), self.pal.text);
        }
        y += h + gap;

        // большие файлы
        if !r.big.is_empty() {
            let files: Vec<(u8, u16, u16, &space::File)> = r.big.iter().take(14).enumerate().map(|(i, f)| (0u8, i as u16, 0u16, f)).collect();
            y = self.file_card(c, x0, y, cw, "Большие файлы", "твои можно убрать в Корзину", &files, &v) + gap;
        }

        // одинаковые
        if !r.dups.is_empty() {
            let extra: u64 = r.dups.iter().map(|g| g[0].size * (g.len() as u64 - 1)).sum();
            let mut hh = p(46);
            for g in &r.dups {
                hh += p(30) + g.len() as i32 * p(44);
            }
            hh += p(8);
            card(c, &self.pal, x0, y, cw, hh, dpi);
            text(c, "Одинаковые файлы", self.fonts.head, x0 + pad, y + pad, self.pal.sub);
            text_r(c, &format!("лишнего {}", fmt_bytes(extra)), self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
            let mut gy = y + p(46);
            for (gi, g) in r.dups.iter().enumerate() {
                text_w(c, &format!("{} — {} по {}", g[0].name, count(g.len() as u64, "копия", "копии", "копий"), fmt_bytes(g[0].size)), self.fonts.bold, x0 + pad, gy + p(4), cw - 2 * pad, self.pal.text);
                gy += p(30);
                for (fi, f) in g.iter().enumerate() {
                    gy = self.file_row(c, x0, gy, cw, (1, gi as u16, fi as u16), f, &v, true);
                }
            }
            y += hh + gap;
        }
        y
    }

    #[allow(clippy::too_many_arguments)]
    fn file_card(&mut self, c: &mut Canvas, x0: i32, y: i32, cw: i32, title: &str, right: &str, files: &[(u8, u16, u16, &space::File)], v: &space::View) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let h = p(46) + files.len() as i32 * p(44) + p(8);
        card(c, &self.pal, x0, y, cw, h, dpi);
        text(c, title, self.fonts.head, x0 + pad, y + pad, self.pal.sub);
        text_r(c, right, self.fonts.small, x0 + cw - pad, y + pad + p(1), self.pal.sub);
        let mut ry = y + p(46);
        for (k, a, b, f) in files {
            ry = self.file_row(c, x0, ry, cw, (*k, *a, *b), f, v, false);
        }
        y + h
    }

    /// Строка файла: имя, папка, размер, «В Корзину» или «Показать». Возвращает низ.
    #[allow(clippy::too_many_arguments)]
    fn file_row(&mut self, c: &mut Canvas, x0: i32, ry: i32, cw: i32, id: (u8, u16, u16), f: &space::File, v: &space::View, dup: bool) -> i32 {
        let dpi = self.dpi;
        let p = move |v: i32| px(v, dpi);
        let pad = p(16);
        let rh = p(44);
        let (rx, rw) = (x0 + p(6), cw - p(12));
        if self.hit(rx, ry, rw - p(140), rh - p(4), Hit::SpaceShow(id.0, id.1, id.2)) {
            c.round_rect(rx, ry, rw - p(140), rh - p(4), p(9) as f32, self.pal.hover);
        }
        let note = v.notes.iter().find(|n| n.0 == f.path);
        let dir = std::path::Path::new(&f.path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let tw = cw - 2 * pad - p(140) - p(90);
        let (name, sub) = if dup { (dir.clone(), String::new()) } else { (f.name.clone(), dir.clone()) };
        text_w(c, &name, if dup { self.fonts.body } else { self.fonts.bold }, x0 + pad, ry + p(4), tw, self.pal.text);
        let sub = note.map_or(sub, |n| n.2.clone());
        let sub_col = note.map_or(self.pal.sub, |n| if n.1 { self.pal.accent } else { self.pal.warn });
        text_w(c, &sub, self.fonts.small, x0 + pad, ry + p(23), tw, sub_col);
        if !dup {
            text_r(c, &fmt_bytes(f.size), self.fonts.bold, x0 + cw - pad - p(140), ry + p(10), self.pal.text);
        }
        let (bw, bx, by) = (p(130), x0 + cw - pad - p(130), ry + p(5));
        if f.mine {
            let sure = self.space_confirm.is_some_and(|(k, at)| k == id && at.elapsed() < Duration::from_secs(5));
            self.button(c, bx, by, bw, p(32), if sure { "Точно?" } else { "В Корзину" }, sure, Hit::SpaceTrash(id.0, id.1, id.2));
        } else {
            self.button(c, bx, by, bw, p(32), "Показать", false, Hit::SpaceShow(id.0, id.1, id.2));
        }
        ry + rh
    }
}

fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(ch);
    }
    out
}

fn fmt_secs_short(s: u64) -> String {
    if s < 60 {
        format!("{s} с")
    } else {
        format!("{} мин {} с", s / 60, s % 60)
    }
}

/// Путь файла по кнопке: 0 — большие, 1 — одинаковые, 2 — старое в «Загрузках».
pub(in crate::home) fn space_path(h: &Home, kind: u8, a: u16, b: u16) -> Option<(String, bool)> {
    match kind {
        0 => space::view().report?.big.get(a as usize).map(|f| (f.path.clone(), f.mine)),
        1 => space::view().report?.dups.get(a as usize)?.get(b as usize).map(|f| (f.path.clone(), f.mine)),
        _ => h.litter.as_ref()?.downloads.get(a as usize).map(|o| (o.path.clone(), true)),
    }
}
