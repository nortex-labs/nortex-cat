//! «Блохи»: кто ест память и процессор, кто ведёт себя подозрительно и что
//! запускается вместе с Windows. Всё без прав администратора: что Windows не
//! показывает обычной программе (защищённые системные процессы), пропускаем.
//!
//! Сбор идёт в отдельном потоке: подписи файлов проверяются не мгновенно.
//! Пока открыта страница — раз в 2 секунды, иначе раз в минуту (для реакции
//! котика на новую «блоху»). Подпись каждого файла проверяется один раз.
//!
//! Мы пишем «подозрительный», а не «вирус», и ничего не закрываем сами.

use crate::audio;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, GENERIC_READ, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Threading::*;

#[derive(Clone, Debug, PartialEq)]
pub enum Sign {
    /// Не удалось прочитать файл.
    Unknown,
    /// Подписан, подпись в порядке: издатель.
    Signed(String),
    Unsigned,
    /// Подпись есть, но не сходится (файл изменён или подпись поддельная).
    Bad,
}

impl Sign {
    pub fn signed(&self) -> bool {
        matches!(self, Sign::Signed(_))
    }

    /// «Google LLC», «без подписи».
    pub fn text(&self) -> String {
        match self {
            Sign::Signed(p) if p.is_empty() => "подпись в порядке".into(),
            Sign::Signed(p) => p.clone(),
            Sign::Unsigned => "без подписи".into(),
            Sign::Bad => "подпись не сходится".into(),
            Sign::Unknown => "не удалось проверить".into(),
        }
    }
}

/// Программа: все её процессы вместе (у браузера их десятки).
#[derive(Clone, Debug)]
pub struct Prog {
    pub path: String,
    pub name: String,
    pub pids: Vec<u32>,
    /// Процент всего процессора.
    pub cpu: f32,
    /// Личная память процессов, байты.
    pub mem: u64,
    /// Видеокарта, % (самый загруженный её блок, как в «Диспетчере задач»).
    pub gpu: f32,
    /// Чтение и запись, байт в секунду.
    pub disk: f64,
    /// Открытых соединений с интернетом и сетью.
    pub net: u32,
    pub sign: Sign,
    pub reasons: Vec<String>,
    pub suspicious: bool,
}

#[derive(Clone, Debug)]
pub struct Startup {
    pub name: String,
    pub command: String,
    /// Какой файл запускается (если удалось понять).
    pub path: String,
    /// Откуда: реестр или папка «Автозагрузка».
    pub source: &'static str,
    /// Не выключено в «Диспетчере задач».
    pub on: bool,
    pub exists: bool,
    pub sign: Sign,
    pub reasons: Vec<String>,
    pub suspicious: bool,
    /// Где лежит запись (чтобы выключить или убрать).
    pub loc: crate::autorun::Loc,
}

/// Задание Планировщика или служба: тоже запускаются сами.
#[derive(Clone, Debug)]
pub struct Auto {
    /// Задание (иначе служба).
    pub task: bool,
    /// Путь задания или имя службы.
    pub id: String,
    pub name: String,
    pub path: String,
    pub command: String,
    /// Когда срабатывает задание.
    pub when: String,
    pub on: bool,
    pub running: bool,
    pub exists: bool,
    pub sign: Sign,
    pub reasons: Vec<String>,
    pub suspicious: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub progs: Vec<Prog>,
    pub startup: Vec<Startup>,
    /// Задания и службы не от Windows.
    pub autos: Vec<Auto>,
    /// Сколько процессов посмотрели и сколько Windows не показала.
    pub seen: usize,
    pub hidden: usize,
}

// ---------------------------------------------------------------- фоновый поток

#[derive(Default)]
struct Shared {
    report: Mutex<Option<Report>>,
    fast: AtomicBool,
}

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();

fn shared() -> &'static Arc<Shared> {
    SHARED.get_or_init(|| {
        let s = Arc::new(Shared::default());
        let w = s.clone();
        std::thread::spawn(move || worker(w));
        s
    })
}

/// Автозагрузку поменяли — пересмотреть при следующем осмотре.
static STARTUP_DIRTY: AtomicBool = AtomicBool::new(false);

pub fn startup_changed() {
    STARTUP_DIRTY.store(true, Ordering::Relaxed);
}

/// Запустить наблюдение (котик зовёт при старте).
pub fn start() {
    shared();
}

/// Страница «Блохи» открыта: смотреть чаще.
pub fn set_fast(on: bool) {
    shared().fast.store(on, Ordering::Relaxed);
}

/// «Почему тормозит?»: смотреть часто, пока котик ищет виновника (страница может быть закрыта).
static BOOST: AtomicBool = AtomicBool::new(false);

pub fn boost(on: bool) {
    shared();
    BOOST.store(on, Ordering::Relaxed);
}

/// Мурометр открыт: смотреть программы раз в 5 секунд, чтобы знать, кто грузил в пик.
static WATCH: AtomicBool = AtomicBool::new(false);

pub fn set_watch(on: bool) {
    shared();
    WATCH.store(on, Ordering::Relaxed);
}

/// Кто больше всех ел в момент осмотра: по три программы на процессор, память, видеокарту и сеть.
#[derive(Clone, Debug, Default)]
pub struct Tops {
    /// Секунды Unix.
    pub at: u64,
    pub cpu: Vec<(String, f32)>,
    pub mem: Vec<(String, u64)>,
    pub gpu: Vec<(String, f32)>,
    /// Открытых соединений.
    pub net: Vec<(String, u32)>,
}

/// Осмотры за последний час.
static TOPS: Mutex<std::collections::VecDeque<Tops>> = Mutex::new(std::collections::VecDeque::new());

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn remember_tops(r: &Report) {
    fn top3<T: Copy + PartialOrd + Default>(r: &Report, key: impl Fn(&Prog) -> T) -> Vec<(String, T)> {
        let mut v: Vec<(String, T)> = r.progs.iter().map(|p| (p.name.clone(), key(p))).filter(|(_, k)| *k > T::default()).collect();
        v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        v.truncate(3);
        v
    }
    let t = Tops { at: unix_now(), cpu: top3(r, |p| p.cpu), mem: top3(r, |p| p.mem), gpu: top3(r, |p| p.gpu), net: top3(r, |p| p.net) };
    if let Ok(mut q) = TOPS.lock() {
        while q.front().is_some_and(|f| t.at.saturating_sub(f.at) > 3700) || q.len() > 2000 {
            q.pop_front();
        }
        q.push_back(t);
    }
}

/// Для снимков страницы: подложить готовый осмотр.
#[doc(hidden)]
pub fn preview_tops(t: Tops) {
    if let Ok(mut q) = TOPS.lock() {
        q.push_back(t);
    }
}

/// Осмотр, ближайший к моменту `at` (не дальше полутора минут).
pub fn tops_near(at: u64) -> Option<Tops> {
    let q = TOPS.lock().ok()?;
    q.iter().filter(|t| t.at.abs_diff(at) <= 90).min_by_key(|t| t.at.abs_diff(at)).cloned()
}

pub fn latest() -> Option<Report> {
    shared().report.lock().ok()?.clone()
}

fn worker(s: Arc<Shared>) {
    unsafe {
        windows_sys::Win32::System::Com::CoInitializeEx(null(), windows_sys::Win32::System::Com::COINIT_APARTMENTTHREADED as u32);
    }
    let mut sc = Scanner::default();
    // после запуска даём компьютеру успокоиться, если страницу не открыли
    let mut wait = Duration::from_secs(30);
    loop {
        let t = Instant::now();
        let fast_now = || s.fast.load(Ordering::Relaxed) || BOOST.load(Ordering::Relaxed);
        let watch = || WATCH.load(Ordering::Relaxed);
        while t.elapsed() < if watch() { wait.min(Duration::from_secs(5)) } else { wait } && !fast_now() {
            std::thread::sleep(Duration::from_millis(250));
        }
        let fast = fast_now();
        let r = sc.scan(fast);
        remember_tops(&r);
        if let Ok(mut g) = s.report.lock() {
            *g = Some(r);
        }
        wait = Duration::from_secs(60);
        if fast {
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(2) && fast_now() {
                std::thread::sleep(Duration::from_millis(100));
            }
            wait = Duration::ZERO;
        }
    }
}

#[derive(Default)]
struct Scanner {
    signs: HashMap<String, Sign>,
    names: HashMap<String, String>,
    /// pid → (время процессора, когда замерили).
    times: HashMap<u32, (u64, Instant)>,
    /// pid → (прочитано и записано байт, когда замерили).
    io: HashMap<u32, (u64, Instant)>,
    /// Видеокарта по процессам — только пока страница открыта (счётчик не бесплатный).
    gpu: Option<crate::sensors::Pdh>,
    startup: Vec<Startup>,
    startup_at: Option<Instant>,
    autos: Vec<Auto>,
}

impl Scanner {
    fn sign(&mut self, path: &str) -> Sign {
        if let Some(s) = self.signs.get(path) {
            return s.clone();
        }
        let s = signature(path);
        self.signs.insert(path.to_string(), s.clone());
        s
    }

    fn name(&mut self, path: &str) -> String {
        if let Some(n) = self.names.get(path) {
            return n.clone();
        }
        let n = audio::file_description(path).unwrap_or_else(|| stem(path));
        self.names.insert(path.to_string(), n.clone());
        n
    }

    fn scan(&mut self, fast: bool) -> Report {
        let now = Instant::now();
        let cpus = std::thread::available_parallelism().map_or(1, |n| n.get()) as f32;
        let idle = crate::mood::idle_secs() >= 120;
        let me = std::process::id();
        let mut by_path: HashMap<String, Prog> = HashMap::new();
        let (mut seen, mut hidden) = (0, 0);
        let mut alive = Vec::new();
        let gpu_on = fast || WATCH.load(Ordering::Relaxed);
        if gpu_on && self.gpu.is_none() {
            self.gpu = crate::sensors::Pdh::new(&[("gpu", r"\GPU Engine(*)\Utilization Percentage")]);
        } else if !gpu_on {
            self.gpu = None;
        }
        let gpu = self.gpu.as_ref().map_or_else(HashMap::new, |q| {
            q.collect();
            gpu_by_pid(&q.array("gpu"))
        });
        let net = connections();
        for (pid, _exe) in processes() {
            if pid <= 4 || pid == me {
                continue;
            }
            seen += 1;
            let Some((path, cpu_time, mem, io)) = (unsafe { probe(pid) }) else {
                hidden += 1;
                continue;
            };
            alive.push(pid);
            let cpu = match self.times.insert(pid, (cpu_time, now)) {
                Some((prev, at)) if now > at && cpu_time >= prev => {
                    let wall = now.duration_since(at).as_nanos() as f32 / 100.0;
                    ((cpu_time - prev) as f32 / wall / cpus * 100.0).min(100.0)
                }
                _ => 0.0,
            };
            let disk = match self.io.insert(pid, (io, now)) {
                Some((prev, at)) if now > at && io >= prev => (io - prev) as f64 / now.duration_since(at).as_secs_f64(),
                _ => 0.0,
            };
            let key = path.to_lowercase();
            let e = by_path.entry(key).or_insert_with(|| Prog {
                path: path.clone(),
                name: String::new(),
                pids: Vec::new(),
                cpu: 0.0,
                mem: 0,
                gpu: 0.0,
                disk: 0.0,
                net: 0,
                sign: Sign::Unknown,
                reasons: Vec::new(),
                suspicious: false,
            });
            e.pids.push(pid);
            e.cpu += cpu;
            e.mem += mem;
            e.gpu = (e.gpu + gpu.get(&pid).copied().unwrap_or(0.0)).min(100.0);
            e.disk += disk;
            e.net += net.get(&pid).copied().unwrap_or(0);
        }
        self.times.retain(|p, _| alive.contains(p));
        self.io.retain(|p, _| alive.contains(p));
        let own = crate::win::exe_path().to_lowercase();
        let mut progs: Vec<Prog> = by_path
            .into_iter()
            // сам котик (и его копия — второй котик, сборка) — не блоха
            .filter(|(k, _)| *k != own && !is_cat(k))
            .map(|(_, mut p)| {
                p.name = self.name(&p.path);
                p.sign = self.sign(&p.path);
                let (reasons, sus) = judge(&p.path, &p.sign);
                p.reasons = reasons;
                p.suspicious = sus;
                if idle && p.cpu >= 15.0 && !p.sign.signed() {
                    p.reasons.push(format!("грузит процессор на {:.0}%, пока тебя нет", p.cpu));
                    p.suspicious = true;
                }
                p
            })
            .collect();
        progs.sort_by(|a, b| b.mem.cmp(&a.mem));

        // автозагрузка меняется редко
        let every = if fast { Duration::from_secs(20) } else { Duration::from_secs(300) };
        if STARTUP_DIRTY.swap(false, Ordering::Relaxed) || self.startup_at.is_none_or(|t| t.elapsed() >= every) {
            self.startup = startup_items()
                .into_iter()
                .filter(|s| s.path.to_lowercase() != own && !is_cat(&s.path))
                .map(|mut s| {
                    s.exists = !s.path.is_empty() && std::path::Path::new(&s.path).is_file();
                    if s.exists {
                        s.sign = self.sign(&s.path);
                        let (mut r, mut sus) = judge(&s.path, &s.sign);
                        if let Some(why) = script_launcher(&s.command) {
                            r.push(why);
                            sus = true;
                        }
                        s.reasons = r;
                        // выключенное в «Диспетчере задач» не запускается — не тревожим
                        s.suspicious = sus && s.on;
                    } else if !s.path.is_empty() {
                        s.reasons = vec!["файла уже нет".into()];
                    }
                    s
                })
                .collect();
            self.autos = self.scan_autos();
            self.startup_at = Some(Instant::now());
        }
        Report { progs, startup: self.startup.clone(), autos: self.autos.clone(), seen, hidden }
    }

    /// Задания Планировщика (не из папки Windows) и службы с автозапуском не от Microsoft.
    fn scan_autos(&mut self) -> Vec<Auto> {
        let mut out = Vec::new();
        for t in crate::sched::tasks() {
            let path = resolve(&t.exe);
            out.push(self.auto(true, t.id, t.name, path, t.command, t.when, t.on, t.running));
        }
        for s in crate::sched::services() {
            let path = resolve(&s.exe);
            let a = self.auto(false, s.id, s.name, path, s.command, String::new(), true, s.running);
            // службы самой Windows и Microsoft — не про блох
            if matches!(&a.sign, Sign::Signed(p) if p.contains("Microsoft")) {
                continue;
            }
            out.push(a);
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn auto(&mut self, task: bool, id: String, name: String, path: String, command: String, when: String, on: bool, running: bool) -> Auto {
        let exists = !path.is_empty() && std::path::Path::new(&path).is_file();
        let mut a = Auto { task, id, name, path, command, when, on, running, exists, sign: Sign::Unknown, reasons: Vec::new(), suspicious: false };
        if exists {
            a.sign = self.sign(&a.path);
            let (mut r, mut sus) = judge(&a.path, &a.sign);
            if let Some(why) = script_launcher(&a.command) {
                r.push(why);
                sus = true;
            }
            a.reasons = r;
            a.suspicious = sus && a.on;
        } else if !a.path.is_empty() {
            a.reasons = vec!["файла уже нет".into()];
        }
        a
    }
}

/// Видеокарта по процессам из «GPU Engine»: экземпляры вида
/// `pid_1234_luid_0x…_phys_0_eng_3_engtype_3D`. Блоки одного типа складываются,
/// у процесса — самый загруженный тип (как в «Диспетчере задач»).
fn gpu_by_pid(items: &[(String, f64)]) -> HashMap<u32, f32> {
    let mut by: HashMap<(u32, String), f64> = HashMap::new();
    for (name, v) in items {
        let lower = name.to_ascii_lowercase();
        let Some(pid) = lower.strip_prefix("pid_").and_then(|r| r.split('_').next()).and_then(|n| n.parse().ok()) else { continue };
        let luid = lower.split("luid_").nth(1).and_then(|r| r.split("_phys").next()).unwrap_or("");
        let eng = lower.rsplit("engtype_").next().unwrap_or("");
        *by.entry((pid, format!("{luid}/{eng}"))).or_default() += v;
    }
    let mut out: HashMap<u32, f32> = HashMap::new();
    for ((pid, _), v) in by {
        let e = out.entry(pid).or_default();
        *e = e.max(v.clamp(0.0, 100.0) as f32);
    }
    out
}

/// Открытые соединения по процессам (TCP, IPv4 и IPv6). Сколько данных идёт —
/// Windows без прав администратора не говорит, а кто и сколько держит — да.
fn connections() -> HashMap<u32, u32> {
    use windows_sys::Win32::NetworkManagement::IpHelper::*;
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
    let mut out: HashMap<u32, u32> = HashMap::new();
    for af in [AF_INET, AF_INET6] {
        let mut size = 0u32;
        unsafe {
            GetExtendedTcpTable(null_mut(), &mut size, 0, af as u32, TCP_TABLE_OWNER_PID_ALL, 0);
            if size == 0 {
                continue;
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8) + 1];
            if GetExtendedTcpTable(buf.as_mut_ptr() as _, &mut size, 0, af as u32, TCP_TABLE_OWNER_PID_ALL, 0) != 0 {
                continue;
            }
            let n = *(buf.as_ptr() as *const u32) as usize;
            // 5 — соединение установлено (MIB_TCP_STATE_ESTAB); слушающие порты не в счёт
            if af == AF_INET {
                let t = &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID);
                for r in std::slice::from_raw_parts(t.table.as_ptr(), n) {
                    if r.dwState == 5 && r.dwRemoteAddr != 0x0100_007F {
                        *out.entry(r.dwOwningPid).or_default() += 1;
                    }
                }
            } else {
                let t = &*(buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID);
                for r in std::slice::from_raw_parts(t.table.as_ptr(), n) {
                    let local = r.ucRemoteAddr[..15].iter().all(|b| *b == 0) && r.ucRemoteAddr[15] == 1;
                    if r.dwState == 5 && !local {
                        *out.entry(r.dwOwningPid).or_default() += 1;
                    }
                }
            }
        }
    }
    out
}

/// Путь, время процессора (100 нс), личная память и сколько байт прочитано и записано.
pub(crate) unsafe fn probe(pid: u32) -> Option<(String, u64, u64, u64)> {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let path = (QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]));
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut c, mut e, mut k, mut u) = (z, z, z, z);
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let cpu = if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0 { ft(k) + ft(u) } else { 0 };
    let mut pm: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
    pm.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    let mem = if K32GetProcessMemoryInfo(h, &mut pm as *mut _ as _, pm.cb) != 0 { pm.PrivateUsage as u64 } else { 0 };
    let mut io: windows_sys::Win32::System::Threading::IO_COUNTERS = std::mem::zeroed();
    let io = if GetProcessIoCounters(h, &mut io) != 0 { io.ReadTransferCount + io.WriteTransferCount } else { 0 };
    CloseHandle(h);
    Some((path?, cpu, mem, io))
}

pub(crate) fn processes() -> Vec<(u32, String)> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
    }
    out
}

/// `conhost.exe` без папки — из System32.
fn resolve(exe: &str) -> String {
    if exe.is_empty() || exe.contains('\\') {
        return exe.to_string();
    }
    let sys = expand(r"%SystemRoot%\System32\");
    format!("{sys}{exe}")
}

/// Сам котик: `claudecat.exe` или его прежний файл после обновления
/// (`claudecat.old-1234.exe` — так его переименовывает установка, а мост
/// расширения браузера, запущенный до обновления, работает дальше).
fn is_cat(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    name == "claudecat.exe" || (name.starts_with("claudecat.old-") && name.ends_with(".exe"))
}

pub(crate) fn stem(path: &str) -> String {
    std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

// ---------------------------------------------------------------- подозрения

/// Имена системных файлов Windows — должны лежать в Windows.
const SYSTEM_NAMES: &[&str] = &[
    "svchost.exe", "csrss.exe", "lsass.exe", "winlogon.exe", "services.exe", "smss.exe", "wininit.exe", "explorer.exe",
    "dwm.exe", "conhost.exe", "rundll32.exe", "taskhostw.exe", "spoolsv.exe", "dllhost.exe", "ctfmon.exe", "sihost.exe",
    "runtimebroker.exe", "searchindexer.exe", "audiodg.exe", "fontdrvhost.exe", "wmiprvse.exe", "taskmgr.exe", "regsvr32.exe",
    "msiexec.exe", "lsm.exe", "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe", "smartscreen.exe",
];

/// Папки менеджеров пакетов и инструментов разработчика.
const DEV_DIRS: &[&str] = &[
    r"\npm\", r"\node_modules\", r"\.cargo\", r"\.rustup\", r"\uv\", r"\pipx\", r"\scoop\", r"\python", r"\miniconda",
    r"\anaconda", r"\.dotnet\", r"\go\bin\", r"\jetbrains\", r"\.vscode\",
];

/// Причины подозревать файл и подозрителен ли он.
pub fn judge(path: &str, sign: &Sign) -> (Vec<String>, bool) {
    let lower = path.to_lowercase();
    let file = lower.rsplit('\\').next().unwrap_or("").to_string();
    let dir = lower[..lower.len() - file.len()].trim_end_matches('\\').to_string();
    let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()).to_lowercase();
    let in_windows = dir == windir || dir.starts_with(&format!("{windir}\\"));
    let in_program_files = ["programfiles", "programfiles(x86)", "programw6432"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .any(|p| lower.starts_with(&format!("{}\\", p.to_lowercase())));
    let mut reasons = Vec::new();
    let mut sus = false;

    let temp = std::env::var("TEMP").map(|t| t.to_lowercase()).unwrap_or_default();
    if lower.contains(r"\appdata\local\temp\") || (!temp.is_empty() && lower.starts_with(&format!("{temp}\\"))) || lower.contains(r"\windows\temp\") {
        reasons.push("запущен из временной папки Temp".into());
        sus = true;
    }
    if lower.contains(r"\downloads\") {
        reasons.push("запущен прямо из «Загрузок»".into());
        sus = true;
    }
    if SYSTEM_NAMES.contains(&file.as_str()) && !in_windows {
        reasons.push(format!("имя системного файла {file}, но лежит не в Windows"));
        sus = true;
    } else if let Some(sys) = SYSTEM_NAMES.iter().find(|s| file != **s && s.len() >= 8 && near(&file, s)) {
        reasons.push(format!("имя похоже на системное {sys}"));
        sus = true;
    }
    match sign {
        Sign::Bad => {
            reasons.push("подпись не сходится: файл изменён или подпись поддельная".into());
            sus = true;
        }
        Sign::Unsigned => {
            let hidey = ["\\appdata\\roaming\\", "\\programdata\\", "\\users\\public\\"].iter().any(|d| lower.contains(d))
                || (lower.contains("\\appdata\\local\\") && !lower.contains("\\appdata\\local\\programs\\"));
            // программы для разработки (npm, cargo, uv, pip…) почти никогда не подписаны — это не блохи
            let dev = DEV_DIRS.iter().any(|d| lower.contains(d));
            if hidey && !dev && !in_program_files && !in_windows {
                reasons.push("без подписи и спрятан в служебной папке".into());
                sus = true;
            } else {
                reasons.push("без подписи".into());
            }
        }
        _ => {}
    }
    (reasons, sus)
}

/// Отличаются одной буквой (замена, лишняя или пропущенная): svch0st.exe ~ svchost.exe.
fn near(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }
    let (mut i, mut j, mut edits) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            i += 1;
            j += 1;
            continue;
        }
        edits += 1;
        if edits > 1 {
            return false;
        }
        match a.len().cmp(&b.len()) {
            std::cmp::Ordering::Greater => i += 1,
            std::cmp::Ordering::Less => j += 1,
            std::cmp::Ordering::Equal => {
                i += 1;
                j += 1;
            }
        }
    }
    edits + (a.len() - i) + (b.len() - j) <= 1
}

/// Автозагрузка через скрипт: powershell, mshta, wscript.
fn script_launcher(cmd: &str) -> Option<String> {
    let lower = cmd.to_lowercase();
    ["powershell", "pwsh", "mshta", "wscript", "cscript"]
        .iter()
        .find(|s| lower.contains(&format!("{s}.exe")) || lower.trim_start_matches('"').starts_with(*s))
        .map(|s| format!("запускает скрипт через {s}"))
}

// ---------------------------------------------------------------- подпись

/// Подпись файла: встроенная или через каталог Windows (так подписаны системные файлы).
pub fn signature(path: &str) -> Sign {
    use windows_sys::Win32::Security::WinTrust::*;
    let wpath = wide(path);
    if !std::path::Path::new(path).is_file() {
        return Sign::Unknown;
    }
    unsafe {
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: wpath.as_ptr(),
            ..Default::default()
        };
        let mut data = trust_data();
        data.dwUnionChoice = WTD_CHOICE_FILE;
        data.Anonymous.pFile = &mut file;
        let (hr, publisher) = verify(&mut data);
        const TRUST_E_NOSIGNATURE: i32 = 0x800B0100u32 as i32;
        const TRUST_E_SUBJECT_FORM_UNKNOWN: i32 = 0x800B0003u32 as i32;
        const TRUST_E_PROVIDER_UNKNOWN: i32 = 0x800B0001u32 as i32;
        if hr == 0 {
            return Sign::Signed(publisher);
        }
        if hr == TRUST_E_NOSIGNATURE || hr == TRUST_E_SUBJECT_FORM_UNKNOWN || hr == TRUST_E_PROVIDER_UNKNOWN {
            return catalog_signature(path).unwrap_or(Sign::Unsigned);
        }
        Sign::Bad
    }
}

unsafe fn trust_data() -> windows_sys::Win32::Security::WinTrust::WINTRUST_DATA {
    use windows_sys::Win32::Security::WinTrust::*;
    WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    }
}

/// WinVerifyTrust и имя того, кто подписал. Состояние закрывается.
unsafe fn verify(data: &mut windows_sys::Win32::Security::WinTrust::WINTRUST_DATA) -> (i32, String) {
    use windows_sys::Win32::Security::Cryptography::CertGetNameStringW;
    use windows_sys::Win32::Security::WinTrust::*;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let hr = WinVerifyTrust(null_mut(), &mut action, data as *mut _ as *mut c_void);
    let mut publisher = String::new();
    if hr == 0 {
        let prov = WTHelperProvDataFromStateData(data.hWVTStateData);
        if !prov.is_null() {
            let sgnr = WTHelperGetProvSignerFromChain(prov, 0, 0, 0);
            if !sgnr.is_null() && (*sgnr).csCertChain > 0 && !(*sgnr).pasCertChain.is_null() {
                let cert = (*(*sgnr).pasCertChain).pCert;
                let mut buf = [0u16; 256];
                let n = CertGetNameStringW(cert, 4 /* SIMPLE_DISPLAY */, 0, null(), buf.as_mut_ptr(), buf.len() as u32);
                if n > 1 {
                    publisher = String::from_utf16_lossy(&buf[..n as usize - 1]);
                }
            }
        }
    }
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    WinVerifyTrust(null_mut(), &mut action, data as *mut _ as *mut c_void);
    (hr, publisher)
}

unsafe fn catalog_signature(path: &str) -> Option<Sign> {
    use windows_sys::Win32::Security::Cryptography::Catalog::*;
    use windows_sys::Win32::Security::WinTrust::*;
    use windows_sys::Win32::Storage::FileSystem::*;
    let wpath = wide(path);
    let file: HANDLE = CreateFileW(wpath.as_ptr(), GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, null(), OPEN_EXISTING, 0, null_mut());
    if file == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut result = None;
    // каталоги бывают с SHA-256 и со старым SHA-1
    for alg in [Some("SHA256"), None] {
        let walg = alg.map(wide);
        let mut admin = 0isize;
        if CryptCATAdminAcquireContext2(&mut admin, &DRIVER_ACTION_VERIFY, walg.as_ref().map_or(null(), |w| w.as_ptr()), null(), 0) == 0 {
            continue;
        }
        let mut hash = [0u8; 64];
        let mut size = hash.len() as u32;
        if CryptCATAdminCalcHashFromFileHandle2(admin, file, &mut size, hash.as_mut_ptr(), 0) != 0 {
            let cat = CryptCATAdminEnumCatalogFromHash(admin, hash.as_ptr(), size, 0, null_mut());
            if cat != 0 {
                let mut info = CATALOG_INFO { cbStruct: std::mem::size_of::<CATALOG_INFO>() as u32, ..Default::default() };
                if CryptCATCatalogInfoFromContext(cat, &mut info, 0) != 0 {
                    let tag = wide(&hash[..size as usize].iter().map(|b| format!("{b:02X}")).collect::<String>());
                    let mut ci = WINTRUST_CATALOG_INFO {
                        cbStruct: std::mem::size_of::<WINTRUST_CATALOG_INFO>() as u32,
                        pcwszCatalogFilePath: info.wszCatalogFile.as_ptr(),
                        pcwszMemberTag: tag.as_ptr(),
                        pcwszMemberFilePath: wpath.as_ptr(),
                        hMemberFile: file,
                        pbCalculatedFileHash: hash.as_mut_ptr(),
                        cbCalculatedFileHash: size,
                        hCatAdmin: admin,
                        ..Default::default()
                    };
                    let mut data = trust_data();
                    data.dwUnionChoice = WTD_CHOICE_CATALOG;
                    data.Anonymous.pCatalog = &mut ci;
                    let (hr, publisher) = verify(&mut data);
                    result = Some(if hr == 0 { Sign::Signed(publisher) } else { Sign::Bad });
                }
                CryptCATAdminReleaseCatalogContext(admin, cat, 0);
            }
        }
        CryptCATAdminReleaseContext(admin, 0);
        if result.is_some() {
            break;
        }
    }
    CloseHandle(file);
    result
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---------------------------------------------------------------- автозагрузка

/// Записи автозагрузки (без проверки подписи) — для «Советов кота».
pub fn startup_items_pub() -> Vec<Startup> {
    startup_items()
}

fn startup_items() -> Vec<Startup> {
    use crate::autorun::{Loc, PlaceKind};
    let mut out = Vec::new();
    for place in crate::autorun::places() {
        let machine = place.machine;
        match place.kind {
            PlaceKind::Reg { key, approved } => {
                // отметки бывают и в соседнем ключе (Run / Run32) — смотрим оба
                let other = if approved.ends_with("Run32") { approved.trim_end_matches("32").to_string() } else { format!("{approved}32") };
                let marks: Vec<_> = crate::autorun::reg_values(machine, &approved).into_iter().chain(crate::autorun::reg_values(machine, &other)).collect();
                for (name, data) in crate::autorun::reg_values(machine, &key) {
                    let command = String::from_utf16_lossy(&data).trim_end_matches('\0').to_string();
                    if command.trim().is_empty() {
                        continue;
                    }
                    let on = enabled(&marks, &name);
                    let loc = Loc::Reg { machine, key: key.clone(), approved: approved.clone(), value: name.clone() };
                    out.push(item(name, command, place.source, on, loc));
                }
            }
            PlaceKind::Folder { dir, approved } => {
                // папки «Автозагрузка»: ярлыки и файлы
                let marks = crate::autorun::reg_values(machine, &approved);
                let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                for e in rd.flatten() {
                    let file = e.file_name().to_string_lossy().into_owned();
                    if file.eq_ignore_ascii_case("desktop.ini") {
                        continue;
                    }
                    let full = e.path().to_string_lossy().into_owned();
                    let target = if file.to_lowercase().ends_with(".lnk") { lnk_target(&full).unwrap_or_default() } else { full.clone() };
                    let name = file.trim_end_matches(".lnk").to_string();
                    let on = enabled(&marks, &file);
                    let loc = Loc::Folder { machine, file: full, approved: approved.clone() };
                    let mut s = item(name, target.clone(), place.source, on, loc);
                    s.path = target;
                    out.push(s);
                }
            }
        }
    }
    out
}

fn item(name: String, command: String, source: &'static str, on: bool, loc: crate::autorun::Loc) -> Startup {
    let path = exe_from_command(&command);
    Startup { name, command, path, source, on, exists: false, sign: Sign::Unknown, reasons: Vec::new(), suspicious: false, loc }
}

/// «Диспетчер задач» хранит выключенные пункты: первый байт нечётный — выключено.
fn enabled(approved: &[(String, Vec<u16>)], name: &str) -> bool {
    approved
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .and_then(|(_, d)| d.first())
        .is_none_or(|b| (b & 0xFF) % 2 == 0)
}

/// Значения ключа реестра: имя и данные (как u16, строки так и читаются).
pub fn reg_values(root: windows_sys::Win32::System::Registry::HKEY, key: &str) -> Vec<(String, Vec<u16>)> {
    use windows_sys::Win32::System::Registry::*;
    let mut out = Vec::new();
    unsafe {
        let mut h: HKEY = null_mut();
        let k = wide(key);
        if RegOpenKeyExW(root, k.as_ptr(), 0, KEY_READ, &mut h) != 0 {
            return out;
        }
        for i in 0.. {
            let mut name = [0u16; 512];
            let mut nlen = name.len() as u32;
            let mut data = vec![0u16; 2048];
            let mut dlen = (data.len() * 2) as u32;
            let mut ty = 0u32;
            let r = RegEnumValueW(h, i, name.as_mut_ptr(), &mut nlen, null_mut(), &mut ty, data.as_mut_ptr() as *mut u8, &mut dlen);
            if r != 0 {
                break;
            }
            let mut d = data[..(dlen as usize).div_ceil(2)].to_vec();
            if ty == REG_EXPAND_SZ {
                d = expand(&String::from_utf16_lossy(&d)).encode_utf16().collect();
            }
            out.push((String::from_utf16_lossy(&name[..nlen as usize]), d));
        }
        RegCloseKey(h);
    }
    out
}

fn expand(s: &str) -> String {
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    let src = wide(s.trim_end_matches('\0'));
    let mut buf = vec![0u16; 2048];
    let n = unsafe { ExpandEnvironmentStringsW(src.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    if n == 0 || n as usize > buf.len() {
        return s.to_string();
    }
    String::from_utf16_lossy(&buf[..n as usize - 1])
}

/// Какой exe запускает команда: «"C:\a b\x.exe" --flag» → C:\a b\x.exe.
pub fn exe_from_command(cmd: &str) -> String {
    let cmd = expand(cmd.trim());
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        return rest.split('"').next().unwrap_or("").to_string();
    }
    let lower = cmd.to_lowercase();
    for ext in [".exe", ".bat", ".cmd", ".vbs", ".js", ".lnk"] {
        if let Some(i) = lower.find(ext) {
            return cmd[..i + ext.len()].to_string();
        }
    }
    cmd.split(' ').next().unwrap_or("").to_string()
}

/// Куда ведёт ярлык (IShellLink).
fn lnk_target(lnk: &str) -> Option<String> {
    use windows_sys::core::GUID;
    use windows_sys::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    const CLSID_SHELL_LINK: GUID = GUID::from_u128(0x00021401_0000_0000_C000_000000000046);
    const IID_SHELL_LINK: GUID = GUID::from_u128(0x000214F9_0000_0000_C000_000000000046);
    const IID_PERSIST_FILE: GUID = GUID::from_u128(0x0000010B_0000_0000_C000_000000000046);
    unsafe fn method<T: Copy>(obj: *mut c_void, slot: usize) -> T {
        let vtbl = *(obj as *const *const usize);
        std::mem::transmute_copy(&*vtbl.add(slot))
    }
    unsafe {
        let mut link: *mut c_void = null_mut();
        if CoCreateInstance(&CLSID_SHELL_LINK, null_mut(), CLSCTX_INPROC_SERVER, &IID_SHELL_LINK, &mut link) < 0 || link.is_null() {
            return None;
        }
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        type Qi = unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32;
        let mut pf: *mut c_void = null_mut();
        let mut out = None;
        if method::<Qi>(link, 0)(link, &IID_PERSIST_FILE, &mut pf) >= 0 && !pf.is_null() {
            let w = wide(lnk);
            type Load = unsafe extern "system" fn(*mut c_void, *const u16, u32) -> i32;
            if method::<Load>(pf, 5)(pf, w.as_ptr(), 0) >= 0 {
                let mut buf = [0u16; 1024];
                type GetPath = unsafe extern "system" fn(*mut c_void, *mut u16, i32, *mut c_void, u32) -> i32;
                if method::<GetPath>(link, 3)(link, buf.as_mut_ptr(), buf.len() as i32, null_mut(), 0) >= 0 {
                    let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
                    out = (n > 0).then(|| String::from_utf16_lossy(&buf[..n]));
                }
            }
            method::<Release>(pf, 2)(pf);
        }
        method::<Release>(link, 2)(link);
        out
    }
}

// ---------------------------------------------------------------- проверка файла

/// SHA-256 файла (для VirusTotal), строчными hex.
pub fn sha256(path: &str) -> Option<String> {
    use std::io::Read;
    use windows_sys::Win32::Security::Cryptography::*;
    let mut f = std::fs::File::open(path).ok()?;
    unsafe {
        let mut alg: BCRYPT_ALG_HANDLE = null_mut();
        let id = wide("SHA256");
        if BCryptOpenAlgorithmProvider(&mut alg, id.as_ptr(), null(), 0) != 0 {
            return None;
        }
        let mut hh: BCRYPT_HASH_HANDLE = null_mut();
        let mut out = None;
        if BCryptCreateHash(alg, &mut hh, null_mut(), 0, null(), 0, 0) == 0 {
            let mut buf = vec![0u8; 1 << 20];
            let mut ok = true;
            loop {
                match f.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if BCryptHashData(hh, buf.as_ptr(), n as u32, 0) != 0 {
                            ok = false;
                            break;
                        }
                    }
                    Err(_) => {
                        ok = false;
                        break;
                    }
                }
            }
            let mut digest = [0u8; 32];
            if ok && BCryptFinishHash(hh, digest.as_mut_ptr(), 32, 0) == 0 {
                out = Some(digest.iter().map(|b| format!("{b:02x}")).collect());
            }
            BCryptDestroyHash(hh);
        }
        BCryptCloseAlgorithmProvider(alg, 0);
        out
    }
}

/// Итог проверки Защитником.
#[derive(Clone, Debug, PartialEq)]
pub enum Defender {
    Clean,
    Threat,
    /// Защитник выключен или не ответил.
    Unavailable(String),
}

/// Проверка одного файла Защитником Windows, локально (MpCmdRun, без прав администратора).
/// Ничего не удаляет: `-DisableRemediation`.
pub fn defender_scan(path: &str) -> Defender {
    use std::os::windows::process::CommandExt;
    let Some(exe) = mpcmdrun() else {
        return Defender::Unavailable("Защитник Windows не найден — возможно, стоит другой антивирус".into());
    };
    let child = std::process::Command::new(exe)
        .args(["-Scan", "-ScanType", "3", "-File", path, "-DisableRemediation"])
        .creation_flags(0x0800_0000) // без окна
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return Defender::Unavailable("Защитник не запустился".into());
    };
    let t = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                return match st.code() {
                    Some(0) => Defender::Clean,
                    Some(2) => Defender::Threat,
                    c => Defender::Unavailable(format!("Защитник не смог проверить (код {})", c.unwrap_or(-1))),
                };
            }
            Ok(None) if t.elapsed() < Duration::from_secs(180) => std::thread::sleep(Duration::from_millis(200)),
            _ => {
                let _ = child.kill();
                return Defender::Unavailable("Защитник слишком долго думал".into());
            }
        }
    }
}

fn mpcmdrun() -> Option<std::path::PathBuf> {
    let pd = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    let platform = std::path::Path::new(&pd).join(r"Microsoft\Windows Defender\Platform");
    let mut dirs: Vec<_> = std::fs::read_dir(platform).ok().into_iter().flatten().flatten().map(|e| e.path()).collect();
    dirs.sort();
    if let Some(p) = dirs.iter().rev().map(|d| d.join("MpCmdRun.exe")).find(|p| p.is_file()) {
        return Some(p);
    }
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    Some(std::path::Path::new(&pf).join(r"Windows Defender\MpCmdRun.exe")).filter(|p| p.is_file())
}

/// Закрыть все процессы программы. Только по кнопке и после «Точно?».
pub fn kill(pids: &[u32]) -> usize {
    let mut n = 0;
    for &pid in pids {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if !h.is_null() {
                if TerminateProcess(h, 1) != 0 {
                    n += 1;
                }
                CloseHandle(h);
            }
        }
    }
    n
}

/// Показать файл в Проводнике, выделенным.
pub fn reveal(path: &str) {
    use std::os::windows::process::CommandExt;
    // Проводник понимает только /select,"путь" — кавычки вокруг всего аргумента он не разбирает
    // и открывает «Документы». Поэтому командную строку собираем сами.
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cat_is_not_a_flea() {
        assert!(is_cat(r"C:\Users\a\AppData\Local\ClaudeCat\claudecat.exe"));
        assert!(is_cat(r"C:\Users\a\AppData\Local\ClaudeCat\claudecat.old-2188.exe"));
        assert!(!is_cat(r"C:\Temp\notclaudecat.exe"));
        assert!(!is_cat(r"C:\Temp\claudecat.old-1.dll"));
    }

    #[test]
    fn gpu_per_process() {
        let items = vec![
            ("pid_100_luid_0x0_0x1_phys_0_eng_0_engtype_3D".to_string(), 20.0),
            ("pid_100_luid_0x0_0x1_phys_0_eng_1_engtype_3D".to_string(), 15.0),
            ("pid_100_luid_0x0_0x1_phys_0_eng_5_engtype_VideoDecode".to_string(), 30.0),
            ("pid_7_luid_0x0_0x1_phys_0_eng_0_engtype_Copy".to_string(), 2.0),
            ("_Total".to_string(), 99.0),
        ];
        let g = gpu_by_pid(&items);
        assert_eq!(g.get(&100), Some(&35.0));
        assert_eq!(g.get(&7), Some(&2.0));
        assert_eq!(g.len(), 2);
    }

    #[test]
    fn judging() {
        let user = r"C:\Users\Admin";
        let (r, sus) = judge(&format!(r"{user}\AppData\Local\Temp\x\run.exe"), &Sign::Unsigned);
        assert!(sus && r[0].contains("Temp"), "{r:?}");
        assert!(judge(&format!(r"{user}\Downloads\setup.exe"), &Sign::Signed("X".into())).1);
        assert!(judge(&format!(r"{user}\AppData\Roaming\svchost.exe"), &Sign::Signed("X".into())).1);
        let (r, sus) = judge(&format!(r"{user}\AppData\Roaming\svch0st.exe"), &Sign::Signed("X".into()));
        assert!(sus && r[0].contains("svchost.exe"), "{r:?}");
        assert!(!judge(r"C:\Windows\System32\svchost.exe", &Sign::Signed("Microsoft Windows".into())).1);
        assert!(judge(&format!(r"{user}\AppData\Roaming\upd\upd.exe"), &Sign::Unsigned).1, "без подписи в Roaming");
        let (r, sus) = judge(r"D:\Games\Terraria\Terraria.exe", &Sign::Unsigned);
        assert!(!sus && r == ["без подписи"], "игра без подписи — не блоха");
        assert!(!judge(&format!(r"{user}\AppData\Local\Programs\Tool\tool.exe"), &Sign::Unsigned).1);
        assert!(!judge(&format!(r"{user}\AppData\Roaming\npm\node_modules\x\bin\x.exe"), &Sign::Unsigned).1, "npm — не блоха");
        assert!(judge(r"C:\Program Files\App\app.exe", &Sign::Bad).1);
        assert!(near("svch0st.exe", "svchost.exe") && !near("scvhost.exe", "svchost.exe") && near("svchostt.exe", "svchost.exe"));
        assert!(!near("chrome.exe", "svchost.exe"));
    }

    #[test]
    fn commands() {
        assert_eq!(exe_from_command(r#""C:\Program Files\A B\a.exe" --min"#), r"C:\Program Files\A B\a.exe");
        assert_eq!(exe_from_command(r"C:\Tools\x.exe -silent"), r"C:\Tools\x.exe");
        assert!(script_launcher(r"powershell.exe -w hidden -enc AAA").is_some());
        assert!(script_launcher(r#""C:\Program Files\Steam\steam.exe" -silent"#).is_none());
        let approved = vec![("Steam".to_string(), vec![0x0003u16]), ("Discord".to_string(), vec![0x0002u16])];
        assert!(!enabled(&approved, "steam") && enabled(&approved, "Discord") && enabled(&approved, "Other"));
    }

    /// Что видят «Блохи» на этом компьютере: cargo test live_fleas -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_fleas() {
        let t = Instant::now();
        for p in [r"C:\Windows\System32\notepad.exe", r"C:\Windows\explorer.exe", r"C:\Windows\System32\svchost.exe"] {
            println!("{p}: {:?}", signature(p));
        }
        println!("подписи: {:?}", t.elapsed());
        let mut sc = Scanner::default();
        let t = Instant::now();
        sc.scan(true);
        println!("первый осмотр {:?}", t.elapsed());
        std::thread::sleep(Duration::from_secs(2));
        let t = Instant::now();
        let r = sc.scan(true);
        println!("второй {:?}; процессов {}, скрыто {}", t.elapsed(), r.seen, r.hidden);
        for p in r.progs.iter().take(6) {
            println!("  {} — {} МБ, {:.1}%, {}", p.name, p.mem >> 20, p.cpu, p.sign.text());
        }
        for p in r.progs.iter().filter(|p| p.suspicious) {
            println!("  ПОДОЗРИТЕЛЬНЫЙ {} ({}) {:?}", p.name, p.path, p.reasons);
        }
        println!("без подписи: {}", r.progs.iter().filter(|p| !p.sign.signed()).map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "));
        for s in &r.startup {
            println!("  автозагрузка: {} [{}] вкл={} {} {:?} {}", s.name, s.source, s.on, s.sign.text(), s.reasons, s.path);
        }
        let t = Instant::now();
        println!("sha256 notepad {:?} за {:?}", sha256(r"C:\Windows\System32\notepad.exe"), t.elapsed());
    }

    /// Защитник на безобидном файле: cargo test live_defender -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_defender() {
        let t = Instant::now();
        println!("{:?} за {:?}", defender_scan(r"C:\Windows\System32\notepad.exe"), t.elapsed());
    }
}
