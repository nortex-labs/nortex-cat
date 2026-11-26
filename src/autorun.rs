//! Автозагрузка: где лежит каждая запись и что с ней можно сделать.
//!
//! - Включить или выключить — как в «Диспетчере задач»: запись остаётся,
//!   Windows просто её не запускает (`StartupApproved`, первый байт 2 — вкл,
//!   3 — выкл).
//! - Убрать — запись удаляется, а котик сохраняет копию: можно вернуть.
//!
//! Записи «для всех пользователей» (HKLM и общая папка) обычной программе
//! менять нельзя — нужны права администратора. Тогда честно говорим и
//! предлагаем настройки Windows.
//!
//! Для проверки без настоящей автозагрузки: `CLAUDECAT_STARTUP_TEST=1` —
//! реестр берётся из `HKCU\Software\ClaudeCatTest\…`, папки — из папки
//! настроек котика (`startup_user`, `startup_common`).

use crate::config::data_dir;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const ACCESS_DENIED: u32 = 5;

/// Где лежит запись автозагрузки.
#[derive(Clone, Debug, PartialEq)]
pub enum Loc {
    /// Неизвестно (для пустых значений по умолчанию).
    None,
    /// Значение `value` в ключе `key` (Run), отметка вкл/выкл — в `approved`.
    Reg { machine: bool, key: String, approved: String, value: String },
    /// Файл или ярлык в папке «Автозагрузка».
    Folder { machine: bool, file: String, approved: String },
}

impl Default for Loc {
    fn default() -> Self {
        Loc::None
    }
}

impl Loc {
    /// Нужны ли права администратора, чтобы менять.
    pub fn machine(&self) -> bool {
        match self {
            Loc::Reg { machine, .. } | Loc::Folder { machine, .. } => *machine,
            Loc::None => false,
        }
    }

    fn approved(&self) -> (&str, String) {
        match self {
            Loc::Reg { approved, value, .. } => (approved, value.clone()),
            Loc::Folder { approved, file, .. } => {
                (approved, Path::new(file).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default())
            }
            Loc::None => ("", String::new()),
        }
    }
}

/// Одно место, где Windows ищет автозагрузку.
pub struct Place {
    pub machine: bool,
    pub source: &'static str,
    pub kind: PlaceKind,
}

pub enum PlaceKind {
    Reg { key: String, approved: String },
    Folder { dir: PathBuf, approved: String },
}

fn test_mode() -> bool {
    std::env::var_os("CLAUDECAT_STARTUP_TEST").is_some()
}

/// Ключ реестра с учётом тестового режима.
fn key(machine: bool, k: &str) -> String {
    if test_mode() {
        format!(r"Software\ClaudeCatTest\{}\{k}", if machine { "Machine" } else { "User" })
    } else {
        k.to_string()
    }
}

/// В тестовом режиме всё живёт в HKCU — менять можно без прав.
fn root(machine: bool) -> HKEY {
    if machine && !test_mode() {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    }
}

pub fn places() -> Vec<Place> {
    let reg = |machine, run: &str, appr: &str, source| Place {
        machine,
        source,
        kind: PlaceKind::Reg { key: key(machine, run), approved: key(machine, &format!(r"{APPROVED}\{appr}")) },
    };
    let folder = |machine, dir: Option<PathBuf>, source| {
        dir.map(|dir| Place { machine, source, kind: PlaceKind::Folder { dir, approved: key(machine, &format!(r"{APPROVED}\StartupFolder")) } })
    };
    let startup = |base: Option<String>| base.map(|b| Path::new(&b).join(r"Microsoft\Windows\Start Menu\Programs\Startup"));
    let (user_dir, common_dir) = if test_mode() {
        (Some(data_dir().join("startup_user")), Some(data_dir().join("startup_common")))
    } else {
        (startup(std::env::var("APPDATA").ok()), startup(std::env::var("ProgramData").ok()))
    };
    let mut out = vec![
        reg(false, RUN, "Run", "реестр, только ты"),
        reg(true, RUN, "Run", "реестр, все пользователи"),
        reg(true, RUN32, "Run32", "реестр, все пользователи"),
    ];
    out.extend(folder(false, user_dir, "папка автозагрузки, только ты"));
    out.extend(folder(true, common_dir, "папка автозагрузки, все пользователи"));
    out
}

// ---------------------------------------------------------------- реестр

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Значения ключа: имя и данные (строки — уже с раскрытыми %ПЕРЕМЕННЫМИ%).
pub fn reg_values(machine: bool, key: &str) -> Vec<(String, Vec<u16>)> {
    crate::fleas::reg_values(root(machine), key)
}

fn reg_set(machine: bool, key: &str, name: &str, ty: u32, data: &[u8]) -> Result<(), u32> {
    unsafe {
        let mut h: HKEY = null_mut();
        let k = wide(key);
        let r = RegCreateKeyExW(root(machine), k.as_ptr(), 0, null_mut(), 0, KEY_SET_VALUE, null_mut(), &mut h, null_mut());
        if r != 0 {
            return Err(r);
        }
        let n = wide(name);
        let r = RegSetValueExW(h, n.as_ptr(), 0, ty, data.as_ptr(), data.len() as u32);
        RegCloseKey(h);
        if r != 0 {
            Err(r)
        } else {
            Ok(())
        }
    }
}

fn reg_delete(machine: bool, key: &str, name: &str) -> Result<(), u32> {
    let (k, n) = (wide(key), wide(name));
    let r = unsafe { RegDeleteKeyValueW(root(machine), k.as_ptr(), n.as_ptr()) };
    // уже нет — тоже хорошо
    if r == 0 || r == 2 {
        Ok(())
    } else {
        Err(r)
    }
}

fn why(code: u32, machine: bool) -> String {
    if code == ACCESS_DENIED || machine {
        "Это запись для всех пользователей — её можно менять только с правами администратора. Переключи её в настройках Windows (кнопка ниже).".into()
    } else {
        format!("Windows не дала это сделать (ошибка {code}).")
    }
}

// ---------------------------------------------------------------- вкл / выкл

/// Включить или выключить, как в «Диспетчере задач».
pub fn set_enabled(loc: &Loc, on: bool) -> Result<(), String> {
    let (approved, name) = loc.approved();
    if approved.is_empty() {
        return Err("Котик не знает, где лежит эта запись.".into());
    }
    // 12 байт: 2 — включено, 3 — выключено; дальше время выключения (FILETIME)
    let mut data = [0u8; 12];
    data[0] = if on { 2 } else { 3 };
    if !on {
        let ft = filetime_now();
        data[4..12].copy_from_slice(&ft.to_le_bytes());
    }
    reg_set(loc.machine(), approved, &name, REG_BINARY, &data).map_err(|c| why(c, loc.machine()))?;
    crate::fleas::startup_changed();
    Ok(())
}

fn filetime_now() -> u64 {
    let mut ft = windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut ft) };
    ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
}

// ---------------------------------------------------------------- убрать / вернуть

/// Убранная котиком запись — чтобы можно было вернуть.
#[derive(Clone, Debug, PartialEq)]
pub struct Removed {
    pub name: String,
    pub source: String,
    pub loc: Loc,
    /// Для реестра — команда; для папки — где лежит сохранённая копия файла.
    pub data: String,
    /// Когда убрали (секунды Unix).
    pub when: u64,
}

fn removed_path() -> PathBuf {
    data_dir().join("startup_removed.json")
}

fn backup_dir() -> PathBuf {
    data_dir().join("startup_removed")
}

pub fn removed() -> Vec<Removed> {
    let v: Value = std::fs::read(removed_path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let s = |k: &str| x[k].as_str().map(str::to_string);
                    let machine = x["machine"].as_bool().unwrap_or(false);
                    let loc = match x["kind"].as_str()? {
                        "reg" => Loc::Reg { machine, key: s("key")?, approved: s("approved")?, value: s("value")? },
                        "folder" => Loc::Folder { machine, file: s("file")?, approved: s("approved")? },
                        _ => return None,
                    };
                    Some(Removed { name: s("name")?, source: s("source").unwrap_or_default(), loc, data: s("data")?, when: x["when"].as_u64().unwrap_or(0) })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save_removed(list: &[Removed]) {
    let v: Vec<Value> = list
        .iter()
        .map(|r| {
            let mut o = json!({ "name": r.name, "source": r.source, "data": r.data, "when": r.when, "machine": r.loc.machine() });
            match &r.loc {
                Loc::Reg { key, approved, value, .. } => {
                    o["kind"] = "reg".into();
                    o["key"] = key.clone().into();
                    o["approved"] = approved.clone().into();
                    o["value"] = value.clone().into();
                }
                Loc::Folder { file, approved, .. } => {
                    o["kind"] = "folder".into();
                    o["file"] = file.clone().into();
                    o["approved"] = approved.clone().into();
                }
                Loc::None => {}
            }
            o
        })
        .collect();
    let _ = std::fs::create_dir_all(data_dir());
    if let Ok(t) = serde_json::to_string_pretty(&v) {
        let _ = std::fs::write(removed_path(), t);
    }
}

/// Убрать из автозагрузки. Котик сохраняет, что было, — можно вернуть.
pub fn remove(name: &str, source: &str, loc: &Loc, command: &str) -> Result<(), String> {
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let data = match loc {
        Loc::Reg { machine, key, value, .. } => {
            reg_delete(*machine, key, value).map_err(|c| why(c, *machine))?;
            command.to_string()
        }
        Loc::Folder { machine, file, .. } => {
            // сначала копия, потом удаление: если не удалилось — копию убираем
            let dir = backup_dir();
            let _ = std::fs::create_dir_all(&dir);
            let fname = Path::new(file).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| "item".into());
            let saved = dir.join(format!("{when}_{fname}"));
            std::fs::copy(file, &saved).map_err(|e| format!("Не получилось сохранить копию: {e}"))?;
            if let Err(e) = std::fs::remove_file(file) {
                let _ = std::fs::remove_file(&saved);
                return Err(if e.kind() == std::io::ErrorKind::PermissionDenied { why(ACCESS_DENIED, *machine) } else { e.to_string() });
            }
            saved.to_string_lossy().into_owned()
        }
        Loc::None => return Err("Котик не знает, где лежит эта запись.".into()),
    };
    // отметка «выключено» больше не нужна
    let (approved, aname) = loc.approved();
    let _ = reg_delete(loc.machine(), approved, &aname);
    let mut list = removed();
    list.push(Removed { name: name.to_string(), source: source.to_string(), loc: loc.clone(), data, when });
    save_removed(&list);
    crate::mood::note(&format!("автозагрузка: убрал «{name}» ({source})"));
    crate::fleas::startup_changed();
    Ok(())
}

/// Вернуть убранное на место.
pub fn restore(i: usize) -> Result<(), String> {
    let mut list = removed();
    let Some(r) = list.get(i).cloned() else { return Err("Уже вернули.".into()) };
    match &r.loc {
        Loc::Reg { machine, key, value, .. } => {
            let mut bytes: Vec<u8> = r.data.encode_utf16().chain(std::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect();
            bytes.shrink_to_fit();
            reg_set(*machine, key, value, REG_SZ, &bytes).map_err(|c| why(c, *machine))?;
        }
        Loc::Folder { machine, file, .. } => {
            if let Some(dir) = Path::new(file).parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            std::fs::copy(&r.data, file).map_err(|e| if e.kind() == std::io::ErrorKind::PermissionDenied { why(ACCESS_DENIED, *machine) } else { e.to_string() })?;
            let _ = std::fs::remove_file(&r.data);
        }
        Loc::None => {}
    }
    list.remove(i);
    save_removed(&list);
    crate::mood::note(&format!("автозагрузка: вернул «{}»", r.name));
    crate::fleas::startup_changed();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Тесты меняют переменные окружения — по одному.
    static LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn toggle_remove_restore_in_test_registry() {
        let _g = LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("claudecat-autorun-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::env::set_var("CLAUDECAT_STARTUP_TEST", "1");
        std::env::set_var("CLAUDECAT_DATA_DIR", &dir);
        let p = places();
        let PlaceKind::Reg { key, approved } = &p[0].kind else { panic!() };
        assert!(key.starts_with(r"Software\ClaudeCatTest\User\"), "{key}");
        // запись в тестовом Run
        let cmd = r#""C:\Tools\tool.exe" --tray"#;
        let bytes: Vec<u8> = cmd.encode_utf16().chain(std::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect();
        reg_set(false, key, "Tool", REG_SZ, &bytes).unwrap();
        let loc = Loc::Reg { machine: false, key: key.clone(), approved: approved.clone(), value: "Tool".into() };

        set_enabled(&loc, false).unwrap();
        let a = reg_values(false, approved);
        assert_eq!(a[0].0, "Tool");
        assert_eq!(a[0].1[0] & 0xFF, 3, "выключено");
        set_enabled(&loc, true).unwrap();
        assert_eq!(reg_values(false, approved)[0].1[0] & 0xFF, 2, "включено");

        remove("Tool", "реестр, только ты", &loc, cmd).unwrap();
        assert!(reg_values(false, key).is_empty(), "убрано");
        assert_eq!(removed().len(), 1);
        restore(0).unwrap();
        let back = reg_values(false, key);
        assert_eq!(String::from_utf16_lossy(&back[0].1).trim_end_matches('\0'), cmd);
        assert!(removed().is_empty());

        // папка
        let PlaceKind::Folder { dir: sdir, approved: fa } = &p[3].kind else { panic!() };
        std::fs::create_dir_all(sdir).unwrap();
        let lnk = sdir.join("App.lnk");
        std::fs::write(&lnk, b"lnk").unwrap();
        let floc = Loc::Folder { machine: false, file: lnk.to_string_lossy().into_owned(), approved: fa.clone() };
        remove("App", "папка", &floc, "").unwrap();
        assert!(!lnk.exists());
        restore(0).unwrap();
        assert_eq!(std::fs::read(&lnk).unwrap(), b"lnk");

        // убираем за собой тестовую ветку реестра
        let k = wide(r"Software\ClaudeCatTest");
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr()) };
        let _ = std::fs::remove_dir_all(&dir);
        std::env::remove_var("CLAUDECAT_STARTUP_TEST");
        std::env::remove_var("CLAUDECAT_DATA_DIR");
    }
}
