//! «Здоровье ПК»: котик ищет то, что **реально** не так, — без общей оценки и
//! зелёных галочек. У каждой беды есть доказательство («28.11 в 14:02 ПК
//! выключился аварийно»), чем она грозит и одна кнопка или точный шаг.
//!
//! Всё читается без прав администратора: журнал «Система», WMI
//! (`MSFT_PhysicalDisk`, `MSFT_MpComputerStatus`, `AntiVirusProduct`,
//! `Win32_QuickFixEngineering`), место на диске, батарея, время работы.
//!
//! Проверка: `CLAUDECAT_HEALTH_FAKE=1` — вместо настоящих данных берутся
//! придуманные беды (для страницы и реплик), ничего не запускается.

use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Что можно сделать с бедой.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    /// Только объяснение и шаг словами.
    None,
    /// Перезагрузить компьютер (с подтверждением).
    Restart,
    /// Обновить базы Защитника (MpCmdRun, без админа).
    DefenderUpdate,
    /// Открыть страницу Windows или сайт.
    Open { label: &'static str, uri: String },
    /// Открыть Лоток котика.
    Litter,
    /// Открыть Блохи (кто ест память).
    Fleas,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    /// Меняется, когда беда новая (например, новый синий экран), — тогда котик скажет о ней.
    pub id: String,
    pub title: String,
    /// Доказательства: даты, цифры.
    pub proof: Vec<String>,
    /// Чем грозит.
    pub risk: String,
    /// Что сделать.
    pub todo: String,
    pub fix: Fix,
    /// Срочно (диск умирает, нет антивируса).
    pub urgent: bool,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub scanning: bool,
    pub scanned: Option<Instant>,
    pub problems: Vec<Problem>,
    /// Что котик проверил: (что, что увидел).
    pub checked: Vec<(String, String)>,
    /// Что сейчас делается или чем кончилось (id беды → текст, хорошо ли).
    pub note: Option<(String, String, bool)>,
    pub busy: bool,
}

static STATE: Mutex<View> = Mutex::new(View { scanning: false, scanned: None, problems: Vec::new(), checked: Vec::new(), note: None, busy: false });

fn lock() -> std::sync::MutexGuard<'static, View> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn view() -> View {
    lock().clone()
}

fn note(id: &str, text: &str, ok: bool) {
    lock().note = Some((id.to_string(), text.to_string(), ok));
}

/// Проверить (в фоне). Повторный вызов во время проверки ничего не делает.
pub fn scan() {
    {
        let mut s = lock();
        if s.scanning {
            return;
        }
        s.scanning = true;
    }
    std::thread::spawn(|| {
        let (problems, checked) = if fake() { fake_collect() } else { collect() };
        let mut s = lock();
        s.problems = problems;
        s.checked = checked;
        s.scanning = false;
        s.scanned = Some(Instant::now());
    });
}

/// Проверить, если давно не проверяли (для фона: раз в 6 часов).
pub fn scan_if_old() {
    let old = lock().scanned.is_none_or(|t| t.elapsed().as_secs() >= 6 * 3600);
    if old {
        scan();
    }
}

/// Беды, о которых котик ещё не говорил. Запоминает их как сказанные.
pub fn take_new() -> Vec<Problem> {
    let v = lock();
    if v.scanning || v.scanned.is_none() {
        return Vec::new();
    }
    let mut seen = load_seen();
    let new: Vec<Problem> = v.problems.iter().filter(|p| !seen.contains(&p.id)).cloned().collect();
    if !new.is_empty() {
        seen.extend(new.iter().map(|p| p.id.clone()));
        // старые записи не копим
        let keep: Vec<String> = seen.into_iter().rev().take(200).collect::<Vec<_>>().into_iter().rev().collect();
        let _ = std::fs::write(seen_path(), serde_json::to_string(&keep).unwrap_or_default());
    }
    new
}

fn seen_path() -> std::path::PathBuf {
    crate::config::data_dir().join("health_seen.json")
}

fn load_seen() -> Vec<String> {
    std::fs::read_to_string(seen_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn fake() -> bool {
    std::env::var("CLAUDECAT_HEALTH_FAKE").is_ok_and(|v| v == "1")
}

// ---------------------------------------------------------------- кнопки

/// Обновить базы Защитника (в фоне), потом проверить заново.
pub fn defender_update() {
    {
        let mut s = lock();
        if s.busy {
            return;
        }
        s.busy = true;
    }
    note("defender", "Обновляю базы Защитника — пару минут…", true);
    std::thread::spawn(|| {
        let r = if fake() {
            std::thread::sleep(std::time::Duration::from_secs(2));
            Ok(())
        } else {
            run_mpcmd()
        };
        lock().busy = false;
        match r {
            Ok(()) => {
                note("defender", "Базы обновлены.", true);
                crate::mood::note("здоровье: базы Защитника обновлены");
                scan();
            }
            Err(e) => note("defender", &format!("Не получилось: {e}. Открою Защитник — там кнопка «Проверить наличие обновлений»."), false),
        }
    });
}

fn run_mpcmd() -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let exe = std::path::PathBuf::from(std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into())).join(r"Windows Defender\MpCmdRun.exe");
    let st = std::process::Command::new(exe).arg("-SignatureUpdate").creation_flags(0x0800_0000).status().map_err(|e| e.to_string())?;
    if st.success() {
        Ok(())
    } else {
        crate::win::open_uri("windowsdefender://threat");
        Err(format!("код {:X}", st.code().unwrap_or(-1) as u32))
    }
}

/// Перезагрузить сейчас. Программы с несохранённым Windows спросит сама.
pub fn restart() {
    use std::os::windows::process::CommandExt;
    if fake() {
        note("uptime", "Тест: перезагрузку не запускаю.", true);
        return;
    }
    crate::mood::note("здоровье: перезагрузка по кнопке");
    let ok = std::process::Command::new("shutdown.exe").args(["/r", "/t", "0"]).creation_flags(0x0800_0000).spawn().is_ok();
    if !ok {
        note("uptime", "Windows не дала перезагрузить — сделай это из Пуска.", false);
    }
}

// ---------------------------------------------------------------- сбор

const DAY: u64 = 86400;

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn collect() -> (Vec<Problem>, Vec<(String, String)>) {
    let now = unix_now();
    let mut probs = Vec::new();
    let mut checked = Vec::new();

    // журнал «Система» за 30 дней
    let events = system_events(30);
    let incidents = crashes(&events);
    let bsod: Vec<&Incident> = incidents.iter().filter(|i| i.bugcheck.is_some()).collect();
    let hard: Vec<&Incident> = incidents.iter().filter(|i| i.bugcheck.is_none()).collect();
    checked.push((
        "Синие экраны и аварийные выключения за 30 дней".into(),
        match (bsod.len(), hard.len()) {
            (0, 0) => "Журнал «Система»: не было.".into(),
            (b, h) => format!("Журнал «Система»: синих экранов — {b}, выключений без синего экрана — {h}."),
        },
    ));
    if let Some(p) = bsod_problem(&bsod) {
        probs.push(p);
    }
    // одно выключение — могли зажать кнопку питания сами; два и больше — уже беда
    if hard.len() >= 2 {
        probs.push(Problem {
            id: format!("crash:{}", hard.last().map_or(0, |i| i.at)),
            title: format!("Компьютер выключался аварийно: {} за 30 дней", count(hard.len() as u64, "раз", "раза", "раз")),
            proof: hard.iter().rev().take(4).map(|i| format!("{} — выключился, не завершив работу", when(i.at))).collect(),
            risk: "Так выключается ПК, когда пропадает питание или он перегревается. Несохранённое теряется, а частые выключения могут испортить файлы на диске.".into(),
            todo: "Если это не ты зажимал кнопку питания: проверь, что вентиляторы крутятся и решётки не забиты пылью, и что провод питания (или зарядка) плотно сидит. Если выключается в играх — чаще всего перегрев или слабый блок питания.".into(),
            fix: Fix::None,
            urgent: false,
        });
    }

    // видеодрайвер
    let tdr: Vec<u64> = events.iter().filter(|e| e.id == 4101).map(|e| e.at).collect();
    let gpu = crate::sensors::Sensors::new().sample().main_gpu().map(|g| g.name.clone()).unwrap_or_default();
    checked.push(("Видеодрайвер".into(), if tdr.is_empty() { "Не падал за 30 дней.".into() } else { format!("Падал и восстанавливался: {}.", count(tdr.len() as u64, "раз", "раза", "раз")) }));
    if tdr.len() >= 2 {
        probs.push(Problem {
            id: format!("tdr:{}", tdr.iter().max().unwrap_or(&0)),
            title: format!("Видеодрайвер падал: {} за 30 дней", count(tdr.len() as u64, "раз", "раза", "раз")),
            proof: tdr.iter().rev().take(4).map(|t| format!("{} — экран моргнул, драйвер перезапустился", when(*t))).collect(),
            risk: "Игры и видео вылетают или замирают. Если так будет чаще — дойдёт до синего экрана.".into(),
            todo: "Поставь свежий драйвер видеокарты с сайта производителя. Не помогло — проверь температуру видеокарты в Мурометре и убери разгон, если он есть.".into(),
            fix: driver_fix(&gpu),
            urgent: false,
        });
    }

    // диски
    let disks = physical_disks();
    let bad: Vec<&(String, i64)> = disks.iter().filter(|d| d.1 == 1 || d.1 == 2).collect();
    checked.push((
        "Состояние дисков".into(),
        if disks.is_empty() {
            "Windows не рассказала о дисках.".into()
        } else {
            capitalize(&disks.iter().map(|(n, h)| format!("{n}: {}", disk_word(*h))).collect::<Vec<_>>().join(", ")) + "."
        },
    ));
    for (name, h) in bad {
        probs.push(Problem {
            id: format!("disk:{name}:{h}"),
            title: if *h == 2 { format!("Диск {name} неисправен") } else { format!("Диск {name} начал сыпаться") },
            proof: vec![format!("Windows отмечает диск как «{}»", disk_word(*h))],
            risk: "Диск может умереть в любой день — вместе с фото, документами и всем, что на нём.".into(),
            todo: "Сегодня же скопируй важное на другой диск, флешку или в облако. Потом замени диск.".into(),
            fix: Fix::None,
            urgent: true,
        });
    }

    // место на системном диске
    let sys = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    if let Some((free, total)) = disk_space(&format!("{sys}\\")) {
        let used = if total > 0 { 100 - free * 100 / total } else { 0 };
        checked.push((format!("Место на {sys}"), format!("Занято {used}%, свободно {}.", crate::sensors::fmt_bytes(free))));
        if used > 90 {
            probs.push(Problem {
                id: format!("full:{}", now / (7 * DAY)),
                title: format!("Системный диск {sys} заполнен на {used}%"),
                proof: vec![format!("Свободно {} из {}", crate::sensors::fmt_bytes(free), crate::sensors::fmt_bytes(total))],
                risk: "Windows не хватает места на обновления и файл подкачки: всё тормозит, обновления не ставятся, программы падают.".into(),
                todo: "Убери мусор в Лотке. Если мало — перенеси фильмы и игры на другой диск.".into(),
                fix: Fix::Litter,
                urgent: used >= 97,
            });
        }
    }

    // антивирус
    let (av, av_text) = antivirus();
    checked.push(("Антивирус".into(), av_text));
    if let Some(p) = av {
        probs.push(p);
    }

    // обновления Windows
    match last_update() {
        Some(t) => {
            let d = now.saturating_sub(t) / DAY;
            checked.push(("Обновления Windows".into(), format!("Последнее поставлено {} ({}).", date(t), ago(d))));
            if d > 60 {
                probs.push(Problem {
                    id: format!("wu:{}", t),
                    title: format!("Windows не обновлялась {}", ago_long(d)),
                    proof: vec![format!("Последнее обновление поставлено {}", date(t))],
                    risk: "Microsoft каждый месяц закрывает дыры, через которые заражают компьютеры. Без обновлений они остаются открытыми.".into(),
                    todo: "Открой Центр обновления и нажми «Проверить наличие обновлений». Если обновления на паузе — сними паузу.".into(),
                    fix: Fix::Open { label: "Проверить обновления", uri: "ms-settings:windowsupdate-action".into() },
                    urgent: false,
                });
            }
        }
        None => checked.push(("Обновления Windows".into(), "Windows не сказала, когда обновлялась.".into())),
    }

    // батарея
    let bat = crate::sensors::Sensors::new().sample().battery.clone();
    match bat.as_ref().and_then(|b| b.health) {
        Some(h) => {
            checked.push(("Батарея".into(), format!("Держит {h:.0}% от новой.")));
            if h < 70.0 {
                probs.push(Problem {
                    id: format!("battery:{}", (h / 5.0) as i32),
                    title: format!("Батарея изношена на {:.0}%", 100.0 - h),
                    proof: vec![format!("Держит {h:.0}% от заводской ёмкости")],
                    risk: "Ноутбук садится заметно быстрее, чем новый. Очень изношенная батарея может вздуться.".into(),
                    todo: "Если ноутбук почти всегда на зарядке — ничего страшного. Если нужен в дороге или корпус начал выгибаться — замени батарею в сервисе.".into(),
                    fix: Fix::None,
                    urgent: false,
                });
            }
        }
        None => checked.push(("Батарея".into(), if bat.is_some() { "Windows не знает её износ.".into() } else { "Нет — настольный компьютер.".into() })),
    }

    // без перезагрузки
    let up = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    let up_d = up / DAY;
    checked.push(("Перезагрузка".into(), format!("Работает без перезагрузки {}.", crate::sensors::fmt_uptime(up))));
    if up_d >= 7 {
        probs.push(Problem {
            id: format!("uptime:{}", (now - up) / DAY),
            title: format!("Без перезагрузки {}", ago_long(up_d)),
            proof: vec![format!("Включён с {}", when(now - up))],
            risk: "Обновления ждут перезагрузки и не ставятся, память понемногу забивается, драйверы начинают глючить.".into(),
            todo: "Перезагрузи компьютер. «Завершение работы» не помогает: с быстрым запуском Windows после него продолжает с того же места.".into(),
            fix: Fix::Restart,
            urgent: false,
        });
    }

    history(&crate::week::last_days(7), &mut probs, &mut checked);

    probs.sort_by_key(|p| !p.urgent);
    (probs, checked)
}

/// Перегрев видеокарты и нехватка памяти — по истории «Кошачьей недели».
fn history(days: &[crate::week::Day], probs: &mut Vec<Problem>, checked: &mut Vec<(String, String)>) {
    let ddmm = |d: u32| format!("{:02}.{:02}", d % 100, (d / 100) % 100);
    if days.iter().all(|d| d.active < 600) {
        checked.push(("Перегрев и память за неделю".into(), "Нет истории. Включи игрушку «Кошачья неделя» — котик будет следить и за этим.".into()));
        return;
    }
    let hot: Vec<&crate::week::Day> = days.iter().filter(|d| d.gpu_hot >= 300).collect();
    let tight: Vec<&crate::week::Day> = days.iter().filter(|d| d.ram_n >= 3600 && d.ram_hi * 2 >= d.ram_n).collect();
    let max_t = days.iter().map(|d| d.gpu_temp_max).fold(0.0f32, f32::max);
    checked.push((
        format!("Перегрев и память за {}", count(days.len() as u64, "день", "дня", "дней")),
        format!(
            "{}. Память занята на 90% и выше больше половины времени: {}.",
            if max_t > 0.0 { format!("Видеокарта — до {max_t:.0}°C, горячее 88°C дольше 5 минут: {}", count(hot.len() as u64, "день", "дня", "дней")) } else { "Температуру видеокарты Windows не показывает".to_string() },
            count(tight.len() as u64, "день", "дня", "дней")
        ),
    ));
    if hot.len() >= 2 {
        probs.push(Problem {
            id: format!("gpuhot:{}", hot.last().map_or(0, |d| d.date)),
            title: format!("Видеокарта перегревается: {} за неделю", count(hot.len() as u64, "день", "дня", "дней")),
            proof: hot.iter().rev().take(4).map(|d| format!("{} — до {:.0}°C, горячее 88°C — {}", ddmm(d.date), d.gpu_temp_max, crate::week::dur(d.gpu_hot))).collect(),
            risk: "От жары видеокарта сбрасывает частоты (игры тормозят), а со временем быстрее изнашивается.".into(),
            todo: "Почисти компьютер от пыли, проверь, что вентиляторы видеокарты крутятся и корпусу есть чем дышать. В играх поставь ограничение кадров — например, по частоте монитора.".into(),
            fix: Fix::None,
            urgent: false,
        });
    }
    if tight.len() >= 4 {
        probs.push(Problem {
            id: format!("ram:{}", tight.last().map_or(0, |d| d.date)),
            title: format!("Памяти не хватает: {} из {}", count(tight.len() as u64, "день", "дня", "дней"), days.len()),
            proof: tight.iter().rev().take(4).map(|d| format!("{} — занято 90% и выше {} из {}", ddmm(d.date), crate::week::dur(d.ram_hi), crate::week::dur(d.ram_n))).collect(),
            risk: "Когда память кончается, Windows сбрасывает её на диск — всё тормозит, программы закрываются сами.".into(),
            todo: "Посмотри в Блохах, кто ест память, и закрой лишнее. Если не помогает — добавь планку памяти.".into(),
            fix: Fix::Fleas,
            urgent: false,
        });
    }
}

// ---------------------------------------------------------------- журнал событий

#[derive(Clone, Debug, PartialEq)]
struct Event {
    id: u32,
    at: u64,
    provider: String,
    /// Код синего экрана: из 41 (BugcheckCode) или 1001 (param1).
    bugcheck: Option<u32>,
}

/// События 41, 1001, 6008, 4101 из журнала «Система» за `days` дней, по времени.
fn system_events(days: u64) -> Vec<Event> {
    use windows_sys::Win32::System::EventLog::*;
    let q = format!(
        "*[System[(EventID=41 or EventID=1001 or EventID=6008 or EventID=4101) and TimeCreated[timediff(@SystemTime) <= {}]]]",
        days * DAY * 1000
    );
    let (path, query) = (wide("System"), wide(&q));
    let mut out = Vec::new();
    unsafe {
        let rs = EvtQuery(0, path.as_ptr(), query.as_ptr(), EvtQueryChannelPath);
        if rs == 0 {
            return out;
        }
        loop {
            let mut hs = [0isize; 32];
            let mut n = 0u32;
            if EvtNext(rs, hs.len() as u32, hs.as_mut_ptr(), 2000, 0, &mut n) == 0 || n == 0 {
                break;
            }
            for &h in &hs[..n as usize] {
                if let Some(e) = render(h).as_deref().and_then(parse_event) {
                    out.push(e);
                }
                EvtClose(h);
            }
        }
        EvtClose(rs);
    }
    out.retain(|e| match e.id {
        41 => e.provider.contains("Kernel-Power"),
        6008 => e.provider.eq_ignore_ascii_case("EventLog"),
        1001 => e.provider.contains("WER-SystemErrorReporting") || e.provider.contains("BugCheck"),
        4101 => e.provider.contains("Display"),
        _ => false,
    });
    out.sort_by_key(|e| e.at);
    out
}

unsafe fn render(h: isize) -> Option<String> {
    use windows_sys::Win32::System::EventLog::*;
    let (mut used, mut props) = (0u32, 0u32);
    EvtRender(0, h, EvtRenderEventXml, 0, std::ptr::null_mut(), &mut used, &mut props);
    if used == 0 {
        return None;
    }
    let mut buf = vec![0u16; used as usize / 2 + 1];
    if EvtRender(0, h, EvtRenderEventXml, (buf.len() * 2) as u32, buf.as_mut_ptr() as _, &mut used, &mut props) == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Значение атрибута `name='…'` или `name="…"` после `after`.
fn attr<'a>(xml: &'a str, after: &str, name: &str) -> Option<&'a str> {
    let s = &xml[xml.find(after)?..];
    let i = s.find(&format!("{name}="))? + name.len() + 1;
    let q = s[i..].chars().next()?;
    let rest = &s[i + 1..];
    Some(&rest[..rest.find(q)?])
}

/// Текст элемента `<tag ...>текст</tag>`.
fn elem<'a>(xml: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let s = &xml[xml.find(open)?..];
    let s = &s[s.find('>')? + 1..];
    Some(&s[..s.find(close)?])
}

fn data<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    for q in ['\'', '"'] {
        if let Some(v) = elem(xml, &format!("<Data Name={q}{name}{q}"), "</Data>") {
            return Some(v);
        }
    }
    None
}

fn parse_event(xml: &str) -> Option<Event> {
    let id: u32 = elem(xml, "<EventID", "</EventID>")?.trim().parse().ok()?;
    let at = iso_to_unix(attr(xml, "<TimeCreated", "SystemTime")?)?;
    let provider = attr(xml, "<Provider", "Name").unwrap_or("").to_string();
    let bugcheck = match id {
        41 => data(xml, "BugcheckCode").and_then(|v| v.trim().parse::<u32>().ok()).filter(|c| *c != 0),
        1001 => data(xml, "param1").and_then(|v| {
            let h = v.trim().trim_start_matches("0x").trim_start_matches("0X");
            u32::from_str_radix(h.split(|c: char| !c.is_ascii_hexdigit()).next().unwrap_or(""), 16).ok()
        }),
        _ => None,
    };
    Some(Event { id, at, provider, bugcheck })
}

/// «2026-10-26T10:28:20.1234567Z» → секунды unix.
fn iso_to_unix(s: &str) -> Option<u64> {
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    // дни от 1970-01-01 (алгоритм Хиннанта)
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    u64::try_from(days * 86400 + h * 3600 + mi * 60 + se).ok()
}

/// Одно аварийное выключение: события 41, 6008 и 1001 рядом по времени.
#[derive(Clone, Debug, PartialEq)]
struct Incident {
    at: u64,
    bugcheck: Option<u32>,
}

fn crashes(events: &[Event]) -> Vec<Incident> {
    let mut out: Vec<Incident> = Vec::new();
    for e in events.iter().filter(|e| matches!(e.id, 41 | 6008 | 1001)) {
        match out.last_mut() {
            // события одного выключения пишутся после загрузки, в пределах пары минут
            Some(last) if e.at.saturating_sub(last.at) <= 15 * 60 => {
                last.bugcheck = last.bugcheck.or(e.bugcheck);
            }
            _ => out.push(Incident { at: e.at, bugcheck: e.bugcheck }),
        }
    }
    out
}

/// Что обычно значит код синего экрана — простыми словами.
fn bugcheck_word(code: u32) -> (&'static str, &'static str) {
    match code {
        0x116 | 0x117 | 0x119 | 0x10E => ("видеодрайвер", "gpu"),
        0x124 | 0x9C => ("железо: перегрев, разгон или питание", "hw"),
        0x1A | 0x50 | 0x4E | 0x12B => ("память или драйвер", "ram"),
        0x7A | 0x77 | 0xF4 | 0x7B | 0xED => ("диск", "disk"),
        0xD1 | 0xA | 0x3B | 0x7E | 0x1E | 0xC2 | 0x133 | 0x9F => ("драйвер", "drv"),
        0xEF => ("сбой системного процесса", "sys"),
        _ => ("неизвестно", "?"),
    }
}

fn bsod_problem(list: &[&Incident]) -> Option<Problem> {
    let last = list.last()?;
    let proof = list
        .iter()
        .rev()
        .take(4)
        .map(|i| {
            let c = i.bugcheck.unwrap_or(0);
            let (w, _) = bugcheck_word(c);
            format!("{} — синий экран, код 0x{c:X} ({w})", when(i.at))
        })
        .collect();
    let kinds: Vec<&str> = list.iter().map(|i| bugcheck_word(i.bugcheck.unwrap_or(0)).1).collect();
    let all = |k: &str| kinds.iter().all(|x| *x == k);
    let gpu = crate::sensors::Sensors::new().sample().main_gpu().map(|g| g.name.clone()).unwrap_or_default();
    let (todo, fix) = if all("gpu") {
        ("Виноват видеодрайвер: поставь свежий с сайта производителя видеокарты.".to_string(), driver_fix(&gpu))
    } else if all("hw") {
        ("Это железо: убери разгон, если он есть, проверь температуру в Мурометре и почисти компьютер от пыли.".to_string(), Fix::None)
    } else if all("ram") {
        ("Чаще всего это память. Запусти «Средство проверки памяти Windows» (найдётся в Пуске) — оно проверит планки при перезагрузке.".to_string(), Fix::None)
    } else if all("disk") {
        ("Похоже на диск или его провод. Скопируй важное на другой диск, если ещё не.".to_string(), Fix::None)
    } else {
        ("Чаще всего виноват драйвер: поставь обновления Windows и свежий драйвер видеокарты. Если синий экран появился после установки программы или устройства — удали её.".to_string(), Fix::Open { label: "Обновления Windows", uri: "ms-settings:windowsupdate-action".into() })
    };
    Some(Problem {
        id: format!("bsod:{}", last.at),
        title: format!("Синий экран: {} за 30 дней", count(list.len() as u64, "раз", "раза", "раз")),
        proof,
        risk: "Компьютер падает, всё несохранённое пропадает. Если не лечить, падений обычно становится больше.".into(),
        todo,
        fix,
        urgent: list.len() >= 3,
    })
}

/// Кнопка на сайт драйверов по названию видеокарты.
fn driver_fix(gpu: &str) -> Fix {
    let g = gpu.to_lowercase();
    let (label, uri) = if g.contains("nvidia") || g.contains("geforce") || g.contains("rtx") || g.contains("gtx") {
        ("Драйвер NVIDIA", "https://www.nvidia.com/Download/index.aspx")
    } else if g.contains("amd") || g.contains("radeon") {
        ("Драйвер AMD", "https://www.amd.com/en/support/download/drivers.html")
    } else if g.contains("intel") {
        ("Драйвер Intel", "https://www.intel.com/content/www/us/en/support/detect.html")
    } else {
        ("Обновления Windows", "ms-settings:windowsupdate-action")
    };
    Fix::Open { label, uri: uri.into() }
}

// ---------------------------------------------------------------- WMI

fn physical_disks() -> Vec<(String, i64)> {
    let Some(w) = crate::wmi::Wmi::connect(r"ROOT\Microsoft\Windows\Storage") else { return Vec::new() };
    w.rows("SELECT FriendlyName, HealthStatus FROM MSFT_PhysicalDisk", &["FriendlyName", "HealthStatus"])
        .into_iter()
        .filter_map(|r| Some((r[0].text()?.trim().to_string(), r[1].num()?)))
        .collect()
}

fn disk_word(h: i64) -> &'static str {
    match h {
        0 => "исправен",
        1 => "внимание",
        2 => "неисправен",
        _ => "неизвестно",
    }
}

/// Антивирус: беда (если есть) и что увидел.
fn antivirus() -> (Option<Problem>, String) {
    // кто зарегистрирован в Центре безопасности и включён
    let others: Vec<(String, bool)> = crate::wmi::Wmi::connect(r"ROOT\SecurityCenter2")
        .map(|w| w.rows("SELECT displayName, productState FROM AntiVirusProduct", &["displayName", "productState"]))
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| Some((r[0].text()?, (r[1].num()? >> 12) & 0xF == 1)))
        .collect();
    let def = crate::wmi::Wmi::connect(r"ROOT\Microsoft\Windows\Defender").and_then(|w| {
        w.rows("SELECT AMRunningMode, AntivirusEnabled, RealTimeProtectionEnabled, AntivirusSignatureAge FROM MSFT_MpComputerStatus", &["AMRunningMode", "AntivirusEnabled", "RealTimeProtectionEnabled", "AntivirusSignatureAge"])
            .into_iter()
            .next()
    });
    let third: Vec<&String> = others.iter().filter(|(n, on)| *on && !n.to_lowercase().contains("defender")).map(|(n, _)| n).collect();
    if !third.is_empty() {
        return (None, format!("Работает {}.", third.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let Some(d) = def else {
        if others.is_empty() {
            return (None, "Windows не рассказала об антивирусе.".into());
        }
        return (
            Some(Problem {
                id: "av:off".into(),
                title: "Антивирус выключен".into(),
                proof: vec![format!("Центр безопасности: {} — выключен", others.iter().map(|o| o.0.as_str()).collect::<Vec<_>>().join(", "))],
                risk: "Компьютер ничем не защищён: любой скачанный файл может оказаться вирусом.".into(),
                todo: "Включи защиту в «Безопасности Windows».".into(),
                fix: Fix::Open { label: "Включить защиту", uri: "windowsdefender://threatsettings".into() },
                urgent: true,
            }),
            "Включённого антивируса нет.".into(),
        );
    };
    let mode = d[0].text().unwrap_or_default();
    let rt = d[2].bool().unwrap_or(true) && d[1].bool().unwrap_or(true);
    let age = d[3].num().unwrap_or(0);
    if !mode.to_lowercase().contains("normal") && !mode.is_empty() {
        return (None, format!("Защитник в режиме «{mode}»."));
    }
    if !rt {
        return (
            Some(Problem {
                id: "av:rt".into(),
                title: "Защита Защитника в реальном времени выключена".into(),
                proof: vec!["Защитник Windows: «Защита в режиме реального времени» — выкл.".into()],
                risk: "Вирус успеет запуститься до того, как его кто-то проверит.".into(),
                todo: "Включи переключатель «Защита в режиме реального времени». Windows иногда выключает его сама после чужих «оптимизаторов».".into(),
                fix: Fix::Open { label: "Включить защиту", uri: "windowsdefender://threatsettings".into() },
                urgent: true,
            }),
            "Защитник: защита в реальном времени выключена.".into(),
        );
    }
    let text = format!("Защитник работает, базы {}.", if age == 0 { "сегодняшние".to_string() } else { format!("от {}", ago(age as u64)) });
    if age > 7 {
        return (
            Some(Problem {
                id: format!("av:old:{}", unix_now() / (7 * DAY)),
                title: format!("Базы Защитника не обновлялись {}", ago_long(age as u64)),
                proof: vec![format!("Возраст баз: {}", count(age as u64, "день", "дня", "дней"))],
                risk: "Защитник не узнает новые вирусы, которые появились за это время.".into(),
                todo: "Обнови базы — котик сделает это сам.".into(),
                fix: Fix::DefenderUpdate,
                urgent: false,
            }),
            text,
        );
    }
    (None, text)
}

/// Когда ставилось последнее обновление Windows (unix, полночь).
fn last_update() -> Option<u64> {
    let w = crate::wmi::Wmi::connect(r"ROOT\CIMV2")?;
    w.rows("SELECT InstalledOn FROM Win32_QuickFixEngineering", &["InstalledOn"]).into_iter().filter_map(|r| r[0].text().and_then(|s| us_date(&s))).max()
}

/// «11/11/2026» → unix.
fn us_date(s: &str) -> Option<u64> {
    let p: Vec<i64> = s.trim().split('/').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [m, d, y] = p[..] else { return None };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || y < 2000 {
        return None;
    }
    iso_to_unix(&format!("{y:04}-{m:02}-{d:02}T12:00:00"))
}

// ---------------------------------------------------------------- мелочи

fn disk_space(root: &str) -> Option<(u64, u64)> {
    let w = wide(root);
    let (mut free, mut total) = (0u64, 0u64);
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (ok != 0).then_some((free, total))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Местное время по unix: (день, месяц, год, час, минута).
fn local(unix: u64) -> (u16, u16, u16, u16, u16) {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ft = (unix + 11_644_473_600) * 10_000_000;
    let f = FILETIME { dwLowDateTime: ft as u32, dwHighDateTime: (ft >> 32) as u32 };
    unsafe {
        let (mut utc, mut loc): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        if FileTimeToSystemTime(&f, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut loc) == 0 {
            return (0, 0, 0, 0, 0);
        }
        (loc.wDay, loc.wMonth, loc.wYear, loc.wHour, loc.wMinute)
    }
}

/// «28.11 в 14:02».
fn when(unix: u64) -> String {
    let (d, m, _, h, mi) = local(unix);
    format!("{d:02}.{m:02} в {h}:{mi:02}")
}

/// «11.11.2026».
fn date(unix: u64) -> String {
    let (d, m, y, _, _) = local(unix);
    format!("{d:02}.{m:02}.{y}")
}

fn ago(days: u64) -> String {
    match days {
        0 => "сегодня".into(),
        1 => "вчера".into(),
        d => format!("{} назад", count(d, "день", "дня", "дней")),
    }
}

/// «9 дней», «3 месяца».
fn ago_long(days: u64) -> String {
    if days < 60 {
        count(days, "день", "дня", "дней")
    } else {
        count(days / 30, "месяц", "месяца", "месяцев")
    }
}

fn count(n: u64, one: &str, few: &str, many: &str) -> String {
    let w = match (n % 10, n % 100) {
        (1, x) if x != 11 => one,
        (2..=4, x) if !(12..=14).contains(&x) => few,
        _ => many,
    };
    format!("{n} {w}")
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}

/// Придуманные беды — для проверки страницы и реплик.
fn fake_collect() -> (Vec<Problem>, Vec<(String, String)>) {
    let now = unix_now();
    let ev = |id, at, bugcheck| Incident { at, bugcheck: if id == 1 { Some(bugcheck) } else { None } };
    let b1 = ev(1, now - 3 * DAY, 0x116);
    let b2 = ev(1, now - 9 * DAY, 0x116);
    let mut probs = vec![bsod_problem(&[&b2, &b1]).expect("есть")];
    probs.push(Problem {
        id: "disk:Тестовый диск:1".into(),
        title: "Диск Тестовый диск начал сыпаться".into(),
        proof: vec!["Windows отмечает диск как «внимание»".into()],
        risk: "Диск может умереть в любой день — вместе с фото, документами и всем, что на нём.".into(),
        todo: "Сегодня же скопируй важное на другой диск, флешку или в облако. Потом замени диск.".into(),
        fix: Fix::None,
        urgent: true,
    });
    probs.push(Problem {
        id: "av:old:test".into(),
        title: "Базы Защитника не обновлялись 12 дней".into(),
        proof: vec!["Возраст баз: 12 дней".into()],
        risk: "Защитник не узнает новые вирусы, которые появились за это время.".into(),
        todo: "Обнови базы — котик сделает это сам.".into(),
        fix: Fix::DefenderUpdate,
        urgent: false,
    });
    probs.push(Problem {
        id: "uptime:test".into(),
        title: "Без перезагрузки 9 дней".into(),
        proof: vec![format!("Включён с {}", when(now - 9 * DAY))],
        risk: "Обновления ждут перезагрузки и не ставятся, память понемногу забивается, драйверы начинают глючить.".into(),
        todo: "Перезагрузи компьютер. «Завершение работы» не помогает: с быстрым запуском Windows после него продолжает с того же места.".into(),
        fix: Fix::Restart,
        urgent: false,
    });
    probs.sort_by_key(|p| !p.urgent);
    let checked = vec![
        ("Синие экраны и аварийные выключения за 30 дней".into(), "Журнал «Система»: синих экранов — 2, выключений без синего экрана — 0.".into()),
        ("Состояние дисков".into(), "Тестовый диск: внимание.".into()),
        ("Антивирус".into(), "Защитник работает, базы от 12 дней назад.".into()),
    ];
    (probs, checked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_event_xml() {
        let x = "<Event><System><Provider Name='Microsoft-Windows-Kernel-Power' Guid='{x}'/><EventID>41</EventID><TimeCreated SystemTime='2026-10-26T10:28:20.5000000Z'/></System><EventData><Data Name='BugcheckCode'>278</Data></EventData></Event>";
        let e = parse_event(x).unwrap();
        assert_eq!((e.id, e.bugcheck, e.provider.as_str()), (41, Some(0x116), "Microsoft-Windows-Kernel-Power"));
        assert_eq!(e.at, 1_793_010_500);
        let x = "<Event><System><Provider Name=\"Microsoft-Windows-WER-SystemErrorReporting\"/><EventID Qualifiers=\"16384\">1001</EventID><TimeCreated SystemTime=\"2026-10-26T10:29:00Z\"/></System><EventData><Data Name=\"param1\">0x00000124 (0x0, 0x1)</Data></EventData></Event>";
        assert_eq!(parse_event(x).unwrap().bugcheck, Some(0x124));
    }

    #[test]
    fn groups_one_crash() {
        let e = |id, at, b| Event { id, at, provider: String::new(), bugcheck: b };
        let ev = vec![e(6008, 1000, None), e(41, 1030, Some(0x116)), e(1001, 1100, Some(0x116)), e(41, 90_000, None)];
        let c = crashes(&ev);
        assert_eq!(c, vec![Incident { at: 1000, bugcheck: Some(0x116) }, Incident { at: 90_000, bugcheck: None }]);
    }

    #[test]
    fn dates() {
        assert_eq!(iso_to_unix("1970-01-02T00:00:00Z"), Some(86400));
        assert_eq!(us_date("11/11/2026"), iso_to_unix("2026-11-11T12:00:00"));
        assert_eq!(us_date("2026-11-11"), None);
        assert_eq!(count(21, "день", "дня", "дней"), "21 день");
    }

    #[test]
    #[ignore]
    fn live_events() {
        for e in system_events(90) {
            println!("{} {} {} {:?}", when(e.at), e.id, e.provider, e.bugcheck);
        }
    }

    /// На настоящем ПК: что нашёл (ничего не меняет).
    #[test]
    #[ignore]
    fn live_collect() {
        let (p, c) = collect();
        for (a, b) in c {
            println!("[проверил] {a} — {b}");
        }
        for x in p {
            println!("[беда] {} | {:?} | {:?}", x.title, x.proof, x.fix);
        }
    }
}
