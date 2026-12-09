//! Самообновление котика: раз в день спрашивает у GitHub, не вышла ли новая
//! версия, и по кнопке ставит её — скачивает NortexCat.exe, сверяет SHA-256 с
//! тем, что пишет GitHub, и запускает его установку (`install --quiet`): она сама
//! закрывает старого котика, кладёт новый на место и запускает.
//!
//! Без ключей: открытый API GitHub, 60 запросов в час на адрес — нам хватает.
//! Проверка без интернета: `CLAUDECAT_UPDATE_API=<адрес фальшивого latest>`.

use std::path::PathBuf;
use std::sync::Mutex;

const API: &str = "https://api.github.com/repos/nortex-labs/nortex-cat/releases/latest";
/// Страница выпусков — для тех, у кого котик не установлен.
pub const PAGE: &str = "https://github.com/nortex-labs/nortex-cat/releases/latest";
/// Имя файла в выпуске.
const ASSET: &str = "NortexCat.exe";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Release {
    pub version: String,
    pub url: String,
    pub size: u64,
    /// SHA-256 из GitHub (строчными), если он его дал.
    pub sha: Option<String>,
    /// Первые строки описания выпуска.
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Stage {
    #[default]
    Idle,
    Checking,
    /// Стоит последняя.
    Latest,
    Avail(Release),
    /// Скачано, %.
    Downloading(u8),
    /// Скачано и проверено — запускаем установку.
    Installing,
    Failed(String),
}

static STATE: Mutex<Stage> = Mutex::new(Stage::Idle);

fn set(s: Stage) {
    if let Ok(mut g) = STATE.lock() {
        *g = s;
    }
}

pub fn stage() -> Stage {
    STATE.lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Котик стоит в своей папке — только такого можно обновить на месте.
pub fn installed() -> bool {
    if std::env::var_os("CLAUDECAT_UPDATE_API").is_some() {
        return true;
    }
    let target = crate::install::install_dir().join("claudecat.exe");
    let me = std::env::current_exe().ok().and_then(|p| std::fs::canonicalize(p).ok());
    me.is_some() && me == std::fs::canonicalize(&target).ok()
}

/// «v1.10.0» новее «1.9.2»?
pub fn newer(remote: &str, local: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> { s.trim().trim_start_matches(['v', 'V']).split(['.', '-']).map_while(|p| p.parse().ok()).collect() };
    let (a, b) = (parse(remote), parse(local));
    if a.is_empty() {
        return false;
    }
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Ответ GitHub → выпуск (если в нём есть наш exe).
pub fn parse(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v["draft"].as_bool() == Some(true) || v["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let version = v["tag_name"].as_str()?.trim_start_matches(['v', 'V']).to_string();
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(ASSET)))?;
    let url = asset["browser_download_url"].as_str()?.to_string();
    let size = asset["size"].as_u64().unwrap_or(0);
    let sha = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|s| s.to_lowercase());
    let notes: String = v["body"].as_str().unwrap_or("").lines().map(str::trim).filter(|l| !l.is_empty()).take(6).collect::<Vec<_>>().join("\n");
    Some(Release { version, url, size, sha, notes })
}

fn api() -> String {
    std::env::var("CLAUDECAT_UPDATE_API").unwrap_or_else(|_| API.into())
}

/// Спросить GitHub. Готово — `msg` главному окну (wparam 1 — есть новая).
pub fn check(main: usize, msg: u32) {
    if matches!(stage(), Stage::Checking | Stage::Downloading(_) | Stage::Installing) {
        return;
    }
    set(Stage::Checking);
    std::thread::spawn(move || {
        let r = crate::net::request(&api(), None, 15_000);
        let st = match r {
            Ok((200, body)) => match parse(&String::from_utf8_lossy(&body)) {
                Some(rel) if newer(&rel.version, current()) => Stage::Avail(rel),
                _ => Stage::Latest,
            },
            Ok((403 | 429, _)) => Stage::Failed("GitHub просит подождать — проверю позже".into()),
            Ok((404, _)) => Stage::Latest,
            Ok((code, _)) => Stage::Failed(format!("GitHub ответил {code}")),
            Err(e) => Stage::Failed(format!("Не проверил: {e}")),
        };
        crate::mood::note(&format!("обновление: {st:?}"));
        let avail = matches!(st, Stage::Avail(_));
        set(st);
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(main as _, msg, avail as usize, 0) };
    });
}

fn temp_exe() -> PathBuf {
    crate::install::install_dir().join("claudecat.new.exe")
}

/// Скачать, проверить и запустить установку новой версии.
pub fn install(main: usize, msg: u32) {
    let Stage::Avail(rel) = stage() else { return };
    set(Stage::Downloading(0));
    std::thread::spawn(move || {
        let post = || unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(main as _, msg, 0, 0) };
        let r = fetch(&rel, &|pc| {
            if let Ok(mut g) = STATE.lock() {
                if *g != Stage::Downloading(pc) {
                    *g = Stage::Downloading(pc);
                    drop(g);
                    if pc % 10 == 0 {
                        post();
                    }
                }
            }
        });
        match r {
            Ok(exe) => {
                set(Stage::Installing);
                post();
                crate::mood::note(&format!("обновление: ставлю {}", rel.version));
                // новый exe сам закроет этого котика, встанет на место и запустится
                let ok = std::process::Command::new(&exe).args(["install", "--quiet"]).spawn().is_ok();
                if !ok {
                    let _ = std::fs::remove_file(&exe);
                    set(Stage::Failed("Не запустилась установка — скачай вручную".into()));
                    post();
                }
            }
            Err(e) => {
                crate::mood::note(&format!("обновление: не вышло: {e}"));
                set(Stage::Failed(e));
                post();
            }
        }
    });
}

fn fetch(rel: &Release, progress: &dyn Fn(u8)) -> Result<PathBuf, String> {
    let exe = temp_exe();
    let _ = std::fs::create_dir_all(crate::install::install_dir());
    let size = rel.size.max(1);
    crate::net::download(&rel.url, &exe, &|got| progress((got * 100 / size).min(99) as u8)).map_err(|e| format!("Не скачалось: {e}"))?;
    let bad = |why: &str| {
        let _ = std::fs::remove_file(&exe);
        Err(why.to_string())
    };
    let len = std::fs::metadata(&exe).map_or(0, |m| m.len());
    if rel.size > 0 && len != rel.size {
        return bad("Скачалось не целиком — попробуй ещё раз");
    }
    let head = std::fs::read(&exe).ok().map(|b| b.get(..2) == Some(b"MZ")).unwrap_or(false);
    if !head {
        return bad("Скачался не тот файл");
    }
    if let Some(want) = &rel.sha {
        let got = crate::fleas::sha256(&exe.to_string_lossy()).unwrap_or_default().to_lowercase();
        if &got != want {
            return bad("Файл не совпал с выпуском на GitHub — не ставлю");
        }
    }
    progress(100);
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("v1.4.0", "1.3.0"));
        assert!(newer("1.10.0", "1.9.9"));
        assert!(newer("2.0", "1.99.99"));
        assert!(!newer("v1.3.0", "1.3.0"));
        assert!(!newer("1.2.9", "1.3.0"));
        assert!(!newer("latest", "1.3.0"));
    }

    #[test]
    fn parses_release() {
        let j = r###"{"tag_name":"v1.4.0","draft":false,"prerelease":false,"body":"## Новое\r\n\r\n- Котик обновляется сам\r\n",
            "assets":[{"name":"other.zip","browser_download_url":"x","size":1},
                      {"name":"NortexCat.exe","browser_download_url":"https://e/x.exe","size":8268800,"digest":"sha256:ABCD"}]}"###;
        let r = parse(j).unwrap();
        assert_eq!(r.version, "1.4.0");
        assert_eq!(r.url, "https://e/x.exe");
        assert_eq!(r.size, 8268800);
        assert_eq!(r.sha.as_deref(), Some("abcd"));
        assert_eq!(r.notes, "## Новое\n- Котик обновляется сам");
        assert!(parse(r#"{"tag_name":"v9","assets":[]}"#).is_none());
        assert!(parse(r#"{"tag_name":"v9","prerelease":true,"assets":[{"name":"NortexCat.exe","browser_download_url":"u"}]}"#).is_none());
    }
}
