//! Снимки меню котика и облачка: cargo run --example menus -- out_dir
use claudecat::canvas::Canvas;
use claudecat::menu::{preview, Item};
use claudecat::scene::{self, Face};
use claudecat::sprites::Sprites;
use claudecat::text::{Fonts, TextCache};

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let dpi = 120;
    let main = vec![
        Item::new(1, "Кошкин дом").hint("2× клик").icon("logo"),
        Item::new(2, "Котоглаз").checked(true).hint("Ctrl+Shift+E").icon("eye"),
        Item::new(3, "Магазин игрушек").hint("включено 9").icon("shop"),
        Item::new(4, "Почему тормозит?").icon("slow"),
        Item::new(5, "Открыть терминал…").icon("term"),
        Item::sep(),
        Item::new(6, "Мурометр").icon("meter"),
        Item::new(7, "Почистить лоток").hint("1,2 ГБ").icon("litter"),
        Item::new(8, "Мяу-свитчер").checked(false).icon("keys"),
        Item::new(9, "Погода сейчас").icon("bright"),
        Item::sep(),
        Item::new(10, "Без звука").checked(false).icon("mute"),
        Item::new(11, "Вернуть на место").icon("reset"),
        Item::sep(),
        Item::new(12, "Выход").icon("power"),
    ];
    let term = vec![
        Item::new(1, "Обычный терминал").hint("~\\Documents").icon("term"),
        Item::sep(),
        Item::new(2, "ClaudeCat").hint("~\\Documents\\ClaudeCat").icon("folder"),
        Item::new(3, "MyGame").hint("папки нет").enabled(false).icon("folder"),
        Item::sep(),
        Item::new(4, "Добавить проект…").icon("plus"),
        Item::new(5, "Убрать проект…").icon("minus"),
    ];
    let ask = vec![
        Item::info("Telegram: это ты?"),
        Item::info("Боту написал «Аня»"),
        Item::sep(),
        Item::new(1, "Да, это я").hint("котик будет слушаться этот чат"),
        Item::new(2, "Нет, не я").hint("не подключать"),
    ];
    let shots: Vec<(&str, Canvas)> = vec![
        ("menu_main", preview(&main, false, true, Some(6), dpi)),
        ("menu_main_light", preview(&main, true, false, Some(0), dpi)),
        ("menu_term", preview(&term, false, true, Some(2), dpi)),
        ("menu_ask", preview(&ask, false, true, Some(3), dpi)),
    ];
    for (name, c) in shots {
        save(&c, if name.ends_with("light") { 0xFFE8EAEE } else { 0xFF2A2D33 }, &format!("{out}/{name}.png"));
    }
    let fonts = Fonts::new(dpi);
    let mut cache = TextCache::default();
    let (unit, _) = scene::art_size(60);
    let sprites = Sprites::new(unit, scene::face_h(dpi));
    let mut c = Canvas::new(860, 420, 0xFF2A2D33);
    c.fill_rect(430, 0, 430, 420, 0xFFE8EAEE);
    let b = [
        ("Claude закончил ✓", "MyGame · 2:31", Face::Happy, None),
        ("Нужно разрешение", "MyGame · Claude ждёт тебя", Face::Alert, None),
        ("Остановился с ошибкой", "MyGame · 0:40", Face::Sad, None),
        ("Отправляю в Telegram…", "photo.jpg", Face::Happy, Some("Отмена")),
    ];
    for (i, (t, s, f, btn)) in b.iter().enumerate() {
        for light in [false, true] {
            let bc = scene::bubble(t, s, *f, 400, 70, light, &fonts, &mut cache, &sprites, *btn);
            blit(&mut c, &bc, if light { 445 } else { 15 }, 15 + i as i32 * 100);
        }
    }
    save(&c, 0, &format!("{out}/bubbles.png"));
}

fn blit(dst: &mut Canvas, src: &Canvas, x0: i32, y0: i32) {
    for y in 0..src.h {
        for x in 0..src.w {
            let p = src.px[(y * src.w + x) as usize];
            let a = p >> 24;
            if a == 0 {
                continue;
            }
            let un = |c: u32| ((c * 255 + a / 2) / a).min(255);
            let c = 0xFF00_0000 | un((p >> 16) & 0xFF) << 16 | un((p >> 8) & 0xFF) << 8 | un(p & 0xFF);
            dst.blend(x0 + x, y0 + y, c, a);
        }
    }
}

fn save(c: &Canvas, bg: u32, path: &str) {
    let mut out = Canvas::new(c.w, c.h, if bg == 0 { 0xFF00_0000 } else { bg });
    if bg != 0 {
        blit(&mut out, c, 0, 0);
    } else {
        out.px.clone_from(&c.px);
    }
    let f = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), c.w as u32, c.h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().unwrap();
    let mut data = Vec::with_capacity((c.w * c.h * 4) as usize);
    for &p in &out.px {
        data.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
    }
    wr.write_image_data(&data).unwrap();
}
