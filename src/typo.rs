//! Опечатки и мелочи при наборе — правила для Мяу-свитчера.
//! Здесь только текст: что заменить и на что. Словарь передаётся снаружи
//! (`ok(язык, слово)` — словари проверки орфографии Windows), без интернета.

use crate::switcher::Lang;

/// Слово без знаков по краям: (знаки до, слово, знаки после).
pub fn split(token: &str) -> (&str, &str, &str) {
    let core = token.trim_matches(|c: char| !c.is_alphanumeric());
    let a = token.find(core).unwrap_or(0);
    (&token[..a], core, &token[a + core.len()..])
}

/// Заглавная, как в набранном: «Првиет» → «Привет».
pub fn match_case(orig: &str, sugg: &str) -> String {
    if orig.chars().next().is_some_and(char::is_uppercase) {
        cap(sugg)
    } else {
        sugg.to_string()
    }
}

fn cap(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// Сколько букв поменять, чтобы из одного слова получить другое (без учёта регистра).
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.to_lowercase().chars().collect();
    let b: Vec<char> = b.to_lowercase().chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut prev2 = prev.clone();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            // переставленные соседние буквы («пирвет») — одна ошибка
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cur[j] = cur[j].min(prev2[j - 2] + 1);
            }
        }
        prev2 = std::mem::replace(&mut prev, cur);
    }
    prev[b.len()]
}

/// Буква той раскладки, в которой набрано слово.
fn own_letter(c: char, lang: Lang) -> bool {
    match lang {
        Lang::En => c.is_ascii_alphabetic(),
        Lang::Ru => matches!(c.to_lowercase().next().unwrap_or(c), 'а'..='я' | 'ё'),
    }
}

/// Слово можно исправлять: от трёх букв своей раскладки (дефис внутри можно),
/// строчными или с одной заглавной. «iPhone», «НАСА», «abc123» не трогаем.
pub fn candidate(core: &str, lang: Lang) -> bool {
    core.chars().filter(|c| c.is_alphabetic()).count() >= 3
        && core.chars().all(|c| own_letter(c, lang) || c == '-')
        && core.chars().skip(1).all(|c| !c.is_uppercase())
}

/// Клавиша, на которой буква (строка, место): русские — по месту на английской раскладке.
fn key_pos(c: char) -> Option<(i32, i32)> {
    let c = c.to_lowercase().next().unwrap_or(c);
    let k = if c.is_ascii() { c } else { crate::switcher::convert_char(c, Lang::Ru) };
    const ROWS: [&str; 3] = ["qwertyuiop[]", "asdfghjkl;'", "zxcvbnm,./"];
    // в четвертях клавиши: ряды сдвинуты друг относительно друга
    ROWS.iter().enumerate().find_map(|(r, row)| row.find(k).map(|i| (r as i32, i as i32 * 4 + [0, 1, 3][r])))
}

/// То же, что `key_pos`, но из таблицы: для строчных букв, в подборе по словарю
/// это зовётся сотни тысяч раз на слово.
fn key_fast(c: char) -> Option<(i32, i32)> {
    static T: std::sync::OnceLock<Vec<Option<(i32, i32)>>> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        let mut v: Vec<Option<(i32, i32)>> = ('a'..='z').map(key_pos).collect();
        v.extend(('а'..='я').map(key_pos));
        v.push(key_pos('ё'));
        v
    });
    match c {
        'a'..='z' => t[c as usize - 'a' as usize],
        'а'..='я' => t[26 + c as usize - 'а' as usize],
        'ё' => t[58],
        _ => key_pos(c),
    }
}

/// Похожие звуки, которые путают на слух.
/// «е»/«и» сюда не входят: так «приет» стало бы «преет», а не «привет»
const ALIKE: [(char, char); 13] = [
    ('з', 'с'), ('б', 'п'), ('д', 'т'), ('в', 'ф'), ('г', 'к'), ('ж', 'ш'), ('а', 'о'),
    ('е', 'ё'), ('и', 'ы'), ('ь', 'ъ'), ('е', 'э'), ('ц', 'с'), ('ю', 'у'),
];

/// Соседние клавиши: промахнулся пальцем.
fn near_keys(a: Option<(i32, i32)>, b: Option<(i32, i32)>) -> bool {
    match (a, b) {
        (Some((ra, xa)), Some((rb, xb))) => (ra - rb).abs() <= 1 && (xa - xb).abs() <= 4,
        _ => false,
    }
}

/// Насколько правдоподобна такая опечатка (меньше — правдоподобнее). Десятые доли ошибки:
/// похожий звук 5; переставленные буквы, пропущенная буква или пробел 6,
/// соседняя клавиша 7, лишняя буква 8 (повтор соседней — 4), совсем другая 10.
pub fn cost(typed: &str, word: &str) -> u32 {
    let a = Typed::new(typed);
    let b: Vec<char> = word.to_lowercase().chars().collect();
    let mut t = Table::default();
    t.fill(&a, &b, u32::MAX);
    t.d[a.c.len() * (b.len() + 1) + b.len()]
}

/// Набранное слово: буквы и их клавиши (клавиши считаются один раз на слово).
struct Typed {
    c: Vec<char>,
    k: Vec<Option<(i32, i32)>>,
    /// Похожие по звуку на каждую букву (не больше двух, «с» — «з» и «ц»).
    al: Vec<[char; 2]>,
}

impl Typed {
    fn new(s: &str) -> Typed {
        let c: Vec<char> = s.to_lowercase().chars().collect();
        let k = c.iter().map(|&x| key_fast(x)).collect();
        let al = c
            .iter()
            .map(|&x| {
                let mut p = ['\0'; 2];
                for (i, y) in ALIKE.iter().filter_map(|&(a, b)| if a == x { Some(b) } else if b == x { Some(a) } else { None }).take(2).enumerate() {
                    p[i] = y;
                }
                p
            })
            .collect();
        Typed { c, k, al }
    }
}

/// Таблица цены опечатки: `d[i * (b.len() + 1) + j]` — из первых `i` набранных букв
/// получить первые `j` букв слова. Последняя строка — набранное против начал слова.
#[derive(Default)]
struct Table {
    d: Vec<u32>,
    kb: Vec<Option<(i32, i32)>>,
}

impl Table {
    /// Заполнить; `false` — дешевле `cut` уже не выйдет (строка целиком дороже).
    fn fill(&mut self, a: &Typed, b: &[char], cut: u32) -> bool {
        let (n, w) = (a.c.len(), b.len() + 1);
        self.kb.clear();
        self.kb.extend(b.iter().map(|&x| key_fast(x)));
        let d = &mut self.d;
        d.clear();
        d.resize((n + 1) * w, 0);
        // лишняя буква в конце чаще нарочно («растик», «винда» → не «расти», «вина»)
        // лишняя буква рядом с соседней клавишей — задел пальцем («молэно» → «можно»)
        let fat = |i: usize| i > 1 && (near_keys(a.k[i - 1], a.k[i - 2]) || (i < n && near_keys(a.k[i - 1], a.k[i])));
        let extra = |i: usize| {
            if i > 1 && a.c[i - 1] == a.c[i - 2] {
                4
            } else if i == n && n > 1 {
                12
            } else if fat(i) {
                6
            } else {
                8
            }
        };
        for i in 1..=n {
            d[i * w] = d[(i - 1) * w] + extra(i);
        }
        for j in 1..w {
            d[j] = d[j - 1] + 6;
        }
        for i in 1..=n {
            let x = a.c[i - 1];
            for j in 1..w {
                let y = b[j - 1];
                let sub = if x == y {
                    0
                } else if a.al[i - 1].contains(&y) {
                    5
                } else if near_keys(a.k[i - 1], self.kb[j - 1]) {
                    7
                } else {
                    10
                };
                let mut v = (d[(i - 1) * w + j - 1] + sub).min(d[(i - 1) * w + j] + extra(i)).min(d[i * w + j - 1] + 6);
                if i > 1 && j > 1 && x == b[j - 2] && a.c[i - 2] == y {
                    v = v.min(d[(i - 2) * w + j - 2] + 6);
                }
                d[i * w + j] = v;
            }
            if d[i * w..(i + 1) * w].iter().all(|&v| v > cut) {
                return false;
            }
        }
        true
    }

    /// Цена: опечатка во всём слове или (от четырёх набранных букв) недописанное
    /// слово — начало с ошибкой не больше одной, дальше каждая буква чуть дороже.
    fn fit(&mut self, a: &Typed, b: &[char]) -> u32 {
        if !self.fill(a, b, 20) {
            return u32::MAX;
        }
        let (n, m) = (a.c.len(), b.len());
        let row = &self.d[n * (m + 1)..];
        let mut v = row[m];
        // начало без ошибок, а от шести букв — с одной простой («здраствуй» → «здравствуйте»)
        let can = if n >= 6 { 7 } else { 0 };
        if n >= 4 {
            for j in n.saturating_sub(1).max(3)..m {
                if row[j] <= can {
                    // недописанная буква: первая 3, дальше по 1,5 («индикато» — скорее «индикатор»)
                    let k = (m - j) as u32;
                    v = v.min(row[j] + 2 + k + k / 2);
                }
            }
        }
        v
    }
}

/// Цена частоты: редкое слово — как лишняя ошибка. Место 1 — 0, 100 — 12, 1000 — 17, 40000 — 27.
fn rarity(rank: u32) -> u32 {
    (2.5 * (rank.max(1) as f32).ln()).round() as u32
}

/// Соседние слова (как набраны): по ним выбираем между похожими вариантами.
#[derive(Clone, Copy, Default)]
pub struct Ctx<'a> {
    pub prev: Option<&'a str>,
    pub next: Option<&'a str>,
}

/// Поправка цены по соседу: пару пишут часто — вариант дешевле; пары нет — без изменений.
/// `c` — цена второго слова после первого (`words::pair`), `r` — цена того же слова без соседа.
/// Как в языковых моделях: смесь P(слово | сосед) и P(слово), соседу — 3/4.
fn ctx_adj(c: Option<u32>, r: u32) -> i32 {
    // rarity — 2,5·ln(место); как −ln P это на ~2,7 больше (самое частое слово — около 7 %)
    const K: f32 = 6.7;
    let Some(c) = c else { return 0 };
    let d = (r as f32 + K - c as f32) / 2.5;
    // вес соседа подобран замером (live_noise): 3 — больше верных и меньше неверных правок
    -(2.5 * (1.0 + 3.0 * d.exp()).ln()).round() as i32
}

/// Место по частоте для варианта Windows: «a lot» — как его самое редкое слово.
fn phrase_rank(lang: Lang, s: &str) -> Option<u32> {
    s.split(' ').map(|w| crate::words::rank(lang, w).filter(|r| r.1).map(|r| r.0)).try_fold(0, |m, r| r.map(|r| m.max(r)))
}

/// Вариант для набранного: слово, цена опечатки (или недописанного) и общая — с частотой.
#[derive(Debug, Clone)]
struct Cand {
    /// Как писать (у вариантов Windows — их заглавные: «GitHub»).
    word: String,
    typo: u32,
    score: i32,
}

/// Варианты для набранного (не слова): частые слова, близкие по набору, и недописанные
/// до частого слова; плюс варианты Windows. Лучшие — первыми.
/// Как у Norvig и SymSpell: правдоподобие опечатки вместе с тем, как часто пишут слово.
fn options(core: &str, lang: Lang, windows: &[String], ctx: Ctx) -> Vec<Cand> {
    let a = Typed::new(core);
    // соседи — места по частоте (только известные слова)
    let near = |w: Option<&str>| w.map(|w| split(w).1).filter(|w| !w.is_empty()).and_then(|w| crate::words::rank(lang, w)).map(|r| r.0);
    let (prev, next) = (near(ctx.prev), near(ctx.next));
    let lm = |rank: u32| -> i32 {
        let r = rarity(rank);
        let mut v = r as i32;
        if let Some(p) = prev {
            v += ctx_adj(crate::words::pair(lang, p, rank), r);
        }
        if let Some(nx) = next {
            v += ctx_adj(crate::words::pair(lang, rank, nx), rarity(nx));
        }
        v
    };
    let n = a.c.len();
    let mut out: Vec<Cand> = Vec::new();
    let mut b: Vec<char> = Vec::with_capacity(32);
    let mut t = Table::default();
    // какие буквы набраны (по битам): слово, где нет многих из них, дальше двух ошибок
    let bit = |c: char| 1u64 << ((c as u32) % 64);
    let typed_mask = a.c.iter().fold(0u64, |m, &c| m | bit(c));
    let distinct = typed_mask.count_ones();
    for (rank, w, known) in crate::words::all(lang) {
        if !known {
            continue;
        }
        // длина в символах не больше длины в байтах: дешёвая отсечка до подсчёта
        if w.len() + 2 < n {
            continue;
        }
        b.clear();
        b.extend(w.chars());
        let m = b.len();
        if m + 2 < n || m > n + 10 {
            continue;
        }
        // каждой набранной буквы, которой нет в слове, — ошибка не дешевле 4 (из 20 можно)
        let wm = b.iter().fold(0u64, |m, &c| m | bit(c));
        if (typed_mask & !wm).count_ones() > 5 || (distinct >= 4 && (typed_mask & wm).count_ones() * 2 < distinct) {
            continue;
        }
        let typo = t.fit(&a, &b);
        if typo <= 20 {
            out.push(Cand { word: w.to_string(), typo, score: typo as i32 + lm(rank) });
        }
    }
    for s in windows {
        let low = s.to_lowercase();
        if low.is_empty() || low == a.c.iter().collect::<String>() {
            continue; // «котейка» → «Котейка» — не исправление
        }
        if let Some(o) = out.iter_mut().find(|o| o.word.to_lowercase() == low) {
            // то же слово; заглавные внутри — как у Windows: «ГитХаб», «США»
            if s.chars().skip(1).any(char::is_uppercase) {
                o.word = s.clone();
            }
            continue;
        }
        // на два слова — только на частые: «alot» → «a lot», но не «сторис» → «сто рис»
        let rank = phrase_rank(lang, &low);
        if low.contains(' ') && rank.is_none_or(|r| r > 1000) {
            continue;
        }
        b.clear();
        b.extend(low.chars());
        let typo = t.fit(&a, &b);
        let rank = rank.unwrap_or(crate::words::size(lang) + 1);
        let word = if s.chars().any(char::is_uppercase) { s.clone() } else { low };
        out.push(Cand { word, typo, score: typo.min(1000) as i32 + rarity(rank) as i32 });
    }
    out.sort_by_key(|o| (o.score, o.typo));
    out
}

/// Опечатка ли это частого слова: есть слово хотя бы в `times` раз чаще
/// на одну ошибку (или недописанное). Для чистки списков.
#[cfg(test)]
pub fn typo_of<'a>(core: &str, rank: u32, list: &[(u32, &'a str, bool)], times: u32) -> Option<&'a str> {
    let a = Typed::new(core);
    let n = a.c.len();
    let mut t = Table::default();
    let mut b = Vec::new();
    for &(r, w, known) in list {
        if r * times > rank {
            break;
        }
        if !known || w.len() + 1 < n {
            continue;
        }
        b.clear();
        b.extend(w.chars());
        if b.len() + 1 < n || b.len() > n + 4 {
            continue;
        }
        if t.fit(&a, &b) <= 10 {
            return Some(w);
        }
    }
    None
}

#[test]
#[ignore]
fn speed() {
    for w in ["здравству", "приве", "кмопьютер", "nderstand"] {
        let lang = if w.is_ascii() { Lang::En } else { Lang::Ru };
        let t = std::time::Instant::now();
        let o = options(w, lang, &[], Ctx::default());
        let t1 = t.elapsed();
        let t = std::time::Instant::now();
        let r = crate::words::rank(lang, w);
        println!("{w}: options {t1:?} ({} шт.), rank {:?} {r:?}", o.len(), t.elapsed());
    }
}

/// Для замера: 12 лучших вариантов с ценой опечатки и общей.
#[cfg(test)]
pub fn costs(core: &str, lang: Lang, windows: &[String], ctx: Ctx) -> Vec<(String, u32, i32)> {
    options(core, lang, windows, ctx).iter().take(12).map(|c| (match_case(core, &c.word), c.typo, c.score)).collect()
}

/// Для замера: пять лучших вариантов.
#[cfg(test)]
pub fn debug(core: &str, lang: Lang, windows: &[String], ctx: Ctx) {
    for o in options(core, lang, windows, ctx).iter().take(5) {
        println!("        {:16} опечатка {:3} итого {:3}", o.word, o.typo, o.score);
    }
}

/// Слово, которое котик ставит сам, пока печатаешь: опечатка или недописанное слово.
/// Только когда вариант явно лучше остальных и слово не из «своих» (сленг, имена).
pub fn best(core: &str, lang: Lang, windows: &[String]) -> Option<String> {
    best_in(core, lang, windows, Ctx::default())
}

/// То же с соседними словами: «скажи как етеб» → «тебе», а не «тебя».
pub fn best_in(core: &str, lang: Lang, windows: &[String], ctx: Ctx) -> Option<String> {
    weigh(core, lang, windows, ctx).sure
}

/// Что делать с незнакомым словом. Всё пустое — оно похоже не на опечатку, а на своё
/// (сленг, название).
#[derive(Default)]
pub struct Guess {
    /// Уверенный вариант: ставить самому.
    pub sure: Option<String>,
    /// Не уверен: варианты для вопроса.
    pub ask: Vec<String>,
    /// То же, но больше вариантов и с ценами — для нейросети.
    pub wide: Vec<crate::brain::Opt>,
}

/// Исправить самому или спросить.
pub fn weigh(core: &str, lang: Lang, windows: &[String], ctx: Ctx) -> Guess {
    if core.chars().count() < 4 || crate::words::rank(lang, core).is_some() {
        return Guess::default(); // так пишут: «щас», «норм», «гошан» и т.п.
    }
    let opts = options(core, lang, windows, ctx);
    if let Some(w) = decide(core, &opts) {
        return Guess { sure: Some(w), ..Default::default() };
    }
    let ask = unsure(core, &opts);
    let wide = if ask.is_empty() { Vec::new() } else { opts.iter().take(12).map(|c| crate::brain::Opt { word: match_case(core, &c.word), typo: c.typo, score: c.score }).collect() };
    Guess { sure: None, ask, wide }
}

/// Сколько вариантов показывать: правильного нет среди трёх — быстрее перепечатать.
pub const ASK: usize = 3;

/// Варианты для вопроса: похожие на набранное и не редкие, лучшие первыми.
fn unsure(core: &str, opts: &[Cand]) -> Vec<String> {
    let n = core.chars().count();
    let (typo, score) = match n {
        0..=4 => (10, 30),
        5 => (12, 34),
        6..=7 => (15, 38),
        _ => (20, 44),
    };
    let good = |o: &&Cand| o.typo <= typo && o.score <= score;
    let Some(first) = opts.iter().find(good) else { return Vec::new() };
    let mut v: Vec<String> = Vec::new();
    for o in opts.iter().filter(good).filter(|o| o.score <= first.score + 14) {
        let w = match_case(core, &o.word);
        if !v.contains(&w) {
            v.push(w);
        }
        if v.len() == ASK {
            break;
        }
    }
    v
}

/// Насколько проще должна быть ошибка в соседнем слове и насколько реже оно может быть,
/// чтобы котик засомневался.
const CLOSER: (u32, i32) = (5, 14);
/// Вариант, который можно поставить без вопроса.
fn decide(core: &str, opts: &[Cand]) -> Option<String> {
    let n = core.chars().count();
    // сколько ошибок можно: короткое слово — одну, длинное — две; и насколько редкое слово
    let (limit, most) = match n {
        0..=4 => (10, 26),
        5 => (10, 30),
        6..=7 => (13, 32),
        _ => (20, 42),
    };
    // дальше этого — не опечатка, а другое слово («тсет» — не «нет»)
    let opts: Vec<&Cand> = opts.iter().filter(|o| o.typo <= limit + 8).collect();
    let first = *opts.first()?;
    // соперник — вариант с ошибками не намного больше (как у Norvig: одна ошибка важнее частоты,
    // «процесора» — «процессора», а не «профессора»)
    let gap = opts.iter().skip(1).filter(|o| o.typo < first.typo + 6).map(|o| o.score - first.score).min().unwrap_or(i32::MAX);
    // рядом слово, где ошибка гораздо проще, пусть оно и реже: «вакум» — «вакуум», а не «вам»
    if opts.iter().any(|o| o.typo + CLOSER.0 <= first.typo && o.score <= first.score + CLOSER.1) {
        return None;
    }
    // вариант один и намного лучше остальных — можно и больше ошибок («ыбтсо» → «быстро»)
    let extra = if gap >= 10 && n >= 5 { 8 } else { 0 };
    let rare_ok = match gap {
        10.. => 4,
        6..=9 => 2,
        _ => 0,
    };
    if first.typo > limit + extra || first.score > most + rare_ok {
        return None;
    }
    // две ошибки и больше — только если второй вариант заметно хуже
    // слово с заглавной — первую букву не меняем: «Мурометр» не «Урометр»
    let low0 = |w: &str| w.chars().next().map(|c| c.to_lowercase().collect::<String>());
    if core.chars().next().is_some_and(char::is_uppercase) && low0(core) != low0(&first.word) {
        return None;
    }
    // недописал или одна простая ошибка — хватит и небольшого перевеса («наверн» → «наверное»)
    let need = match first.typo {
        0..=6 => 2,
        7..=10 => 3,
        _ => 6,
    };
    (gap >= need).then(|| match_case(core, &first.word))
}

/// Варианты Windows, близкие к набранному, — от самого правдоподобного.
/// Далёкие отбрасываются: это не опечатка, а другое слово.
pub fn rank(core: &str, suggestions: &[String]) -> Vec<(String, u32)> {
    let max = if core.chars().count() <= 4 { 1 } else { 2 };
    let mut v: Vec<(String, u32)> = suggestions
        .iter()
        .filter(|s| !s.is_empty() && distance(core, s) <= max)
        .map(|s| (match_case(core, s), cost(core, s)))
        .collect();
    v.sort_by_key(|x| x.1); // при равенстве — как предложила Windows
    v
}

/// Лучший вариант для лапки.
pub fn pick(core: &str, suggestions: &[String]) -> Option<String> {
    rank(core, suggestions).into_iter().next().map(|x| x.0)
}

/// Вариант, который можно поставить без вопроса: одна ошибка, от четырёх букв,
/// и других правдоподобных вариантов нет.
pub fn sure(core: &str, suggestions: &[String]) -> Option<String> {
    let r = rank(core, suggestions);
    let best = r.first()?;
    let clear = r.get(1).is_none_or(|second| second.1 >= best.1 + 4);
    (core.chars().count() >= 4 && best.1 <= 10 && clear).then(|| best.0.clone())
}

/// Вариант, который котик ставит сам, пока печатаешь: слово от четырёх букв,
/// одна правдоподобная ошибка, и лучший вариант не делит первое место с другим
/// (или делит, но его же первым предлагает Windows: «alot» → «a lot»).
pub fn auto_pick(core: &str, suggestions: &[String]) -> Option<String> {
    if core.chars().count() < 4 {
        return None;
    }
    let r = rank(core, suggestions);
    let best = r.first()?;
    if best.1 > 12 {
        return None;
    }
    let first = suggestions.first().map(|s| match_case(core, s));
    let clear = r.get(1).is_none_or(|s| s.1 > best.1) || first.as_deref() == Some(best.0.as_str());
    clear.then(|| best.0.clone())
}

/// Короткие слова, которые сами по себе — настоящие слова. Двухбуквенное не из
/// списка («ес», «пр») скорее обрывок: словари Windows знают много сокращений.
const SHORT_REAL: &[&str] = &[
    "а", "в", "и", "к", "о", "с", "у", "я", "ж", "бы", "во", "вы", "да", "до", "же", "за", "из", "им", "их", "ко", "ли", "мы", "на", "не",
    "ни", "но", "ну", "об", "он", "от", "по", "со", "то", "ту", "те", "уж", "чё", "эй", "ой", "ах", "ох", "эх", "ей", "её", "ее",
    "a", "i", "am", "an", "as", "at", "be", "by", "do", "go", "he", "if", "in", "is", "it", "me", "my", "no", "of", "oh", "ok", "on", "or", "so",
    "to", "up", "us", "we",
];

/// Настоящее слово, а не обрывок: есть в словаре и (от трёх букв или частое короткое).
fn real(core: &str, lang: Lang, ok: &mut dyn FnMut(Lang, &str) -> bool) -> bool {
    let low = core.to_lowercase();
    if low.chars().count() <= 2 {
        return SHORT_REAL.contains(&low.as_str());
    }
    ok(lang, core)
}

/// Слово разорвали лишним пробелом: «Приве т», «ес ли», «недописы ваетсья».
/// `left` — прошлое слово (как набрано), `right` — новое (знаки после него можно).
/// Склеиваем, только если хотя бы половинка — не слово: «по этому», «и так», «в место»
/// без смысла предложения не решить. Ответ — новое слово со знаками после.
pub fn join(left: &str, right: &str, lang: Lang, d: &mut dyn Dict) -> Option<String> {
    let ok = &mut |l: Lang, w: &str| d.ok(l, w);
    let (lpre, lcore, lpost) = split(left);
    let (rpre, rcore, rpost) = split(right);
    if !lpost.is_empty() || !rpre.is_empty() || lcore.is_empty() || rcore.is_empty() {
        return None; // «привет, как» — знаки между словами: это два слова
    }
    let letters = |w: &str| w.chars().all(|c| own_letter(c, lang) || c == '-');
    if !letters(lcore) || !letters(rcore) || rcore.chars().any(char::is_uppercase) {
        return None;
    }
    if lcore.chars().skip(1).any(char::is_uppercase) {
        return None;
    }
    let (lr, rr) = (real(lcore, lang, ok), real(rcore, lang, ok));
    if lr && rr {
        return None;
    }
    let joined = format!("{lcore}{rcore}");
    if joined.chars().count() < 3 {
        return None;
    }
    if d.ok(lang, &joined) {
        return Some(format!("{lpre}{joined}{rpost}"));
    }
    // и после склейки опечатка: «недописы ваетсья» → «недописываетсья» → «недописывается».
    // Только когда обе половинки не слова: иначе «Steam b» → «Steamb» → «Steam» съест «b»
    if !lr && !rr && lcore.chars().count() >= 3 && rcore.chars().count() >= 3 && candidate(&joined, lang) {
        let opts = d.suggest(lang, &joined);
        if let Some(r) = best(&joined, lang, &opts) {
            if !r.contains(' ') {
                return Some(format!("{lpre}{r}{rpost}"));
            }
        }
    }
    None
}

/// Начало предложения: поле только началось или перед словом «.!?».
pub fn sentence_start(prev: &str) -> bool {
    let t = prev.trim_end();
    t.is_empty() || t.ends_with(['.', '!', '?'])
}

/// Словарь: есть ли слово и как его исправить.
pub trait Dict {
    fn ok(&mut self, lang: Lang, word: &str) -> bool;
    fn suggest(&mut self, lang: Lang, word: &str) -> Vec<String>;
    /// Слово из списка «Не исправлять».
    fn keep(&self, _word: &str) -> bool {
        false
    }
}

/// Исправить готовый текст целиком (выделенное): раскладку, опечатки, мелочи.
/// Тут можно смелее, чем при наборе: человек сам попросил и видит результат.
pub fn fix_text(text: &str, d: &mut dyn Dict) -> String {
    use crate::switcher::{convert, guess_lang, judge, short_kind, ShortKind, Verdict};
    // слова и промежутки между ними
    let mut parts: Vec<(bool, String)> = Vec::new();
    for ch in text.chars() {
        let word = !ch.is_whitespace();
        match parts.last_mut() {
            Some((w, s)) if *w == word => s.push(ch),
            _ => parts.push((word, ch.to_string())),
        }
    }
    // разорванные лишним пробелом слова — склеить
    let mut i = 0;
    while i + 2 < parts.len() {
        if parts[i].0 && parts[i + 1].1 == " " && parts[i + 2].0 {
            let (l, r) = (&parts[i].1, &parts[i + 2].1);
            let lang = guess_lang(l);
            if guess_lang(r) == lang && !d.keep(l) && !d.keep(r) {
                if let Some(j) = join(l, r, lang, d) {
                    parts[i].1 = j;
                    parts.drain(i + 1..i + 3);
                    continue;
                }
            }
        }
        i += 1;
    }
    let verdicts: Vec<Option<(Lang, Verdict)>> = parts
        .iter()
        .map(|(w, s)| {
            w.then(|| {
                let l = guess_lang(s);
                (l, if d.keep(s) { Verdict::Right } else { judge(s, l, |a, b| d.ok(a, b)) })
            })
        })
        .collect();
    let words: Vec<usize> = (0..parts.len()).filter(|&i| parts[i].0).collect();
    let wrong = |k: usize| matches!(verdicts[k], Some((_, Verdict::Wrong(_))));
    let mut out = String::new();
    for (i, (w, s)) in parts.iter().enumerate() {
        if !w {
            out.push_str(s);
            continue;
        }
        let Some((lang, v)) = verdicts[i] else { continue };
        let (mut t, mut tl) = (s.clone(), lang);
        match v {
            Verdict::Wrong(to) => {
                t = convert(s, lang);
                tl = to;
            }
            // «b» рядом со словами в неправильной раскладке — это «и»
            Verdict::Short => {
                let pos = words.iter().position(|&k| k == i).unwrap_or(0);
                let near = [pos.checked_sub(1), Some(pos + 1)].into_iter().flatten().filter_map(|p| words.get(p)).any(|&k| wrong(k));
                if near && short_kind(s, lang) == ShortKind::Word {
                    t = convert(s, lang);
                    tl = lang.other();
                }
            }
            Verdict::Odd | Verdict::Unknown => {
                let (pre, core, post) = split(s);
                // «ютуб», «щас» — так пишут: варианты Windows тут только портят
                if candidate(core, lang) && crate::words::rank(lang, core).is_none() {
                    let opts = d.suggest(lang, core);
                    let pos = words.iter().position(|&k| k == i).unwrap_or(0);
                    let ctx = Ctx {
                        prev: pos.checked_sub(1).and_then(|p| words.get(p)).map(|&k| parts[k].1.as_str()),
                        next: words.get(pos + 1).map(|&k| parts[k].1.as_str()),
                    };
                    if let Some(r) = best_in(core, lang, &opts, ctx).or_else(|| pick(core, &opts)) {
                        t = format!("{pre}{r}{post}");
                    }
                }
            }
            Verdict::Right => {}
        }
        if d.keep(s) {
            out.push_str(&t);
            continue;
        }
        if let Some((back, nt)) = tidy(&out, &t, tl, |a, b| d.ok(a, b)) {
            for _ in 0..back {
                out.pop();
            }
            t = nt;
        }
        out.push_str(&t);
    }
    out
}

/// Мелочи после законченного слова. `prev` — текст поля до слова, `token` — слово
/// со знаками. Ответ: сколько знаков перед словом заменить вместе с ним и на что.
pub fn tidy(prev: &str, token: &str, lang: Lang, mut ok: impl FnMut(Lang, &str) -> bool) -> Option<(usize, String)> {
    let before = prev.trim_end();
    let spaced = prev.len() > before.len();
    let after_word = before.chars().last().is_some_and(char::is_alphanumeric);

    // «это - тест» → «это — тест»
    if (token == "-" || token == "--") && spaced && after_word {
        return Some((0, "—".to_string()));
    }
    // «привет , как» → «привет, как»
    if !token.is_empty() && token.chars().all(|c| ",.!?;:".contains(c)) && prev.ends_with(' ') && !prev.ends_with("  ") && after_word {
        return Some((1, token.to_string()));
    }
    let (pre, core, post) = split(token);
    // «i think» → «I think»
    if lang == Lang::En && pre.is_empty() && ["i", "i'm", "i've", "i'll", "i'd"].contains(&core) {
        return Some((0, format!("{}{post}", cap(core))));
    }
    // «привет,как» → «привет, как»; «конец.начало» → «конец. Начало»
    let chars: Vec<char> = token.chars().collect();
    for i in 1..chars.len().saturating_sub(1) {
        let p = chars[i];
        if !",;!?.".contains(p) || !chars[i - 1].is_alphabetic() || !chars[i + 1].is_alphabetic() {
            continue;
        }
        // точка между латинскими словами — скорее адрес сайта или файл
        if p == '.' && lang != Lang::Ru {
            break;
        }
        let left: String = chars[..i].iter().collect();
        let right: String = chars[i + 1..].iter().collect();
        let (lw, rw) = (split(&left).1.to_string(), split(&right).1.to_string());
        let words = |w: &str| w.chars().count() >= 2 && w.chars().all(char::is_alphabetic);
        if !words(&lw) || !words(&rw) || !ok(lang, &lw) || !ok(lang, &rw) {
            break;
        }
        let right = if ".!?".contains(p) { cap(&right) } else { right };
        return Some((0, format!("{left}{p} {right}")));
    }
    // заглавная в начале предложения: «конец. начало» → «конец. Начало»
    if spaced && pre.is_empty() && core.chars().next().is_some_and(char::is_lowercase) {
        let last = before.rsplit(' ').next().unwrap_or("");
        let ends = last.ends_with(['.', '!', '?']) && !last.ends_with("..");
        let (_, lcore, _) = split(last);
        // «т.е.», «др.», «5.» — не конец предложения
        let real = lcore.chars().count() >= 3 && lcore.chars().all(char::is_alphabetic);
        if ends && real && core.chars().all(char::is_alphabetic) && ok(lang, core) {
            return Some((0, format!("{}{post}", cap(core))));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict(l: Lang, w: &str) -> bool {
        let w = w.to_lowercase();
        match l {
            Lang::Ru => ["привет", "как", "конец", "начало", "дела", "люди"].contains(&w.as_str()),
            Lang::En => ["hello", "think", "google", "com", "end", "start"].contains(&w.as_str()),
        }
    }

    #[test]
    fn splits_and_cases() {
        assert_eq!(split("«Првиет!»"), ("«", "Првиет", "!»"));
        assert_eq!(split("слово"), ("", "слово", ""));
        assert_eq!(match_case("Првиет", "привет"), "Привет");
        assert_eq!(match_case("првиет", "привет"), "привет");
    }

    #[test]
    fn distances() {
        assert_eq!(distance("привет", "привет"), 0);
        assert_eq!(distance("приет", "привет"), 1);
        assert_eq!(distance("пирвет", "привет"), 1);
        assert_eq!(distance("зделать", "сделать"), 1);
        assert_eq!(distance("ghjlevnfm", "glamour"), 7);
    }

    #[test]
    fn picks_close_words() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(pick("Приет", &s(&["привет", "приют"])).as_deref(), Some("Привет"));
        assert_eq!(pick("ghjlevnf", &s(&["glamour"])), None);
        // Windows ставит первым «преет» и «заделать» — правдоподобнее пропущенная «в» и «з» вместо «с»
        assert_eq!(pick("приет", &s(&["преет", "прият", "приют", "привет", "придёт"])).as_deref(), Some("привет"));
        assert_eq!(pick("зделать", &s(&["заделать", "сделать", "делать"])).as_deref(), Some("сделать"));
        assert_eq!(pick("alot", &s(&["a lot", "allot", "alto"])).as_deref(), Some("a lot"));
        assert_eq!(pick("пожалуста", &s(&["пожалуйста", "пожал уста"])).as_deref(), Some("пожалуйста"));
        assert_eq!(sure("recieve", &s(&["receive"])).as_deref(), Some("receive"));
        assert_eq!(sure("приет", &s(&["преет", "привет"])).as_deref(), Some("привет"));
        assert_eq!(sure("зделать", &s(&["заделать", "сделать"])), None);
        assert_eq!(sure("кек", &s(&["как"])), None);
        assert_eq!(pick("teh", &s(&["the", "ten", "tea", "tee"])).as_deref(), Some("the"));
        assert!(candidate("приет", Lang::Ru));
        assert!(!candidate("iPhone", Lang::En));
        assert!(!candidate("НАСА", Lang::Ru));
        assert!(!candidate("ab", Lang::En));
        assert!(!candidate("abc1", Lang::En));
    }

    struct Fake;
    impl Dict for Fake {
        fn ok(&mut self, l: Lang, w: &str) -> bool {
            let w = w.to_lowercase();
            match l {
                Lang::Ru => ["привет", "как", "дела", "и", "поиграй", "сделать", "надо", "это", "тест", "если", "ли", "по", "этому", "поэтому", "так", "итак", "ес"].contains(&w.as_str()),
                Lang::En => ["steam", "hello", "i", "think"].contains(&w.as_str()),
            }
        }
        fn suggest(&mut self, _: Lang, w: &str) -> Vec<String> {
            match w {
                "зделать" => vec!["заделать".into(), "сделать".into()],
                "приет" => vec!["преет".into(), "привет".into()],
                "недописываетсья" => vec!["недописывается".into()],
                "Steamb" => vec!["Steam".into()],
                _ => vec![],
            }
        }
    }

    #[test]
    fn fixes_whole_text() {
        assert_eq!(fix_text("ghbdtn? rfr ltkf", &mut Fake), "привет, как дела");
        assert_eq!(fix_text("Steam b gjbuhfq", &mut Fake), "Steam и поиграй");
        assert_eq!(fix_text("надо зделать это - тест", &mut Fake), "надо сделать это — тест");
        assert_eq!(fix_text("приет\ni think", &mut Fake), "привет\nI think");
        assert_eq!(fix_text("hello", &mut Fake), "hello");
    }

    #[test]
    fn joins_torn_words() {
        let j = |l: &str, r: &str| join(l, r, Lang::Ru, &mut Fake);
        assert_eq!(j("Приве", "т").as_deref(), Some("Привет"));
        assert_eq!(j("ес", "ли").as_deref(), Some("если"), "«ес» — не частое слово, хоть и в словаре");
        assert_eq!(j("ес", "ли,").as_deref(), Some("если,"));
        assert_eq!(j("недописы", "ваетсья").as_deref(), Some("недописывается"));
        assert_eq!(j("по", "этому"), None, "оба слова — не трогаем");
        assert_eq!(j("и", "так"), None);
        assert_eq!(j("привет,", "как"), None);
        assert_eq!(j("кек", "лол"), None);
        assert_eq!(j("Приве", "Т"), None);
        assert_eq!(join("Steam", "b", Lang::En, &mut Fake), None, "«b» — это «и» в другой раскладке");
        assert_eq!(fix_text("Приве т, ес ли надо", &mut Fake), "Привет, если надо");
    }

    #[test]
    fn auto_picks_only_clear_cases() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(auto_pick("приет", &s(&["преет", "прият", "приют", "привет"])).as_deref(), Some("привет"));
        assert_eq!(auto_pick("зделать", &s(&["заделать", "сделать"])).as_deref(), Some("сделать"));
        assert_eq!(auto_pick("alot", &s(&["a lot", "allot", "alto"])).as_deref(), Some("a lot"));
        assert_eq!(auto_pick("пожалуста", &s(&["пожалуйста", "пожал уста"])).as_deref(), Some("пожалуйста"));
        assert_eq!(auto_pick("кек", &s(&["как"])), None, "три буквы — не трогаем");
        assert!(sentence_start("") && sentence_start("конец. ") && !sentence_start("привет "));
    }

    #[test]
    fn best_by_frequency() {
        let b = |w: &str| best(w, if w.is_ascii() { Lang::En } else { Lang::Ru }, &[]);
        // недописанные
        assert_eq!(b("приве").as_deref(), Some("привет"));
        assert_eq!(b("Сегодн").as_deref(), Some("Сегодня"));
        assert_eq!(b("пожалуйс").as_deref(), Some("пожалуйста"));
        assert_eq!(b("tomorr").as_deref(), Some("tomorrow"));
        // ошибка в начале
        assert_eq!(b("ривет").as_deref(), Some("привет"));
        assert_eq!(b("оманда").as_deref(), Some("команда"));
        assert_eq!(b("ткрыть").as_deref(), Some("открыть"));
        assert_eq!(b("hink").as_deref(), Some("think"));
        // частое слово, а не редкое
        assert_eq!(b("наверн").as_deref(), Some("наверное"));
        assert_eq!(b("зделать").as_deref(), Some("сделать"));
        // сленг и имена — свои
        assert_eq!(b("ваще"), None);
        assert_eq!(b("пасиб"), None);
        assert_eq!(b("норм"), None);
        // непонятно, что имели в виду
        assert_eq!(b("здравству"), None);
        // быстрый набор вслепую (сообщение владельца)
        assert_eq!(b("тектс").as_deref(), Some("текст"));
        // «печатаю» нет в частотном списке — его предлагает Windows
        assert_eq!(best("преччатаю", Lang::Ru, &["печатаю".to_string()]).as_deref(), Some("печатаю"));
        assert_eq!(b("ыбтсо").as_deref(), Some("быстро"));
        assert_eq!(b("молэно").as_deref(), Some("можно"));
        assert_eq!(b("враинат").as_deref(), Some("вариант"));
        assert_eq!(b("етеб"), None, "тебе или тебя");
        assert_eq!(b("мониторо"), None, "мониторов, монитора, монитор — непонятно");
        assert_eq!(b("кекв"), None);
        assert_eq!(b("ghjlevnfm"), None);
        // вариант Windows — с его заглавными
        // редкое слово, которого нет в частотном списке, — от Windows, с её заглавными
        assert_eq!(best("клавиатрура", Lang::Ru, &["клавиатура".to_string()]).as_deref(), Some("клавиатура"));
        assert_eq!(best("гитхабб", Lang::Ru, &["ГитХаб".to_string()]).as_deref(), Some("ГитХаб"));
    }

    /// Для разбора: `W=гитхабб cargo test show_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn show_costs() {
        for w in std::env::var("W").unwrap_or_default().split_whitespace() {
            println!("{w}: {:?} {:?}", best(w, Lang::Ru, &[]), costs(w, Lang::Ru, &[], Ctx::default()));
        }
    }

    #[test]
    fn tidies() {
        let t = |prev: &str, tok: &str, l: Lang| tidy(prev, tok, l, dict);
        assert_eq!(t("это ", "-", Lang::Ru), Some((0, "—".into())));
        assert_eq!(t("", "-", Lang::Ru), None);
        assert_eq!(t("привет ", ",", Lang::Ru), Some((1, ",".into())));
        assert_eq!(t("", "i", Lang::En), Some((0, "I".into())));
        assert_eq!(t("so ", "i'm", Lang::En), Some((0, "I'm".into())));
        assert_eq!(t("", "привет,как", Lang::Ru), Some((0, "привет, как".into())));
        assert_eq!(t("", "конец.начало", Lang::Ru), Some((0, "конец. Начало".into())));
        assert_eq!(t("", "google.com", Lang::En), None);
        assert_eq!(t("", "привет,кек", Lang::Ru), None);
        assert_eq!(t("конец. ", "начало", Lang::Ru), Some((0, "Начало".into())));
        assert_eq!(t("конец! ", "дела,", Lang::Ru), Some((0, "Дела,".into())));
        assert_eq!(t("т.е. ", "люди", Lang::Ru), None);
        assert_eq!(t("и др. ", "люди", Lang::Ru), None);
        assert_eq!(t("так... ", "люди", Lang::Ru), None);
        assert_eq!(t("конец ", "начало", Lang::Ru), None);
        assert_eq!(t("", "hello", Lang::En), None);
    }
}
