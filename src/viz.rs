//! Визуализатор «Плеера» на плашке.
//!
//! - «Полоски» — уровень звука той программы, что играет (измеритель микшера
//!   Windows): почти ничего не стоит.
//! - «Спектр» — что звучит в динамиках (WASAPI loopback, микрофон не трогается)
//!   + своя маленькая FFT на 32 полосы. Свой поток, живёт, только пока плашка
//!   видна и музыка играет; через 2 секунды без спроса закрывается сам.
//! - «Волна» — тот же звук, нарисованный волной.
//!
//! Цвет — главный цвет обложки (или оранжевый котика, или как текст).

use crate::canvas::Canvas;
use crate::scene::px;
use crate::sprites::Img;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Режимы (номер — `config::Player::viz`).
pub const MODES: [&str; 4] = ["Выкл", "Полоски", "Спектр", "Волна"];
/// Цвет (номер — `config::Player::viz_color`).
pub const COLORS: [&str; 3] = ["Из обложки", "Цвет плеера", "Как текст"];
pub const BANDS: usize = 32;
/// Точек волны.
pub const WAVE: usize = 64;
const N: usize = 2048;
/// Сколько поток ждёт спроса, прежде чем закрыться.
const IDLE: Duration = Duration::from_secs(2);

/// Что слышно сейчас.
#[derive(Clone)]
pub struct Frame {
    /// Полосы от низких к высоким, 0..1, уже сглажены (быстро вверх, плавно вниз).
    pub bands: [f32; BANDS],
    /// Волна −1..1 (с автоусилением).
    pub wave: [f32; WAVE],
}

impl Default for Frame {
    fn default() -> Self {
        Frame { bands: [0.0; BANDS], wave: [0.0; WAVE] }
    }
}

struct Shared {
    asked: Instant,
    running: bool,
    /// Открыть звук не вышло — не пытаться снова до этого времени.
    retry: Option<Instant>,
    frame: Frame,
    ok: bool,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

fn lock() -> std::sync::MutexGuard<'static, Option<Shared>> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Свежий кадр «Спектра» и «Волны». Сам запускает поток; не спрашивают — поток уходит.
/// None — звук не открылся (нет устройства вывода).
pub fn spectrum() -> Option<Frame> {
    let now = Instant::now();
    let mut g = lock();
    let s = g.get_or_insert_with(|| Shared { asked: now, running: false, retry: None, frame: Frame::default(), ok: false });
    s.asked = now;
    if !s.running && s.retry.is_none_or(|t| now >= t) {
        s.running = true;
        s.ok = true;
        s.frame = Frame::default();
        if std::thread::Builder::new().name("viz".into()).spawn(run).is_err() {
            s.running = false;
        }
    }
    s.ok.then(|| s.frame.clone())
}

fn run() {
    unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32);
    }
    let mut an = Analyzer::new();
    let mut lb: Option<crate::audio::Loopback> = None;
    let mut buf: Vec<f32> = Vec::with_capacity(N * 2);
    let mut chunk = Vec::with_capacity(4096);
    let mut checked = Instant::now();
    let mut last = Instant::now();
    let mut fails = 0;
    loop {
        if lock().as_ref().is_none_or(|s| s.asked.elapsed() >= IDLE) {
            break;
        }
        if lb.is_none() {
            lb = crate::audio::Loopback::open();
            if lb.is_none() {
                fails += 1;
                if fails >= 3 {
                    let mut g = lock();
                    if let Some(s) = g.as_mut() {
                        s.ok = false;
                        s.retry = Some(Instant::now() + Duration::from_secs(10));
                    }
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            fails = 0;
        }
        let l = lb.as_ref().unwrap();
        chunk.clear();
        let alive = l.read(&mut chunk);
        if !alive || (checked.elapsed() >= Duration::from_secs(2) && {
            checked = Instant::now();
            l.moved()
        }) {
            lb = None;
            continue;
        }
        buf.extend_from_slice(&chunk);
        if buf.len() > N * 2 {
            buf.drain(..buf.len() - N * 2);
        }
        let dt = last.elapsed().as_secs_f32();
        if dt >= 0.03 {
            last = Instant::now();
            let rate = l.rate;
            an.feed(&buf, rate, dt);
            if let Some(s) = lock().as_mut() {
                s.frame = an.frame.clone();
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    drop(lb);
    if let Some(s) = lock().as_mut() {
        s.running = false;
    }
}

// ---------------------------------------------------------------- разбор звука

struct Analyzer {
    win: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    frame: Frame,
    /// Автоусиление волны: недавний пик.
    peak: f32,
}

impl Analyzer {
    fn new() -> Analyzer {
        let win = (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (N - 1) as f32).cos()).collect();
        Analyzer { win, re: vec![0.0; N], im: vec![0.0; N], frame: Frame::default(), peak: 0.05 }
    }

    /// Последние `N` отсчётов → полосы и волна. `dt` — сколько прошло с прошлого раза.
    fn feed(&mut self, buf: &[f32], rate: u32, dt: f32) {
        let s = &buf[buf.len().saturating_sub(N)..];
        let pad = N - s.len();
        for i in 0..N {
            self.re[i] = if i < pad { 0.0 } else { s[i - pad] * self.win[i] };
            self.im[i] = 0.0;
        }
        fft(&mut self.re, &mut self.im);
        let raw = bands(&self.re, &self.im, rate);
        // быстро вверх, плавно вниз (~1,6 высоты в секунду)
        let fall = 1.6 * dt;
        for (b, r) in self.frame.bands.iter_mut().zip(raw) {
            *b = if r > *b { *b + (r - *b) * 0.7 } else { (*b - fall).max(r) };
        }
        // волна: от точки, где звук идёт вверх через ноль (так она не дрожит)
        let take = N / 4;
        let start = s.len().saturating_sub(take * 2);
        let tail = &s[start..];
        let trig = (1..tail.len().saturating_sub(take)).find(|&i| tail[i - 1] <= 0.0 && tail[i] > 0.0).unwrap_or(0);
        let seg = &tail[trig..(trig + take).min(tail.len())];
        let pk = seg.iter().fold(0f32, |m, v| m.max(v.abs()));
        self.peak = if pk > self.peak { pk } else { (self.peak * (1.0 - dt)).max(0.02) };
        let k = 0.9 / self.peak.max(0.05);
        let step = (seg.len() / WAVE).max(1);
        for (i, w) in self.frame.wave.iter_mut().enumerate() {
            let a = (i * step).min(seg.len());
            let b = ((i + 1) * step).min(seg.len());
            let v = if b > a { seg[a..b].iter().sum::<f32>() / (b - a) as f32 } else { 0.0 };
            *w = (v * k).clamp(-1.0, 1.0);
        }
    }
}

/// Быстрое преобразование Фурье на месте (N — степень двойки).
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f32::consts::TAU / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for i in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1f32, 0f32);
            for k in 0..len / 2 {
                let (a, b) = (i + k, i + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// Спектр → 32 полосы от 50 Гц до 16 кГц (поровну по октавам), 0..1.
fn bands(re: &[f32], im: &[f32], rate: u32) -> [f32; BANDS] {
    let n = re.len();
    let hz = rate as f32 / n as f32;
    let (lo, hi) = (50f32, 16000f32.min(rate as f32 / 2.0));
    let mut out = [0f32; BANDS];
    // окно Ханна гасит половину: полная громкость синуса ≈ n/4
    let norm = 4.0 / n as f32;
    for (i, o) in out.iter_mut().enumerate() {
        let f0 = lo * (hi / lo).powf(i as f32 / BANDS as f32);
        let f1 = lo * (hi / lo).powf((i + 1) as f32 / BANDS as f32);
        let b0 = ((f0 / hz) as usize).clamp(1, n / 2 - 1);
        let b1 = ((f1 / hz) as usize).clamp(b0 + 1, n / 2);
        let m = (b0..b1).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt()).fold(0f32, f32::max) * norm;
        // высоких в музыке меньше — приподнимаем на 4,5 дБ за октаву
        let fc = (f0 * f1).sqrt();
        let db = 20.0 * m.max(1e-6).log10() + 4.5 * (fc / 1000.0).log2();
        *o = ((db + 64.0) / 56.0).clamp(0.0, 1.0);
    }
    out
}

// ---------------------------------------------------------------- цвет

/// Главный цвет обложки: самый частый заметный (не серый) цвет, подогнанный
/// под панель — на тёмной посветлее, на светлой потемнее. None — обложка серая.
pub fn cover_color(img: &Img, light: bool) -> Option<u32> {
    let mut acc = vec![[0f32; 4]; 512];
    for &p in &img.px {
        let a = p >> 24;
        if a < 200 {
            continue;
        }
        let (r, g, b) = ((p >> 16) & 0xFF, (p >> 8) & 0xFF, p & 0xFF);
        let mx = r.max(g).max(b);
        let sat = mx - r.min(g).min(b);
        if sat < 50 || mx < 60 {
            continue;
        }
        let w = sat as f32 * mx as f32;
        let k = ((r >> 5) << 6 | (g >> 5) << 3 | (b >> 5)) as usize;
        acc[k][0] += r as f32 * w;
        acc[k][1] += g as f32 * w;
        acc[k][2] += b as f32 * w;
        acc[k][3] += w;
    }
    let best = acc.iter().max_by(|a, b| a[3].total_cmp(&b[3]))?;
    // хотя бы ~2% обложки
    if best[3] < img.px.len() as f32 * 0.02 * 50.0 * 60.0 {
        return None;
    }
    let (r, g, b) = (best[0] / best[3], best[1] / best[3], best[2] / best[3]);
    let k = if light { 175.0 } else { 240.0 } / r.max(g).max(b).max(1.0);
    let c = |v: f32| ((v * k).round() as u32).min(255);
    Some(0xFF00_0000 | c(r) << 16 | c(g) << 8 | c(b))
}

// ---------------------------------------------------------------- рисование

/// Что рисовать.
#[derive(Clone, Copy)]
pub enum Data<'a> {
    /// «Полоски»: уровень программы 0..1 и время (для живости).
    Level(f32, f32),
    Frame(&'a Frame),
    /// Пауза или тишина: ровная полоска точек.
    Idle,
}

/// Ширина зоны визуализатора (логические пиксели) для режима.
pub fn zone_w(mode: u8) -> i32 {
    match mode {
        1 => 30,
        _ => 56,
    }
}

/// Рисует визуализатор в прямоугольнике (x, y, w, h).
#[allow(clippy::too_many_arguments)]
pub fn draw(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, mode: u8, data: Data, col: u32, dpi: u32) {
    let p = |v| px(v, dpi);
    let cy = y as f32 + h as f32 / 2.0;
    let dim = (col & 0x00FF_FFFF) | 0x5000_0000;
    let bar = |c: &mut Canvas, bx: i32, bw: i32, v: f32, col: u32| {
        let hh = (v.clamp(0.0, 1.0) * h as f32).max(bw as f32);
        c.round_rect(bx, (cy - hh / 2.0).round() as i32, bw, hh.round() as i32, bw as f32 / 2.0, col);
    };
    match (mode, data) {
        (_, Data::Idle) => {
            let (bw, gap) = (p(3), p(if mode == 1 { 3 } else { 2 }));
            let n = ((w + gap) / (bw + gap)).max(1);
            let x0 = x + (w - (n * (bw + gap) - gap)) / 2;
            for i in 0..n {
                bar(c, x0 + i * (bw + gap), bw, 0.0, dim);
            }
        }
        (1, Data::Level(lv, t)) => {
            // пять полосок: громкость программы, у каждой свой ритм
            let (bw, gap) = (p(4), p(2));
            let n = 5;
            let x0 = x + (w - (n * (bw + gap) - gap)) / 2;
            let lv = (lv.clamp(0.0, 1.0).sqrt() * 1.5).min(1.0);
            for i in 0..n {
                let f = i as f32;
                let shape = 0.45 + 0.55 * ((t * (5.0 + f * 1.7) + f * 1.3).sin() * 0.5 + 0.5) * ((t * (2.3 + f * 0.9) + f).sin() * 0.25 + 0.75);
                let mid = 1.0 - (f - 2.0).abs() * 0.12;
                bar(c, x0 + i * (bw + gap), bw, lv * shape * mid, col);
            }
        }
        (3, Data::Frame(f)) => {
            // волна: лента толщиной 2 px и лёгкая заливка до середины
            let amp = h as f32 / 2.0 - p(1) as f32;
            let th = p(2).max(2) as f32 / 2.0;
            let pts: Vec<(f32, f32)> = f.wave.iter().enumerate().map(|(i, v)| (x as f32 + i as f32 * w as f32 / (WAVE - 1) as f32, cy - v * amp)).collect();
            let mut fill: Vec<(f32, f32)> = pts.clone();
            fill.push((x as f32 + w as f32, cy));
            fill.push((x as f32, cy));
            c.poly(&fill, (col & 0x00FF_FFFF) | 0x3000_0000);
            for s in pts.windows(2) {
                let ((x1, y1), (x2, y2)) = (s[0], s[1]);
                c.poly(&[(x1, y1 - th), (x2, y2 - th), (x2, y2 + th), (x1, y1 + th)], col);
            }
        }
        (_, Data::Frame(f)) => {
            // спектр: столько столбиков, сколько влезает, симметрично от середины
            let (bw, gap) = (p(2).max(2), p(1).max(1));
            let n = ((w + gap) / (bw + gap)).clamp(4, BANDS as i32) as usize;
            let x0 = x + (w - (n as i32 * (bw + gap) - gap)) / 2;
            for i in 0..n {
                let a = i * BANDS / n;
                let b = ((i + 1) * BANDS / n).max(a + 1);
                let v = f.bands[a..b].iter().fold(0f32, |m, v| m.max(*v));
                bar(c, x0 + i as i32 * (bw + gap), bw, v, col);
            }
        }
        _ => {}
    }
}

/// Придуманный кадр для превью на странице настроек.
pub fn demo() -> Frame {
    let mut f = Frame::default();
    for (i, b) in f.bands.iter_mut().enumerate() {
        let t = i as f32 / BANDS as f32;
        *b = (0.85 - t * 0.55 + 0.18 * (i as f32 * 1.9).sin()).clamp(0.1, 1.0);
    }
    for (i, w) in f.wave.iter_mut().enumerate() {
        let t = i as f32 / WAVE as f32 * std::f32::consts::TAU;
        *w = 0.6 * (t * 2.0).sin() + 0.3 * (t * 5.0 + 1.0).sin();
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_lands_in_its_band() {
        // синус 1 кГц, 48 кГц: самая высокая полоса — та, где 1 кГц
        let rate = 48000;
        let buf: Vec<f32> = (0..N).map(|i| 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / rate as f32).sin()).collect();
        let mut an = Analyzer::new();
        an.feed(&buf, rate, 1.0);
        let top = (0..BANDS).max_by(|&a, &b| an.frame.bands[a].total_cmp(&an.frame.bands[b])).unwrap();
        let f0 = 50f32 * (16000f32 / 50.0).powf(top as f32 / BANDS as f32);
        let f1 = 50f32 * (16000f32 / 50.0).powf((top + 1) as f32 / BANDS as f32);
        assert!(f0 <= 1000.0 && 1000.0 < f1 * 1.05, "полоса {top}: {f0}–{f1} Гц");
        assert!(an.frame.bands[top] > 0.6, "громкий тон виден: {}", an.frame.bands[top]);
        assert!(an.frame.bands[2] < 0.3, "в басах тихо: {}", an.frame.bands[2]);
    }

    #[test]
    fn silence_is_flat() {
        let mut an = Analyzer::new();
        an.feed(&vec![0.0; N], 48000, 1.0);
        assert!(an.frame.bands.iter().all(|b| *b == 0.0));
        assert!(an.frame.wave.iter().all(|w| *w == 0.0));
    }

    #[test]
    fn cover_main_color() {
        // красная обложка с серой рамкой → красный
        let mut px = vec![0xFF808080u32; 32 * 32];
        for y in 4..28 {
            for x in 4..28 {
                px[y * 32 + x] = 0xFFC02020;
            }
        }
        let img = Img { w: 32, h: 32, px, ox: 0, oy: 0 };
        let c = cover_color(&img, false).unwrap();
        assert!((c >> 16) & 0xFF > 200 && (c >> 8) & 0xFF < 80, "{c:08X}");
        let grey = Img { w: 4, h: 4, px: vec![0xFF808080; 16], ox: 0, oy: 0 };
        assert_eq!(cover_color(&grey, false), None);
    }

    #[test]
    #[ignore]
    fn live_sound() {
        for ex in ["msedge.exe", "chrome.exe", "firefox.exe", "browser.exe"] {
            println!("{ex}: {:?}", crate::audio::app_peak(&[ex.to_string()]));
        }
        let _ = spectrum();
        for _ in 0..10 {
            std::thread::sleep(Duration::from_millis(200));
            let f = spectrum().unwrap_or_default();
            println!("bands {:?}", f.bands.iter().map(|b| (b * 9.0) as u8).collect::<Vec<_>>());
        }
    }

    #[test]
    fn every_mode_draws() {
        let f = demo();
        for mode in 1..4u8 {
            let mut c = Canvas::new(60, 40, 0);
            let d = if mode == 1 { Data::Level(0.8, 1.0) } else { Data::Frame(&f) };
            draw(&mut c, 0, 0, 60, 40, mode, d, 0xFFD97757, 96);
            assert!(c.px.iter().any(|p| *p >> 24 > 0), "режим {mode}");
        }
    }
}
