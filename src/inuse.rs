//! «Файл занят»: Проводник не может удалить, переименовать или перенести
//! файл, потому что его держит программа. Котик замечает окно «Файл уже
//! используется», сам узнаёт, какая программа держит файл (Restart Manager
//! Windows, без прав администратора), и предлагает закрыть её как крестиком
//! (несохранённое она спросит сама) или показать её окно.
//!
//! Как узнаём файл: имя — из текста окна (UI Automation), папку — у окна
//! Проводника, которому принадлежит это окно, или у всех открытых окон
//! Проводника (Shell Windows): в Windows 11 у окна хода операции нет владельца.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::UI::Accessibility::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Кто держит файл.
#[derive(Clone, Debug)]
pub struct Holder {
    pub pid: u32,
    pub name: String,
    /// Есть видимые окна — можно закрыть вежливо и показать.
    pub windowed: bool,
}

#[derive(Clone, Debug)]
pub struct Found {
    /// Окно «Файл уже используется».
    pub dialog: usize,
    pub file: String,
    pub holders: Vec<Holder>,
}

static MAIN: AtomicUsize = AtomicUsize::new(0);
static MSG: AtomicUsize = AtomicUsize::new(0);
/// Окна, про которые уже думали (чтобы не спрашивать дважды).
static SEEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Следить за окнами «Файл уже используется». Звать в потоке с очередью сообщений.
pub fn start(main: usize, msg: u32) {
    MAIN.store(main, Ordering::Relaxed);
    MSG.store(msg as usize, Ordering::Relaxed);
    // Windows 10 — отдельный диалог (DIALOGSTART). Windows 11 — окно хода
    // операции: оно появляется как «Удаление…» и потом меняет заголовок,
    // и одно и то же окно служит следующим операциям (SHOW, NAMECHANGE).
    unsafe {
        for ev in [EVENT_SYSTEM_DIALOGSTART, EVENT_OBJECT_SHOW, EVENT_OBJECT_NAMECHANGE] {
            SetWinEventHook(ev, ev, null_mut(), Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        }
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, _ev: u32, hwnd: HWND, obj: i32, _child: i32, _thread: u32, _time: u32) {
    if hwnd.is_null() || obj != 0 {
        return;
    }
    let Some(in_use) = in_use_dialog(hwnd) else { return };
    if !in_use {
        // окно хода операции занялось другим — в следующий раз снова спросим
        SEEN.lock().unwrap_or_else(|e| e.into_inner()).retain(|&w| w != hwnd as usize);
        return;
    }
    {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        if seen.contains(&(hwnd as usize)) {
            return;
        }
        seen.push(hwnd as usize);
        if seen.len() > 50 {
            seen.remove(0);
        }
    }
    let h = hwnd as usize;
    std::thread::spawn(move || {
        let Some(found) = investigate(h as HWND) else { return };
        crate::mood::note(&format!("файл занят: {} — {}", found.file, found.holders.iter().map(|h| h.name.as_str()).collect::<Vec<_>>().join(", ")));
        let main = MAIN.load(Ordering::Relaxed);
        if main != 0 {
            let b = Box::into_raw(Box::new(found));
            if PostMessageW(main as HWND, MSG.load(Ordering::Relaxed) as u32, 0, b as isize) == 0 {
                drop(Box::from_raw(b));
            }
        }
    });
}

fn window_text(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Окно Проводника «Файл уже используется» / «Папка уже используется» / «File In Use».
/// `None` — не окно Проводника такого вида; `Some(false)` — оно, но про другое.
fn in_use_dialog(h: HWND) -> Option<bool> {
    // сначала дешёвые проверки: событий SHOW и NAMECHANGE в системе много
    let cls = class_of(h);
    if cls != "#32770" && cls != "OperationStatusWindow" {
        return None;
    }
    let matches = title_matches(&window_text(h));
    if !matches && cls == "#32770" {
        return None;
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, &mut pid) };
    if !crate::win::process_name(pid).eq_ignore_ascii_case("explorer.exe") {
        return None;
    }
    Some(matches)
}

pub fn title_matches(t: &str) -> bool {
    let t = t.to_lowercase();
    t.contains("уже используется") || t.contains("in use") || t.contains("используется другой")
}

/// Что за файл и кто его держит.
fn investigate(dialog: HWND) -> Option<Found> {
    unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) };
    // окно рисуется не сразу — даём ему секунду
    let mut texts = Vec::new();
    for _ in 0..6 {
        std::thread::sleep(std::time::Duration::from_millis(250));
        texts = uia_texts(dialog);
        if texts.len() > 3 {
            break;
        }
    }
    let owner = unsafe { GetWindow(dialog, GW_OWNER) };
    let mut dirs = explorer_folders(owner);
    // с рабочего стола — окно принадлежит рабочему столу
    for k in ["USERPROFILE", "PUBLIC"] {
        if let Ok(p) = std::env::var(k) {
            dirs.push(format!("{p}\\Desktop"));
        }
    }
    let paths = candidates(&texts, &dirs);
    unsafe { CoUninitialize() };
    if paths.is_empty() {
        return None;
    }
    for p in &paths {
        let files = files_to_check(p);
        let holders = holders(&files);
        if !holders.is_empty() {
            return Some(Found { dialog: dialog as usize, file: p.clone(), holders });
        }
    }
    None
}

/// Пути из текста окна: имя + папка Проводника. Расширение могут не показывать — ищем и без него.
pub fn candidates(texts: &[String], dirs: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        let entries: Vec<(String, String)> = rd
            .flatten()
            .map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let stem = std::path::Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                (name, stem)
            })
            .collect();
        for t in texts {
            let t = t.trim();
            if t.is_empty() || t.len() > 260 {
                continue;
            }
            for (name, stem) in &entries {
                if name.eq_ignore_ascii_case(t) || (stem.eq_ignore_ascii_case(t) && !stem.is_empty()) {
                    let p = format!("{}\\{}", d.trim_end_matches('\\'), name);
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

/// Файл — он сам; папка — файлы в ней (не больше 3000).
fn files_to_check(p: &str) -> Vec<String> {
    let path = std::path::Path::new(p);
    if !path.is_dir() {
        return vec![p.to_string()];
    }
    let mut out = Vec::new();
    let mut stack = vec![path.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if out.len() >= 3000 {
                return out;
            }
            let ep = e.path();
            if ep.is_dir() {
                stack.push(ep);
            } else {
                out.push(ep.to_string_lossy().into_owned());
            }
        }
    }
    out
}

/// Кто держит эти файлы (Restart Manager).
pub fn holders(files: &[String]) -> Vec<Holder> {
    use windows_sys::Win32::System::RestartManager::*;
    if files.is_empty() {
        return Vec::new();
    }
    let wide: Vec<Vec<u16>> = files.iter().map(|f| crate::win::wide(f)).collect();
    let ptrs: Vec<*const u16> = wide.iter().map(|w| w.as_ptr()).collect();
    let mut out: Vec<Holder> = Vec::new();
    unsafe {
        let mut session = 0u32;
        let mut key = [0u16; 64];
        if RmStartSession(&mut session, 0, key.as_mut_ptr()) != 0 {
            return out;
        }
        if RmRegisterResources(session, ptrs.len() as u32, ptrs.as_ptr(), 0, null(), 0, null()) == 0 {
            let mut need = 0u32;
            let mut n = 16u32;
            let mut list: Vec<RM_PROCESS_INFO> = vec![std::mem::zeroed(); n as usize];
            let mut reasons = 0u32;
            let mut r = RmGetList(session, &mut need, &mut n, list.as_mut_ptr(), &mut reasons);
            if r == ERROR_MORE_DATA {
                n = need;
                list = vec![std::mem::zeroed(); n as usize];
                r = RmGetList(session, &mut need, &mut n, list.as_mut_ptr(), &mut reasons);
            }
            if r == 0 {
                for i in list.iter().take(n as usize) {
                    let pid = i.Process.dwProcessId;
                    if pid == std::process::id() || out.iter().any(|h| h.pid == pid) {
                        continue;
                    }
                    let app = String::from_utf16_lossy(&i.strAppName[..i.strAppName.iter().position(|&c| c == 0).unwrap_or(0)]);
                    let exe = crate::win::process_name(pid);
                    let name = if !app.trim().is_empty() { app } else { exe.trim_end_matches(".exe").to_string() };
                    out.push(Holder { pid, name, windowed: !windows_of(pid).is_empty() });
                }
            }
        }
        RmEndSession(session);
    }
    out
}

/// Видимые окна верхнего уровня процесса.
pub fn windows_of(pid: u32) -> Vec<HWND> {
    struct Ctx {
        pid: u32,
        out: Vec<HWND>,
    }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> windows_sys::core::BOOL {
        let c = &mut *(lp as *mut Ctx);
        let mut p = 0u32;
        GetWindowThreadProcessId(h, &mut p);
        if p == c.pid && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() && GetWindowTextLengthW(h) > 0 {
            c.out.push(h);
        }
        1
    }
    let mut c = Ctx { pid, out: Vec::new() };
    unsafe { EnumWindows(Some(each), &mut c as *mut Ctx as LPARAM) };
    c.out
}

/// Закрыть программу вежливо, как крестиком: несохранённое она спросит сама.
pub fn close_politely(pid: u32) -> bool {
    let ws = windows_of(pid);
    for h in &ws {
        unsafe { PostMessageW(*h, WM_CLOSE, 0, 0) };
    }
    !ws.is_empty()
}

/// Показать окно программы.
pub fn show_window(pid: u32) {
    if let Some(h) = windows_of(pid).first() {
        unsafe {
            if IsIconic(*h) != 0 {
                ShowWindow(*h, SW_RESTORE);
            }
            SetForegroundWindow(*h);
        }
    }
}

/// Программа ещё жива.
pub fn alive(pid: u32) -> bool {
    use windows_sys::Win32::System::Threading::*;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut code = 0u32;
        let ok = GetExitCodeProcess(h, &mut code) != 0 && code == 259; // STILL_ACTIVE
        CloseHandle(h);
        ok
    }
}

// ---------------------------------------------------------------- COM: тексты окна и папки Проводника

unsafe fn method<T: Copy>(obj: *mut c_void, slot: usize) -> T {
    let vtbl = *(obj as *const *const usize);
    std::mem::transmute_copy(&*vtbl.add(slot))
}

unsafe fn release(obj: *mut c_void) {
    if !obj.is_null() {
        type R = unsafe extern "system" fn(*mut c_void) -> u32;
        method::<R>(obj, 2)(obj);
    }
}

unsafe fn bstr(b: windows_sys::core::BSTR) -> String {
    if b.is_null() {
        return String::new();
    }
    let n = (0..).take_while(|&i| *b.add(i) != 0).count();
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(b, n));
    SysFreeString(b);
    s
}

const CLSID_CUIAUTOMATION: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0xff48dba4_60ef_4201_aa87_54103eef594e);
const IID_IUIAUTOMATION: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x30cbe57d_d9d0_452a_ab13_7ac5ac4825ee);

/// Все надписи окна (имена элементов UI Automation).
fn uia_texts(h: HWND) -> Vec<String> {
    type FromHandle = unsafe extern "system" fn(*mut c_void, HWND, *mut *mut c_void) -> i32;
    type TrueCond = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32;
    type FindAll = unsafe extern "system" fn(*mut c_void, i32, *mut c_void, *mut *mut c_void) -> i32;
    type Len = unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;
    type Get = unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> i32;
    type Name = unsafe extern "system" fn(*mut c_void, *mut windows_sys::core::BSTR) -> i32;
    let mut out = vec![window_text(h)];
    unsafe {
        let mut ua: *mut c_void = null_mut();
        if CoCreateInstance(&CLSID_CUIAUTOMATION, null_mut(), CLSCTX_INPROC_SERVER, &IID_IUIAUTOMATION, &mut ua) < 0 || ua.is_null() {
            return out;
        }
        let mut el: *mut c_void = null_mut();
        let mut cond: *mut c_void = null_mut();
        let mut arr: *mut c_void = null_mut();
        if method::<FromHandle>(ua, 6)(ua, h, &mut el) >= 0
            && !el.is_null()
            && method::<TrueCond>(ua, 21)(ua, &mut cond) >= 0
            && method::<FindAll>(el, 6)(el, 4 /* TreeScope_Descendants */, cond, &mut arr) >= 0
            && !arr.is_null()
        {
            let mut n = 0i32;
            method::<Len>(arr, 3)(arr, &mut n);
            for i in 0..n.min(200) {
                let mut e: *mut c_void = null_mut();
                if method::<Get>(arr, 4)(arr, i, &mut e) >= 0 && !e.is_null() {
                    let mut b: windows_sys::core::BSTR = null_mut();
                    if method::<Name>(e, 23)(e, &mut b) >= 0 {
                        let s = bstr(b);
                        // в тексте бывает «Имя: отчёт.docx» и переносы строк
                        for part in s.split(['\n', '\r']) {
                            let part = part.trim();
                            if !part.is_empty() {
                                out.push(part.to_string());
                                if let Some((_, v)) = part.split_once(": ") {
                                    out.push(v.trim().to_string());
                                }
                            }
                        }
                    }
                    release(e);
                }
            }
        }
        release(arr);
        release(cond);
        release(el);
        release(ua);
    }
    out
}

const CLSID_SHELL_WINDOWS: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x9ba05972_f6a8_11cf_a442_00a0c90a8f39);
const IID_ISHELL_WINDOWS: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x85cb6900_4d95_11cf_960c_0080c7f4ee85);
const IID_IWEB_BROWSER2: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0xd30c1661_cdaf_11d0_8a3e_00c04fc9e26e);

/// Папки открытых окон Проводника; сначала — того, чьё это окно.
fn explorer_folders(owner: HWND) -> Vec<String> {
    type Count = unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;
    type Item = unsafe extern "system" fn(*mut c_void, *const [u64; 3], *mut *mut c_void) -> i32;
    type Qi = unsafe extern "system" fn(*mut c_void, *const windows_sys::core::GUID, *mut *mut c_void) -> i32;
    type Url = unsafe extern "system" fn(*mut c_void, *mut windows_sys::core::BSTR) -> i32;
    type Hwnd = unsafe extern "system" fn(*mut c_void, *mut isize) -> i32;
    let (mut mine, mut other) = (Vec::new(), Vec::new());
    unsafe {
        let mut sw: *mut c_void = null_mut();
        if CoCreateInstance(&CLSID_SHELL_WINDOWS, null_mut(), CLSCTX_ALL, &IID_ISHELL_WINDOWS, &mut sw) < 0 || sw.is_null() {
            return mine;
        }
        let mut n = 0i32;
        method::<Count>(sw, 7)(sw, &mut n);
        for i in 0..n.min(64) {
            // VARIANT: VT_I4 (3), значение — с 8-го байта
            let var: [u64; 3] = [3, i as u64, 0];
            let mut disp: *mut c_void = null_mut();
            if method::<Item>(sw, 8)(sw, &var, &mut disp) < 0 || disp.is_null() {
                continue;
            }
            let mut wb: *mut c_void = null_mut();
            if method::<Qi>(disp, 0)(disp, &IID_IWEB_BROWSER2, &mut wb) >= 0 && !wb.is_null() {
                let mut b: windows_sys::core::BSTR = null_mut();
                let mut hw = 0isize;
                method::<Hwnd>(wb, 37)(wb, &mut hw);
                if method::<Url>(wb, 30)(wb, &mut b) >= 0 {
                    if let Some(p) = url_to_path(&bstr(b)) {
                        if hw as HWND == owner && !owner.is_null() {
                            mine.push(p);
                        } else {
                            other.push(p);
                        }
                    }
                }
                release(wb);
            }
            release(disp);
        }
        release(sw);
    }
    mine.extend(other);
    mine
}

/// «file:///C:/Users/Me/My%20Docs» → «C:\Users\Me\My Docs».
pub fn url_to_path(url: &str) -> Option<String> {
    let rest = url.strip_prefix("file:///").map(str::to_string).or_else(|| url.strip_prefix("file://").map(|r| format!("//{r}")))?;
    let mut bytes = Vec::new();
    let b = rest.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&rest[i + 1..i + 3], 16) {
                bytes.push(v);
                i += 3;
                continue;
            }
        }
        bytes.push(b[i]);
        i += 1;
    }
    Some(String::from_utf8_lossy(&bytes).replace('/', "\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_and_titles() {
        assert_eq!(url_to_path("file:///C:/Users/Me/My%20Docs").as_deref(), Some(r"C:\Users\Me\My Docs"));
        assert_eq!(url_to_path("file:///C:/%D0%9A%D0%BE%D1%82").as_deref(), Some(r"C:\Кот"));
        assert_eq!(url_to_path("file://server/share/a").as_deref(), Some(r"\\server\share\a"));
        assert_eq!(url_to_path("::{20D04FE0}"), None);
        assert!(title_matches("Файл уже используется"));
        assert!(title_matches("Папка уже используется"));
        assert!(title_matches("File In Use"));
        assert!(!title_matches("Свойства: отчёт.docx"));
    }

    #[test]
    fn finds_held_file_and_holder() {
        let dir = std::env::temp_dir().join("claudecat_inuse_test");
        let _ = std::fs::create_dir_all(&dir);
        let f = dir.join("отчёт.docx");
        std::fs::write(&f, b"x").unwrap();
        // имя без расширения (расширения скрыты) — тоже находим
        let c = candidates(&["Что-то ещё".into(), "отчёт".into()], &[dir.to_string_lossy().into_owned()]);
        assert_eq!(c, vec![f.to_string_lossy().into_owned()]);
        // держим файл сами — Restart Manager нас видит, но себя котик не показывает
        let _keep = std::fs::OpenOptions::new().read(true).open(&f).unwrap();
        assert!(holders(&c).is_empty());
        drop(_keep);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
