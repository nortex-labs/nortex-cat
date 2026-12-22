//! Частотные словари для Мяу-свитчера: какие слова употребляют чаще и какие — рядом.
//! Слова — FrequencyWords (Hermit Dave, субтитры OpenSubtitles 2018, CC BY-SA 4.0),
//! пары соседних слов посчитаны по тем же субтитрам (OPUS OpenSubtitles 2018).
//! Почищены словарями Windows: `cargo test make_words -- --ignored`.
//! Русских слов мало для сегодняшней переписки, поэтому добавлены (`add_words`) слова из
//! wordfreq (Robyn Speer, CC BY-SA 4.0) и свои — «нейросеть», «видеокарта», «промт»: `words/own.tsv`.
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
            save(&lines, out);
            pairs(&dir, lang, &lines, out);
        }
    }

    /// Место своих частых слов: про нейросети и видеокарты сейчас пишут чаще, чем в кино.
    const LIVELY: usize = 12_000;

    /// Добавить русские слова, которых не было в субтитрах: `CLAUDECAT_FREQ` — папка с `wf.txt`
    /// (слова wordfreq от частых) и `own.tsv` (свои: «1<Tab>нейросеть», 1 — частое, 2 — реже).
    /// `CLAUDECAT_MORE` — сколько брать из wordfreq: они идут в конец. Если ставить их по
    /// частоте, старые слова сдвигаются и редкие начинают спорить с частыми — верных
    /// правок меньше (проверено `dump_ask`). На своё место — только свои слова.
    /// Пары соседних слов остаются: меняются только номера.
    #[test]
    #[ignore]
    fn add_words() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(std::ptr::null(), 2) };
        let dir = std::path::PathBuf::from(std::env::var("CLAUDECAT_FREQ").expect("CLAUDECAT_FREQ"));
        let most: usize = std::env::var("CLAUDECAT_MORE").ok().and_then(|x| x.parse().ok()).unwrap_or(30_000);
        let mut d = crate::switcher::test_speller();
        let mut ok = |w: &str| crate::typo::Dict::ok(&mut d, Lang::Ru, w);
        let old: Vec<String> = RU.lines().map(String::from).collect();
        let have: std::collections::HashSet<&str> = old.iter().map(|l| l.trim_start_matches('*')).collect();
        let freq: Vec<(u32, &str, bool)> = all(Lang::Ru).take(60_000).collect();
        let wf = std::fs::read_to_string(dir.join("wf.txt")).unwrap();
        let own = std::fs::read_to_string(dir.join("own.tsv")).unwrap();
        // формы идут подряд, первая — главная; «клавиатурам» и «клавиатур» пишут реже
        let mut place: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        let mut first = "";
        for (_, w) in own.lines().filter_map(|l| l.split_once('\t')).filter(|x| x.0 == "1") {
            let same = first.chars().zip(w.chars()).take_while(|(a, b)| a == b).count();
            if same < 3 || same + 2 < first.chars().count().min(w.chars().count()) {
                first = w;
            }
            let rare = w != first && (w.chars().count() < first.chars().count() || ["ам", "ами", "ах", "ям", "ями", "ях"].iter().any(|e| w.ends_with(e)));
            place.entry(w).or_insert(if rare { LIVELY * 3 } else { LIVELY });
        }
        let mut own: Vec<(&str, &str)> = own.lines().filter_map(|l| l.split_once('\t')).map(|(t, w)| (w, t)).collect();
        own.sort_by(|a, b| b.cmp(a)); // слово записано дважды — считаем частым
        let own: std::collections::HashMap<&str, &str> = own.into_iter().collect();
        let seen: std::collections::HashSet<&str> = wf.lines().collect();
        // своё слово можно предлагать, если его и правда пишут или оно из частых; остальные формы — только не трогать
        let offer = |w: &str| own.get(w).is_some_and(|t| *t == "1" || seen.contains(w));
        let cap = |w: &str| w.chars().next().into_iter().flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>();
        // (после какого места, строка)
        let mut new: Vec<(usize, String)> = Vec::new();
        let (mut at, mut plain, mut star, mut typos) = (0, 0, 0, 0);
        for w in wf.lines() {
            if have.contains(w) {
                at += 1;
                continue;
            }
            let good = w.chars().count() >= 4 && w.chars().all(|c| matches!(c, 'а'..='я' | 'ё' | '-')) && !w.starts_with('-') && !w.ends_with('-');
            if !good || (plain + star >= most && !own.contains_key(w)) {
                continue;
            }
            if !rude(w) && (offer(w) || ok(w)) {
                plain += 1;
                new.push((match own.get(w) {
                    Some(&"1") => at.min(place[w]),
                    Some(_) => at,
                    None => old.len(),
                }, w.to_string()));
            } else if rude(w) || own.contains_key(w) || ok(&cap(w)) || crate::typo::typo_of(w, at as u32, &freq, 4).is_none() {
                star += 1;
                new.push((old.len(), format!("*{w}")));
            } else {
                typos += 1;
            }
        }
        let (mut more, mut opened) = (0, 0);
        let mut rest: Vec<(&&str, &&str)> = own.iter().filter(|(w, _)| !have.contains(**w) && !seen.contains(**w)).collect();
        rest.sort();
        for (w, t) in rest {
            more += 1;
            let (at, line) = if *t == "1" { (place[*w], w.to_string()) } else { (old.len(), if ok(w) { w.to_string() } else { format!("*{w}") }) };
            new.push((at, line));
        }
        // своё частое слово лежит далеко (субтитры 2018 года): «нейросеть», «*гитхаб» — ближе
        let mut moved: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for (i, l) in old.iter().enumerate().skip(LIVELY) {
            let w = l.trim_start_matches('*');
            if own.get(w) == Some(&"1") {
                new.push((place[w].min(i), w.to_string()));
                moved.insert(i);
            }
        }
        // главная форма (она короче) — раньше прочих
        new.sort_by_key(|x| (x.0, if x.0 % LIVELY == 0 { x.1.chars().count() } else { 0 }));
        // вставить на свои места; `to[i]` — новый номер старого слова i (с единицы)
        let (mut lines, mut to, mut k) = (Vec::with_capacity(old.len() + new.len()), vec![0u32; old.len() + 1], 0);
        for (i, l) in old.iter().enumerate() {
            while k < new.len() && new[k].0 <= i {
                lines.push(new[k].1.clone());
                k += 1;
            }
            if moved.contains(&i) {
                continue;
            }
            let bare = l.trim_start_matches('*');
            let open = l.starts_with('*') && offer(bare);
            opened += usize::from(open);
            lines.push(if open { bare.to_string() } else { l.clone() });
            to[i + 1] = lines.len() as u32;
        }
        lines.extend(new[k..].iter().map(|x| x.1.clone()));
        // пары: те же, с новыми номерами — и снова по порядку номеров
        let id: std::collections::HashMap<&str, u32> = lines.iter().enumerate().map(|(i, l)| (l.trim_start_matches('*'), i as u32 + 1)).collect();
        moved.iter().for_each(|&i| to[i + 1] = id[old[i].trim_start_matches('*')]);
        let n3 = |i: usize| ((RU_BI[i] as usize) << 16) | ((RU_BI[i + 1] as usize) << 8) | RU_BI[i + 2] as usize;
        let count = u32::from_be_bytes([RU_BI[0], RU_BI[1], RU_BI[2], RU_BI[3]]) as usize;
        let base = 4 + count * 6;
        let total = (RU_BI.len() - base) / 4;
        let mut heads: Vec<(u32, Vec<(u32, u8)>)> = (0..count)
            .map(|h| {
                let end = if h + 1 < count { n3(4 + (h + 1) * 6 + 3) } else { total };
                let mut v: Vec<(u32, u8)> = (n3(4 + h * 6 + 3)..end).map(|k| (to[n3(base + k * 4)], RU_BI[base + k * 4 + 3])).collect();
                v.sort();
                (to[n3(4 + h * 6)], v)
            })
            .collect();
        heads.sort();
        let (mut bi, mut tail, mut at) = (RU_BI[..4].to_vec(), Vec::new(), 0u32);
        for (h, v) in &heads {
            bi.extend_from_slice(&h.to_be_bytes()[1..]);
            bi.extend_from_slice(&at.to_be_bytes()[1..]);
            at += v.len() as u32;
            v.iter().for_each(|(w, c)| tail.extend_from_slice(&[w.to_be_bytes()[1..].to_vec(), vec![*c]].concat()));
        }
        bi.extend(tail);
        assert_eq!(bi.len(), RU_BI.len());
        std::fs::write("words/ru.bi", bi).unwrap();
        save(&lines, "words/ru.txt");
        println!("из wordfreq: {plain} слов, {star} со звёздочкой, {typos} опечаток мимо; своих сверх того {more}, открыто {opened}, на место {}; всего {} → {}", moved.len(), old.len(), lines.len());
    }

    /// Список и указатель по алфавиту (как сравнивает Rust — по байтам).
    fn save(lines: &[String], out: &str) {
        std::fs::write(out, lines.join("\n") + "\n").unwrap();
        let mut order: Vec<usize> = (0..lines.len()).collect();
        order.sort_by(|&a, &b| lines[a].trim_start_matches('*').cmp(lines[b].trim_start_matches('*')));
        order.dedup_by(|a, b| lines[*a].trim_start_matches('*') == lines[*b].trim_start_matches('*'));
        let mut off = vec![0u32; lines.len()];
        for i in 1..lines.len() {
            off[i] = off[i - 1] + lines[i - 1].len() as u32 + 1;
        }
        let ix: Vec<u8> = order.iter().flat_map(|&i| [off[i].to_be_bytes()[1..].to_vec(), (i as u32).to_be_bytes()[1..].to_vec()].concat()).collect();
        std::fs::write(out.replace(".txt", ".ix"), ix).unwrap();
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
