//! Своя жизнь котика в простое: пока Claude не работает и новостей нет,
//! котик не крутит одну позу по кругу, а живёт — сидит, оглядывается,
//! гуляет вдоль панели задач около своего места, умывается, зевает,
//! нюхает, дремлет. Ты отошёл — засыпает, вернулся — просыпается.
//!
//! Случайность в рамках: занятие выбирается по весам (время суток, есть ли
//! ты за компьютером), одно и то же подряд не повторяется. Никаких шкал
//! и цифр — только поведение.

use crate::art::Anim;
use std::time::{Duration, Instant};

/// Занятие котика.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Sit,
    Look,
    Walk,
    Wash,
    Yawn,
    Sniff,
    Wonder,
    Nap,
    /// Глубокий сон: тебя нет за компьютером.
    Sleep,
    /// Просыпается (один раз, потом выбирает дальше).
    Wake,
}

impl Act {
    fn anim(self) -> Anim {
        match self {
            Act::Sit => Anim::Idle,
            Act::Look => Anim::Idle2,
            Act::Walk => Anim::Walk,
            Act::Wash => Anim::Scratch,
            Act::Yawn => Anim::Yawn,
            Act::Sniff => Anim::Sniff,
            Act::Wonder => Anim::Confused,
            Act::Nap | Act::Sleep => Anim::Sleep,
            Act::Wake => Anim::Wake,
        }
    }
}

/// Что сейчас вокруг.
#[derive(Clone, Copy, Debug)]
pub struct Ctx {
    /// Сколько секунд ты не трогал мышь и клавиатуру.
    pub away: u64,
    /// Час (местное время).
    pub hour: u8,
    /// Куда можно отойти от своего места (логические пиксели, как `offset`:
    /// плюс — влево). None — гулять негде (котик в левой зоне панели и т.п.).
    pub room: Option<(i32, i32)>,
}

/// Поза для отрисовки.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pose {
    pub anim: Anim,
    /// Отразить по горизонтали (кадры ходьбы смотрят вправо).
    pub flip: bool,
}

/// Ты отошёл — котик засыпает.
const AWAY_SLEEP: u64 = 180;
/// Скорость ходьбы, логических пикселей в секунду.
const WALK_SPEED: f32 = 26.0;
/// С места трогается и к месту подходит медленнее: такая доля скорости и столько пикселей
/// (или полсекунды) на разгон и торможение.
const WALK_SLOW: f32 = 0.35;
const WALK_EASE: f32 = 12.0;
/// Дальше этого от своего места котик не уходит.
const WANDER_MAX: i32 = 160;
/// Короче этого не гуляет.
const WALK_MIN: i32 = 30;
/// Ближе этого к своему месту — уже дома.
const HOME_NEAR: f32 = 3.0;

pub struct Life {
    act: Act,
    until: Instant,
    last_tick: Instant,
    /// Сдвиг от своего места (плюс — влево), дробный — для плавной ходьбы.
    wander: f32,
    target: f32,
    /// Сколько секунд уже идёт.
    walked: f32,
    rng: u64,
}

impl Life {
    pub fn new(now: Instant) -> Life {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9E37_79B9, |d| d.as_nanos() as u64);
        Life::with_seed(now, seed)
    }

    pub fn with_seed(now: Instant, seed: u64) -> Life {
        Life { act: Act::Sit, until: now + Duration::from_secs(20), last_tick: now, wander: 0.0, target: 0.0, walked: 0.0, rng: seed | 1 }
    }

    /// Сдвиг от своего места, логические пиксели (плюс — влево).
    pub fn wander(&self) -> i32 {
        self.wander.round() as i32
    }

    /// То же без округления: на экране 125–150 % шаг мельче логического пикселя.
    pub fn wander_exact(&self) -> f32 {
        self.wander
    }

    /// Котика взяли мышкой: место теперь там, где он стоит.
    pub fn settle(&mut self) {
        self.wander = 0.0;
        self.target = 0.0;
        if self.act == Act::Walk {
            self.act = Act::Sit;
        }
    }

    /// Тронули котика: спящий просыпается.
    pub fn poke(&mut self, now: Instant) {
        if matches!(self.act, Act::Nap | Act::Sleep) {
            self.set(Act::Wake, now, Duration::from_millis(1300));
        }
    }

    pub fn act(&self) -> Act {
        self.act
    }

    /// Котик занят другим (Claude, новость, будильник): жизнь на паузе,
    /// ходьба останавливается там, где он стоит.
    pub fn pause(&mut self, now: Instant) {
        self.last_tick = now;
        if self.act == Act::Walk {
            self.target = self.wander;
            self.act = Act::Sit;
            self.until = now;
        }
    }

    /// Шаг жизни (каждый кадр, пока котик свободен).
    pub fn tick(&mut self, now: Instant, ctx: Ctx) -> Pose {
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f32().min(0.5);
        self.last_tick = now;
        let away = ctx.away >= AWAY_SLEEP;
        // места меньше, чем было (панель поменялась) — стоим в пределах
        if let Some((lo, hi)) = ctx.room {
            self.wander = self.wander.clamp(lo as f32, hi as f32);
        } else {
            self.wander = 0.0;
        }
        match self.act {
            // ты ушёл — засыпает, где стоит
            _ if away && !matches!(self.act, Act::Nap | Act::Sleep) => self.set(Act::Sleep, now, Duration::from_secs(3600)),
            // ты вернулся — просыпается
            Act::Sleep if !away => self.set(Act::Wake, now, Duration::from_millis(1300)),
            Act::Sleep => self.until = now + Duration::from_secs(3600),
            Act::Walk => {
                let d = self.target - self.wander;
                let ease = (self.walked * 2.0).min(d.abs() / WALK_EASE).min(1.0);
                let step = WALK_SPEED * (WALK_SLOW + (1.0 - WALK_SLOW) * ease) * dt;
                self.walked += dt;
                if d.abs() <= step || ctx.room.is_none() {
                    self.wander = if ctx.room.is_some() { self.target } else { 0.0 };
                    self.until = now; // дошёл
                } else {
                    self.wander += step * d.signum();
                }
            }
            _ => {}
        }
        if now >= self.until {
            self.next(now, ctx);
        }
        Pose { anim: self.act.anim(), flip: self.act == Act::Walk && self.target > self.wander }
    }

    fn set(&mut self, act: Act, now: Instant, dur: Duration) {
        self.act = act;
        self.until = now + dur;
        self.walked = 0.0;
    }

    fn rand(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.rand() % (hi - lo + 1).max(1)
    }

    /// Выбрать следующее занятие: по весам, не то же, что сейчас.
    fn next(&mut self, now: Instant, ctx: Ctx) {
        if ctx.away >= AWAY_SLEEP {
            self.set(Act::Sleep, now, Duration::from_secs(3600));
            return;
        }
        let night = ctx.hour < 6;
        let morning = (6..10).contains(&ctx.hour);
        let evening = ctx.hour >= 22;
        let secs = |s: u64| Duration::from_secs(s);
        // Прогулка — это «сходить и вернуться»: дошёл — постоял, огляделся
        // и пошёл обратно на своё место. Где бы ни остановился (Claude отвлёк,
        // уснул в гостях) — потом тоже идёт домой.
        if ctx.room.is_some() && self.wander.abs() > HOME_NEAR {
            if self.act == Act::Walk {
                let stops = [(Act::Look, 4, 9), (Act::Sniff, 3, 6), (Act::Sit, 3, 8), (Act::Wash, 3, 5)];
                let (a, lo, hi) = stops[(self.rand() % stops.len() as u64) as usize];
                let s = self.range(lo, hi);
                self.set(a, now, secs(s));
            } else {
                self.target = 0.0;
                self.set(Act::Walk, now, secs(30));
            }
            return;
        }
        // куда можно отойти: влево (плюс) и вправо (минус) от своего места
        let (room_l, room_r) = ctx.room.map_or((0, 0), |(lo, hi)| (hi.min(WANDER_MAX), (-lo).min(WANDER_MAX)));
        let can_walk = room_l.max(room_r) >= WALK_MIN;
        let weights: [(Act, u32); 8] = [
            (Act::Sit, 26),
            (Act::Look, 18),
            (Act::Walk, if !can_walk { 0 } else if night { 4 } else { 24 }),
            (Act::Wash, 7),
            (Act::Yawn, if night || evening || morning { 10 } else { 4 }),
            (Act::Sniff, if night { 2 } else { 6 }),
            (Act::Wonder, if night { 0 } else { 3 }),
            (Act::Nap, if night { 30 } else if evening { 6 } else { 2 }),
        ];
        let prev = if self.act == Act::Wake { Act::Nap } else { self.act };
        let total: u32 = weights.iter().filter(|w| w.0 != prev).map(|w| w.1).sum();
        let mut pick = (self.rand() % total.max(1) as u64) as u32;
        let mut act = Act::Sit;
        for (a, w) in weights {
            if a == prev || w == 0 {
                continue;
            }
            if pick < w {
                act = a;
                break;
            }
            pick -= w;
        }
        match act {
            Act::Walk => {
                // сторона — поровну, если место есть с обеих; иначе туда, где есть
                let left = match (room_l >= WALK_MIN, room_r >= WALK_MIN) {
                    (true, true) => self.rand() % 2 == 0,
                    (l, _) => l,
                };
                let side = if left { room_l } else { room_r };
                let dist = self.range(WALK_MIN as u64, side.min(120) as u64) as f32;
                self.target = if left { dist } else { -dist };
                // время — с запасом, дойдёт раньше
                self.set(Act::Walk, now, secs(30));
            }
            Act::Sit => {
                let s = self.range(10, 35);
                self.set(act, now, secs(s));
            }
            Act::Look => {
                let s = self.range(8, 20);
                self.set(act, now, secs(s));
            }
            Act::Wash => {
                let s = self.range(3, 6);
                self.set(act, now, secs(s));
            }
            Act::Yawn => self.set(act, now, Duration::from_millis(2700)),
            Act::Sniff => self.set(act, now, Duration::from_millis(2700 * 2)),
            Act::Wonder => self.set(act, now, Duration::from_millis(2700)),
            Act::Nap => {
                let s = if night { self.range(240, 900) } else if evening { self.range(60, 180) } else { self.range(30, 90) };
                self.set(act, now, secs(s));
            }
            Act::Sleep | Act::Wake => self.set(Act::Sit, now, secs(20)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(away: u64, hour: u8) -> Ctx {
        Ctx { away, hour, room: Some((-200, 200)) }
    }

    /// Прогнать жизнь `secs` секунд кадрами по 75 мс.
    fn run(l: &mut Life, t: &mut Instant, secs: u64, c: Ctx, mut f: impl FnMut(Pose, &Life)) {
        for _ in 0..secs * 1000 / 75 {
            *t += Duration::from_millis(75);
            let p = l.tick(*t, c);
            f(p, l);
        }
    }

    #[test]
    fn lives_variously_and_never_repeats() {
        let mut t = Instant::now();
        let mut l = Life::with_seed(t, 42);
        let mut seen = std::collections::HashSet::new();
        let mut prev = l.act();
        let mut changes = 0;
        run(&mut l, &mut t, 4 * 3600, ctx(0, 14), |_, l| {
            if l.act() != prev {
                assert_ne!(l.act(), prev);
                prev = l.act();
                changes += 1;
            }
            seen.insert(format!("{:?}", l.act()));
        });
        for a in ["Sit", "Look", "Walk", "Wash", "Yawn", "Sniff", "Nap"] {
            assert!(seen.contains(a), "{a} ни разу за 4 часа: {seen:?}");
        }
        assert!(changes > 100, "мало перемен: {changes}");
    }

    #[test]
    fn walks_within_room_and_comes_back() {
        let mut t = Instant::now();
        let mut l = Life::with_seed(t, 7);
        let c = Ctx { away: 0, hour: 14, room: Some((-50, 120)) };
        let mut max_far = 0;
        run(&mut l, &mut t, 6 * 3600, c, |p, l| {
            let w = l.wander();
            assert!((-50..=120).contains(&w), "{w}");
            max_far = max_far.max(w.abs());
            if p.anim == Anim::Walk {
                assert_eq!(p.flip, l.target > l.wander, "смотрит туда, куда идёт");
            }
        });
        assert!(max_far > 30, "котик никуда не ходил");
    }

    /// Место у трея: гулять можно только влево — уходит и возвращается,
    /// большую часть времени сидит у себя.
    #[test]
    fn goes_out_and_returns_home() {
        let mut t = Instant::now();
        let mut l = Life::with_seed(t, 21);
        let c = Ctx { away: 0, hour: 14, room: Some((0, 400)) };
        let (mut home, mut total, mut trips, mut max_far) = (0u32, 0u32, 0u32, 0);
        let mut was_home = true;
        run(&mut l, &mut t, 4 * 3600, c, |_, l| {
            let w = l.wander();
            total += 1;
            max_far = max_far.max(w);
            let at_home = w == 0;
            if at_home {
                home += 1;
                if !was_home {
                    trips += 1;
                }
            }
            was_home = at_home;
        });
        assert!(max_far >= 60 && max_far <= WANDER_MAX, "далеко ли ходил: {max_far}");
        assert!(trips > 30, "мало возвращений: {trips}");
        assert!(home * 100 / total > 60, "дома меньше 60% времени: {home}/{total}");
    }

    /// Место с обеих сторон — ходит и туда, и туда.
    #[test]
    fn walks_both_ways() {
        let mut t = Instant::now();
        let mut l = Life::with_seed(t, 33);
        let (mut left, mut right) = (0, 0);
        run(&mut l, &mut t, 4 * 3600, ctx(0, 14), |_, l| {
            left = left.max(l.wander());
            right = right.min(l.wander());
        });
        assert!(left > 30 && right < -30, "влево {left}, вправо {right}");
    }

    #[test]
    fn no_room_no_walk() {
        let mut t = Instant::now();
        let mut l = Life::with_seed(t, 3);
        run(&mut l, &mut t, 3600, Ctx { away: 0, hour: 14, room: None }, |p, l| {
            assert_ne!(p.anim, Anim::Walk);
            assert_eq!(l.wander(), 0);
        });
    }

    #[test]
    fn sleeps_when_away_and_wakes_on_return() {
        let mut t = Instant::now();
        let mut l = Life::with_seed(t, 11);
        run(&mut l, &mut t, 5, ctx(AWAY_SLEEP + 1, 14), |_, _| {});
        assert_eq!(l.act(), Act::Sleep);
        run(&mut l, &mut t, 600, ctx(AWAY_SLEEP + 600, 14), |p, _| assert_eq!(p.anim, Anim::Sleep));
        t += Duration::from_millis(75);
        assert_eq!(l.tick(t, ctx(0, 14)).anim, Anim::Wake);
        run(&mut l, &mut t, 2, ctx(1, 14), |_, _| {});
        assert!(!matches!(l.act(), Act::Sleep | Act::Wake));
    }

    #[test]
    fn night_is_sleepy() {
        let (mut day, mut night) = (0u32, 0u32);
        for (hour, n) in [(14u8, &mut day), (3u8, &mut night)] {
            let mut t = Instant::now();
            let mut l = Life::with_seed(t, 5);
            run(&mut l, &mut t, 6 * 3600, ctx(0, hour), |p, _| {
                if p.anim == Anim::Sleep {
                    *n += 1;
                }
            });
        }
        assert!(night > day * 2, "ночью дремлет чаще: ночь {night}, день {day}");
    }

    #[test]
    fn poke_wakes_and_settle_keeps_place() {
        let mut t = Instant::now();
        let mut l = Life::with_seed(t, 9);
        run(&mut l, &mut t, 5, ctx(AWAY_SLEEP + 1, 14), |_, _| {});
        l.poke(t);
        assert_eq!(l.act(), Act::Wake);
        l.wander = 40.0;
        l.settle();
        assert_eq!(l.wander(), 0);
    }
}
