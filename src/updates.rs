//! Обновления программ через winget — он встроен в Windows 11 («Установщик
//! приложений»), ничего ставить не нужно. Котик спрашивает у winget, что
//! устарело, и обновляет по кнопке: по одной или всё подряд, тихо.
//!
//! Всё в фоновом потоке; страница читает `view()` при каждой отрисовке.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Без окна консоли.
const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, PartialEq)]
pub struct Pkg {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
}

/// Чем закончилось обновление одной программы.
#[derive(Clone, Debug)]
pub struct Done {
    pub name: String,
    pub ok: bool,
    pub note: String,
}

#[derive(Clone, Debug, Default)]
pub struct View {
    pub scanning: bool,
    /// None — ещё не проверяли.
    pub list: Option<Vec<Pkg>>,
    /// winget не нашёлся или не ответил.
    pub err: Option<String>,
    /// Что обновляется сейчас (id) и что ждёт очереди.
    pub busy: Option<String>,
    pub queue: Vec<String>,
    pub done: Vec<Done>,
    pub checked: Option<Instant>,
    /// Нажали «Остановить»: очередь снята, ждём, пока доставится текущая программа.
    pub stopping: bool,
}

static STATE: Mutex<View> = Mutex::new(View { scanning: false, list: None, err: None, busy: None, queue: Vec::new(), done: Vec::new(), checked: None, stopping: false });

/// «Остановить»: всё, что ждёт, снимается сразу. Текущую установку не обрываем —
/// прерванная на середине программа может не запуститься; остановимся, когда она доставится.
pub fn stop() {
    let mut s = lock();
    let left = s.queue.len();
    s.queue.clear();
    if s.busy.is_some() {
        s.stopping = true;
    }
    crate::mood::note(&format!("обновления: остановить (снято из очереди: {left})"));
}

/// Имя того, что обновляется сейчас.
pub fn busy_name(v: &View) -> Option<String> {
    let id = v.busy.as_ref()?;
    Some(v.list.as_ref().and_then(|l| l.iter().find(|p| &p.id == id)).map_or(id.clone(), |p| p.name.clone()))
}

fn lock() -> std::sync::MutexGuard<'static, View> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn view() -> View {
    lock().clone()
}

/// Проверить, если давно не проверяли (страницу открыли).
pub fn refresh_if_old() {
    let old = lock().checked.is_none_or(|t| t.elapsed() > Duration::from_secs(3600));
    if old {
        refresh();
    }
}

/// Спросить у winget, что устарело.
pub fn refresh() {
    {
        let mut s = lock();
        if s.scanning || s.busy.is_some() {
            return;
        }
        s.scanning = true;
    }
    std::thread::spawn(|| {
        let r = scan();
        let mut s = lock();
        s.scanning = false;
        s.checked = Some(Instant::now());
        match r {
            Ok(list) => {
                s.list = Some(list);
                s.err = None;
            }
            Err(e) => s.err = Some(e),
        }
    });
}

/// Обновить эти программы (по очереди, тихо).
pub fn upgrade(ids: &[String]) {
    let start = {
        let mut s = lock();
        // снова попросили обновить — значит, уже не останавливаемся
        s.stopping = false;
        for id in ids {
            if s.busy.as_deref() != Some(id.as_str()) && !s.queue.contains(id) {
                s.queue.push(id.clone());
            }
        }
        s.busy.is_none() && !s.queue.is_empty()
    };
    if start {
        std::thread::spawn(worker);
    }
}

fn worker() {
    loop {
        let (id, name) = {
            let mut s = lock();
            if s.queue.is_empty() || s.stopping {
                if s.stopping {
                    crate::mood::note("обновления: остановлено");
                }
                s.queue.clear();
                s.stopping = false;
                s.busy = None;
                break;
            }
            let id = s.queue.remove(0);
            s.busy = Some(id.clone());
            let name = s.list.as_ref().and_then(|l| l.iter().find(|p| p.id == id)).map_or(id.clone(), |p| p.name.clone());
            (id, name)
        };
        let r = run_upgrade(&id);
        crate::mood::note(&format!("обновления: {name} — {}", if r.is_ok() { "обновлено" } else { "не вышло" }));
        let mut s = lock();
        let (ok, note) = match r {
            Ok(()) => (true, "обновлено".to_string()),
            Err(e) => (false, e),
        };
        if ok {
            if let Some(l) = s.list.as_mut() {
                l.retain(|p| p.id != id);
            }
        }
        s.done.retain(|d| d.name != name);
        s.done.push(Done { name, ok, note });
    }
    // список заново: что-то могло обновиться само вместе с другим
    refresh();
}

fn winget() -> Option<std::path::PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join(r"Microsoft\WindowsApps\winget.exe"));
    local.filter(|p| p.exists()).or_else(|| {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).map(|d| d.join("winget.exe")).find(|p| p.exists())
    })
}

/// Запустить winget без окна и дождаться (не дольше `limit`): (код, вывод).
pub fn run_winget(args: &[&str], limit: Duration) -> Result<(i32, String), String> {
    run(args, limit)
}

fn run(args: &[&str], limit: Duration) -> Result<(i32, String), String> {
    let exe = winget().ok_or_else(|| "Нет winget. Поставь «Установщик приложений» из Microsoft Store.".to_string())?;
    let mut child = Command::new(exe)
        .args(args)
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("winget не запустился: {e}"))?;
    let mut out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(o) = out.as_mut() {
            let _ = std::io::Read::read_to_end(o, &mut buf);
        }
        buf
    });
    let t = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code().unwrap_or(-1),
            Ok(None) if t.elapsed() < limit => std::thread::sleep(Duration::from_millis(200)),
            _ => {
                let _ = child.kill();
                return Err("winget слишком долго не отвечал".into());
            }
        }
    };
    let bytes = reader.join().unwrap_or_default();
    Ok((code, decode(&bytes)))
}

/// Вывод winget: обычно UTF-8, на старых — кодовая страница консоли.
fn decode(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => unsafe {
            use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP};
            let n = MultiByteToWideChar(CP_OEMCP, 0, b.as_ptr(), b.len() as i32, std::ptr::null_mut(), 0);
            let mut w = vec![0u16; n.max(0) as usize];
            MultiByteToWideChar(CP_OEMCP, 0, b.as_ptr(), b.len() as i32, w.as_mut_ptr(), n);
            String::from_utf16_lossy(&w)
        },
    }
}

fn scan() -> Result<Vec<Pkg>, String> {
    if fake() {
        let p = |n: &str, id: &str| Pkg { name: n.into(), id: id.into(), version: "1.0".into(), available: "2.0".into() };
        return Ok(vec![p("Тест-один", "test.one"), p("Тест-два", "test.two"), p("Тест-три", "test.three")]);
    }
    let (_, out) = run(&["upgrade", "--accept-source-agreements", "--disable-interactivity"], Duration::from_secs(180))?;
    let list = parse(&out);
    if list.is_empty() && !out.contains("---") && out.trim().len() > 200 {
        return Err("winget ответил что-то непонятное".into());
    }
    Ok(list)
}

/// Проверка без настоящих обновлений: `CLAUDECAT_UPD_FAKE=1` — три придуманные программы,
/// «обновление» каждой — 6 секунд ожидания.
fn fake() -> bool {
    std::env::var_os("CLAUDECAT_UPD_FAKE").is_some()
}

fn run_upgrade(id: &str) -> Result<(), String> {
    if fake() {
        std::thread::sleep(Duration::from_secs(6));
        crate::mood::note(&format!("обновления: (проверка) {id}"));
        return Ok(());
    }
    let args = ["upgrade", "--id", id, "-e", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"];
    let (code, out) = run(&args, Duration::from_secs(20 * 60))?;
    if code == 0 {
        return Ok(());
    }
    // самые частые причины — человеческими словами
    let c = code as u32;
    Err(match c {
        0x8A15_002B => "уже последняя версия".into(),
        0x8A15_0101 | 0x8A15_010B => "программа сейчас открыта — закрой её и попробуй ещё раз".into(),
        0x8A15_0019 | 0x8A15_0056 => "нужны права администратора: Windows спросила, а ответа не было".into(),
        0x8A15_0010 => "winget не нашёл программу в каталоге".into(),
        _ => {
            let last = out.lines().map(|l| l.rsplit('\r').next().unwrap_or("").trim()).filter(|l| l.len() > 3 && !l.starts_with('-')).last().unwrap_or("").to_string();
            if last.is_empty() { format!("не вышло (код 0x{c:08X})") } else { last }
        }
    })
}

/// Строка так, как её показал бы терминал: winget рисует крутилку через
/// \r и \b поверх, а цвета — ESC-последовательностями.
fn screen_line(l: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::new();
    let mut cur = 0usize;
    let mut it = l.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => cur = 0,
            '\u{8}' => cur = cur.saturating_sub(1),
            '\u{1b}' => {
                // ESC [ … буква
                if it.peek() == Some(&'[') {
                    it.next();
                    for d in it.by_ref() {
                        if d.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
            }
            c if c.is_control() => {}
            c => {
                if cur < out.len() {
                    out[cur] = c;
                } else {
                    out.push(c);
                }
                cur += 1;
            }
        }
    }
    while out.last() == Some(&' ') {
        out.pop();
    }
    out
}

/// Таблицы из `winget upgrade`: строка заголовков, под ней «-----», дальше строки.
/// Столбцы ищем по заголовку (он переведён на язык Windows, поэтому по позициям).
pub fn parse(out: &str) -> Vec<Pkg> {
    let lines: Vec<Vec<char>> = out.split('\n').map(screen_line).collect();
    let mut list: Vec<Pkg> = Vec::new();
    for i in 1..lines.len() {
        let dash = &lines[i];
        if dash.len() < 20 || dash.iter().any(|&c| c != '-') {
            continue;
        }
        let head = &lines[i - 1];
        // начала столбцов: непробел после пробела (или в начале строки)
        let cols: Vec<usize> = (0..head.len()).filter(|&k| head[k] != ' ' && (k == 0 || head[k - 1] == ' ')).collect();
        if cols.len() < 4 {
            continue;
        }
        for row in &lines[i + 1..] {
            if row.is_empty() || row.len() < cols[3] {
                break;
            }
            let cell = |k: usize| -> String {
                let a = cols[k].min(row.len());
                let b = cols.get(k + 1).map_or(row.len(), |&e| e.min(row.len()));
                row[a..b].iter().collect::<String>().trim().to_string()
            };
            let p = Pkg { name: cell(0), id: cell(1), version: cell(2), available: cell(3) };
            if p.id.is_empty() || p.available.is_empty() || p.id.contains(' ') || list.iter().any(|q| q.id == p.id) {
                continue;
            }
            list.push(p);
        }
    }
    list
}

#[cfg(test)]
mod tests {
    #[test]
    fn stop_clears_queue_and_waits_for_current() {
        {
            let mut v = lock();
            v.busy = Some("a".into());
            v.queue = vec!["b".into(), "c".into()];
        }
        stop();
        let v = view();
        assert!(v.queue.is_empty() && v.stopping && v.busy.as_deref() == Some("a"));
        // снова «Обновить» — уже не останавливаемся
        upgrade(&["d".to_string()]);
        let v = view();
        assert!(!v.stopping && v.queue == vec!["d".to_string()]);
        let mut v = lock();
        v.busy = None;
        v.queue.clear();
    }

    use super::*;

    #[test]
    fn parses_winget_tables() {
        let out = "   - \u{8}\u{8}\u{8}\u{8}\u{1b}[0m   \\ \r\
Name                                       Id                       Version      Available    Source\n\
------------------------------------------------------------------------------------------------\n\
Git                                        Git.Git                  2.56.0.3     2.56.1       winget\n\
Microsoft Visual C++ 2013 Redistributable… Microsoft.VCRedist.2013… 12.0.30501.0 12.0.40664.0 winget\n\
Python Launcher                            Python.Launcher          < 3.14.7     3.15.2       winget\n\
3 upgrades available.\n\
\n\
The following packages have an upgrade available, but require explicit targeting for upgrade:\n\
Имя       ИД               Версия  Доступно Источник\n\
-----------------------------------------------------\n\
Discord   Discord.Discord  1.0.9   1.0.10   winget\n";
        let l = parse(out);
        assert_eq!(l.len(), 4, "{l:?}");
        assert_eq!(l[0], Pkg { name: "Git".into(), id: "Git.Git".into(), version: "2.56.0.3".into(), available: "2.56.1".into() });
        assert_eq!(l[2].version, "< 3.14.7");
        assert_eq!(l[3].id, "Discord.Discord");
        assert_eq!(l[3].available, "1.0.10");
    }

    #[test]
    fn nothing_to_update() {
        assert!(parse("No installed package found matching input criteria.\n").is_empty());
    }

    #[test]
    #[ignore]
    fn live_winget_scan() {
        let (code, out) = run(&["upgrade", "--accept-source-agreements", "--disable-interactivity"], Duration::from_secs(180)).expect("winget");
        println!("code {code}
{out}");
        let l = scan().expect("winget");
        for p in &l {
            println!("{p:?}");
        }
    }
}
