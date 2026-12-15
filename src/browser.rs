//! Нейросети в браузере: ChatGPT, Claude.ai, Gemini.
//!
//! Расширение Nortex Cat (папка `browser/` в исходниках, встроено в exe)
//! смотрит на вкладках, пишет ли нейросеть ответ, и передаёт это котику через
//! native messaging: браузер сам запускает `claudecat.exe` и пишет ему в stdin
//! сообщения «длина (4 байта) + JSON». Котик-посредник переводит их в события,
//! как от хуков, и отдаёт работающему котику. Портов и прав администратора не нужно:
//! связь прописывается в HKCU.
//!
//! Для проверки без настоящего реестра и папок: CLAUDECAT_BROWSER_ROOT —
//! ветка HKCU вместо Software (например, Software\ClaudeCatBrowserTest),
//! CLAUDECAT_INSTALL_DIR — папка вместо %LOCALAPPDATA%\ClaudeCat.

use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const HOST: &str = "com.nortexlabs.cat";
/// Постоянный адрес расширения в Chrome и Edge (из ключа в manifest.json).
pub const CHROME_ID: &str = "lmpgoaghlnmncaekdbhonamekoiefmdm";
/// Адрес расширения в Firefox.
pub const GECKO_ID: &str = "cat@nortex-labs.github.io";

/// Файлы расширения: (путь, содержимое).
const FILES: &[(&str, &[u8])] = &[
    ("manifest.json", include_bytes!("../browser/manifest.json")),
    ("background.js", include_bytes!("../browser/background.js")),
    ("content.js", include_bytes!("../browser/content.js")),
    ("music.js", include_bytes!("../browser/music.js")),
    ("icons/cat16.png", include_bytes!("../browser/icons/cat16.png")),
    ("icons/cat32.png", include_bytes!("../browser/icons/cat32.png")),
    ("icons/cat48.png", include_bytes!("../browser/icons/cat48.png")),
    ("icons/cat128.png", include_bytes!("../browser/icons/cat128.png")),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Browser {
    Chrome,
    Edge,
    Firefox,
}

pub const ALL: [Browser; 3] = [Browser::Firefox, Browser::Chrome, Browser::Edge];

impl Browser {
    pub fn code(self) -> &'static str {
        match self {
            Browser::Chrome => "chrome",
            Browser::Edge => "edge",
            Browser::Firefox => "firefox",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Browser::Chrome => "Google Chrome",
            Browser::Edge => "Microsoft Edge",
            Browser::Firefox => "Firefox",
        }
    }

    pub fn from_code(s: &str) -> Option<Browser> {
        ALL.into_iter().find(|b| b.code() == s)
    }

    /// Где лежит браузер (None — не установлен).
    pub fn exe(self) -> Option<PathBuf> {
        let env = |k: &str| std::env::var(k).unwrap_or_default();
        let list: Vec<PathBuf> = match self {
            Browser::Chrome => vec![
                PathBuf::from(env("ProgramFiles")).join(r"Google\Chrome\Application\chrome.exe"),
                PathBuf::from(env("ProgramFiles(x86)")).join(r"Google\Chrome\Application\chrome.exe"),
                PathBuf::from(env("LOCALAPPDATA")).join(r"Google\Chrome\Application\chrome.exe"),
            ],
            Browser::Edge => vec![
                PathBuf::from(env("ProgramFiles(x86)")).join(r"Microsoft\Edge\Application\msedge.exe"),
                PathBuf::from(env("ProgramFiles")).join(r"Microsoft\Edge\Application\msedge.exe"),
            ],
            Browser::Firefox => vec![
                PathBuf::from(env("ProgramFiles")).join(r"Mozilla Firefox\firefox.exe"),
                PathBuf::from(env("ProgramFiles(x86)")).join(r"Mozilla Firefox\firefox.exe"),
                PathBuf::from(env("LOCALAPPDATA")).join(r"Mozilla Firefox\firefox.exe"),
            ],
        };
        list.into_iter().find(|p| p.is_file())
    }

    /// Ветка реестра, где браузер ищет посредников native messaging.
    fn reg_key(self) -> String {
        let root = std::env::var("CLAUDECAT_BROWSER_ROOT").unwrap_or_else(|_| "Software".into());
        let vendor = match self {
            Browser::Chrome => r"Google\Chrome",
            Browser::Edge => r"Microsoft\Edge",
            Browser::Firefox => "Mozilla",
        };
        format!(r"{root}\{vendor}\NativeMessagingHosts\{HOST}")
    }

    fn manifest_file(self) -> PathBuf {
        let name = if self == Browser::Firefox { "firefox.json" } else { "chromium.json" };
        crate::install::install_dir().join("browser").join(name)
    }
}

/// Папка с расширением для «Загрузить распакованное» (Chrome, Edge) и временной загрузки (Firefox).
pub fn extension_dir() -> PathBuf {
    crate::install::install_dir().join("browser").join("extension")
}

/// Подписанное Mozilla расширение для Firefox: кладётся в exe при сборке, если есть
/// browser/nortex-cat.xpi (его делает browser/sign-firefox.ps1).
#[cfg(signed_xpi)]
const XPI: Option<&[u8]> = Some(include_bytes!("../browser/nortex-cat.xpi"));
#[cfg(not(signed_xpi))]
const XPI: Option<&[u8]> = None;

/// Подписанное расширение для Firefox (если есть): ставится одной кнопкой «Добавить».
pub fn signed_xpi() -> Option<PathBuf> {
    let p = crate::install::install_dir().join("browser").join("nortex-cat.xpi");
    p.is_file().then_some(p)
}

/// Кладёт расширение в папку котика и прописывает связь для всех браузеров.
/// Повторный вызов просто обновляет файлы (после переустановки котика путь мог смениться).
pub fn prepare() -> Result<(), String> {
    let dir = extension_dir();
    for (name, bytes) in FILES {
        let p = dir.join(name);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("Не получилось создать {}: {e}", d.display()))?;
        }
        if std::fs::read(&p).ok().as_deref() != Some(*bytes) {
            std::fs::write(&p, bytes).map_err(|e| format!("Не получилось записать {}: {e}", p.display()))?;
        }
    }
    if let Some(xpi) = XPI {
        let p = crate::install::install_dir().join("browser").join("nortex-cat.xpi");
        if std::fs::read(&p).ok().as_deref() != Some(xpi) {
            std::fs::write(&p, xpi).map_err(|e| format!("Не получилось записать {}: {e}", p.display()))?;
        }
    }
    let installed = crate::install::install_dir().join("claudecat.exe");
    let exe = if installed.is_file() { installed } else { std::env::current_exe().map_err(|e| e.to_string())? };
    for b in ALL {
        let m = host_manifest(b, &exe);
        let path = b.manifest_file();
        std::fs::write(&path, serde_json::to_string_pretty(&m).unwrap_or_default()).map_err(|e| format!("Не получилось записать {}: {e}", path.display()))?;
        reg_set_default(&b.reg_key(), &path.to_string_lossy())?;
    }
    Ok(())
}

pub fn host_manifest(b: Browser, exe: &Path) -> Value {
    let mut m = json!({
        "name": HOST,
        "description": "Nortex Cat",
        "path": exe.to_string_lossy(),
        "type": "stdio",
    });
    if b == Browser::Firefox {
        m["allowed_extensions"] = json!([GECKO_ID]);
    } else {
        m["allowed_origins"] = json!([format!("chrome-extension://{CHROME_ID}/")]);
    }
    m
}

/// Связь с браузером прописана.
pub fn registered(b: Browser) -> bool {
    reg_get_default(&b.reg_key()).is_some_and(|p| Path::new(&p).is_file())
}

/// Убрать связь со всеми браузерами (расширение в браузере удаляется там же, в браузере).
pub fn unregister() {
    for b in ALL {
        let k = crate::win::wide(&b.reg_key());
        unsafe { windows_sys::Win32::System::Registry::RegDeleteKeyW(windows_sys::Win32::System::Registry::HKEY_CURRENT_USER, k.as_ptr()) };
    }
}

fn reg_set_default(key: &str, value: &str) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::*;
    let (k, v) = (crate::win::wide(key), crate::win::wide(value));
    let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), std::ptr::null(), REG_SZ, v.as_ptr() as _, (v.len() * 2) as u32) };
    if r == 0 {
        Ok(())
    } else {
        Err(format!("Не получилось записать в реестр {key} (код {r})"))
    }
}

fn reg_get_default(key: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::*;
    let k = crate::win::wide(key);
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as _, &mut size) };
    if r != 0 {
        return None;
    }
    let n = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
}

/// Из этого браузера расширение уже отзывалось (запоминается в browsers.txt).
pub fn seen(b: Browser) -> bool {
    std::fs::read_to_string(crate::config::data_dir().join("browsers.txt")).is_ok_and(|t| t.lines().any(|l| l == b.code()))
}

/// Расширение отозвалось. Возвращает true, если из этого браузера — впервые.
pub fn mark_seen(code: &str) -> bool {
    let Some(b) = Browser::from_code(code) else { return false };
    if seen(b) {
        return false;
    }
    let path = crate::config::data_dir().join("browsers.txt");
    let mut t = std::fs::read_to_string(&path).unwrap_or_default();
    t.push_str(b.code());
    t.push('\n');
    let _ = std::fs::create_dir_all(crate::config::data_dir());
    let _ = std::fs::write(path, t);
    true
}

// ---------------------------------------------------------------- установка по шагам

/// Что показать человеку, пока он ставит расширение.
pub struct Guide {
    pub steps: Vec<String>,
    /// Что скопировано в буфер обмена.
    pub copied: String,
}

/// Готовит всё и открывает браузер на нужной странице. Дальше — шаги на экране.
pub fn start_install(b: Browser) -> Result<Guide, String> {
    prepare()?;
    let exe = b.exe().ok_or_else(|| format!("{} не найден на этом компьютере.", b.title()))?;
    let g = guide(b, signed_xpi().is_some());
    if !g.copied.is_empty() {
        crate::switcher::clipboard_set(&g.copied);
    }
    let page = match (b, signed_xpi()) {
        (Browser::Firefox, Some(xpi)) => format!("\"{}\"", xpi.display()),
        (Browser::Firefox, None) => "about:debugging#/runtime/this-firefox".into(),
        (Browser::Edge, _) => "edge://extensions".into(),
        (Browser::Chrome, _) => "chrome://extensions".into(),
    };
    crate::win::spawn(&format!("\"{}\" {page}", exe.display()), None, 0);
    Ok(g)
}

/// Шаги установки (без действий — для экрана и предпросмотра).
pub fn guide(b: Browser, signed: bool) -> Guide {
    let refresh = "Обнови открытые вкладки ChatGPT, Claude и Gemini — котик скажет «Расширение работает».".to_string();
    match b {
        Browser::Firefox if signed => Guide { steps: vec!["Firefox спросит «Добавить Nortex Cat?» — нажми «Добавить».".into(), refresh], copied: String::new() },
        Browser::Firefox => Guide {
            steps: vec![
                "В открывшейся вкладке Firefox нажми «Загрузить временное дополнение…».".into(),
                "В окне выбора файла нажми Ctrl+V — путь уже скопирован — и «Открыть».".into(),
                refresh,
                "Пока расширение не подписано Mozilla, Firefox забудет его после перезапуска — тогда просто повтори.".into(),
            ],
            copied: extension_dir().join("manifest.json").display().to_string(),
        },
        Browser::Chrome | Browser::Edge => {
            let dev = if b == Browser::Edge { "слева внизу включи «Режим разработчика»" } else { "справа вверху включи «Режим разработчика»" };
            Guide {
                steps: vec![
                    format!("На странице расширений {dev}."),
                    "Нажми «Загрузить распакованное расширение».".into(),
                    "В окне выбора папки нажми Ctrl+V — путь уже скопирован — и «Выбор папки».".into(),
                    refresh,
                ],
                copied: extension_dir().display().to_string(),
            }
        }
    }
}

// ---------------------------------------------------------------- посредник

/// Запуск браузером: Chrome и Edge передают адрес расширения
/// («chrome-extension://…/»), Firefox — путь к манифесту и id расширения.
pub fn is_host_launch(args: &[String]) -> bool {
    args.get(1).is_some_and(|a| a.starts_with("chrome-extension://")) || args.get(2).is_some_and(|a| a == GECKO_ID)
}

/// Сообщение расширения → событие для котика. None — ничего не слать.
pub fn to_event(m: &Value) -> Option<Value> {
    let browser = m["browser"].as_str().unwrap_or("browser");
    let tab = m["tab"].as_i64().unwrap_or(0);
    let session = format!("web:{browser}:{tab}");
    match m["kind"].as_str()? {
        "hello" => Some(json!({"e": "__browser", "b": browser})),
        // что играет на музыкальном сайте — для Плеера
        "music" => {
            let s = |k: &str, n: usize| m[k].as_str().unwrap_or("").chars().take(n).collect::<String>();
            let art = s("art", 1000);
            let art = if art.starts_with("https://") { art } else { String::new() };
            let mut ev = json!({"e": "__music", "t": s("t", 200), "a": s("a", 200), "al": s("al", 200), "art": art, "pl": m["pl"].as_bool().unwrap_or(false), "b": browser, "tab": tab});
            // время, громкость на сайте и лайк — если страница их отдала
            for k in ["p", "d", "v"] {
                if let Some(x) = m[k].as_f64().filter(|x| x.is_finite() && *x >= 0.0) {
                    ev[k] = json!(x);
                }
            }
            if let Some(l) = m["lk"].as_bool() {
                ev["lk"] = json!(l);
            }
            Some(ev)
        }
        "closed" => Some(json!({"e": "SessionEnd", "s": session})),
        "state" => {
            let site = m["site"].as_str()?;
            let ag = match site {
                "chatgpt" => "chatgpt",
                "claude" => "claude_web",
                "gemini" => "gemini_web",
                _ => return None,
            };
            let title = m["title"].as_str().unwrap_or("").chars().take(60).collect::<String>();
            let e = if m["generating"].as_bool()? { "UserPromptSubmit" } else { "Stop" };
            Some(json!({"e": e, "s": session, "c": title, "tp": "", "ag": ag, "b": browser}))
        }
        _ => None,
    }
}

/// Браузер этого посредника (узнаём из первых сообщений расширения).
static MY_BROWSER: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static OUT: std::sync::Mutex<()> = std::sync::Mutex::new(());
const HOST_CLASS: &str = "NortexCatHost";

/// Сообщение расширению: «длина (4 байта) + JSON» в stdout.
fn to_extension(v: &Value) {
    use std::io::Write;
    let _g = OUT.lock();
    let b = v.to_string();
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(&(b.len() as u32).to_le_bytes()).and_then(|_| out.write_all(b.as_bytes())).and_then(|_| out.flush());
}

/// Команда странице с музыкой (котик → посредник этого браузера → расширение → вкладка):
/// `seek` (секунды), `vol` (0..1), `like`.
pub fn command(browser: &str, tab: i64, cmd: &str, v: f64) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, HWND_MESSAGE};
    let msg = json!({"kind": "cmd", "b": browser, "tab": tab, "cmd": cmd, "v": v}).to_string();
    let cls = crate::win::wide(HOST_CLASS);
    let mut prev = std::ptr::null_mut();
    for _ in 0..16 {
        let h = unsafe { FindWindowExW(HWND_MESSAGE, prev, cls.as_ptr(), std::ptr::null()) };
        if h.is_null() {
            break;
        }
        crate::hook::send(h, &msg);
        prev = h;
    }
}

unsafe extern "system" fn host_proc(hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, wp: usize, lp: isize) -> isize {
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if msg == WM_COPYDATA && lp != 0 {
        let cds = &*(lp as *const COPYDATASTRUCT);
        let bytes = std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
        if let Ok(v) = serde_json::from_slice::<Value>(bytes) {
            let mine = MY_BROWSER.lock().map(|b| b.clone()).unwrap_or_default();
            if v["kind"] == "cmd" && v["b"].as_str() == Some(mine.as_str()) {
                to_extension(&v);
            }
        }
        return 1;
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Окно для команд от котика (только сообщения, на экране его нет).
fn host_window() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let cls = crate::win::wide(HOST_CLASS);
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(host_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls.as_ptr(),
        };
        RegisterClassW(&wc);
        CreateWindowExW(0, cls.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), hinst, std::ptr::null());
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            DispatchMessageW(&m);
        }
    }
}

/// Посредник: читает расширение (stdin) и ждёт команд котика (окно).
/// Браузер закрыл связь — выходим.
pub fn run_host() {
    std::thread::spawn(|| {
        read_host();
        std::process::exit(0);
    });
    host_window();
}

/// Читает сообщения из stdin, пока браузер не закроет связь.
fn read_host() {
    let mut stdin = std::io::stdin().lock();
    let echo = std::env::var_os("CLAUDECAT_HOST_ECHO").is_some();
    loop {
        let mut len = [0u8; 4];
        if stdin.read_exact(&mut len).is_err() {
            return;
        }
        let n = u32::from_le_bytes(len) as usize;
        if n > 1 << 20 {
            return;
        }
        let mut buf = vec![0u8; n];
        if stdin.read_exact(&mut buf).is_err() {
            return;
        }
        let Ok(m) = serde_json::from_slice::<Value>(&buf) else { continue };
        if let Some(b) = m["browser"].as_str() {
            if let Ok(mut my) = MY_BROWSER.lock() {
                if my.as_str() != b {
                    *my = b.to_string();
                }
            }
        }
        let Some(ev) = to_event(&m) else { continue };
        // проверка без котика: события — строками в stdout
        if echo {
            use std::io::Write;
            let mut out = std::io::stdout();
            let _ = writeln!(out, "{ev}").and_then(|_| out.flush());
            continue;
        }
        // котик не запущен — некому показывать, браузер работает дальше
        let hwnd = crate::hook::find_widget();
        if !hwnd.is_null() {
            crate::hook::send(hwnd, &ev.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_become_events() {
        let st = to_event(&json!({"kind": "state", "site": "chatgpt", "generating": true, "title": "Рецепт борща", "tab": 12, "browser": "firefox"})).unwrap();
        assert_eq!((st["e"].as_str(), st["s"].as_str(), st["c"].as_str(), st["ag"].as_str()), (Some("UserPromptSubmit"), Some("web:firefox:12"), Some("Рецепт борща"), Some("chatgpt")));
        let done = to_event(&json!({"kind": "state", "site": "claude", "generating": false, "tab": 3, "browser": "chrome"})).unwrap();
        assert_eq!((done["e"].as_str(), done["ag"].as_str()), (Some("Stop"), Some("claude_web")));
        assert_eq!(to_event(&json!({"kind": "closed", "tab": 3, "browser": "chrome"})).unwrap()["e"], "SessionEnd");
        assert_eq!(to_event(&json!({"kind": "hello", "browser": "edge"})).unwrap()["b"], "edge");
        assert!(to_event(&json!({"kind": "state", "site": "evil", "generating": true})).is_none());
        let mu = to_event(&json!({"kind": "music", "t": "Хочешь?", "a": "Земфира", "art": "http://x/1.jpg", "pl": true, "tab": 7, "browser": "chrome"})).unwrap();
        assert_eq!((mu["e"].as_str(), mu["t"].as_str(), mu["art"].as_str(), mu["pl"].as_bool(), mu["tab"].as_i64()), (Some("__music"), Some("Хочешь?"), Some(""), Some(true), Some(7)));
        assert!(mu.get("p").is_none() && mu.get("lk").is_none(), "нет времени и лайка — не придумываем");
        let mu = to_event(&json!({"kind": "music", "t": "Хочешь?", "pl": true, "tab": 7, "browser": "chrome", "p": 61.5, "d": 200.0, "v": 0.5, "lk": false})).unwrap();
        assert_eq!((mu["p"].as_f64(), mu["d"].as_f64(), mu["v"].as_f64(), mu["lk"].as_bool()), (Some(61.5), Some(200.0), Some(0.5), Some(false)));
    }

    #[test]
    fn launched_by_browser() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(is_host_launch(&a(&["cat.exe", "chrome-extension://lmpgoaghlnmncaekdbhonamekoiefmdm/", "--parent-window=0"])));
        assert!(is_host_launch(&a(&["cat.exe", r"C:\x\firefox.json", GECKO_ID])));
        assert!(!is_host_launch(&a(&["cat.exe", "home"])));
    }

    #[test]
    fn manifests_and_registry_in_test_branch() {
        let exe = Path::new(r"C:\Users\U\AppData\Local\ClaudeCat\claudecat.exe");
        assert_eq!(host_manifest(Browser::Firefox, exe)["allowed_extensions"][0], GECKO_ID);
        assert_eq!(host_manifest(Browser::Edge, exe)["allowed_origins"][0], format!("chrome-extension://{CHROME_ID}/"));
        // манифест расширения и встроенный id совпадают с файлами расширения
        let m: Value = serde_json::from_slice(FILES[0].1).unwrap();
        assert_eq!(m["browser_specific_settings"]["gecko"]["id"], GECKO_ID);
        assert!(m["content_scripts"][0]["matches"].as_array().unwrap().len() == 3);

        let dir = std::env::temp_dir().join(format!("claudecat_browser_{}", std::process::id()));
        std::env::set_var("CLAUDECAT_INSTALL_DIR", &dir);
        std::env::set_var("CLAUDECAT_BROWSER_ROOT", r"Software\ClaudeCatBrowserTest");
        prepare().unwrap();
        assert!(extension_dir().join("icons/cat128.png").is_file());
        assert!(ALL.into_iter().all(registered));
        unregister();
        assert!(!registered(Browser::Chrome));
        let k = crate::win::wide(r"Software\ClaudeCatBrowserTest");
        unsafe { windows_sys::Win32::System::Registry::RegDeleteTreeW(windows_sys::Win32::System::Registry::HKEY_CURRENT_USER, k.as_ptr()) };
        std::env::remove_var("CLAUDECAT_BROWSER_ROOT");
        std::env::remove_var("CLAUDECAT_INSTALL_DIR");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
