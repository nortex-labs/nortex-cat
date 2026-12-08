//! Мелкие обёртки над WinAPI.

use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "ClaudeCat";

fn reg_dword(subkey: &str, value: &str) -> Option<u32> {
    let (k, v) = (wide(subkey), wide(value));
    let mut data: u32 = 0;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            v.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            &mut data as *mut u32 as _,
            &mut size,
        )
    };
    (r == 0).then_some(data)
}

fn reg_has_value(root: HKEY, subkey: &str, value: &str) -> bool {
    let (k, v) = (wide(subkey), wide(value));
    let mut size = 0u32;
    let r = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_ANY, null_mut(), null_mut(), &mut size) };
    r == 0
}

/// Claude Code передаёт запущенным из него программам служебные переменные
/// (CLAUDECODE, CLAUDE_CODE_CHILD_SESSION, CLAUDE_CODE_SESSION_ID…). Если
/// котик запущен из Claude Code (установка, хук), он унаследовал бы их и
/// передал дальше — и Claude, открытый двойным кликом по котику, считал бы
/// себя дочерней сессией: не сохранял журнал (котик не видит Esc и токены).
/// Командам Claude Code также ставит NO_COLOR=1, TERM, GIT_TERMINAL_PROMPT=0 —
/// с ними Claude, открытый через котика, был бы без цветов (белый значок).
/// Убираем такие переменные, кроме заданных пользователем в настройках Windows.
pub fn scrub_claude_env() {
    const USER_ENV: &str = "Environment";
    const MACHINE_ENV: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment";
    const INHERITED: [&str; 3] = ["NO_COLOR", "TERM", "GIT_TERMINAL_PROMPT"];
    let names: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| {
            let k = k.to_ascii_uppercase();
            // свои настройки котика (CLAUDECAT_DATA_DIR и др.) оставляем
            (k.starts_with("CLAUDE") && !k.starts_with("CLAUDECAT_")) || INHERITED.contains(&k.as_str())
        })
        .collect();
    for name in names {
        let persistent =
            reg_has_value(HKEY_CURRENT_USER, USER_ENV, &name) || reg_has_value(HKEY_LOCAL_MACHINE, MACHINE_ENV, &name);
        if !persistent {
            std::env::remove_var(&name);
        }
    }
}

/// Строковое значение реестра (REG_EXPAND_SZ раскрывается).
fn reg_string(root: HKEY, subkey: &str, value: &str) -> Option<String> {
    let (k, v) = (wide(subkey), wide(value));
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let mut size = 0u32;
    let r = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), flags, null_mut(), null_mut(), &mut size) };
    if r != 0 || size < 2 {
        return None;
    }
    let mut buf = vec![0u16; size as usize / 2 + 1];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(root, k.as_ptr(), v.as_ptr(), flags, null_mut(), buf.as_mut_ptr() as _, &mut size)
    };
    if r != 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Котик живёт с момента входа в Windows, и его PATH — снимок того времени.
/// Программы (в том числе обновление Claude Code) меняют PATH в реестре —
/// перед запуском консоли берём свежий PATH (системный + пользовательский).
pub fn refresh_path() {
    let machine = reg_string(
        HKEY_LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        "Path",
    );
    let user = reg_string(HKEY_CURRENT_USER, "Environment", "Path");
    let fresh: Vec<String> = [machine, user].into_iter().flatten().filter(|s| !s.is_empty()).collect();
    if !fresh.is_empty() {
        std::env::set_var("PATH", fresh.join(";"));
    }
}

/// Светлая ли сейчас панель задач.
pub fn light_taskbar() -> bool {
    reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "SystemUsesLightTheme",
    ) == Some(1)
}

/// Светлая ли тема у программ (окна «Кошкин дом»).
pub fn light_apps() -> bool {
    reg_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    ) != Some(0)
}

pub fn exe_path() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn autostart_enabled() -> bool {
    let (k, v) = (wide(RUN_KEY), wide(RUN_VALUE));
    let mut size = 0u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size)
    };
    r == 0
}

pub fn set_autostart(on: bool) {
    let exe = exe_path();
    set_autostart_for(on.then_some(exe.as_str()));
}

/// Включает автозапуск указанной программы (None — выключает).
pub fn set_autostart_for(exe: Option<&str>) {
    let (k, v) = (wide(RUN_KEY), wide(RUN_VALUE));
    unsafe {
        if let Some(exe) = exe {
            let data = wide(&format!("\"{exe}\""));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                k.as_ptr(),
                v.as_ptr(),
                REG_SZ,
                data.as_ptr() as _,
                (data.len() * 2) as u32,
            );
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr());
        }
    }
}

/// Отдаёт Windows всю память, которую процесс сейчас не использует.
pub fn trim_memory() {
    unsafe {
        SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub fn play_sound(file: &str) {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let path = wide(&format!(r"{dir}\Media\{file}"));
    unsafe {
        PlaySoundW(path.as_ptr(), null_mut(), SND_FILENAME | SND_ASYNC | SND_NODEFAULT);
    }
}

/// Запускает процесс, не передавая ему наши дескрипторы (важно для хука:
/// иначе Claude Code ждал бы, пока закроется унаследованный канал).
pub fn spawn(cmdline: &str, dir: Option<&str>, flags: PROCESS_CREATION_FLAGS) -> bool {
    let mut cmd = wide(cmdline);
    let dir_w = dir.map(wide);
    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        let run = |extra: PROCESS_CREATION_FLAGS, pi: &mut PROCESS_INFORMATION, cmd: &mut Vec<u16>| {
            CreateProcessW(
                null(),
                cmd.as_mut_ptr(),
                null(),
                null(),
                0,
                flags | extra,
                null(),
                dir_w.as_ref().map_or(null(), |d| d.as_ptr()),
                &si,
                pi,
            ) != 0
        };
        let ok = run(CREATE_BREAKAWAY_FROM_JOB, &mut pi, &mut cmd) || run(0, &mut pi, &mut cmd);
        if ok {
            CloseHandle(pi.hProcess);
            CloseHandle(pi.hThread);
        }
        ok
    }
}

// ---------------------------------------------------------------- окно Claude

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::System::Console::{AttachConsole, FreeConsole, GetConsoleWindow};
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Обычное окно, которое видно в Alt+Tab: не скрытое, без владельца, не служебное.
fn is_app_window(h: HWND) -> bool {
    unsafe {
        if h.is_null() || IsWindowVisible(h) == 0 || !GetWindow(h, GW_OWNER).is_null() {
            return false;
        }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        ex & WS_EX_TOOLWINDOW == 0 && GetWindowTextLengthW(h) > 0
    }
}

struct Find {
    pid: u32,
    found: HWND,
}

unsafe extern "system" fn find_proc(h: HWND, lp: LPARAM) -> BOOL {
    let f = &mut *(lp as *mut Find);
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, &mut pid);
    if pid == f.pid && is_app_window(h) {
        f.found = h;
        return 0;
    }
    1
}

fn window_of_pid(pid: u32) -> HWND {
    let mut f = Find { pid, found: null_mut() };
    unsafe { EnumWindows(Some(find_proc), &mut f as *mut Find as LPARAM) };
    f.found
}

/// Процесс Claude Code, который запустил этот хук: ближайший предок
/// claude.exe (или node.exe/bun.exe — у установки через npm). 0 — не нашли.
pub fn claude_pid() -> u32 {
    let procs = processes();
    let mut pid = procs.get(&std::process::id()).map_or(0, |p| p.0);
    for _ in 0..16 {
        let Some((parent, name)) = procs.get(&pid) else { break };
        if is_claude_exe(name) {
            return pid;
        }
        pid = *parent;
    }
    0
}

pub fn is_claude_exe(name: &str) -> bool {
    matches!(name.to_lowercase().as_str(), "claude.exe" | "node.exe" | "bun.exe")
}

/// Имя exe процесса (пусто — процесса нет).
pub fn process_name(pid: u32) -> String {
    processes().remove(&pid).map(|p| p.1).unwrap_or_default()
}

/// Имена exe всех запущенных процессов.
pub fn process_names() -> Vec<String> {
    processes().into_values().map(|p| p.1).collect()
}

/// Все процессы: pid → (родитель, имя exe).
fn processes() -> std::collections::HashMap<u32, (u32, String)> {
    let mut map = std::collections::HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return map;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            map.insert(e.th32ProcessID, (e.th32ParentProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    map
}

/// Напечатать текст в консоль процесса `pid` и нажать Enter — как будто набрали
/// на клавиатуре в его окне. Окно не активируется, фокус не забирается.
/// Переводы строк заменяются пробелами: Enter в Claude Code отправляет запрос.
pub fn type_into_console(pid: u32, text: &str) -> Result<(), String> {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let recs: Vec<_> = flat.encode_utf16().flat_map(|c| [console_key(c, 0, true), console_key(c, 0, false)]).collect();
    console_input(pid, &recs, true)
}

/// Нажать Esc в консоли процесса `pid` (Claude Code: прервать, «Нет» в вопросе).
pub fn esc_into_console(pid: u32) -> Result<(), String> {
    console_input(pid, &[console_key(27, 0x1B, true), console_key(27, 0x1B, false)], false)
}

fn console_key(ch: u16, vk: u16, down: bool) -> windows_sys::Win32::System::Console::INPUT_RECORD {
    use windows_sys::Win32::System::Console::{INPUT_RECORD, KEY_EVENT};
    let mut r: INPUT_RECORD = unsafe { std::mem::zeroed() };
    r.EventType = KEY_EVENT as u16;
    r.Event.KeyEvent.bKeyDown = down as i32;
    r.Event.KeyEvent.wRepeatCount = 1;
    r.Event.KeyEvent.wVirtualKeyCode = vk;
    r.Event.KeyEvent.uChar.UnicodeChar = ch;
    r
}

fn console_input(pid: u32, recs: &[windows_sys::Win32::System::Console::INPUT_RECORD], enter: bool) -> Result<(), String> {
    use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows_sys::Win32::System::Console::WriteConsoleInputW;
    let key = console_key;
    unsafe {
        FreeConsole();
        if AttachConsole(pid) == 0 {
            return Err("терминал не найден — Claude закрыт?".into());
        }
        // пока подключены, Ctrl+C и закрытие окна в том терминале котика не касаются
        unsafe extern "system" fn ignore(_: u32) -> windows_sys::core::BOOL {
            1
        }
        windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(ignore), 1);
        let name = wide("CONIN$");
        let h = CreateFileW(name.as_ptr(), 0xC000_0000, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut());
        if h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            FreeConsole();
            return Err("не открылся ввод терминала".into());
        }
        let mut n = 0u32;
        let mut ok = recs.is_empty() || WriteConsoleInputW(h, recs.as_ptr(), recs.len() as u32, &mut n) != 0;
        // Enter отдельно и чуть позже: иначе Claude примет его за часть вставки
        if enter {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let enter = [key(13, 0x0D, true), key(13, 0x0D, false)];
            ok &= WriteConsoleInputW(h, enter.as_ptr(), 2, &mut n) != 0;
        }
        CloseHandle(h);
        FreeConsole();
        if ok {
            Ok(())
        } else {
            Err("терминал не принял текст".into())
        }
    }
}

/// Родитель каждого процесса (pid → ppid).
fn parents() -> std::collections::HashMap<u32, u32> {
    let mut map = std::collections::HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return map;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            map.insert(e.th32ProcessID, e.th32ParentProcessID);
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    map
}

/// Окно консоли: обычное или, у Windows Terminal, окно терминала — владелец
/// скрытого окна псевдоконсоли.
fn console_host(con: HWND) -> HWND {
    if con.is_null() {
        return null_mut();
    }
    if is_app_window(con) {
        return con;
    }
    let owner = unsafe { GetAncestor(con, GA_ROOTOWNER) };
    if owner != con && is_app_window(owner) {
        owner
    } else {
        null_mut()
    }
}

/// Окно, в котором запущен этот Claude Code (вызывается из хука): консоль,
/// Windows Terminal, VS Code и т.п. Идём вверх по родительским процессам:
/// у каждого ищем своё окно или окно его консоли.
pub fn host_window() -> HWND {
    let own = console_host(unsafe { GetConsoleWindow() });
    if !own.is_null() {
        return own;
    }
    let map = parents();
    let mut pid = map.get(&std::process::id()).copied().unwrap_or(0);
    for _ in 0..16 {
        if pid == 0 || pid == 4 {
            break;
        }
        let h = window_of_pid(pid);
        if !h.is_null() {
            return h;
        }
        // Консоль родителя: подключаемся к ней на миг и смотрим её окно.
        unsafe {
            FreeConsole();
            if AttachConsole(pid) != 0 {
                let h = console_host(GetConsoleWindow());
                FreeConsole();
                if !h.is_null() {
                    return h;
                }
            }
        }
        pid = map.get(&pid).copied().unwrap_or(0);
    }
    null_mut()
}

/// Заголовок окна (для проверки `claudecat.exe where`).
pub fn window_title(h: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Выводит окно на передний план (разворачивает, если свёрнуто).
pub fn focus_window(h: HWND) -> bool {
    unsafe {
        if h.is_null() || IsWindow(h) == 0 {
            return false;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        if SetForegroundWindow(h) == 0 || GetForegroundWindow() != h {
            // Windows не даёт фоновым программам забирать фокус; нажатие Alt снимает запрет.
            keybd_event(VK_MENU as u8, 0, 0, 0);
            SetForegroundWindow(h);
            keybd_event(VK_MENU as u8, 0, KEYEVENTF_KEYUP, 0);
        }
        GetForegroundWindow() == h
    }
}

/// Где лежит Claude Code: PATH или стандартные папки установки.
pub fn find_claude() -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        for name in ["claude.exe", "claude.cmd"] {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    [
        std::path::PathBuf::from(env("USERPROFILE")).join(r".local\bin\claude.exe"),
        std::path::PathBuf::from(env("APPDATA")).join(r"npm\claude.cmd"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    #[test]
    fn scrub_removes_inherited_claude_markers() {
        std::env::set_var("CLAUDE_CODE_CHILD_SESSION", "1");
        std::env::set_var("CLAUDECODE", "1");
        std::env::set_var("SOME_OTHER_VAR_CC", "1");
        std::env::set_var("NO_COLOR", "1");
        std::env::set_var("CLAUDECAT_SCRUB_TEST", "1");
        super::scrub_claude_env();
        assert!(std::env::var_os("CLAUDECAT_SCRUB_TEST").is_some(), "свои переменные котика остаются");
        assert!(std::env::var_os("NO_COLOR").is_none());
        assert!(std::env::var_os("CLAUDE_CODE_CHILD_SESSION").is_none());
        assert!(std::env::var_os("CLAUDECODE").is_none());
        assert!(std::env::var_os("SOME_OTHER_VAR_CC").is_some());
    }
}

/// Окно Windows «Выбор папки» (IFileOpenDialog с FOS_PICKFOLDERS).
/// Возвращает путь или None, если выбор отменили.
pub fn pick_folder(title: &str, ok_label: &str, start: Option<&str>) -> Option<String> {
    pick(title, ok_label, start, None)
}

/// Окно Windows «Открыть»: выбрать файл. `filter` — (подпись, «*.exe;*.lnk»).
/// Ярлык Windows сама превращает в путь программы.
pub fn pick_file(title: &str, ok_label: &str, start: Option<&str>, filter: (&str, &str)) -> Option<String> {
    pick(title, ok_label, start, Some(filter))
}

fn pick(title: &str, ok_label: &str, start: Option<&str>, filter: Option<(&str, &str)>) -> Option<String> {
    use std::ffi::c_void;
    use windows_sys::core::{GUID, HRESULT, PCWSTR, PWSTR};
    use windows_sys::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };

    const CLSID_FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xDC1C5A9C_E88A_4DDE_A5A1_60F82A20AEF7);
    const IID_IFILE_OPEN_DIALOG: GUID = GUID::from_u128(0xD57C7288_D4AD_4768_BE02_9D969532D960);
    const IID_ISHELL_ITEM: GUID = GUID::from_u128(0x43826D1E_E718_42EE_BC55_A1E261C37BFE);
    const FOS_PICKFOLDERS: u32 = 0x20;
    const FOS_FORCEFILESYSTEM: u32 = 0x40;
    const SIGDN_FILESYSPATH: i32 = 0x80058000u32 as i32;

    // Места в таблицах методов COM (IUnknown → IModalWindow → IFileDialog, IShellItem).
    const RELEASE: usize = 2;
    const SHOW: usize = 3;
    const SET_FILE_TYPES: usize = 4;
    const SET_OPTIONS: usize = 9;
    const GET_OPTIONS: usize = 10;
    const SET_FOLDER: usize = 12;
    const SET_TITLE: usize = 17;
    const SET_OK_LABEL: usize = 18;
    const GET_RESULT: usize = 20;
    const GET_DISPLAY_NAME: usize = 5;

    type Release = unsafe extern "system" fn(*mut c_void) -> u32;
    type Show = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
    type SetU32 = unsafe extern "system" fn(*mut c_void, u32) -> HRESULT;
    type GetU32 = unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT;
    type SetPtr = unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT;
    type SetStr = unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT;
    type GetPtr = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
    type GetName = unsafe extern "system" fn(*mut c_void, i32, *mut PWSTR) -> HRESULT;
    type ItemFromPath =
        unsafe extern "system" fn(PCWSTR, *mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;

    unsafe fn method<T: Copy>(obj: *mut c_void, slot: usize) -> T {
        let vtbl = *(obj as *const *const usize);
        std::mem::transmute_copy(&*vtbl.add(slot))
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHCreateItemFromParsingName(path: PCWSTR, bc: *mut c_void, riid: *const GUID, out: *mut *mut c_void) -> HRESULT;
    }

    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut dlg: *mut c_void = null_mut();
        if CoCreateInstance(&CLSID_FILE_OPEN_DIALOG, null_mut(), CLSCTX_INPROC_SERVER, &IID_IFILE_OPEN_DIALOG, &mut dlg) < 0
            || dlg.is_null()
        {
            return None;
        }
        let mut opts = 0u32;
        method::<GetU32>(dlg, GET_OPTIONS)(dlg, &mut opts);
        let folders = if filter.is_none() { FOS_PICKFOLDERS } else { 0 };
        method::<SetU32>(dlg, SET_OPTIONS)(dlg, opts | folders | FOS_FORCEFILESYSTEM);
        if let Some((label, spec)) = filter {
            let (l, sp) = (wide(label), wide(spec));
            let types = [[l.as_ptr(), sp.as_ptr()]];
            type SetTypes = unsafe extern "system" fn(*mut c_void, u32, *const [PCWSTR; 2]) -> HRESULT;
            method::<SetTypes>(dlg, SET_FILE_TYPES)(dlg, 1, types.as_ptr());
        }
        let (t, ok) = (wide(title), wide(ok_label));
        method::<SetStr>(dlg, SET_TITLE)(dlg, t.as_ptr());
        method::<SetStr>(dlg, SET_OK_LABEL)(dlg, ok.as_ptr());
        if let Some(dir) = start.filter(|d| std::path::Path::new(d).is_dir()) {
            let d = wide(dir);
            let mut item: *mut c_void = null_mut();
            let create: ItemFromPath = SHCreateItemFromParsingName;
            if create(d.as_ptr(), null_mut(), &IID_ISHELL_ITEM, &mut item) >= 0 && !item.is_null() {
                method::<SetPtr>(dlg, SET_FOLDER)(dlg, item);
                method::<Release>(item, RELEASE)(item);
            }
        }
        let mut result = None;
        if method::<Show>(dlg, SHOW)(dlg, null_mut()) >= 0 {
            let mut item: *mut c_void = null_mut();
            if method::<GetPtr>(dlg, GET_RESULT)(dlg, &mut item) >= 0 && !item.is_null() {
                let mut name: PWSTR = null_mut();
                if method::<GetName>(item, GET_DISPLAY_NAME)(item, SIGDN_FILESYSPATH, &mut name) >= 0 && !name.is_null() {
                    let len = (0..).take_while(|&i| *name.add(i) != 0).count();
                    result = Some(String::from_utf16_lossy(std::slice::from_raw_parts(name, len)));
                    CoTaskMemFree(name as _);
                }
                method::<Release>(item, RELEASE)(item);
            }
        }
        method::<Release>(dlg, RELEASE)(dlg);
        result
    }
}

/// Короткий путь для подсказки в меню: «D:\…\Games\Cat Game».
pub fn short_path(path: &str, max: usize) -> String {
    let n = path.chars().count();
    if n <= max {
        return path.to_string();
    }
    let is_sep = |c: char| c == '\\' || c == '/';
    let head: String = path.chars().take_while(|&c| !is_sep(c)).collect();
    let keep = max.saturating_sub(head.chars().count() + 3);
    let tail: String = path.chars().skip(n.saturating_sub(keep)).collect();
    // начинаем с целой папки, если граница есть
    let tail = match tail.find(is_sep) {
        Some(i) if i + 1 < tail.len() => &tail[i + 1..],
        _ => &tail[..],
    };
    format!("{head}\\…\\{tail}")
}

#[cfg(test)]
mod path_tests {
    use super::short_path;

    #[test]
    fn short_paths() {
        assert_eq!(short_path(r"D:\Projects\Cat Game", 32), r"D:\Projects\Cat Game");
        assert_eq!(short_path(r"C:\Users\Admin\Documents\Work\Very Long Project", 28), r"C:\…\Work\Very Long Project");
        let s = short_path(r"C:\aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 20);
        assert!(s.starts_with(r"C:\…\") && s.chars().count() <= 20, "{s}");
    }
}

// ---------------------------------------------------------------- поверхность
// Готовая картинка с прозрачностью для слоистого окна (UpdateLayeredWindow).

use crate::canvas::Canvas;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

pub struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
}

impl Surface {
    pub fn new(w: i32, h: i32) -> Option<Surface> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB as _;
            let mut bits: *mut c_void = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp as _);
            Some(Surface { dc, bmp, old, bits: bits as *mut u32, w, h })
        }
    }

    pub fn load(&mut self, c: &Canvas) {
        let n = (self.w * self.h) as usize;
        if c.px.len() == n {
            unsafe { std::ptr::copy_nonoverlapping(c.px.as_ptr(), self.bits, n) };
        }
    }

    pub fn present(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) {
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let pos = POINT { x, y };
        let size = SIZE { cx: self.w, cy: self.h };
        let src = POINT { x: 0, y: 0 };
        unsafe {
            UpdateLayeredWindow(hwnd, null_mut(), &pos, &size, self.dc, &src, 0, &blend, ULW_ALPHA);
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp as _);
            DeleteDC(self.dc);
        }
    }
}

/// Пересоздаёт поверхность, если размер изменился.
pub fn ensure_surface(slot: &mut Option<Surface>, w: i32, h: i32) -> Option<&mut Surface> {
    if slot.as_ref().is_none_or(|s| s.w != w || s.h != h) {
        *slot = Surface::new(w, h);
    }
    slot.as_mut()
}


/// Открывает ссылку или страницу «Параметров» (`ms-settings:sound`).
pub fn open_uri(uri: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let (verb, target) = (wide("open"), wide(uri));
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), target.as_ptr(), null(), null(), 1) };
}
