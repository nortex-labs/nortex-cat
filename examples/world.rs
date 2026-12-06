//! Мини-мир котика: каждая погода в несколько моментов времени на тёмной и
//! светлой панели. cargo run --example world -- out.png
use claudecat::art::Anim;
use claudecat::canvas::Canvas;
use claudecat::scene::{self, Sky, World};
use claudecat::sprites::Sprites;
use claudecat::state::Display;
use claudecat::text::{Fonts, TextCache};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "world.png".into());
    let wid_h = 60; // панель 48 логических при 125%
    let fonts = Fonts::new(120);
    let mut cache = TextCache::default();
    let (unit, _) = scene::art_size(wid_h);
    let sprites = Sprites::new(unit, scene::face_h(120));
    let rows: Vec<(Option<Sky>, bool)> = vec![
        (Some(Sky::Sun), false),
        (Some(Sky::Moon), false),
        (Some(Sky::Clouds), false),
        (Some(Sky::Rain), false),
        (Some(Sky::Downpour), true),
        (Some(Sky::Storm), false),
        (Some(Sky::Snow), false),
        (Some(Sky::Snow), true),
        (Some(Sky::Fog), false),
        (Some(Sky::Clouds), true),
    ];
    let times = [1000u32, 1130, 1260, 1390, 3000, 4200 * 2 + 1200, 7000];
    let cw = sprites.box_w + 10;
    let scale = 3;
    let w = (cw * times.len() as i32 * 2 + 30) * scale;
    let h = ((wid_h + 6) * rows.len() as i32 + 10) * scale;
    let mut c = Canvas::new(w, h, 0xFF101010);
    for (ri, (sky, wind)) in rows.iter().enumerate() {
        for (li, light) in [false, true].into_iter().enumerate() {
            for (ti, &t) in times.iter().enumerate() {
                let world = World { sky: *sky, wind: *wind, t, awake: ri == 0 };
                let anim = world.dress(if ri % 3 == 1 { Anim::Sleep } else { Anim::Idle });
                let d = Display { anim, line1: String::new(), line2: String::new(), accent: false, progress: None, fit: false };
                let wc = scene::widget(&d, anim, t / 125, false, sprites.box_w + 6, wid_h, light, &fonts, &mut cache, &sprites, &world);
                let x = 10 + li as i32 * (cw * times.len() as i32 + 10) + ti as i32 * cw;
                let y = 5 + ri as i32 * (wid_h + 6);
                let bg = if light { 0xFFE9E9EE } else { 0xFF202020 };
                for yy in 0..wid_h {
                    for xx in 0..wc.w {
                        let s = wc.px[(yy * wc.w + xx) as usize];
                        let a = s >> 24;
                        let mix = |sh: u32| {
                            let sc = (s >> sh) & 0xFF;
                            let bc = (bg >> sh) & 0xFF;
                            // в холсте цвета уже умножены на альфу
                            (sc + bc * (255 - a) / 255).min(255)
                        };
                        let col = 0xFF00_0000 | (mix(16) << 16) | (mix(8) << 8) | mix(0);
                        for dy in 0..scale {
                            for dx in 0..scale {
                                let (px, py) = ((x + xx) * scale + dx, (y + yy) * scale + dy);
                                if px < c.w && py < c.h {
                                    c.px[(py * c.w + px) as usize] = col;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let f = std::fs::File::create(&out).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), c.w as u32, c.h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().unwrap();
    let data: Vec<u8> = c.px.iter().flat_map(|&p| [(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]).collect();
    wr.write_image_data(&data).unwrap();
    println!("{out}");
}
