//! Анимации котика: какой кадр атласа показывать в какой момент.
//!
//! Таймер окна тикает раз в `frame_ms`, `t` — номер тика с начала анимации.
//! Каждая анимация — цепочка шагов (кадр, сколько тиков держать, подскок).

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anim {
    Sleep,
    Wake,
    Idle,
    Think,
    Type,
    Read,
    Search,
    Run,
    Plan,
    Wait,
    Alert,
    Happy,
    Meow,
    Sad,
    Idle2,
    NewYear,
    Hot,
    Wheel,
    Eat,
    Dizzy,
    Shock,
    Angry,
    Purr,
    Hungry,
    Sniff,
    Box,
    Yawn,
    Scoop,
    Scratch,
    Headphones,
    Confused,
    Walk,
    Alarm,
    Game,
    Facepalm,
    Call,
    Umbrella,
    /// Идёт дождь: котик спокойно сидит под зонтиком (первые два кадра «Дождя»).
    Rainy,
    Cold,
    Sun,
    Dance,
    Party,
    /// Котика нет на панели: ушёл к курсору (будильник). Кадров нет — пусто.
    Away,
}

/// Шаг анимации: номер кадра, длительность в тиках, подскок в процентах роста кота.
type Step = (u8, u16, u8);

impl Anim {
    pub const ALL: [Anim; 41] = [
        Anim::Sleep,
        Anim::Wake,
        Anim::Idle,
        Anim::Think,
        Anim::Type,
        Anim::Read,
        Anim::Search,
        Anim::Run,
        Anim::Plan,
        Anim::Wait,
        Anim::Alert,
        Anim::Happy,
        Anim::Meow,
        Anim::Sad,
        Anim::Idle2,
        Anim::NewYear,
        Anim::Hot,
        Anim::Wheel,
        Anim::Eat,
        Anim::Dizzy,
        Anim::Shock,
        Anim::Angry,
        Anim::Purr,
        Anim::Hungry,
        Anim::Sniff,
        Anim::Box,
        Anim::Yawn,
        Anim::Scoop,
        Anim::Scratch,
        Anim::Headphones,
        Anim::Confused,
        Anim::Walk,
        Anim::Alarm,
        Anim::Game,
        Anim::Facepalm,
        Anim::Call,
        Anim::Umbrella,
        Anim::Cold,
        Anim::Sun,
        Anim::Dance,
        Anim::Party,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Anim::Sleep => "Спит",
            Anim::Wake => "Просыпается",
            Anim::Idle => "Ждёт задачу",
            Anim::Think => "Думает",
            Anim::Type => "Пишет код",
            Anim::Read => "Читает",
            Anim::Search => "Ищет",
            Anim::Run => "Команда в терминале",
            Anim::Plan => "Составляет план",
            Anim::Wait => "Ждёт процесс",
            Anim::Alert => "Нужен ты",
            Anim::Happy => "Готово!",
            Anim::Meow => "Мяу!",
            Anim::Sad => "Ошибка",
            Anim::Idle2 => "Оглядывается",
            Anim::NewYear => "Новый год",
            Anim::Hot => "Жарко",
            Anim::Wheel => "Бежит в колесе",
            Anim::Eat => "Ест",
            Anim::Dizzy => "Голова кругом",
            Anim::Shock => "Испуг",
            Anim::Angry => "Злится",
            Anim::Purr => "Мурчит",
            Anim::Hungry => "Пустая миска",
            Anim::Sniff => "Нюхает флешку",
            Anim::Box => "Посылка",
            Anim::Yawn => "Зевает",
            Anim::Scoop => "Убирает лоток",
            Anim::Scratch => "Чешется",
            Anim::Headphones => "В наушниках",
            Anim::Confused => "Чего?",
            Anim::Walk => "Идёт",
            Anim::Alarm => "Будильник",
            Anim::Game => "Играет",
            Anim::Facepalm => "Рука-лицо",
            Anim::Call => "Звонок",
            Anim::Umbrella => "Дождь",
            Anim::Rainy => "Под зонтиком",
            Anim::Cold => "Холодно",
            Anim::Sun => "Солнышко",
            Anim::Dance => "Танцует",
            Anim::Party => "Праздник",
            Anim::Away => "Ушёл",
        }
    }

    /// Имя анимации в атласе.
    pub fn key(self) -> &'static str {
        match self {
            Anim::Sleep => "sleep",
            Anim::Wake => "wake",
            Anim::Idle => "idle",
            Anim::Think => "think",
            Anim::Type => "type",
            Anim::Read => "read",
            Anim::Search => "search",
            Anim::Run => "terminal",
            Anim::Plan => "plan",
            Anim::Wait => "wait",
            Anim::Alert => "alert",
            Anim::Happy => "happy",
            Anim::Meow => "meow",
            Anim::Sad => "sad",
            Anim::Idle2 => "idle2",
            Anim::NewYear => "newyear",
            Anim::Hot => "hot",
            Anim::Wheel => "wheel",
            Anim::Eat => "eat",
            Anim::Dizzy => "dizzy",
            Anim::Shock => "shock",
            Anim::Angry => "angry",
            Anim::Purr => "purr",
            Anim::Hungry => "hungry",
            Anim::Sniff => "sniff",
            Anim::Box => "box",
            Anim::Yawn => "yawn",
            Anim::Scoop => "scoop",
            Anim::Scratch => "scratch",
            Anim::Headphones => "headphones",
            Anim::Confused => "confused",
            Anim::Walk => "walk",
            Anim::Alarm => "alarm",
            Anim::Game => "game",
            Anim::Facepalm => "facepalm",
            Anim::Call => "call",
            Anim::Umbrella | Anim::Rainy => "umbrella",
            Anim::Cold => "cold",
            Anim::Sun => "sun",
            Anim::Dance => "dance",
            Anim::Party => "party",
            Anim::Away => "away",
        }
    }

    /// Чем заменить анимацию, которой пока нет в атласе (лист ещё не нарисован).
    pub fn fallback(self) -> Anim {
        match self {
            Anim::Hot | Anim::Wheel => Anim::Dizzy,
            Anim::Eat => Anim::Purr,
            _ => Anim::Idle,
        }
    }

    /// Эта анимация или замена, если её нет в атласе.
    pub fn resolve(self) -> Anim {
        if self == Anim::Away || crate::sprites::meta().count(self.key()) > 0 {
            self
        } else {
            self.fallback()
        }
    }

    /// Сон тикает реже: там только дыхание и буквы Z. Ходьба — чаще: котик едет по панели
    /// плавно, а лапы переставляет с прежней скоростью (`pose`).
    pub fn frame_ms(self) -> u32 {
        match self {
            Anim::Sleep => 150,
            Anim::Walk => 30,
            _ => 75,
        }
    }

    fn steps(self) -> &'static [Step] {
        match self {
            Anim::Sleep => &[(0, 4, 0), (1, 4, 0), (2, 4, 0), (3, 4, 0)],
            Anim::Wake => &[(0, 4, 0), (1, 7, 0), (2, 5, 0), (3, 0, 0)],
            Anim::Idle => &[
                (0, 30, 0),
                (1, 2, 0),
                (0, 25, 0),
                (2, 12, 0),
                (3, 8, 0),
                (0, 20, 0),
                (4, 14, 0),
                (5, 14, 0),
            ],
            Anim::Think => &[(0, 6, 0), (1, 6, 0), (2, 6, 0), (3, 6, 0)],
            Anim::Type => &[(0, 2, 0), (1, 2, 0), (2, 2, 0), (3, 2, 0), (4, 2, 0), (5, 2, 0)],
            Anim::Read => &[(0, 10, 0), (1, 4, 0), (2, 4, 0), (3, 10, 0)],
            Anim::Search => &[(0, 6, 0), (1, 6, 0), (2, 8, 0), (3, 6, 0)],
            Anim::Run => &[(0, 5, 0), (1, 3, 0), (2, 4, 0), (3, 5, 0)],
            Anim::Plan => &[(0, 5, 0), (1, 5, 0), (2, 5, 0), (3, 5, 0)],
            Anim::Wait => &[(0, 4, 0), (1, 4, 0), (2, 6, 0), (3, 4, 0), (4, 4, 0), (5, 6, 0)],
            Anim::Alert => &[(0, 3, 0), (1, 3, 0), (2, 3, 0), (3, 3, 0), (2, 3, 0), (1, 3, 0)],
            Anim::Happy => &[(0, 2, 0), (1, 2, 6), (2, 2, 10), (3, 3, 12), (4, 2, 6), (5, 3, 0)],
            Anim::Meow => &[(0, 3, 0), (1, 3, 0), (2, 6, 0), (3, 4, 0)],
            Anim::Sad => &[(0, 5, 0), (1, 5, 0), (2, 5, 0), (3, 5, 0)],
            Anim::Idle2 => &[(0, 24, 0), (1, 3, 0), (0, 16, 0), (2, 12, 0), (3, 12, 0), (0, 14, 0), (4, 14, 0), (5, 18, 0)],
            Anim::NewYear => &[(0, 8, 0), (1, 8, 0), (2, 6, 0), (3, 10, 0)],
            Anim::Hot => &[(0, 5, 0), (1, 5, 0), (2, 5, 0), (3, 5, 0)],
            Anim::Wheel => &[(0, 2, 0), (1, 2, 0), (2, 2, 0), (3, 2, 0)],
            Anim::Eat => &[(0, 4, 0), (1, 4, 0), (0, 4, 0), (1, 4, 0), (2, 8, 0), (3, 10, 0)],
            Anim::Dizzy => &[(0, 4, 0), (1, 4, 0), (2, 4, 0), (3, 4, 0)],
            Anim::Shock => &[(0, 3, 0), (1, 4, 8), (2, 4, 0), (3, 6, 0)],
            Anim::Angry => &[(0, 4, 0), (1, 4, 0), (2, 4, 0), (3, 4, 0)],
            Anim::Purr => &[(0, 6, 0), (1, 6, 0), (2, 6, 0), (3, 6, 0)],
            Anim::Hungry => &[(0, 8, 0), (1, 6, 0), (2, 8, 0), (3, 6, 0)],
            Anim::Sniff => &[(0, 6, 0), (1, 6, 0), (2, 6, 0), (3, 6, 0), (4, 6, 0), (5, 6, 0)],
            Anim::Box => &[(0, 8, 0), (1, 6, 0), (2, 6, 0), (3, 14, 0)],
            Anim::Yawn => &[(0, 10, 0), (1, 8, 0), (2, 8, 0), (3, 10, 0)],
            Anim::Scoop => &[(0, 5, 0), (1, 5, 0), (2, 5, 0), (3, 10, 0)],
            Anim::Scratch => &[(0, 3, 0), (1, 3, 0), (2, 3, 0), (3, 3, 0)],
            Anim::Headphones => &[(0, 5, 0), (1, 5, 0), (2, 5, 0), (3, 5, 0)],
            Anim::Confused => &[(0, 10, 0), (1, 8, 0), (2, 8, 0), (3, 10, 0)],
            Anim::Walk => &[(0, 3, 0), (1, 3, 0), (2, 3, 0), (3, 3, 0), (4, 3, 0), (5, 3, 0)],
            Anim::Alarm => &[(0, 3, 0), (1, 3, 0), (2, 3, 0), (3, 3, 0)],
            Anim::Game => &[(0, 4, 0), (1, 4, 0), (2, 4, 0), (3, 8, 0)],
            Anim::Facepalm => &[(0, 6, 0), (1, 8, 0), (2, 8, 0), (3, 8, 0)],
            Anim::Call => &[(0, 5, 0), (1, 5, 0), (2, 5, 0), (3, 5, 0)],
            Anim::Umbrella => &[(0, 8, 0), (1, 8, 0), (2, 4, 0), (3, 4, 0)],
            Anim::Rainy => &[(0, 40, 0), (1, 12, 0), (0, 30, 0), (1, 8, 0)],
            Anim::Cold => &[(0, 3, 0), (1, 3, 0), (2, 3, 0), (3, 3, 0)],
            Anim::Sun => &[(0, 8, 0), (1, 8, 0), (2, 8, 0), (3, 8, 0)],
            Anim::Dance => &[(0, 3, 0), (1, 3, 0), (2, 3, 0), (3, 3, 0)],
            Anim::Party => &[(0, 5, 0), (1, 5, 0), (2, 5, 0), (3, 5, 0)],
            Anim::Away => &[(0, 20, 0)],
        }
    }

    /// Кадр и подскок (доля роста кота) на тике `t`. Шаг длиной 0 — «стоять
    /// на этом кадре до конца» (просыпание играет один раз).
    pub fn pose(self, t: u32) -> (usize, f32) {
        let t = if self == Anim::Walk { t * 2 / 5 } else { t };
        let steps = self.steps();
        let total: u32 = steps.iter().map(|s| s.1 as u32).sum();
        let mut t = if steps.iter().any(|s| s.1 == 0) { t } else { t % total.max(1) };
        for &(f, len, lift) in steps {
            if len == 0 || t < len as u32 {
                return (f as usize, lift as f32 / 100.0);
            }
            t -= len as u32;
        }
        let last = steps[steps.len() - 1];
        (last.0 as usize, last.2 as f32 / 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sprites::meta;

    #[test]
    fn every_step_has_a_frame_in_atlas() {
        let m = meta();
        for anim in Anim::ALL.map(Anim::resolve) {
            let n = m.count(anim.key());
            assert!(n > 0, "{anim:?} нет в атласе");
            for &(f, _, _) in anim.steps() {
                assert!((f as usize) < n, "{anim:?}: кадр {f} из {n}");
            }
        }
        for &(f, _, _) in Anim::Rainy.steps() {
            assert!((f as usize) < m.count(Anim::Rainy.key()), "Rainy: кадр {f}");
        }
        for face in ["face_happy", "face_alert", "face_sad"] {
            assert_eq!(m.count(face), 1, "{face}");
        }
    }

    #[test]
    fn wake_stops_on_last_frame_and_loops_wrap() {
        assert_eq!(Anim::Wake.pose(0).0, 0);
        assert_eq!(Anim::Wake.pose(1000).0, 3);
        assert_eq!(Anim::Type.pose(12), Anim::Type.pose(0));
        assert!(Anim::Happy.pose(6).1 > 0.0);
    }
}
