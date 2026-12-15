//! Рисует все анимации и примеры плашки в PNG, чтобы проверить картинку
//! без запуска окна: cargo run --example preview -- out.png
use claudecat::art::Anim;
use claudecat::canvas::Canvas;
use claudecat::scene::{self, Face};
use claudecat::sprites::Sprites;
use claudecat::state::Display;
use claudecat::text::{Fonts, TextCache};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "preview.png".into());
    let wid_w = 238; // 190 логических при 125%
    let wid_h = 60; // панель задач 48 логических при 125%
    let fonts = Fonts::new(120);
    let mut cache = TextCache::default();
    let (unit, _) = scene::art_size(wid_h);
    let sprites = Sprites::new(unit, scene::face_h(120));

    // Каждая анимация: 8 моментов времени в натуральную величину на тёмной панели.
    let times: Vec<u32> = (0..8).map(|i| i * 4).collect();
    let cell = sprites.box_w + 10;
    let samples = [
        ("Думает…", "MyGame · 0:12", Anim::Think, None, false),
        ("Правит PlayerController.cs", "3/5 · Пишу тесты", Anim::Type, Some((3, 5)), false),
        ("Ждёт: cargo build --release", "ClaudeCat · 1:48", Anim::Wait, None, false),
        ("Нужно разрешение", "MyGame", Anim::Alert, None, true),
        ("Готово ✓", "MyGame · 2:31", Anim::Happy, None, false),
        ("Остановился с ошибкой", "MyGame · 0:40", Anim::Sad, None, true),
        ("", "", Anim::Sleep, None, false),
    ];
    let w = (cell * times.len() as i32 + 20).max(wid_w * 2 + 40);
    let h = (wid_h + 6) * Anim::ALL.len() as i32 + (wid_h + 10) * samples.len() as i32 + 120;
    let mut c = Canvas::new(w, h, 0xFF1C1C1C);
    for (row, anim) in Anim::ALL.iter().enumerate() {
        for (col, &t) in times.iter().enumerate() {
            let d = Display { anim: *anim, line1: String::new(), line2: String::new(), accent: false, progress: None, fit: false };
            let wc = scene::widget(&d, *anim, t, false, sprites.box_w + 6, wid_h, false, &fonts, &mut cache, &sprites, &Default::default());
            let (x, y) = (10 + col as i32 * cell, 10 + row as i32 * (wid_h + 6));
            c.fill_rect(x, y, sprites.box_w + 6, wid_h, 0xFF202020);
            blit(&mut c, &wc, x, y);
        }
    }
    let y0 = 20 + (wid_h + 6) * Anim::ALL.len() as i32;
    for (i, (l1, l2, anim, progress, accent)) in samples.iter().enumerate() {
        let d = Display { anim: *anim, line1: l1.to_string(), line2: l2.to_string(), accent: *accent, progress: *progress, fit: false };
        for (j, light) in [false, true].iter().enumerate() {
            let bg = if *light { 0xFFEEEEEE } else { 0xFF202020 };
            let x = 10 + j as i32 * (wid_w + 20);
            let y = y0 + i as i32 * (wid_h + 10);
            c.fill_rect(x, y, wid_w, wid_h, bg);
            let wc = scene::widget(&d, *anim, 9, false, wid_w, wid_h, *light, &fonts, &mut cache, &sprites, &Default::default());
            blit(&mut c, &wc, x, y);
        }
    }
    let by = y0 + samples.len() as i32 * (wid_h + 10) + 10;
    let b1 = scene::bubble("Claude закончил ✓", "MyGame · 2:31", Face::Happy, 325, 70, false, &fonts, &mut cache, &sprites, None);
    blit(&mut c, &b1, 10, by);
    let b2 = scene::bubble("Нужно разрешение", "MyGame · Claude ждёт тебя", Face::Alert, 325, 70, true, &fonts, &mut cache, &sprites, None);
    c.fill_rect(345, by - 5, 335, 80, 0xFFDDDDDD);
    blit(&mut c, &b2, 350, by);
    save(&c, &out);
    println!("saved {out}");
}

fn blit(dst: &mut Canvas, src: &Canvas, x0: i32, y0: i32) {
    for y in 0..src.h {
        for x in 0..src.w {
            let p = src.px[(y * src.w + x) as usize];
            let a = p >> 24;
            if a == 0 {
                continue;
            }
            // src премультиплицирован: распакуем обратно для blend
            let un = |c: u32| ((c * 255 + a / 2) / a).min(255);
            let c = 0xFF00_0000 | un((p >> 16) & 0xFF) << 16 | un((p >> 8) & 0xFF) << 8 | un(p & 0xFF);
            dst.blend(x0 + x, y0 + y, c, a);
        }
    }
}

fn save(c: &Canvas, path: &str) {
    let f = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), c.w as u32, c.h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().unwrap();
    let mut data = Vec::with_capacity((c.w * c.h * 4) as usize);
    for &p in &c.px {
        data.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
    }
    wr.write_image_data(&data).unwrap();
}
