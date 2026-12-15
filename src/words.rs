//! Частотные словари для Мяу-свитчера: какие слова употребляют чаще.
//! Списки — FrequencyWords (Hermit Dave, субтитры OpenSubtitles 2018, CC BY-SA 4.0),
//! почищенные словарями Windows: `cargo test make_words -- --ignored`.
//! Строка — слово, по убыванию частоты. `*слово` — словарь Windows его не знает,
//! но так часто пишут («щас», «норм», имена): не исправлять, но и не предлагать.
//! Лежат в exe как есть: в памяти котика не копируются.

use crate::switcher::Lang;

static RU: &str = include_str!("../words/ru.txt");
static EN: &str = include_str!("../words/en.txt");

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
    all(lang).find(|x| x.1 == w).map(|x| (x.0, x.2))
}

/// Сколько слов в списке.
pub fn size(lang: Lang) -> u32 {
    list(lang).lines().count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Почистить списки FrequencyWords словарями Windows: папка со скачанными
    /// `ru_50k.txt` и `en_50k.txt` — в `CLAUDECAT_FREQ`.
    #[test]
    #[ignore]
    fn make_words() {
        unsafe { windows_sys::Win32::System::Com::CoInitializeEx(std::ptr::null(), 2) };
        let dir = std::path::PathBuf::from(std::env::var("CLAUDECAT_FREQ").expect("CLAUDECAT_FREQ"));
        let mut d = crate::switcher::test_speller();
        for (lang, file, out) in [(Lang::Ru, "ru_50k.txt", "words/ru.txt"), (Lang::En, "en_50k.txt", "words/en.txt")] {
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
        }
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
        "телеге", "тиммейт", "катка", "катку", "нерф", "агрится", "изи", "чатик", "чатике", "крафт", "фарм", "фармить", "гринд",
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
