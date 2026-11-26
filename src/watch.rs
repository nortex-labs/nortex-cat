//! Что ты делаешь за компьютером: играешь, звонишь, смотришь кино, ставишь
//! программу, или у тебя что-то зависло. Только то, что Windows рассказывает
//! любой программе: активное окно, список процессов, кто звучит и кто слушает
//! микрофон. Ничего не читаем из чужих окон, кроме заголовка.

use crate::audio;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Активное окно.
#[derive(Clone, Debug, Default)]
pub struct Fg {
    pub pid: u32,
    pub hwnd: usize,
    /// Название для реплики: заголовок окна, описание файла или имя exe.
    pub name: String,
    pub game: bool,
    /// Браузер или видеоплеер.
    pub player: bool,
    /// Окно закрывает весь монитор.
    pub fullscreen: bool,
    /// Windows считает окно зависшим.
    pub hung: bool,
    /// Эта программа сейчас играет звук.
    pub playing: bool,
}

#[derive(Clone, Debug, Default)]
pub struct World {
    pub fg: Option<Fg>,
    /// Все запущенные процессы.
    pub pids: HashSet<u32>,
    /// Окна установщиков: процесс и заголовок.
    pub installers: Vec<(u32, String)>,
    /// Программы для звонков, которые сейчас слушают микрофон: процесс и название.
    pub calling: Vec<(u32, String)>,
}

/// Где лежат игры, если Windows о них не знает.
const GAME_DIRS: &[&str] = &[
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\gog galaxy\\games\\",
    "\\gog games\\",
    "\\riot games\\",
    "\\xboxgames\\",
    "\\ubisoft game launcher\\games\\",
    "\\ea games\\",
];

/// Лаунчеры и служебное, что лежит рядом с играми, но игрой не является.
const NOT_GAMES: &[&str] = &[
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "galaxyclient.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "riotclientuxrender.exe",
    "unitycrashhandler64.exe",
    "unitycrashhandler32.exe",
    "crashreportclient.exe",
    "wallpaper32.exe",
    "wallpaper64.exe",
    "ui32.exe",
];

const PLAYERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "opera.exe",
    "opera_gx.exe",
    "browser.exe",
    "brave.exe",
    "vivaldi.exe",
    "arc.exe",
    "vlc.exe",
    "mpc-hc64.exe",
    "mpc-hc.exe",
    "mpc-be64.exe",
    "potplayermini64.exe",
    "potplayer.exe",
    "wmplayer.exe",
    "video.ui.exe",
    "microsoft.media.player.exe",
    "mpv.exe",
    "kmplayer.exe",
    "smplayer.exe",
    "stremio.exe",
];

/// Программы для звонков → как их назвать.
const CALL_APPS: &[(&str, &str)] = &[
    ("discord.exe", "Discord"),
    ("discordptb.exe", "Discord"),
    ("discordcanary.exe", "Discord"),
    ("telegram.exe", "Telegram"),
    ("ayugram.exe", "Telegram"),
    ("zoom.exe", "Zoom"),
    ("cpthost.exe", "Zoom"),
    ("ms-teams.exe", "Teams"),
    ("teams.exe", "Teams"),
    ("skype.exe", "Skype"),
    ("whatsapp.exe", "WhatsApp"),
    ("whatsapp.root.exe", "WhatsApp"),
    ("slack.exe", "Slack"),
    ("viber.exe", "Viber"),
    ("element.exe", "Element"),
    ("teamspeak.exe", "TeamSpeak"),
    ("ts3client_win64.exe", "TeamSpeak"),
];

pub struct Watcher {
    /// Игры, которые знает Windows (Xbox Game Bar), — полные пути строчными.
    known_games: HashSet<String>,
    loaded: Option<Instant>,
    paths: HashMap<u32, String>,
}

impl Default for Watcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Watcher {
    pub fn new() -> Watcher {
        Watcher { known_games: HashSet::new(), loaded: None, paths: HashMap::new() }
    }

    fn path(&mut self, pid: u32) -> String {
        if let Some(p) = self.paths.get(&pid) {
            return p.clone();
        }
        let p = audio::process_path(pid).unwrap_or_default();
        self.paths.insert(pid, p.clone());
        p
    }

    fn is_game(&mut self, path: &str) -> bool {
        if self.loaded.is_none_or(|t| t.elapsed() > Duration::from_secs(3600)) {
            self.known_games = known_games();
            self.loaded = Some(Instant::now());
        }
        let lower = path.to_lowercase();
        let file = lower.rsplit('\\').next().unwrap_or("");
        if lower.is_empty() || NOT_GAMES.contains(&file) {
            return false;
        }
        self.known_games.contains(&lower) || GAME_DIRS.iter().any(|d| lower.contains(d))
    }

    /// Имя exe строчными: «discord.exe».
    fn exe(&mut self, pid: u32) -> String {
        let p = self.path(pid);
        p.rsplit('\\').next().unwrap_or("").to_lowercase()
    }

    /// Осмотреться (раз в пару секунд). Обычно занимает пару миллисекунд.
    pub fn look(&mut self) -> World {
        let pids = processes();
        self.paths.retain(|pid, _| pids.contains(pid));

        let mut calling = Vec::new();
        for pid in audio::active_pids(true) {
            let exe = self.exe(pid);
            if let Some(&(_, label)) = CALL_APPS.iter().find(|(e, _)| *e == exe) {
                calling.push((pid, label.to_string()));
            } else if PLAYERS.contains(&exe.as_str()) {
                calling.push((pid, "браузер".to_string()));
            }
        }

        let mut installers = Vec::new();
        for (pid, title) in windows() {
            if is_installer(&self.exe(pid)) {
                installers.push((pid, title));
            }
        }

        let fg = unsafe { GetForegroundWindow() };
        let fg = (!fg.is_null()).then(|| self.foreground(fg)).flatten();
        World { fg, pids, installers, calling }
    }

    fn foreground(&mut self, hwnd: HWND) -> Option<Fg> {
        let class = class_name(hwnd);
        // рабочий стол и панель задач — не окно программы
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return None;
        }
        let title = window_text(hwnd);
        // зависшее окно Windows подменяет «призраком» с припиской «(Не отвечает)»
        let ghost = class == "Ghost";
        let hung = ghost || unsafe { IsHungAppWindow(hwnd) } != 0;
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let exe = self.exe(pid);
        let path = if ghost { String::new() } else { self.path(pid) };
        let game = !ghost && self.is_game(&path);
        let name = if ghost {
            strip_not_responding(&title)
        } else if let Some(n) = game.then(|| store_folder(&path)).flatten() {
            n
        } else if game && !title.is_empty() {
            title.clone()
        } else {
            audio::file_description(&path)
                .or_else(|| (!title.is_empty()).then(|| title.clone()))
                .unwrap_or_else(|| exe.trim_end_matches(".exe").to_string())
        };
        let player = PLAYERS.contains(&exe.as_str());
        let full = fullscreen(hwnd);
        // звук спрашиваем у Windows, только когда это может быть кино
        let playing = player && full && audio::active_pids(false).into_iter().any(|p| self.exe(p) == exe);
        Some(Fg { pid, hwnd: hwnd as usize, name: short(&name, 30), game, player, fullscreen: full, hung, playing })
    }
}

/// Название игры по папке магазина: `…\steamapps\common\Terraria\…` → «Terraria».
fn store_folder(path: &str) -> Option<String> {
    let lower = path.to_lowercase();
    for d in [r"\steamapps\common\", r"\epic games\", r"\gog games\", r"\gog galaxy\games\", r"\xboxgames\"] {
        if let Some(i) = lower.find(d) {
            // строчные и обычные буквы в путях одной длины только для ASCII — режем по строчной копии
            let rest = &lower[i + d.len()..];
            let n = rest.split('\\').next().unwrap_or("").chars().count();
            let start = path.char_indices().nth(lower[..i + d.len()].chars().count()).map(|c| c.0)?;
            let name: String = path[start..].chars().take(n).collect();
            return (!name.is_empty()).then_some(name);
        }
    }
    None
}

/// Установщик по имени файла: setup.exe, …Installer.exe, msiexec. Удаление — не считаем.
fn is_installer(exe: &str) -> bool {
    if exe.is_empty() || exe.contains("unins") || exe == "trustedinstaller.exe" {
        return false;
    }
    exe == "msiexec.exe" || exe.contains("setup") || exe.contains("install")
}

fn strip_not_responding(title: &str) -> String {
    match title.rfind(" (") {
        Some(i) if title.ends_with(')') => title[..i].to_string(),
        _ => title.to_string(),
    }
}

fn short(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Все запущенные процессы (только номера — это быстро).
fn processes() -> HashSet<u32> {
    use windows_sys::Win32::System::ProcessStatus::K32EnumProcesses;
    let mut buf = vec![0u32; 4096];
    let mut got = 0u32;
    loop {
        let size = (buf.len() * 4) as u32;
        if unsafe { K32EnumProcesses(buf.as_mut_ptr(), size, &mut got) } == 0 {
            return HashSet::new();
        }
        if got < size {
            break;
        }
        buf.resize(buf.len() * 2, 0);
    }
    buf[..got as usize / 4].iter().copied().collect()
}

/// Видимые окна верхнего уровня с заголовком: процесс и заголовок.
fn windows() -> Vec<(u32, String)> {
    unsafe extern "system" fn each(hwnd: HWND, lp: isize) -> i32 {
        let out = &mut *(lp as *mut Vec<(u32, String)>);
        if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() {
            return 1;
        }
        let title = window_text(hwnd);
        if !title.is_empty() {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            out.push((pid, short(&title, 30)));
        }
        1
    }
    let mut out: Vec<(u32, String)> = Vec::new();
    unsafe { EnumWindows(Some(each), &mut out as *mut _ as isize) };
    out
}

fn window_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Окно закрывает весь свой монитор (игра, видео во весь экран).
fn fullscreen(hwnd: HWND) -> bool {
    unsafe {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        if GetWindowRect(hwnd, &mut r) == 0 {
            return false;
        }
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(mon, &mut mi) == 0 {
            return false;
        }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Игры, которые запомнила Xbox Game Bar: HKCU\System\GameConfigStore\Children\*\MatchedExeFullPath.
fn known_games() -> HashSet<String> {
    use windows_sys::Win32::System::Registry::*;
    let mut out = HashSet::new();
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    unsafe {
        let mut root: HKEY = std::ptr::null_mut();
        let path = wide("System\\GameConfigStore\\Children");
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut root) != 0 {
            return out;
        }
        let value = wide("MatchedExeFullPath");
        for i in 0.. {
            let mut name = [0u16; 128];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(root, i, name.as_mut_ptr(), &mut len, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                break;
            }
            let mut buf = [0u16; 1024];
            let mut size = (buf.len() * 2) as u32;
            if RegGetValueW(root, name.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as _, &mut size) == 0 {
                let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
                if n > 0 {
                    out.insert(String::from_utf16_lossy(&buf[..n]).to_lowercase());
                }
            }
        }
        RegCloseKey(root);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installers_and_names() {
        assert!(is_installer("discordsetup.exe"));
        assert!(is_installer("setup.tmp"));
        assert!(is_installer("msiexec.exe"));
        assert!(is_installer("steaminstaller.exe"));
        assert!(!is_installer("unins000.exe"));
        assert!(!is_installer("trustedinstaller.exe"));
        assert_eq!(strip_not_responding("Блокнот (Не отвечает)"), "Блокнот");
        assert_eq!(short("Очень длинное название окна программы", 12), "Очень длинн…");
        assert_eq!(store_folder(r"D:\Steam\steamapps\common\Cookie Clicker\Cookie Clicker.exe").as_deref(), Some("Cookie Clicker"));
        assert_eq!(store_folder(r"D:\TEKKEN 8\Polaris.exe"), None);
    }

    #[test]
    fn games_by_folder() {
        let mut w = Watcher::new();
        w.loaded = Some(Instant::now());
        assert!(w.is_game(r"D:\Steam\steamapps\common\Terraria\Terraria.exe"));
        assert!(!w.is_game(r"C:\Program Files (x86)\Steam\steam.exe"));
        assert!(!w.is_game(r"C:\Windows\notepad.exe"));
        w.known_games.insert(r"d:\hollow knight\hollow knight.exe".into());
        assert!(w.is_game(r"D:\Hollow Knight\Hollow Knight.exe"));
    }

    /// Окно по заголовку глазами наблюдателя: cargo test live_window -- --ignored --nocapture
    /// (заголовок в переменной WATCH_TITLE).
    #[test]
    #[ignore]
    fn live_window() {
        let title = std::env::var("WATCH_TITLE").unwrap_or_default();
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
        assert!(!hwnd.is_null(), "окно «{title}» не найдено");
        let mut w = Watcher::new();
        println!("{:?}", w.foreground(hwnd));
        println!("установщики {:?}", w.look().installers);
    }

    /// Что видит наблюдатель сейчас: cargo test live_watch -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_watch() {
        let mut w = Watcher::new();
        let t = Instant::now();
        let world = w.look();
        println!("{:?}\nустановщики {:?}\nзвонки {:?}\nпроцессов {}, игр в Game Bar {}", world.fg, world.installers, world.calling, world.pids.len(), w.known_games.len());
        let t2 = Instant::now();
        w.look();
        println!("первый взгляд {:?}, второй {:?}", t2 - t, t2.elapsed());
        let t3 = Instant::now();
        w.look();
        println!("третий {:?}", t3.elapsed());
    }
}
