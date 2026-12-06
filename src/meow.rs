//! Голос котика — мультяшный: высокий чистый «мью!», тон взлетает и мягко
//! опускается, как у котёнка из мультика. Звук собирается в коде из
//! нескольких чистых тонов: без хрипа, шума дыхания и резких призвуков,
//! чтобы уведомление не пугало.
//!
//! Чтобы котик не звучал как одна и та же запись, каждый раз чуть
//! меняются высота и длина.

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

/// Громкость уведомлений: как системный сигнал Windows (около −22 LUFS), Будильник — заметнее.
const QUIET: f32 = 0.16;
const LOUD: f32 = 0.3;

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
    let (p, d) = (j(0.04), j(0.08));
    let mut out = match v {
        Voice::Meow => mew(&Mew::meow(p, d)),
        Voice::Urgent => {
            let mut a = mew(&Mew::meow(p * 1.08, d * 0.8));
            gap(&mut a, 0.09);
            a.extend(mew(&Mew::meow(p * 1.16, d * 0.9)));
            a
        }
        Voice::Grumble => {
            let mut a = mew(&Mew::meow(p * 0.94, d));
            gap(&mut a, 0.06);
            a.extend(hmph(d));
            a
        }
        Voice::Happy => {
            // «мью-мью!»
            let mut a = mew(&Mew::chirp(p, d));
            gap(&mut a, 0.04);
            a.extend(mew(&Mew::chirp(p * 1.1, d * 1.15)));
            a
        }
        Voice::Need => mew(&Mew::question(p, d)),
        Voice::Sad => mew(&Mew::sad(p, d)),
        Voice::Alert => mew(&Mew::question(p * 1.05, d * 0.85)),
    };
    let peak = match v {
        Voice::Meow | Voice::Urgent | Voice::Grumble => LOUD,
        _ => QUIET,
    };
    normalize(&mut out, peak);
    out
}

/// Одно мультяшное «мью»: длина, тон (Гц) и «открытость рта» 0..1 по времени t ∈ [0, 1].
struct Mew {
    dur: f32,
    pitch: Vec<(f32, f32)>,
    open: Vec<(f32, f32)>,
}

impl Mew {
    fn scaled(mut self, p: f32, d: f32) -> Mew {
        self.dur *= d;
        self.pitch.iter_mut().for_each(|x| x.1 *= p);
        self
    }

    /// «Мью!»: тон взлетает и мягко опускается.
    fn meow(p: f32, d: f32) -> Mew {
        Mew {
            dur: 0.42,
            pitch: vec![(0.0, 640.0), (0.3, 900.0), (0.65, 820.0), (1.0, 600.0)],
            open: vec![(0.0, 0.1), (0.3, 0.6), (0.7, 0.45), (1.0, 0.1)],
        }
        .scaled(p, d)
    }

    /// Короткое радостное «мью»: выше и быстрее.
    fn chirp(p: f32, d: f32) -> Mew {
        Mew {
            dur: 0.2,
            pitch: vec![(0.0, 760.0), (0.45, 1080.0), (1.0, 920.0)],
            open: vec![(0.0, 0.15), (0.4, 0.55), (1.0, 0.2)],
        }
        .scaled(p, d)
    }

    /// «Мью?»: в конце тон поднимается, как вопрос.
    fn question(p: f32, d: f32) -> Mew {
        Mew {
            dur: 0.46,
            pitch: vec![(0.0, 650.0), (0.35, 820.0), (0.65, 720.0), (1.0, 1000.0)],
            open: vec![(0.0, 0.1), (0.3, 0.55), (0.65, 0.35), (1.0, 0.45)],
        }
        .scaled(p, d)
    }

    /// Грустное «мяяу»: медленно и вниз.
    fn sad(p: f32, d: f32) -> Mew {
        Mew {
            dur: 0.72,
            pitch: vec![(0.0, 780.0), (0.25, 720.0), (1.0, 440.0)],
            open: vec![(0.0, 0.1), (0.3, 0.45), (1.0, 0.1)],
        }
        .scaled(p, d)
    }
}

/// Синтез «мью»: основной тон и пять обертонов, которые тем тише, чем
/// «закрытее рот»; лёгкое дрожание голоса, мягкое начало и конец.
fn mew(m: &Mew) -> Vec<f32> {
    let n = (m.dur * RATE as f32) as usize;
    let mut out = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let sec = i as f32 / RATE as f32;
        let f0 = curve(&m.pitch, t) * (1.0 + 0.012 * (TAU * 6.5 * sec).sin());
        phase += TAU * f0 / RATE as f32;
        if phase > TAU * 64.0 {
            phase -= TAU * 64.0;
        }
        let b = curve(&m.open, t);
        let mut s = 0.0;
        let mut a = 1.0;
        for k in 1..=6 {
            // верхние обертоны плавно гаснут к 6 кГц: без щелчков, когда тон высокий
            let top = ((6500.0 - f0 * k as f32) / 1500.0).clamp(0.0, 1.0);
            s += a * top * (phase * k as f32).sin();
            a *= b * 0.8;
        }
        // мягкий вход (40 мс) и выход (треть звука)
        let env = (sec / 0.04).min(1.0) * ((1.0 - t) / 0.33).min(1.0);
        out.push(s * env * env.sqrt());
    }
    out
}

/// Мультяшное ворчание «хмф»: низкий мягкий тон с дрожью, тише мяуканья.
fn hmph(d: f32) -> Vec<f32> {
    let n = (0.38 * d * RATE as f32) as usize;
    let mut g = Vec::with_capacity(n);
    let mut phase = 0.0f32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let sec = i as f32 / RATE as f32;
        let f0 = curve(&[(0.0, 300.0), (1.0, 230.0)], t);
        phase += TAU * f0 / RATE as f32;
        if phase > TAU * 64.0 {
            phase -= TAU * 64.0;
        }
        let s = phase.sin() + 0.35 * (2.0 * phase).sin() + 0.12 * (3.0 * phase).sin();
        let flutter = 0.7 + 0.3 * (TAU * 22.0 * sec).sin();
        g.push(s * flutter * curve(&[(0.0, 0.0), (0.15, 1.0), (0.6, 0.8), (1.0, 0.0)], t));
    }
    normalize(&mut g, 0.6);
    g
}

/// Тишина между «мяу».
fn gap(s: &mut Vec<f32>, secs: f32) {
    fade_out(s, 0.03);
    s.extend(std::iter::repeat_n(0.0, (secs * RATE as f32) as usize));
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
