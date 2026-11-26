//! Голос котика: мяуканье, мурлыканье и ворчание, собранные из гармоник
//! прямо в коде (своих звуков кошки в Windows нет, а файлы с собой не носим).
//!
//! Голос — сумма гармоник основного тона, громкость каждой задают
//! «форманты» (как рот открывается: м-и-а-у). Чтобы котик не звучал как
//! запись, каждый раз немного меняются высота, длина и дрожание голоса,
//! тон чуть «гуляет», слышно дыхание. «Мрр» в начале — голос, прерывистый
//! ~22 раза в секунду при закрытом рте. Ворчание — низкий тон с дрожью.

use std::f32::consts::TAU;
use std::sync::Mutex;

const RATE: u32 = 22050;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// Обычное «мяу» (напоминание Будильника).
    Meow,
    /// Настойчивое: два «мяу» повыше (будильник).
    Urgent,
    /// «Мяу» и недовольное ворчание (таймер).
    Grumble,
    /// Довольное «мрр-мяу!» — Claude закончил.
    Happy,
    /// «Мяу? Мяу!» — Claude ждёт тебя.
    Need,
    /// Грустное протяжное «мяааау» — ошибка.
    Sad,
    /// Вопросительное «мяу?» — важное о компьютере.
    Alert,
}

/// Громкость уведомлений: тише системных сигналов (Будильник — громче).
const QUIET: f32 = 0.3;

/// Сыграть, не дожидаясь конца (поверх прошлого звука котика).
pub fn play(v: Voice) {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    // PlaySound читает звук из памяти, пока играет: держим его до следующего
    static SLOT: Mutex<Vec<u8>> = Mutex::new(Vec::new());
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.subsec_nanos()) | 1;
    let w = wav(&voice(v, seed));
    let mut slot = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
        *slot = w;
        PlaySoundW(slot.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

/// Звук целиком. `seed` задаёт мелкие отличия от раза к разу.
fn voice(v: Voice, seed: u32) -> Vec<f32> {
    let mut rng = Noise(seed);
    let mut j = |spread: f32| 1.0 + spread * rng.next();
    let (p, d) = (j(0.05), j(0.08));
    let mut out = match v {
        Voice::Meow => call(&Call::meow(p, d), seed),
        Voice::Urgent => {
            let mut a = call(&Call::meow(p * 1.18, d * 0.8), seed);
            gap(&mut a, 0.11);
            a.extend(call(&Call::meow(p * 1.3, d), seed ^ 0x55));
            a
        }
        Voice::Grumble => {
            let mut a = call(&Call::meow(p * 0.92, d), seed);
            gap(&mut a, 0.08);
            a.extend(grumble(d, seed));
            a
        }
        Voice::Happy => call(&Call::happy(p, d), seed),
        Voice::Need => {
            let mut a = call(&Call::question(p * 1.05, d * 0.75), seed);
            gap(&mut a, 0.14);
            a.extend(call(&Call::meow(p * 1.15, d * 0.8), seed ^ 0x77));
            a
        }
        Voice::Sad => call(&Call::sad(p, d), seed),
        Voice::Alert => call(&Call::question(p, d), seed),
    };
    let peak = match v {
        Voice::Meow | Voice::Urgent | Voice::Grumble => 0.5,
        _ => QUIET,
    };
    normalize(&mut out, peak);
    out
}

/// Как звучит одно «мяу»: кривые по времени t ∈ [0, 1].
struct Call {
    dur: f32,
    /// Основной тон, Гц.
    pitch: Vec<(f32, f32)>,
    /// Первая и вторая форманты (рот: «м» → «а» → «у»).
    f1: Vec<(f32, f32)>,
    f2: Vec<(f32, f32)>,
    /// Громкость.
    env: Vec<(f32, f32)>,
    /// Сколько секунд в начале — «мрр».
    trill: f32,
    /// Дрожание голоса: частота (Гц) и глубина.
    vib: (f32, f32),
    /// Дыхание и хрипотца.
    breath: f32,
}

impl Call {
    fn scaled(mut self, p: f32, d: f32) -> Call {
        self.dur *= d;
        for pt in &mut self.pitch {
            pt.1 *= p;
        }
        let s = p.sqrt();
        for pt in self.f1.iter_mut().chain(self.f2.iter_mut()) {
            pt.1 *= s;
        }
        self
    }

    fn meow(p: f32, d: f32) -> Call {
        Call {
            dur: 0.7,
            pitch: vec![(0.0, 430.0), (0.12, 520.0), (0.38, 780.0), (0.62, 700.0), (1.0, 440.0)],
            f1: vec![(0.0, 300.0), (0.15, 520.0), (0.4, 950.0), (0.7, 800.0), (1.0, 420.0)],
            f2: vec![(0.0, 1300.0), (0.15, 2300.0), (0.4, 1700.0), (0.7, 1300.0), (1.0, 900.0)],
            env: vec![(0.0, 0.0), (0.06, 0.55), (0.2, 1.0), (0.7, 0.85), (1.0, 0.0)],
            trill: 0.0,
            vib: (6.0, 0.012),
            breath: 0.035,
        }
        .scaled(p, d)
    }

    /// «Мрр-мяу!»: мурлыкающее начало, бодрый подъём, короткий конец.
    fn happy(p: f32, d: f32) -> Call {
        Call {
            dur: 0.62,
            pitch: vec![(0.0, 470.0), (0.22, 500.0), (0.45, 860.0), (0.7, 820.0), (1.0, 620.0)],
            f1: vec![(0.0, 280.0), (0.22, 330.0), (0.45, 1000.0), (0.75, 850.0), (1.0, 500.0)],
            f2: vec![(0.0, 1200.0), (0.22, 1500.0), (0.45, 2100.0), (0.75, 1600.0), (1.0, 1100.0)],
            env: vec![(0.0, 0.0), (0.05, 0.6), (0.22, 0.7), (0.45, 1.0), (0.8, 0.8), (1.0, 0.0)],
            trill: 0.13,
            vib: (6.5, 0.015),
            breath: 0.035,
        }
        .scaled(p, d)
    }

    /// «Мяу?» — в конце тон снова вверх.
    fn question(p: f32, d: f32) -> Call {
        Call {
            dur: 0.55,
            pitch: vec![(0.0, 450.0), (0.3, 690.0), (0.65, 610.0), (1.0, 820.0)],
            f1: vec![(0.0, 300.0), (0.3, 900.0), (0.65, 760.0), (1.0, 600.0)],
            f2: vec![(0.0, 1300.0), (0.3, 1900.0), (0.65, 1500.0), (1.0, 1800.0)],
            env: vec![(0.0, 0.0), (0.08, 0.7), (0.3, 1.0), (0.85, 0.85), (1.0, 0.0)],
            trill: 0.0,
            vib: (6.0, 0.014),
            breath: 0.035,
        }
        .scaled(p, d)
    }

    /// Грустное «мяааау»: длинное, вниз, с дрожащим голосом.
    fn sad(p: f32, d: f32) -> Call {
        Call {
            dur: 1.05,
            pitch: vec![(0.0, 520.0), (0.25, 640.0), (0.55, 560.0), (1.0, 360.0)],
            f1: vec![(0.0, 300.0), (0.2, 760.0), (0.6, 650.0), (1.0, 380.0)],
            f2: vec![(0.0, 1200.0), (0.2, 1600.0), (0.6, 1250.0), (1.0, 850.0)],
            env: vec![(0.0, 0.0), (0.1, 0.6), (0.3, 1.0), (0.75, 0.7), (1.0, 0.0)],
            trill: 0.0,
            vib: (4.5, 0.03),
            breath: 0.06,
        }
        .scaled(p, d)
    }
}

/// Синтез одного «мяу» по описанию.
fn call(c: &Call, seed: u32) -> Vec<f32> {
    let n = (c.dur * RATE as f32) as usize;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    let mut noise = Noise(seed ^ 0x9E37_79B9);
    let mut wander = 0.0f32;
    let mut lp = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let sec = i as f32 / RATE as f32;
        // тон чуть «гуляет», как у живого голоса
        wander += 0.002 * (noise.next() - wander * 0.5);
        let f0 = curve(&c.pitch, t) * (1.0 + c.vib.1 * (TAU * c.vib.0 * sec).sin() + 0.02 * wander);
        phase += TAU * f0 / RATE as f32;
        if phase > TAU * 64.0 {
            phase -= TAU * 64.0;
        }
        let f1 = curve(&c.f1, t);
        let f2 = curve(&c.f2, t);
        let mut s = 0.0;
        for k in 1..=18 {
            let fk = f0 * k as f32;
            if fk > RATE as f32 / 2.0 - 500.0 {
                break;
            }
            let a = 0.15 / k as f32 + formant(fk, f1, 220.0) + 0.6 * formant(fk, f2, 320.0) + 0.15 * formant(fk, 3200.0, 500.0);
            s += a * (phase * k as f32).sin();
        }
        // дыхание: шум, окрашенный открытым ртом
        lp += 0.35 * (noise.next() - lp);
        s += c.breath * lp * (0.4 + formant(f1, 900.0, 400.0));
        // «мрр»: голос прерывается ~22 раза в секунду
        if sec < c.trill {
            let k = sec / c.trill;
            let flutter = 0.5 + 0.5 * (TAU * 22.0 * sec).sin();
            s *= lerp(flutter, 1.0, k * k);
        }
        out.push(s * curve(&c.env, t));
    }
    out
}

/// Низкое ворчание «мрррр».
fn grumble(d: f32, seed: u32) -> Vec<f32> {
    let n = (d * RATE as f32) as usize;
    let mut g = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    let mut noise = Noise(seed ^ 0x1234_5678);
    let mut lp = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let sec = i as f32 / RATE as f32;
        let f0 = curve(&[(0.0, 150.0), (0.3, 135.0), (1.0, 105.0)], t);
        phase += TAU * f0 / RATE as f32;
        if phase > TAU * 64.0 {
            phase -= TAU * 64.0;
        }
        let mut s = 0.0;
        for k in 1..=24 {
            let fk = f0 * k as f32;
            let a = 0.3 / k as f32 + formant(fk, 550.0, 200.0) + 0.5 * formant(fk, 1100.0, 300.0);
            s += a * (phase * k as f32).sin();
        }
        let flutter = 0.55 + 0.45 * (TAU * 25.0 * sec).sin().max(-0.6);
        lp += 0.25 * (noise.next() - lp);
        s = s * flutter + 0.25 * lp;
        g.push(s * curve(&[(0.0, 0.0), (0.1, 0.9), (0.6, 1.0), (1.0, 0.0)], t));
    }
    normalize(&mut g, 0.85);
    g
}

/// Тишина между «мяу».
fn gap(s: &mut Vec<f32>, secs: f32) {
    fade_out(s, 0.03);
    s.extend(std::iter::repeat_n(0.0, (secs * RATE as f32) as usize));
}

/// Гауссов «горб» форманты: насколько гармоника `f` попадает в резонанс.
fn formant(f: f32, center: f32, width: f32) -> f32 {
    let d = (f - center) / width;
    (-d * d).exp()
}

/// Плавно от a к b по t ∈ [0, 1].
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

/// Кривая по точкам (t, значение), t ∈ [0, 1].
fn curve(pts: &[(f32, f32)], t: f32) -> f32 {
    for w in pts.windows(2) {
        let ((t0, v0), (t1, v1)) = (w[0], w[1]);
        if t <= t1 {
            let k = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
            // сглаженный шаг: без изломов в звуке
            return lerp(v0, v1, k * k * (3.0 - 2.0 * k));
        }
    }
    pts.last().map_or(0.0, |p| p.1)
}

/// Маленький генератор шума.
struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
}

fn fade_out(s: &mut [f32], secs: f32) {
    let n = ((secs * RATE as f32) as usize).min(s.len());
    let len = s.len();
    if n == 0 {
        return;
    }
    for (i, v) in s[len - n..].iter_mut().enumerate() {
        *v *= 1.0 - i as f32 / n as f32;
    }
}

fn normalize(s: &mut [f32], peak: f32) {
    let m = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    if m > 0.0 {
        s.iter_mut().for_each(|v| *v *= peak / m);
    }
}

/// WAV в памяти: 16 бит, моно.
fn wav(s: &[f32]) -> Vec<u8> {
    let data = (s.len() * 2) as u32;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // моно
    w.extend_from_slice(&RATE.to_le_bytes());
    w.extend_from_slice(&(RATE * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    for v in s {
        w.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Voice; 7] = [Voice::Meow, Voice::Urgent, Voice::Grumble, Voice::Happy, Voice::Need, Voice::Sad, Voice::Alert];

    #[test]
    fn sounds_are_sane_and_vary() {
        for v in ALL {
            let a = voice(v, 12345);
            assert!(a.len() > RATE as usize / 3, "{v:?}");
            assert!(a.iter().all(|x| x.is_finite() && x.abs() <= 0.51), "{v:?}");
            // каждый раз немного по-разному
            assert_ne!(voice(v, 999).len(), a.len(), "{v:?}");
        }
        let w = wav(&voice(Voice::Meow, 1));
        assert_eq!(&w[..4], b"RIFF");
    }

    /// Записать все звуки в файлы, чтобы послушать:
    /// MEOW_DIR=папка cargo test save_meows -- --ignored
    #[test]
    #[ignore]
    fn save_meows() {
        let dir = std::env::var("MEOW_DIR").unwrap_or_else(|_| ".".into());
        for v in ALL {
            for k in 1..=2u32 {
                std::fs::write(format!("{dir}/{v:?}_{k}.wav").to_lowercase(), wav(&voice(v, k * 7919))).unwrap();
            }
        }
    }
}
