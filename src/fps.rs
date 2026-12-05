//! FPS для Котоглаза.
//!
//! Честно посчитать кадры можно только через трассировку событий Windows (ETW):
//! слушаем вызовы Present у DirectX 9/10/11/12 и считаем их у окна на переднем плане.
//! Для трассировки нужны права администратора, поэтому котик запускает свою копию
//! с аргументом `fps-helper` (Windows спросит разрешение один раз за запуск).
//! Помощник пишет число в файл `fps.txt`, а основной котик его читает.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::Etw::*;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Что котик знает про FPS.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub enum Fps {
    /// Помощник не запущен (не включили или отказали в правах).
    #[default]
    Off,
    /// Помощник работает, но в активном окне кадры не идут.
    Idle,
    Rate(f32),
}

const SESSION: &str = "NortexCatFps";
// Microsoft-Windows-DXGI, событие 42 — Present::Start
const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
const DXGI_PRESENT: u16 = 42;
// Microsoft-Windows-D3D9, событие 1 — Present::Start
const D3D9: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);
const D3D9_PRESENT: u16 = 1;

fn fps_file() -> PathBuf {
    crate::config::data_dir().join("fps.txt")
}

fn stop_file() -> PathBuf {
    crate::config::data_dir().join("fps.stop")
}

// ---------------------------------------------------------------- котик

static LAUNCHED: AtomicU64 = AtomicU64::new(0);

/// Разбор строки «<кадров/с или -> <тики>».
pub fn parse(s: &str, now_ms: u64) -> Fps {
    let mut it = s.split_whitespace();
    let (Some(v), Some(t)) = (it.next(), it.next()) else { return Fps::Off };
    let Ok(t) = t.parse::<u64>() else { return Fps::Off };
    if now_ms.saturating_sub(t) > 3500 {
        return Fps::Off;
    }
    match v.parse::<f32>() {
        Ok(f) if f >= 0.5 => Fps::Rate(f),
        _ => Fps::Idle,
    }
}

/// Последнее значение от помощника.
pub fn read() -> Fps {
    match std::fs::read_to_string(fps_file()) {
        Ok(s) => parse(&s, unsafe { GetTickCount64() }),
        Err(_) => Fps::Off,
    }
}

/// Включить или выключить помощника. Вызывать, когда меняются настройки Котоглаза.
pub fn ensure(want: bool) {
    let stop = stop_file();
    if !want {
        if LAUNCHED.load(Ordering::Relaxed) != 0 {
            let _ = std::fs::create_dir_all(crate::config::data_dir());
            let _ = std::fs::write(&stop, b"stop");
        }
        return;
    }
    let _ = std::fs::remove_file(&stop);
    if read() != Fps::Off {
        return; // помощник уже работает
    }
    let now = unsafe { GetTickCount64() };
    let last = LAUNCHED.load(Ordering::Relaxed);
    if last != 0 && now.saturating_sub(last) < 15_000 {
        return; // только что запускали, ждём ответа Windows
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = std::fs::create_dir_all(crate::config::data_dir());
    let args = format!("fps-helper {} \"{}\"", std::process::id(), fps_file().display());
    // Запрос прав висит, пока человек не ответит. Ждём его в фоне: иначе котик
    // всё это время занят и, например, Котоглаз не выключается по клавише.
    LAUNCHED.store(now.max(1), Ordering::Relaxed);
    std::thread::spawn(move || {
        use windows_sys::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let (verb, file, par) = (crate::win::wide("runas"), crate::win::wide(&exe.to_string_lossy()), crate::win::wide(&args));
        let r = unsafe {
            CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), par.as_ptr(), null(), 0)
        };
        if r as usize <= 32 {
            LAUNCHED.store(0, Ordering::Relaxed); // отказали — в следующий раз спросим снова
        }
    });
}

// ---------------------------------------------------------------- помощник

static COUNTS: Mutex<Option<HashMap<u32, u32>>> = Mutex::new(None);

unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    let h = &(*rec).EventHeader;
    let id = h.EventDescriptor.Id;
    let p = h.ProviderId;
    let same = |a: &GUID, b: &GUID| (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4);
    let hit = (same(&p, &DXGI) && id == DXGI_PRESENT) || (same(&p, &D3D9) && id == D3D9_PRESENT);
    if hit {
        if let Ok(mut g) = COUNTS.lock() {
            *g.get_or_insert_with(HashMap::new).entry(h.ProcessId).or_insert(0) += 1;
        }
    }
}

fn session_name() -> Vec<u16> {
    SESSION.encode_utf16().chain(Some(0)).collect()
}

/// Буфер EVENT_TRACE_PROPERTIES с именем сессии сразу за структурой.
fn props() -> Vec<u64> {
    let head = std::mem::size_of::<EVENT_TRACE_PROPERTIES>();
    let total = head + 2 * (SESSION.len() + 1) + 8;
    let mut b = vec![0u64; total.div_ceil(8)];
    let p = b.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
    unsafe {
        (*p).Wnode.BufferSize = (b.len() * 8) as u32;
        (*p).Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        (*p).Wnode.ClientContext = 1; // время в QPC
        (*p).LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
        (*p).LoggerNameOffset = head as u32;
    }
    b
}

fn stop_session(name: &[u16]) {
    let mut b = props();
    unsafe { ControlTraceW(CONTROLTRACE_HANDLE { Value: 0 }, name.as_ptr(), b.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES, EVENT_TRACE_CONTROL_STOP) };
}

fn foreground_pid() -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut pid) };
    pid
}

fn parent_alive(h: HANDLE) -> bool {
    !h.is_null() && unsafe { WaitForSingleObject(h, 0) } == WAIT_TIMEOUT
}

/// Точка входа помощника: `claudecat fps-helper <pid котика> <файл>`.
pub fn run_helper(parent: u32, out: &Path) {
    let name = session_name();
    let mut b = props();
    let mut handle = CONTROLTRACE_HANDLE::default();
    let mut err = unsafe { StartTraceW(&mut handle, name.as_ptr(), b.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    if err == ERROR_ALREADY_EXISTS {
        stop_session(&name); // остатки от прошлого запуска
        b = props();
        err = unsafe { StartTraceW(&mut handle, name.as_ptr(), b.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES) };
    }
    if err != 0 {
        return;
    }
    for g in [&DXGI, &D3D9] {
        // уровень 5 (подробно), все ключевые слова
        unsafe { EnableTraceEx2(handle, g, EVENT_CONTROL_CODE_ENABLE_PROVIDER, 5, u64::MAX, 0, 0, null()) };
    }

    // читает события, пока сессию не остановят
    let reader = std::thread::spawn(move || unsafe {
        let mut name = session_name();
        let mut log: EVENT_TRACE_LOGFILEW = std::mem::zeroed();
        log.LoggerName = name.as_mut_ptr();
        log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        log.Anonymous2.EventRecordCallback = Some(on_event);
        let h = OpenTraceW(&mut log);
        if h.Value == u64::MAX {
            return;
        }
        ProcessTrace(&h, 1, null(), null());
        CloseTrace(h);
    });

    let parent_h = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, parent) };
    let mut last = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if !parent_alive(parent_h) || stop_file_exists(out) {
            break;
        }
        let now = Instant::now();
        let secs = now.duration_since(last).as_secs_f32().max(0.1);
        last = now;
        let counts = COUNTS.lock().ok().and_then(|mut g| g.take()).unwrap_or_default();
        let n = counts.get(&foreground_pid()).copied().unwrap_or(0);
        let v = if n > 0 { format!("{:.1}", n as f32 / secs) } else { "-".into() };
        let _ = std::fs::write(out, format!("{} {}", v, unsafe { GetTickCount64() }));
    }
    stop_session(&name);
    let _ = reader.join();
    let _ = std::fs::remove_file(out);
}

fn stop_file_exists(out: &Path) -> bool {
    out.with_file_name("fps.stop").exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_helper_line() {
        assert_eq!(parse("143.2 10000", 10500), Fps::Rate(143.2));
        assert_eq!(parse("- 10000", 10500), Fps::Idle);
        assert_eq!(parse("60.0 10000", 20000), Fps::Off, "устарело — помощник умер");
        assert_eq!(parse("", 0), Fps::Off);
    }
}
