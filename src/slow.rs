//! «Почему тормозит?» — котик несколько секунд смотрит процессор, память,
//! диск, видеокарту и температуру и называет главного виновника с одной
//! кнопкой, что сделать. Если виновата не программа, говорит честно, что не так.
//!
//! Проверка без настоящей нагрузки: `CLAUDECAT_SLOW_FAKE=cpu|ram|disk|defender|calm`.

use crate::fleas::Prog;
use crate::sensors::{fmt_bytes, Snapshot};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Что котик может сделать сам.
#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    /// Ничего: только объяснить.
    None,
    /// Закрыть программу: сначала как крестиком, потом принудительно.
    Close { name: String, pids: Vec<u32> },
    /// Включена схема питания «Экономия энергии» — переключить на сбалансированную.
    Balanced,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub title: String,
    pub sub: String,
    pub fix: Fix,
}

/// Схема «Экономия энергии» и «Сбалансированная» (одинаковы во всех Windows).
const SAVER: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const BALANCED: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);

/// Что ещё известно о компьютере, кроме датчиков и программ.
#[derive(Clone, Copy, Default, Debug)]
pub struct Extra {
    /// Схема питания «Экономия энергии».
    pub saver_plan: bool,
    /// Windows включила экономию заряда батареи.
    pub battery_saver: bool,
}

/// Процессы Windows: закрыть нельзя, объясняем, что они делают.
fn windows_part(p: &Prog) -> Option<(String, String)> {
    let exe = p.path.rsplit(['\\', '/']).next().unwrap_or(&p.path).to_lowercase();
    let (t, s) = match exe.as_str() {
        "msmpeng.exe" | "mpdefendercoreservice.exe" | "nissrv.exe" => ("Защитник проверяет компьютер", "Обычно 10–30 минут, потом отпустит"),
        "tiworker.exe" | "trustedinstaller.exe" | "mousocoreworker.exe" | "wuauclt.exe" | "usocoreworker.exe" => {
            ("Windows ставит обновления", "Обычно до получаса. Не выключай компьютер")
        }
        "searchindexer.exe" | "searchprotocolhost.exe" | "searchfilterhost.exe" => ("Windows готовит поиск по файлам", "Пройдёт само за несколько минут"),
        "compattelrunner.exe" | "devicecensus.exe" => ("Windows собирает отчёты о совместимости", "Пройдёт само за несколько минут"),
        _ => {
            let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
            if !p.path.to_lowercase().starts_with(&win) {
                return None;
            }
            return Some((format!("{} — это часть Windows", p.name), "Закрыть нельзя. Не отпускает долго — перезагрузи компьютер".into()));
        }
    };
    Some((t.into(), s.into()))
}

/// Про программу-виновника: что с ней сделать.
fn blame(p: &Prog, title: String) -> Finding {
    match windows_part(p) {
        Some((t, s)) => Finding { title: t, sub: s, fix: Fix::None },
        None => Finding { title, sub: String::new(), fix: Fix::Close { name: p.name.clone(), pids: p.pids.clone() } },
    }
}

fn top<'a>(progs: &'a [Prog], key: impl Fn(&Prog) -> f64) -> Option<&'a Prog> {
    progs.iter().max_by(|a, b| key(a).total_cmp(&key(b)))
}

/// Главное, что тормозит, по порядку важности (не больше трёх).
pub fn judge(s: &Snapshot, progs: &[Prog], x: Extra) -> Vec<Finding> {
    let mut out = Vec::new();
    // процессор
    if s.cpu >= 70.0 {
        if let Some(p) = top(progs, |p| p.cpu as f64).filter(|p| p.cpu >= 15.0) {
            let mut f = blame(p, format!("{} ест {:.0}% процессора", p.name, p.cpu));
            if f.sub.is_empty() {
                f.sub = format!("Процессор занят на {:.0}%", s.cpu);
            }
            out.push(f);
        } else {
            out.push(Finding {
                title: format!("Процессор занят на {:.0}%", s.cpu),
                sub: "Много мелких программ сразу — закрой лишнее".into(),
                fix: Fix::None,
            });
        }
    }
    // память
    let ram = s.ram_pct();
    if ram >= 85.0 {
        if let Some(p) = top(progs, |p| p.mem as f64).filter(|p| p.mem >= 300 << 20) {
            let mut f = blame(p, format!("{} занял {} памяти", p.name, fmt_bytes(p.mem)));
            if f.sub.is_empty() {
                f.sub = format!("Память занята на {ram:.0}% — Windows пишет её на диск, отсюда тормоза");
            }
            out.push(f);
        }
    }
    // диск
    if s.disk_active >= 90.0 {
        match top(progs, |p| p.disk).filter(|p| p.disk >= 1048576.0) {
            Some(p) => {
                let mut f = blame(p, format!("{} нагружает диск", p.name));
                if f.sub.is_empty() {
                    f.sub = format!("Диск занят на {:.0}%: {}/с", s.disk_active, fmt_bytes(p.disk as u64));
                }
                out.push(f);
            }
            None => out.push(Finding {
                title: format!("Диск занят на {:.0}%", s.disk_active),
                sub: if ram >= 85.0 { "Не хватает памяти — Windows пишет её на диск".into() } else { "Кто-то много читает или пишет".into() },
                fix: Fix::None,
            }),
        }
    }
    // видеокарта
    if s.main_gpu().is_some_and(|g| g.load >= 90.0) {
        if let Some(p) = top(progs, |p| p.gpu as f64).filter(|p| p.gpu >= 30.0) {
            let mut f = blame(p, format!("{} грузит видеокарту на {:.0}%", p.name, p.gpu));
            if f.sub.is_empty() {
                f.sub = "Если это игра — так и должно быть".into();
            }
            out.push(f);
        }
    }
    // перегрев
    let hot_cpu = s.temp.filter(|t| *t >= 90.0);
    let hot_gpu = s.main_gpu().and_then(|g| g.temp).filter(|t| *t >= 87.0);
    if let Some(t) = hot_cpu.or(hot_gpu) {
        out.push(Finding {
            title: format!("Перегрев: {t:.0}°"),
            sub: "Компьютер сам сбавляет скорость. Не держи ноутбук на мягком, почисти от пыли".into(),
            fix: Fix::None,
        });
    }
    // питание
    if x.saver_plan {
        out.push(Finding { title: "Включена «Экономия энергии»".into(), sub: "Компьютер нарочно работает медленнее".into(), fix: Fix::Balanced });
    } else if x.battery_saver && s.battery.as_ref().is_some_and(|b| !b.on_ac) {
        out.push(Finding {
            title: "Включена экономия заряда".into(),
            sub: "Windows замедляет компьютер, чтобы батарея жила дольше. Подключи зарядку".into(),
            fix: Fix::None,
        });
    }
    if out.is_empty() && s.uptime >= 7 * 86400 {
        out.push(Finding {
            title: format!("Без перезагрузки {} дн.", s.uptime / 86400),
            sub: "Сейчас всё спокойно, но перезагрузка часто помогает от тормозов".into(),
            fix: Fix::None,
        });
    }
    // один и тот же виновник дважды (и процессор, и память) — показываем один раз
    let mut seen: Vec<String> = Vec::new();
    out.retain(|f| match &f.fix {
        Fix::Close { name, .. } if seen.contains(name) => false,
        Fix::Close { name, .. } => {
            seen.push(name.clone());
            true
        }
        _ => true,
    });
    out.truncate(3);
    if out.is_empty() {
        out.push(Finding {
            title: "Сейчас ничего не тормозит".into(),
            sub: format!("Процессор {:.0}% · память {:.0}% · диск {:.0}%", s.cpu, ram, s.disk_active),
            fix: Fix::None,
        });
    }
    out
}

fn extra() -> Extra {
    use windows_sys::Win32::System::Power::*;
    let mut x = Extra::default();
    unsafe {
        let mut g: *mut windows_sys::core::GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(std::ptr::null_mut(), &mut g) == 0 && !g.is_null() {
            let a = *g;
            x.saver_plan = a.data1 == SAVER.data1 && a.data2 == SAVER.data2 && a.data3 == SAVER.data3 && a.data4 == SAVER.data4;
            windows_sys::Win32::Foundation::LocalFree(g as _);
        }
        let mut st: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut st) != 0 {
            x.battery_saver = st.SystemStatusFlag == 1;
        }
    }
    x
}

/// pid → (путь, время процессора, память, прочитано и записано).
fn probe_all() -> std::collections::HashMap<u32, (String, u64, u64, u64)> {
    let me = std::process::id();
    crate::fleas::processes()
        .into_iter()
        .filter(|(pid, _)| *pid > 4 && *pid != me)
        .filter_map(|(pid, _)| unsafe { crate::fleas::probe(pid) }.map(|v| (pid, v)))
        .collect()
}

/// Программы (все процессы вместе) с нагрузкой между двумя замерами.
fn programs(a: &std::collections::HashMap<u32, (String, u64, u64, u64)>, b: &std::collections::HashMap<u32, (String, u64, u64, u64)>, dt: Duration) -> Vec<Prog> {
    let cpus = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
    let wall = (dt.as_nanos() as f32 / 100.0).max(1.0);
    let mut by: std::collections::HashMap<String, Prog> = std::collections::HashMap::new();
    for (pid, (path, cpu1, mem, io1)) in b {
        let (cpu, disk) = match a.get(pid) {
            Some((_, cpu0, _, io0)) => (
                (cpu1.saturating_sub(*cpu0) as f32 / wall / cpus * 100.0).min(100.0),
                io1.saturating_sub(*io0) as f64 / dt.as_secs_f64().max(0.1),
            ),
            None => (0.0, 0.0),
        };
        let p = by.entry(path.to_lowercase()).or_insert_with(|| Prog {
            path: path.clone(),
            name: String::new(),
            pids: vec![],
            cpu: 0.0,
            mem: 0,
            gpu: 0.0,
            disk: 0.0,
            net: 0,
            sign: crate::fleas::Sign::Unknown,
            reasons: vec![],
            suspicious: false,
        });
        p.pids.push(*pid);
        p.cpu += cpu;
        p.mem += mem;
        p.disk += disk;
    }
    let mut out: Vec<Prog> = by.into_values().collect();
    for p in &mut out {
        p.cpu = p.cpu.min(100.0);
        // имя — только тем, кто может попасть в ответ (чтение описания файла не бесплатное)
        p.name = if p.cpu >= 5.0 || p.mem >= 300 << 20 || p.disk >= 1048576.0 {
            crate::audio::file_description(&p.path).unwrap_or_else(|| crate::fleas::stem(&p.path))
        } else {
            crate::fleas::stem(&p.path)
        };
    }
    out
}

/// Переключить на сбалансированную схему питания (без админа).
pub fn set_balanced() -> bool {
    unsafe { windows_sys::Win32::System::Power::PowerSetActiveScheme(std::ptr::null_mut(), &BALANCED) == 0 }
}

/// Придуманная картина для проверки.
fn fake(kind: &str) -> (Snapshot, Vec<Prog>, Extra) {
    let gb = 1u64 << 30;
    let prog = |name: &str, path: &str, cpu: f32, mem: u64, disk: f64| Prog {
        path: path.into(),
        name: name.into(),
        pids: vec![],
        cpu,
        mem,
        gpu: 0.0,
        disk,
        net: 0,
        sign: crate::fleas::Sign::Unknown,
        reasons: vec![],
        suspicious: false,
    };
    let mut s = Snapshot { cpu: 12.0, ram_used: 8 * gb, ram_total: 16 * gb, disk_active: 3.0, uptime: 3600, ..Default::default() };
    let mut progs = vec![prog("Google Chrome", r"C:\Program Files\Google\Chrome\Application\chrome.exe", 4.0, 2 * gb, 0.0)];
    match kind {
        "cpu" => {
            s.cpu = 93.0;
            progs.push(prog("Блокнот-тест", r"C:\Test\busy.exe", 71.0, gb / 4, 0.0));
        }
        "ram" => {
            s.ram_used = 15 * gb;
            progs[0].mem = 6 * gb;
        }
        "disk" => {
            s.disk_active = 100.0;
            progs.push(prog("Steam", r"C:\Program Files (x86)\Steam\steam.exe", 3.0, gb / 2, 80.0 * 1048576.0));
        }
        "defender" => {
            s.cpu = 88.0;
            progs.push(prog("Antimalware Service Executable", r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MsMpEng.exe", 60.0, gb / 4, 0.0));
        }
        _ => {}
    }
    (s, progs, Extra::default())
}

/// Ищет в фоне (3–6 с) и присылает окну `hwnd` сообщение `msg` с `Box<Vec<Finding>>` в lParam.
pub fn start(hwnd: HWND, msg: u32) {
    let h = hwnd as usize;
    std::thread::spawn(move || {
        let found = find();
        let b = Box::into_raw(Box::new(found));
        if unsafe { PostMessageW(h as HWND, msg, 0, b as isize) } == 0 {
            drop(unsafe { Box::from_raw(b) });
        }
    });
}

/// Замер и вывод (3–6 с, звать не из главного потока).
pub fn find() -> Vec<Finding> {
    {
        let found = if let Ok(kind) = std::env::var("CLAUDECAT_SLOW_FAKE") {
            std::thread::sleep(Duration::from_millis(1500));
            let (s, p, x) = fake(&kind);
            judge(&s, &p, x)
        } else {
            // видеокарту по программам знают только Блохи — пусть смотрят, пока мы меряем сами
            crate::fleas::boost(true);
            let mut sensors = crate::sensors::Sensors::new();
            let t = Instant::now();
            let before = probe_all();
            for _ in 0..3 {
                std::thread::sleep(Duration::from_millis(1000));
                sensors.sample();
            }
            let mut progs = programs(&before, &probe_all(), t.elapsed());
            crate::fleas::boost(false);
            let s = sensors.sample().clone();
            if let Some(r) = crate::fleas::latest() {
                for p in &mut progs {
                    if let Some(f) = r.progs.iter().find(|f| f.path.eq_ignore_ascii_case(&p.path)) {
                        p.gpu = f.gpu;
                    }
                }
            }
            let mut by_cpu: Vec<&Prog> = progs.iter().collect();
            by_cpu.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
            let tops: Vec<String> = by_cpu.iter().take(3).map(|p| format!("{} {:.0}%", p.name, p.cpu)).collect();
            crate::mood::note(&format!("тормозит: замер {:.1} с, процессор {:.0}%, больше всех: {}", t.elapsed().as_secs_f32(), s.cpu, tops.join(", ")));
            judge(&s, &progs, extra())
        };
        crate::mood::note(&format!("тормозит: {}", found.iter().map(|f| f.title.as_str()).collect::<Vec<_>>().join("; ")));
        found
    }
}

/// Чем кончилось закрытие.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Closed {
    Yes,
    /// Окно ещё открыто: скорее всего, спрашивает «Сохранить?» — не трогаем.
    Asking,
    /// Не дала себя закрыть (запущена от администратора).
    No,
}

/// Закрыть программу: как крестиком. Процессы без окон (фоновые, консольные),
/// которые не закрылись за 4 с, — принудительно. С окнами не трогаем:
/// там может быть вопрос «Сохранить?», несохранённое не пропадёт.
pub fn close(pids: &[u32]) -> Closed {
    let windowed: Vec<u32> = pids.iter().copied().filter(|&p| crate::inuse::close_politely(p)).collect();
    for _ in 0..20 {
        if pids.iter().all(|&p| !crate::inuse::alive(p)) {
            return Closed::Yes;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let left: Vec<u32> = pids.iter().copied().filter(|&p| crate::inuse::alive(p) && !windowed.contains(&p)).collect();
    crate::fleas::kill(&left);
    std::thread::sleep(Duration::from_millis(500));
    if pids.iter().all(|&p| !crate::inuse::alive(p)) {
        Closed::Yes
    } else if pids.iter().any(|&p| crate::inuse::alive(p) && windowed.contains(&p)) {
        Closed::Asking
    } else {
        Closed::No
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_culprit_or_says_calm() {
        let (s, p, x) = fake("cpu");
        let f = judge(&s, &p, x);
        assert_eq!(f[0].title, "Блокнот-тест ест 71% процессора");
        assert!(matches!(f[0].fix, Fix::Close { .. }));

        let (s, p, x) = fake("defender");
        let f = judge(&s, &p, x);
        assert_eq!(f[0].title, "Защитник проверяет компьютер");
        assert_eq!(f[0].fix, Fix::None, "Windows не закрываем");

        let (s, p, x) = fake("ram");
        assert!(judge(&s, &p, x)[0].title.starts_with("Google Chrome занял"));

        let (s, p, x) = fake("disk");
        assert_eq!(judge(&s, &p, x)[0].title, "Steam нагружает диск");

        let (s, p, x) = fake("calm");
        assert_eq!(judge(&s, &p, x)[0].title, "Сейчас ничего не тормозит");

        let (s, p, _) = fake("calm");
        let f = judge(&s, &p, Extra { saver_plan: true, battery_saver: false });
        assert_eq!(f[0].fix, Fix::Balanced);
    }

    #[test]
    fn same_program_once() {
        let (mut s, mut p, x) = fake("cpu");
        s.ram_used = s.ram_total;
        p[1].mem = 4 << 30;
        let f = judge(&s, &p, x);
        assert_eq!(f.iter().filter(|f| matches!(f.fix, Fix::Close { .. })).count(), 1);
    }
}
