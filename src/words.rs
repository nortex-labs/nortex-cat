//! Частотные словари для Мяу-свитчера: какие слова употребляют чаще и какие — рядом.
//! Слова — FrequencyWords (Hermit Dave, субтитры OpenSubtitles 2018, CC BY-SA 4.0),
//! пары соседних слов посчитаны по тем же субтитрам (OPUS OpenSubtitles 2018).
//! Почищены словарями Windows: `cargo test make_words -- --ignored`.
//! Строка — слово, по убыванию частоты. `*слово` — словарь Windows его не знает,
//! но так часто пишут («щас», «норм», имена): не исправлять, но и не предлагать.
//! Пары (`*.bi`): число первых слов (4 байта), затем по каждому первому слову — его номер (3)
//! и где начинаются его пары (3); дальше пары — номер второго слова (3) и цена второго после
//! первого (1, как `rarity`: 2,5·−ln P). Всё по возрастанию — ищем делением пополам.
//! Лежат в exe как есть: в памяти котика не копируются.

use crate::switcher::Lang;

static RU: &str = include_str!("../words/ru.txt");
static EN: &str = include_str!("../words/en.txt");
static RU_BI: &[u8] = include_bytes!("../words/ru.bi");
static EN_BI: &[u8] = include_bytes!("../words/en.bi");
/// Указатель: слова по алфавиту — по 6 байт: где строка в списке (3) и её номер (3).
/// Ищем слово делением пополам, без копий в памяти.
static RU_IX: &[u8] = include_bytes!("../words/ru.ix");
static EN_IX: &[u8] = include_bytes!("../words/en.ix");

fn list(lang: Lang) -> &'static str {
    match lang {
        Lang::Ru => RU,
        Lang::En => EN,
    }
}

/// Все слова языка: (место по частоте с 1, слово, знает ли его Windows).
pub fn all(lang: Lang) -> impl Iterator<Item = (u32, &'static str, bool)> {
    list(lang).lines().enumerate().map(|(i, l)| match l.strip_prefix('*') {
        Some(w) => (i as u32 + 1, w, false),
        None => (i as u32 + 1, l, true),
    })
}

/// Место слова по частоте (строчными) и знает ли его Windows.
pub fn rank(lang: Lang, word: &str) -> Option<(u32, bool)> {
    let w = word.to_lowercase();
    let ix = match lang {
        Lang::Ru => RU_IX,
        Lang::En => EN_IX,
    };
    let num = |k: usize| ((ix[k] as usize) << 16) | ((ix[k + 1] as usize) << 8) | ix[k + 2] as usize;
    let t = list(lang);
    let (mut lo, mut hi) = (0, ix.len() / 6);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (off, i) = (num(mid * 6), num(mid * 6 + 3));
        let l = &t[off..];
        let l = &l[..l.find('\n').unwrap_or(l.len())];
        let (lw, known) = match l.strip_prefix('*') {
            Some(x) => (x, false),
            None => (l, true),
        };
        match lw.cmp(w.as_str()) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => return Some((i as u32 + 1, known)),
        }
    }
    None
}

/// Сколько слов в списке.
pub fn size(lang: Lang) -> u32 {
    list(lang).lines().count() as u32
}

/// Цена слова `b` сразу после `a` (места по частоте), если такую пару пишут.
pub fn pair(lang: Lang, a: u32, b: u32) -> Option<u32> {
    let t = match lang {
        Lang::Ru => RU_BI,
        Lang::En => EN_BI,
    };
    if t.len() < 4 {
        return None;
    }
    let u24 = |i: usize| ((t[i] as u32) << 16) | ((t[i + 1] as u32) << 8) | t[i + 2] as u32;
    let heads = u32::from_be_bytes([t[0], t[1], t[2], t[3]]) as usize;
    let base = 4 + heads * 6;
    // первое слово
    let (mut lo, mut hi) = (0, heads);
    let mut found = None;
    while lo < hi {
        let mid = (lo + hi) / 2;
        match u24(4 + mid * 6).cmp(&a) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => {
                found = Some(mid);
                break;
            }
        }
    }
    let h = found?;
    let from = u24(4 + h * 6 + 3) as usize;
    let to = if h + 1 < heads { u24(4 + (h + 1) * 6 + 3) as usize } else { (t.len() - base) / 4 };
    // второе слово среди его пар
    let (mut lo, mut hi) = (from, to);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let at = base + mid * 4;
        match u24(at).cmp(&b) {
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
            std::cmp::Ordering::Equal => return Some(t[at + 3] as u32),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Почистить списки FrequencyWords словарями Windows: папка со скачанными
    /// `ru_full.txt` и `en_full.txt` (и парами `ru_bi.tsv`, `en_bi.tsv` от bigrams.py) — в `CLAUDECAT_FREQ`.
    #[test]
    #[ignore]
    fn make_words() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(std::ptr::null(), 2) };
        let dir = std::path::PathBuf::from(std::env::var("CLAUDECAT_FREQ").expect("CLAUDECAT_FREQ"));
        let mut d = crate::switcher::test_speller();
        for (lang, file, out, most) in [(Lang::Ru, "ru_full.txt", "words/ru.txt", 150_000), (Lang::En, "en_full.txt", "words/en.txt", 70_000)] {
            let text = std::fs::read_to_string(dir.join(file)).unwrap();
            let mut list: Vec<(u32, String, bool)> = Vec::new();
            let mut names = std::collections::HashSet::new();
            for l in text.lines() {
                let mut it = l.split(' ');
                let (Some(w), Some(n)) = (it.next(), it.next()) else { continue };
                let n: u64 = n.trim().parse().unwrap_or(0);
                let letters = w.chars().all(|c| match lang {
                    Lang::Ru => matches!(c, 'а'..='я' | 'ё' | '-'),
                    Lang::En => c.is_ascii_lowercase() || c == '-',
                });
                if !letters || w.starts_with('-') || w.ends_with('-') || w.chars().count() < 2 || rude(w) {
                    continue;
                }
                if list.len() >= most {
                    break;
                }
                if crate::typo::Dict::ok(&mut d, lang, w) {
                    list.push((list.len() as u32 + 1, w.to_string(), true));
                } else if n >= 150 {
                    // «саша» с заглавной Windows знает — имя, его не исправлять
                    let cap: String = w.chars().next().into_iter().flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect();
                    if crate::typo::Dict::ok(&mut d, lang, &cap) {
                        names.insert(w.to_string());
                    }
                    list.push((list.len() as u32 + 1, w.to_string(), false));
                }
            }
            // «*сегодн», «*пожалуста», «*ello» — опечатки в субтитрах, а не «свои» слова:
            // есть слово в 10 раз чаще на одну ошибку. Сленг из списка оставляем.
            let refs: Vec<(u32, &str, bool)> = list.iter().map(|x| (x.0, x.1.as_str(), x.2)).collect();
            let mut lines = Vec::new();
            let (mut known, mut odd, mut typos) = (0, 0, 0);
            for (r, w, k) in &refs {
                if *k {
                    known += 1;
                    lines.push(w.to_string());
                } else if SLANG.contains(w) || names.contains(*w) || crate::typo::typo_of(w, *r, &refs, 10).is_none() {
                    odd += 1;
                    lines.push(format!("*{w}"));
                } else {
                    typos += 1;
                }
            }
            // сленг, которого нет в субтитрах, — в конец: «пасиб», «крч»
            for w in SLANG.iter().filter(|w| w.chars().all(|c| if lang == Lang::Ru { !c.is_ascii() } else { c.is_ascii() })) {
                if !refs.iter().any(|x| x.1 == *w) {
                    odd += 1;
                    lines.push(format!("*{w}"));
                }
            }
            println!("{out}: {known} слов, {odd} со звёздочкой, {typos} опечаток выкинуто");
            std::fs::write(out, lines.join("\n") + "\n").unwrap();
            // указатель по алфавиту (как сравнивает Rust — по байтам)
            let mut order: Vec<usize> = (0..lines.len()).collect();
            order.sort_by(|&a, &b| lines[a].trim_start_matches('*').cmp(lines[b].trim_start_matches('*')));
            order.dedup_by(|a, b| lines[*a].trim_start_matches('*') == lines[*b].trim_start_matches('*'));
            let mut off = vec![0u32; lines.len()];
            for i in 1..lines.len() {
                off[i] = off[i - 1] + lines[i - 1].len() as u32 + 1;
            }
            let ix: Vec<u8> = order.iter().flat_map(|&i| [off[i].to_be_bytes()[1..].to_vec(), (i as u32).to_be_bytes()[1..].to_vec()].concat()).collect();
            std::fs::write(out.replace(".txt", ".ix"), ix).unwrap();
            pairs(&dir, lang, &lines, out);
        }
    }

    /// Пары соседних слов → `words/xx.bi`: для каждого первого слова — какие слова
    /// пишут после него и как часто. Только частые пары, чтобы exe не распух.
    fn pairs(dir: &std::path::Path, lang: Lang, lines: &[String], out: &str) {
        let tsv = dir.join(if lang == Lang::Ru { "ru_bi.tsv" } else { "en_bi.tsv" });
        let Ok(text) = std::fs::read_to_string(&tsv) else {
            println!("нет {tsv:?} — пары не обновлены");
            return;
        };
        let id: std::collections::HashMap<&str, u32> = lines.iter().enumerate().map(|(i, l)| (l.trim_start_matches('*'), i as u32 + 1)).collect();
        // всего после первого слова (по всем парам) — для P(второе | первое)
        let mut total: std::collections::HashMap<&str, u64> = std::collections::HashMap::new();
        let mut v: Vec<(u32, u32, u64)> = Vec::new();
        for l in text.lines() {
            let mut it = l.split('\t');
            let (Some(a), Some(b), Some(n)) = (it.next(), it.next(), it.next()) else { continue };
            let n: u64 = n.parse().unwrap_or(0);
            *total.entry(a).or_default() += n;
            if let (Some(&x), Some(&y)) = (id.get(a), id.get(b)) {
                v.push((x, y, n));
            }
        }
        let firsts: std::collections::HashMap<u32, u64> = total.iter().filter_map(|(w, n)| id.get(w).map(|&i| (i, *n))).collect();
        // самые частые пары: русских больше — котик в основном для русского
        v.sort_by(|a, b| b.2.cmp(&a.2));
        v.truncate(if lang == Lang::Ru { 700_000 } else { 300_000 });
        let min = v.last().map_or(0, |x| x.2);
        v.sort();
        let mut heads: Vec<u8> = Vec::new();
        let mut body: Vec<u8> = Vec::with_capacity(v.len() * 4);
        let mut nh = 0u32;
        for (i, (a, b, n)) in v.iter().enumerate() {
            if i == 0 || v[i - 1].0 != *a {
                nh += 1;
                heads.extend_from_slice(&a.to_be_bytes()[1..]);
                heads.extend_from_slice(&(i as u32).to_be_bytes()[1..]);
            }
            let p = *n as f64 / firsts[a] as f64;
            let c = (2.5 * -p.ln()).round().clamp(0.0, 255.0) as u8;
            body.extend_from_slice(&b.to_be_bytes()[1..]);
            body.push(c);
        }
        let mut bytes = nh.to_be_bytes().to_vec();
        bytes.extend(heads);
        bytes.extend(body);
        let path = out.replace(".txt", ".bi");
        std::fs::write(&path, &bytes).unwrap();
        println!("{path}: {} пар (от {min} раз), {} КБ", v.len(), bytes.len() / 1024);
    }

    /// Так пишут нарочно — не исправлять, даже если похоже на опечатку частого слова.
    const SLANG: &[&str] = &[
        "щас", "ща", "щя", "чё", "чо", "шо", "ваще", "ващe", "норм", "пасиб", "пасиба", "спс", "пжлст", "плиз", "имхо", "кек", "лол",
        "крч", "кст", "мб", "хз", "оч", "ок", "оки", "окей", "сорян", "сори", "тож", "тоже", "ничо", "ниче", "нече", "чет", "чета", "чето",
        "щас", "када", "тока", "токо", "ток", "канеш", "канешн", "ладн", "прост", "инфа", "комп", "проц", "видос", "спасибки", "збс",
        "грит", "седня", "севодня", "щаc", "пока", "чел", "челик", "нормас", "типа", "кароч", "короч", "карочи", "блин", "ага", "угу",
        "gonna", "wanna", "gotta", "kinda", "sorta", "dunno", "lemme", "gimme", "ya", "yeah", "yep", "nope", "lol", "omg", "btw", "idk",
        "tho", "thx", "pls", "plz", "u", "ur", "cuz", "coz", "ok", "okay", "nah", "yo",
        // жаргон: так пишут в чатах и про компьютер
        "винда", "винды", "винде", "винду", "виндой", "нейронка", "нейронки", "нейронку", "нейронке", "прога", "проги", "прогу", "проге",
        "джава", "раст", "пушнуть", "чекнуть", "апнуть", "кринж", "кринжово", "рофл", "рофлить", "пруф", "пруфы", "мерж", "мержить", "мерджить", "мисать", "мисаю", "мисанул",
        "данж", "данжи", "имба", "имбовый", "ачивка", "ачивку", "сторис", "рилс", "ютуб", "ютубе", "ютубчик", "дискорд", "дискорде",
        "зашквар", "хейтер", "донат", "дебаг", "дебажить", "логи", "котейка", "софтина", "реквест", "коммит", "коммитить", "фича", "фичу",
        "фичи", "апишка", "апишку", "промпт", "промпты", "деплой", "деплоить", "фронт", "бэк", "бэкенд", "фронтенд", "гитхаб", "телега",
        "телеге", "тиммейт", "катка", "катку", "нерф", "агрится", "изи", "чатик", "чатике", "крафт", "фарм", "фармить", "гринд", "свитчер", "свитчера", "свитчеру", "свитчером", "свитчере", "мурометр", "котоглаз",
        // сайты и программы в разных падежах
        "ютуба", "ютубу", "ютубом", "ютюб", "ютюба", "ютюбу", "ютюбом", "ютюбе", "тикток", "тиктока", "тиктоку", "тиктоком",
        "тиктоке", "телеграм", "телеграма", "телеграму", "телеграмом", "телеграме", "стим", "стима", "стиму", "стимом", "стиме", "твич",
        "твича", "твичу", "твичом", "твиче", "дискорда", "дискорду", "дискордом", "вотсап", "вотсапа", "вотсапу", "вотсапом", "вотсапе",
        "ватсап", "ватсапа", "ватсапу", "ватсапом", "ватсапе", "вацап", "вацапа", "вацапу", "вацапом", "вацапе", "роблокс", "роблокса",
        "роблоксу", "роблоксом", "роблоксе", "майнкрафт", "майнкрафта", "майнкрафту", "майнкрафтом", "майнкрафте", "чатгпт", "ютубер", "ютубера", "ютуберы",
        "ютуберов", "авито", "шортс", "шортсы", "шортсов", "рилсы", "рилсов", "инста", "инсты", "инсте", "инсту", "вайлдберриз",
        "озоне",
    ];

    /// Ругательства котик сам не предлагает.
    fn rude(w: &str) -> bool {
        const ROOTS: &[&str] = &[
            "хуй", "хуе", "хуё", "хуя", "хуи", "пизд", "ебат", "ебан", "ебал", "ебну", "ёб", "^бля", "^муда", "^мудо", "пидо", "пидр",
            "залуп", "шлюх", "^сук", "^сучк", "fuck", "shit", "cunt", "bitch", "^dick", "^cock", "whore", "nigg", "^fag", "pussy",
            "slut", "bastard", "asshole",
        ];
        // «^» — только в начале слова: «рубля», «требует», «cocktail» не ругательства
        ROOTS.iter().any(|r| match r.strip_prefix('^') {
            Some(p) => w.starts_with(p) && !(p == "cock" && w.starts_with("cockt")) && !(p == "сук" && w.starts_with("сукн")),
            None => w.contains(r),
        })
    }
}
