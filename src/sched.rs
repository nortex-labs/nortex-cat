//! Что ещё запускается само, кроме автозагрузки: задания Планировщика и
//! службы. Вирусы любят прятаться именно тут. Всё читается без админа;
//! задание, созданное от тебя, можно выключить, службы меняет только админ.

use windows::core::BSTR;
use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::*;

/// Задание Планировщика.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    /// Полный путь задания: `\GoogleUpdateTaskMachineCore`.
    pub id: String,
    pub name: String,
    /// Что запускает: файл и всё вместе с параметрами.
    pub exe: String,
    pub command: String,
    /// Когда: «при входе», «каждый день»…
    pub when: String,
    pub on: bool,
    pub running: bool,
}

/// Служба, которая стартует с Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub id: String,
    pub name: String,
    pub exe: String,
    pub command: String,
    pub running: bool,
}

fn index(i: i32) -> VARIANT {
    let mut v = VARIANT::default();
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = i;
    }
    v
}

fn service() -> Option<ITaskService> {
    unsafe {
        let s: ITaskService = windows::Win32::System::Com::CoCreateInstance(&TaskScheduler, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER).ok()?;
        let e = VARIANT::default();
        s.Connect(&e, &e, &e, &e).ok()?;
        Some(s)
    }
}

/// Задания не от Windows (всё, что не в папке `\Microsoft`), с запуском программы.
/// COM в потоке должен быть уже включён.
pub fn tasks() -> Vec<Task> {
    let mut out = Vec::new();
    let Some(s) = service() else { return out };
    unsafe {
        let Ok(root) = s.GetFolder(&BSTR::from("\\")) else { return out };
        walk(&root, &mut out, 0);
    }
    out
}

unsafe fn walk(folder: &ITaskFolder, out: &mut Vec<Task>, depth: u32) {
    if let Ok(list) = folder.GetTasks(1 /* TASK_ENUM_HIDDEN */) {
        for i in 1..=list.Count().unwrap_or(0) {
            if let Ok(t) = list.get_Item(&index(i)) {
                if let Some(t) = read(&t) {
                    out.push(t);
                }
            }
        }
    }
    if depth > 6 {
        return;
    }
    if let Ok(subs) = folder.GetFolders(0) {
        for i in 1..=subs.Count().unwrap_or(0) {
            let Ok(f) = subs.get_Item(&index(i)) else { continue };
            let path = f.Path().map(|p| p.to_string()).unwrap_or_default();
            // задания самой Windows
            if path.to_lowercase().starts_with("\\microsoft") {
                continue;
            }
            walk(&f, out, depth + 1);
        }
    }
}

unsafe fn read(t: &IRegisteredTask) -> Option<Task> {
    let def = t.Definition().ok()?;
    let actions = def.Actions().ok()?;
    let mut n = 0;
    actions.Count(&mut n).ok()?;
    let mut exe = String::new();
    let mut args = String::new();
    for i in 1..=n {
        let Ok(a) = actions.get_Item(i) else { continue };
        let mut kind = TASK_ACTION_TYPE::default();
        if a.Type(&mut kind).is_err() || kind != TASK_ACTION_EXEC {
            continue;
        }
        let Ok(e) = windows::core::Interface::cast::<IExecAction>(&a) else { continue };
        let mut p = BSTR::new();
        let mut g = BSTR::new();
        let _ = e.Path(&mut p);
        let _ = e.Arguments(&mut g);
        exe = p.to_string().trim().trim_matches('"').to_string();
        args = g.to_string();
        break;
    }
    if exe.is_empty() {
        return None;
    }
    let command = if args.is_empty() { exe.clone() } else { format!("\"{exe}\" {args}") };
    Some(Task {
        id: t.Path().ok()?.to_string(),
        name: t.Name().ok()?.to_string(),
        exe: crate::fleas::exe_from_command(&format!("\"{exe}\"")),
        command,
        when: when(&def),
        on: t.Enabled().is_ok_and(|v| v.as_bool()),
        running: t.State().is_ok_and(|s| s == TASK_STATE_RUNNING),
    })
}

/// Когда задание срабатывает — по первым двум поводам.
unsafe fn when(def: &ITaskDefinition) -> String {
    let Ok(tr) = def.Triggers() else { return String::new() };
    let mut n = 0;
    if tr.Count(&mut n).is_err() {
        return String::new();
    }
    let mut v: Vec<&str> = Vec::new();
    for i in 1..=n {
        let Ok(t) = tr.get_Item(i) else { continue };
        let mut k = TASK_TRIGGER_TYPE2::default();
        if t.Type(&mut k).is_err() {
            continue;
        }
        let w = trigger_text(k.0);
        if !v.contains(&w) {
            v.push(w);
        }
    }
    v.truncate(2);
    v.join(", ")
}

fn trigger_text(k: i32) -> &'static str {
    match k {
        1 => "один раз",
        2 => "каждый день",
        3 => "каждую неделю",
        4 | 5 => "каждый месяц",
        6 => "при простое",
        7 => "при создании",
        8 => "при запуске Windows",
        9 => "при входе",
        11 => "при подключении",
        0 => "по событию",
        _ => "по расписанию",
    }
}

/// Выключить или включить задание. Ошибка — фраза для человека.
pub fn set_enabled(id: &str, on: bool) -> Result<(), String> {
    unsafe {
        let s = service().ok_or("Планировщик заданий не ответил")?;
        let root = s.GetFolder(&BSTR::from("\\")).map_err(|_| "Планировщик заданий не ответил".to_string())?;
        let t = root.GetTask(&BSTR::from(id)).map_err(|_| "Задание уже пропало".to_string())?;
        t.SetEnabled(if on { VARIANT_TRUE } else { VARIANT_FALSE })
            .map_err(|_| "Это задание создано от администратора — выключить его можно в «Планировщике заданий», запустив его от администратора".to_string())
    }
}

/// Службы, которые стартуют сами (автоматически). Обычный пользователь видит все.
pub fn services() -> Vec<Service> {
    use windows_sys::Win32::System::Services::*;
    let mut out = Vec::new();
    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT | SC_MANAGER_ENUMERATE_SERVICE);
        if scm.is_null() {
            return out;
        }
        let (mut need, mut count, mut resume) = (0u32, 0u32, 0u32);
        EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, std::ptr::null_mut(), 0, &mut need, &mut count, &mut resume, std::ptr::null());
        let mut buf = vec![0u64; (need as usize).div_ceil(8) + 1];
        resume = 0;
        if need > 0
            && EnumServicesStatusExW(scm, SC_ENUM_PROCESS_INFO, SERVICE_WIN32, SERVICE_STATE_ALL, buf.as_mut_ptr() as *mut u8, (buf.len() * 8) as u32, &mut need, &mut count, &mut resume, std::ptr::null()) != 0
        {
            let items = std::slice::from_raw_parts(buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW, count as usize);
            for it in items {
                let id = wstr(it.lpServiceName);
                let h = OpenServiceW(scm, it.lpServiceName, SERVICE_QUERY_CONFIG);
                if h.is_null() {
                    continue;
                }
                let mut need = 0u32;
                QueryServiceConfigW(h, std::ptr::null_mut(), 0, &mut need);
                let mut cfg = vec![0u64; (need as usize).div_ceil(8) + 1];
                let ok = need > 0 && QueryServiceConfigW(h, cfg.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW, (cfg.len() * 8) as u32, &mut need) != 0;
                CloseServiceHandle(h);
                if !ok {
                    continue;
                }
                let c = &*(cfg.as_ptr() as *const QUERY_SERVICE_CONFIGW);
                if c.dwStartType != SERVICE_AUTO_START {
                    continue;
                }
                let command = wstr(c.lpBinaryPathName);
                out.push(Service {
                    id,
                    name: wstr(it.lpDisplayName),
                    exe: crate::fleas::exe_from_command(&command),
                    command,
                    running: it.ServiceStatusProcess.dwCurrentState == 4, /* SERVICE_RUNNING */
                });
            }
        }
        CloseServiceHandle(scm);
    }
    out
}

unsafe fn wstr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn triggers() {
        assert_eq!(trigger_text(9), "при входе");
        assert_eq!(trigger_text(8), "при запуске Windows");
        assert_eq!(trigger_text(99), "по расписанию");
    }

    /// Выключить и включить своё задание `\NortexCatTest` (создать заранее:
    /// `schtasks /create /tn NortexCatTest /tr notepad.exe /sc once /st 23:59`).
    #[test]
    #[ignore]
    fn live_toggle() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let on = |id: &str| tasks().into_iter().find(|t| t.id == id).map(|t| t.on);
        let id = "\\NortexCatTest";
        assert_eq!(on(id), Some(true));
        set_enabled(id, false).unwrap();
        assert_eq!(on(id), Some(false));
        set_enabled(id, true).unwrap();
        assert_eq!(on(id), Some(true));
    }

    /// Настоящие задания и службы: только читает.
    #[test]
    #[ignore]
    fn live_list() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        for t in tasks() {
            println!("задание {} | {} | {} | вкл {} | {}", t.id, t.exe, t.when, t.on, t.running);
        }
        let s = services();
        println!("служб с автозапуском: {}", s.len());
        for x in s.iter().filter(|x| !x.exe.to_lowercase().contains("\\windows\\")) {
            println!("служба {} | {} | {} | {}", x.id, x.name, x.exe, x.running);
        }
    }
}
