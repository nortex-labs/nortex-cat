//! Рисует окно «Кошкин дом» на выдуманных цифрах, чтобы проверить картинку
//! без запуска котика: cargo run --release --example home -- out_dir [страница]
use claudecat::app::CatState;
use claudecat::audio::{App, Dev, View};
use claudecat::config::City;
use claudecat::weather::Weather;
use claudecat::canvas::Canvas;
use claudecat::config::Overlay;
use claudecat::home::{render_page, Page};
use claudecat::litter::{OldFile, Pile, Report as Litter};
use claudecat::sensors::{Battery, Disk, Gpu, History, Snapshot, HISTORY, STEPS};

fn main() {
    let dir = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let only = std::env::args().nth(2).unwrap_or_default();
    let gb = 1u64 << 30;
    let snap = Snapshot {
        cpu: 37.0,
        cores: (0..12).map(|i| [62.0, 18.0, 5.0, 91.0, 30.0, 12.0][i % 6]).collect(),
        cpu_mhz: Some(3480.0),
        ram_used: 11 * gb,
        ram_total: 16 * gb,
        disks: vec![
            Disk { root: "C:".into(), label: String::new(), total: 352 * gb, free: 125 * gb, removable: false },
            Disk { root: "D:".into(), label: "Игры".into(), total: 600 * gb, free: 21 * gb, removable: false },
            Disk { root: "E:".into(), label: String::new(), total: 58 * gb, free: 40 * gb, removable: true },
        ],
        disk_read: 1.4 * 1048576.0,
        disk_write: 12.0 * 1048576.0,
        disk_active: 6.0,
        net_down: 2.3 * 1048576.0,
        net_up: 96.0 * 1024.0,
        gpus: vec![
            Gpu { name: "AMD Radeon 740M Graphics".into(), luid: "a".into(), load: 8.0, vram_used: 420 << 20, vram_total: 512 << 20, ..Default::default() },
            Gpu {
                name: "NVIDIA GeForce RTX 4050 Laptop GPU".into(),
                luid: "b".into(),
                nvidia: true,
                load: 64.0,
                vram_used: 3 * gb + gb / 2,
                vram_total: 6 * gb,
                temp: Some(71.0),
                power: Some(48.0),
            },
        ],
        temp: Some(56.0),
        battery: Some(Battery { percent: 78, on_ac: false, charging: false, rate_w: Some(-23.4), health: Some(91.0), secs_left: Some(2 * 3600 + 15 * 60) }),
        uptime: 3 * 86400 + 5 * 3600,
        fps: Default::default(),
    };
    let mut hist = History::default();
    for i in 0..HISTORY {
        let t = i as f32 / 6.0;
        hist.cpu.push_back(35.0 + 20.0 * t.sin() + 10.0 * (t * 2.7).cos());
        hist.ram.push_back(66.0 + 3.0 * (t * 0.5).sin());
        hist.down.push_back((1.5 + 1.2 * (t * 1.3).sin().max(0.0)) * 1048576.0);
        hist.up.push_back((0.1 + 0.08 * t.cos().abs()) * 1048576.0);
        hist.gpu.entry("a".into()).or_default().push_back(8.0 + 4.0 * t.sin());
        hist.gpu.entry("b".into()).or_default().push_back(55.0 + 15.0 * (t * 0.8).sin());
    }
    // графики за минуту, 5 минут и час: всплески раз в несколько минут
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    for back in (0..3600u64).rev() {
        let t = (3600 - back) as f32;
        let bump = |c: f32, w: f32| (-(t - c).powi(2) / (2.0 * w * w)).exp();
        let cpu = 22.0 + 6.0 * (t / 7.0).sin() + 3.0 * (t / 2.3).cos() + 48.0 * bump(3570.0, 4.0) + 30.0 * bump(3420.0, 20.0) + 40.0 * bump(1800.0, 90.0);
        let vals = [
            ("cpu", cpu),
            ("ram", 64.0 + 3.0 * (t / 300.0).sin() + 4.0 * bump(3570.0, 30.0)),
            ("gpu:a", 8.0 + 4.0 * (t / 5.0).sin()),
            ("gpu:b", 55.0 + 15.0 * (t / 8.0).sin()),
            ("down", ((1.5 + 1.2 * (t / 4.0).sin().max(0.0)) * 1048576.0) as f32),
            ("up", ((0.1 + 0.08 * (t / 6.0).cos().abs()) * 1048576.0) as f32),
        ];
        for (k, v) in vals {
            let tr = hist.tracks.entry(k.to_string()).or_default();
            for (i, step) in STEPS.iter().enumerate() {
                tr[i].add(v, now - back, *step);
            }
        }
    }
    claudecat::fleas::preview_tops(claudecat::fleas::Tops {
        at: now - 30,
        cpu: vec![("Браузер".into(), 41.0), ("Антивирус Windows".into(), 12.0), ("Telegram".into(), 4.0)],
        mem: vec![("Браузер".into(), 3 << 30), ("Telegram".into(), 610 << 20), ("Проводник".into(), 280 << 20)],
        gpu: vec![("Браузер".into(), 6.0)],
        net: vec![("Браузер".into(), 38), ("Telegram".into(), 6)],
    });
    let eye = Overlay { on: true, items: vec!["cpu".into(), "ram".into(), "gpu".into(), "gputemp".into(), "net".into(), "clock".into()], ..Default::default() };
    let dev = |name: &str, sub: &str, default: bool, level: f32| Dev { id: name.into(), name: name.into(), sub: sub.into(), default, calls: false, level };
    let app = |name: &str, volume: f32, muted: bool, level: f32, system: bool| App { key: name.into(), name: name.into(), icon: None, volume, muted, level, system };
    let ears = View {
        ok: true,
        outs: vec![dev("Динамики", "Realtek(R) Audio", true, 0.4), dev("Наушники", "HyperX Cloud II", false, 0.0)],
        ins: vec![
            dev("Микрофон", "HyperX Cloud II", true, 0.35),
            Dev { calls: true, ..dev("Микрофонный массив", "Realtek(R) Audio", false, 0.01) },
        ],
        out_vol: Some((0.64, false)),
        in_vol: Some((0.8, false)),
        apps: vec![
            app("Google Chrome", 1.0, false, 0.5, false),
            app("Discord", 0.45, false, 0.08, false),
            app("Spotify", 0.7, true, 0.0, false),
            app("Системные звуки", 0.9, false, 0.0, true),
        ],
        mic_blocked: false,
    };
    let kitty = CatState {
        city: Some(City { name: "Лондон".into(), full: "Лондон, Англия, Британия".into(), lat: 51.5, lon: -0.12 }),
        weather: Some(Weather { temp: 6.4, code: 61, is_day: true, soon_code: 61, soon_prob: 80, wind: 12.0 }),
        birthday: Some((14, 3)),
        born: 20261126,
        chatty: 1,
    };
    // блохи — настоящие с этого компьютера (только для картинки)
    let want_fleas = only.is_empty() || only == "fleas";
    claudecat::fleas::set_fast(want_fleas);
    let mut fleas = None;
    for _ in 0..if want_fleas { 60 } else { 0 } {
        std::thread::sleep(std::time::Duration::from_millis(500));
        fleas = claudecat::fleas::latest();
        if fleas.as_ref().is_some_and(|r| r.progs.iter().any(|p| p.cpu > 0.0)) {
            break;
        }
    }
    // лоток — выдуманный
    let mb = 1u64 << 20;
    let old = |name: &str, bytes: u64, days: u32, dir: bool| OldFile { path: format!(r"C:\Users\Кот\Downloads\{name}"), name: name.into(), bytes, days, dir };
    let litter = Litter {
        piles: [Pile { bytes: 3 * gb + 300 * mb, files: 18342 }, Pile { bytes: 412 * mb, files: 7 }, Pile { bytes: gb + 80 * mb, files: 231 }, Pile { bytes: 640 * mb, files: 2210 }],
        bin_old: Pile { bytes: gb, files: 12 },
        bin: Some((2 * gb + 512 * mb, 41)),
        downloads: vec![
            old("ubuntu-24.04-desktop-amd64.iso", 5 * gb + 700 * mb, 240, false),
            old("Фото с моря", gb + 200 * mb, 410, true),
            old("setup_game_v1.2.exe", 820 * mb, 130, false),
            old("lecture_notes.pdf", 14 * mb, 95, false),
        ],
        downloads_dir: r"C:\Users\Кот\Downloads".into(),
    };
    // «Советы» и «Обновления» берут данные сами — дождёмся их (только чтение)
    if only.is_empty() || only == "tips" || only == "updates" {
        claudecat::tips::scan();
        claudecat::updates::refresh();
        for _ in 0..300 {
            if !claudecat::tips::view().scanning && !claudecat::updates::view().scanning {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    if only == "litter" && std::env::var_os("CLAUDECAT_SPACE_ROOT").is_some() {
        claudecat::space::scan();
        std::thread::sleep(std::time::Duration::from_millis(300));
        while claudecat::space::view().scanning {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    if only.is_empty() || only == "health" {
        claudecat::health::scan();
        for _ in 0..300 {
            if claudecat::health::view().scanned.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    let pages = [(Page::Meter, "meter"), (Page::Eye, "eye"), (Page::Ears, "ears"), (Page::Cat, "cat"), (Page::Fleas, "fleas"), (Page::Litter, "litter"), (Page::Alarm, "alarm"), (Page::Tg, "tg"), (Page::Switch, "switch"), (Page::Tips, "tips"), (Page::Updates, "updates"), (Page::Shop, "shop"), (Page::Ai, "ai"), (Page::Health, "health"), (Page::Week, "week"), (Page::Prefs, "prefs"), (Page::Tools, "tools"), (Page::Player, "player")];
    // витрина: часть игрушек включена
    let mut toys = claudecat::toys::Toys::default();
    for t in [claudecat::toys::Toy::Claude, claudecat::toys::Toy::Weather, claudecat::toys::Toy::Holidays, claudecat::toys::Toy::Health, claudecat::toys::Toy::Fleas, claudecat::toys::Toy::Week, claudecat::toys::Toy::Tools, claudecat::toys::Toy::Picker, claudecat::toys::Toy::Ocr, claudecat::toys::Toy::Drop, claudecat::toys::Toy::Player] {
        toys.set(t, true);
    }
    claudecat::toys::publish(&toys);
    for (page, name) in pages.into_iter().filter(|(_, n)| only.is_empty() || *n == only) {
        for (light, theme) in [(false, "dark"), (true, "light")] {
            let c = render_page(page, &snap, &hist, &eye, &ears, &kitty, fleas.as_ref(), Some(&litter), light, 120);
            save(&c, &format!("{dir}/home_{name}_{theme}.png"));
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
    println!("{path}");
}
