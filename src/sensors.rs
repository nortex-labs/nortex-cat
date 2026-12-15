//! Мурометр: датчики компьютера без прав администратора и сторонних программ.
//!
//! - процессор, диски, сеть, загрузка видеокарт, термозоны — счётчики Windows (PDH);
//! - память, время работы, место на дисках, батарея — обычные функции Windows;
//! - названия видеокарт и объём их памяти — DXGI (без создания устройства);
//! - температура и ватты NVIDIA — NVML из драйвера. Спрашиваем, только пока
//!   видеокарта уже работает: опрос спящей дискретной видеокарты ноутбука
//!   разбудил бы её и тратил батарею. Библиотеку открываем на один опрос
//!   и сразу закрываем, чтобы не держать видеокарту проснувшейся.

use crate::win::wide;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Performance::*;

/// Сколько секунд истории хранить для графиков.
pub const HISTORY: usize = 60;

#[derive(Clone, Default, Debug)]
pub struct Gpu {
    pub name: String,
    pub luid: String,
    pub nvidia: bool,
    /// Загрузка, %.
    pub load: f32,
    pub vram_used: u64,
    pub vram_total: u64,
    pub temp: Option<f32>,
    /// Потребление, Вт.
    pub power: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Disk {
    /// «C:»
    pub root: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub removable: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Battery {
    pub percent: u8,
    pub on_ac: bool,
    pub charging: bool,
    /// Ватты: плюс — заряжается, минус — разряжается.
    pub rate_w: Option<f32>,
    /// Сколько осталось от заводской ёмкости, %.
    pub health: Option<f32>,
    pub secs_left: Option<u64>,
}

#[derive(Clone, Default, Debug)]
pub struct Snapshot {
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub cpu_mhz: Option<f32>,
    pub ram_used: u64,
    pub ram_total: u64,
    pub disks: Vec<Disk>,
    pub disk_read: f64,
    pub disk_write: f64,
    pub disk_active: f32,
    pub net_down: f64,
    pub net_up: f64,
    pub gpus: Vec<Gpu>,
    /// Температура ноутбука (термозона ACPI), °C.
    pub temp: Option<f32>,
    pub battery: Option<Battery>,
    pub uptime: u64,
    pub fps: crate::fps::Fps,
}

impl Snapshot {
    pub fn ram_pct(&self) -> f32 {
        if self.ram_total == 0 {
            0.0
        } else {
            self.ram_used as f32 * 100.0 / self.ram_total as f32
        }
    }

    /// Главная видеокарта: дискретная, если есть, иначе первая.
    pub fn main_gpu(&self) -> Option<&Gpu> {
        self.gpus.iter().find(|g| g.nvidia).or_else(|| self.gpus.first())
    }
}

#[derive(Default, Clone)]
pub struct History {
    pub cpu: VecDeque<f32>,
    pub ram: VecDeque<f32>,
    pub down: VecDeque<f32>,
    pub up: VecDeque<f32>,
    pub gpu: HashMap<String, VecDeque<f32>>,
    /// Графики Мурометра за минуту, 5 минут и час: «cpu», «ram», «down», «up», «gpu:<luid>».
    pub tracks: HashMap<String, [Track; 3]>,
}

/// Шаг точки графика, секунды: минута по секунде, 5 минут по 5 секунд, час по минуте.
pub const STEPS: [u64; 3] = [1, 5, 60];

/// Ряд точек с шагом по времени: среднее за шаг, последняя точка — текущий, ещё не законченный шаг.
#[derive(Clone, Debug, Default)]
pub struct Track {
    pub vals: VecDeque<f32>,
    /// Номер шага последней точки (секунды Unix / шаг).
    pub last: u64,
    sum: f32,
    n: u32,
}

impl Track {
    pub fn add(&mut self, v: f32, now: u64, step: u64) {
        let b = now / step;
        if self.vals.is_empty() || b != self.last {
            // пропущенные шаги (котик спал) — продолжаем последним значением, не больше графика
            let gap = if self.vals.is_empty() { 0 } else { b.saturating_sub(self.last + 1).min(HISTORY as u64) };
            let prev = self.vals.back().copied().unwrap_or(v);
            for _ in 0..gap {
                self.vals.push_back(prev);
            }
            self.vals.push_back(v);
            self.last = b;
            self.sum = v;
            self.n = 1;
        } else {
            self.sum += v;
            self.n += 1;
            if let Some(x) = self.vals.back_mut() {
                *x = self.sum / self.n as f32;
            }
        }
        while self.vals.len() > HISTORY {
            self.vals.pop_front();
        }
    }

    /// Секунды Unix точки номер `i`.
    pub fn time_of(&self, i: usize, step: u64) -> u64 {
        (self.last - (self.vals.len() - 1 - i) as u64) * step
    }
}

fn track(h: &mut History, key: &str, v: f32, now: u64) {
    let t = h.tracks.entry(key.to_string()).or_default();
    for (k, step) in STEPS.iter().enumerate() {
        t[k].add(v, now, *step);
    }
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() >= HISTORY {
        q.pop_front();
    }
    q.push_back(v);
}

// ---------------------------------------------------------------- PDH

const FMT: u32 = PDH_FMT_DOUBLE | 0x8000; // PDH_FMT_NOCAP100: «% Processor Utility» бывает больше 100

pub(crate) struct Pdh {
    q: PDH_HQUERY,
    c: HashMap<&'static str, PDH_HCOUNTER>,
}

impl Pdh {
    pub(crate) fn new(list: &[(&'static str, &str)]) -> Option<Pdh> {
        let mut q: PDH_HQUERY = null_mut();
        if unsafe { PdhOpenQueryW(null(), 0, &mut q) } != 0 {
            return None;
        }
        let mut c = HashMap::new();
        for (key, path) in list {
            let p = wide(path);
            let mut h: PDH_HCOUNTER = null_mut();
            if unsafe { PdhAddEnglishCounterW(q, p.as_ptr(), 0, &mut h) } == 0 {
                c.insert(*key, h);
            }
        }
        Some(Pdh { q, c })
    }

    pub(crate) fn collect(&self) {
        unsafe { PdhCollectQueryData(self.q) };
    }

    fn value(&self, key: &str) -> Option<f64> {
        let h = *self.c.get(key)?;
        let mut v = PDH_FMT_COUNTERVALUE::default();
        let ok = unsafe { PdhGetFormattedCounterValue(h, FMT, null_mut(), &mut v) } == 0;
        (ok && (v.CStatus == 0 || v.CStatus == PDH_CSTATUS_NEW_DATA)).then_some(unsafe { v.Anonymous.doubleValue })
    }

    pub(crate) fn array(&self, key: &str) -> Vec<(String, f64)> {
        let Some(&h) = self.c.get(key) else { return Vec::new() };
        let (mut size, mut count) = (0u32, 0u32);
        unsafe {
            let r = PdhGetFormattedCounterArrayW(h, FMT, &mut size, &mut count, null_mut());
            if r != PDH_MORE_DATA || size == 0 {
                return Vec::new();
            }
            // буфер с запасом: строки имён лежат в нём же после массива
            let n = (size as usize).div_ceil(std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>()) + 1;
            let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![Default::default(); n];
            if PdhGetFormattedCounterArrayW(h, FMT, &mut size, &mut count, buf.as_mut_ptr()) != 0 {
                return Vec::new();
            }
            buf[..count as usize]
                .iter()
                .filter(|it| it.FmtValue.CStatus == 0 || it.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA)
                .map(|it| (from_wide_ptr(it.szName), it.FmtValue.Anonymous.doubleValue))
                .collect()
        }
    }
}

impl Drop for Pdh {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.q) };
    }
}

unsafe fn from_wide_ptr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

const COUNTERS: &[(&str, &str)] = &[
    ("cpu", r"\Processor Information(_Total)\% Processor Utility"),
    ("cores", r"\Processor Information(*)\% Processor Utility"),
    ("perf", r"\Processor Information(_Total)\% Processor Performance"),
    ("freq", r"\Processor Information(_Total)\Processor Frequency"),
    ("dread", r"\PhysicalDisk(_Total)\Disk Read Bytes/sec"),
    ("dwrite", r"\PhysicalDisk(_Total)\Disk Write Bytes/sec"),
    ("didle", r"\PhysicalDisk(_Total)\% Idle Time"),
    ("down", r"\Network Interface(*)\Bytes Received/sec"),
    ("up", r"\Network Interface(*)\Bytes Sent/sec"),
    ("gpu", r"\GPU Engine(*)\Utilization Percentage"),
    ("vram", r"\GPU Adapter Memory(*)\Dedicated Usage"),
    ("tz", r"\Thermal Zone Information(*)\Temperature"),
];

/// «pid_2208_luid_0x00000000_0x000102d5_phys_0_eng_0_engtype_3D» → «0x00000000_0x000102d5».
fn luid_of(instance: &str) -> Option<String> {
    let s = instance.to_ascii_lowercase();
    let i = s.find("luid_")? + 5;
    let rest = &s[i..];
    let end = rest.find("_phys").unwrap_or(rest.len());
    Some(rest[..end].to_string())
}

/// Загрузка видеокарт как в Диспетчере задач: сумма по процессам для каждого
/// типа движка (3D, копирование, видео…), берём самый загруженный тип.
fn gpu_loads(items: &[(String, f64)]) -> HashMap<String, f32> {
    let mut by_engine: HashMap<(String, String), f64> = HashMap::new();
    for (name, v) in items {
        let Some(luid) = luid_of(name) else { continue };
        let lower = name.to_ascii_lowercase();
        let eng = lower.rsplit("engtype_").next().unwrap_or("").to_string();
        *by_engine.entry((luid, eng)).or_default() += v;
    }
    let mut out: HashMap<String, f32> = HashMap::new();
    for ((luid, _), v) in by_engine {
        let e = out.entry(luid).or_default();
        *e = e.max(v.min(100.0) as f32);
    }
    out
}

/// Ядра: экземпляры «0,0», «0,1»… по порядку номера, без «_Total».
fn core_loads(items: &[(String, f64)]) -> Vec<f32> {
    let mut v: Vec<(u32, u32, f32)> = items
        .iter()
        .filter(|(n, _)| !n.contains("_Total"))
        .filter_map(|(n, x)| {
            let (g, c) = n.split_once(',')?;
            Some((g.trim().parse().ok()?, c.trim().parse().ok()?, (*x as f32).clamp(0.0, 100.0)))
        })
        .collect();
    v.sort_by_key(|&(g, c, _)| (g, c));
    v.into_iter().map(|(_, _, x)| x).collect()
}

// ---------------------------------------------------------------- DXGI

#[repr(C)]
struct AdapterDesc1 {
    description: [u16; 128],
    vendor: u32,
    device: u32,
    subsys: u32,
    revision: u32,
    dedicated_video: usize,
    dedicated_system: usize,
    shared_system: usize,
    luid_low: u32,
    luid_high: i32,
    flags: u32,
}

const IID_IDXGIFACTORY1: GUID = GUID::from_u128(0x770aae78_f26f_4dba_a829_253c83d1b387);

/// Видеокарты: (название, luid, производитель, объём своей памяти).
fn adapters() -> Vec<(String, String, u32, u64)> {
    let mut out = Vec::new();
    unsafe {
        let lib = LoadLibraryW(wide("dxgi.dll").as_ptr());
        if lib.is_null() {
            return out;
        }
        let Some(f) = GetProcAddress(lib, c"CreateDXGIFactory1".as_ptr() as _) else { return out };
        let create: unsafe extern "system" fn(*const GUID, *mut *mut c_void) -> i32 = std::mem::transmute(f);
        let mut fac: *mut c_void = null_mut();
        if create(&IID_IDXGIFACTORY1, &mut fac) < 0 || fac.is_null() {
            return out;
        }
        let vt = *(fac as *const *const usize);
        // IUnknown (3) + IDXGIObject (4) + IDXGIFactory (5) → EnumAdapters1 = 12
        let enum1: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 = std::mem::transmute(*vt.add(12));
        let release = |p: *mut c_void| {
            let vt = *(p as *const *const usize);
            let r: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vt.add(2));
            r(p);
        };
        for i in 0..8 {
            let mut ad: *mut c_void = null_mut();
            if enum1(fac, i, &mut ad) < 0 || ad.is_null() {
                break;
            }
            let avt = *(ad as *const *const usize);
            // IUnknown (3) + IDXGIObject (4) + IDXGIAdapter (3) → GetDesc1 = 10
            let desc1: unsafe extern "system" fn(*mut c_void, *mut AdapterDesc1) -> i32 = std::mem::transmute(*avt.add(10));
            let mut d: AdapterDesc1 = std::mem::zeroed();
            if desc1(ad, &mut d) >= 0 && d.flags & 2 == 0 {
                let n = d.description.iter().position(|&c| c == 0).unwrap_or(128);
                let name = String::from_utf16_lossy(&d.description[..n]).trim().to_string();
                let luid = format!("0x{:08x}_0x{:08x}", d.luid_high as u32, d.luid_low);
                out.push((name, luid, d.vendor, d.dedicated_video as u64));
            }
            release(ad);
        }
        release(fac);
    }
    out
}

/// «NVIDIA GeForce RTX 4050 Laptop GPU» → «RTX 4050 Laptop», «AMD Radeon 740M Graphics» → «Radeon 740M».
pub fn short_gpu_name(name: &str) -> String {
    let mut s = name.to_string();
    for junk in ["NVIDIA ", "GeForce ", "AMD ", "Intel(R) ", " Graphics", " GPU"] {
        s = s.replace(junk, "");
    }
    s.trim().to_string()
}

// ---------------------------------------------------------------- NVML

/// Температура и ватты первой видеокарты NVIDIA. Открывает и закрывает NVML.
fn nvml_read() -> Option<(Option<f32>, Option<f32>)> {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let candidates = [
        format!(r"{root}\System32\nvml.dll"),
        r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll".to_string(),
    ];
    unsafe {
        let lib = candidates.iter().map(|p| LoadLibraryW(wide(p).as_ptr())).find(|h| !h.is_null())?;
        let get = |name: &std::ffi::CStr| GetProcAddress(lib, name.as_ptr() as _);
        let result = (|| {
            let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(get(c"nvmlInit_v2")?);
            let shutdown: unsafe extern "C" fn() -> i32 = std::mem::transmute(get(c"nvmlShutdown")?);
            let by_index: unsafe extern "C" fn(u32, *mut *mut c_void) -> i32 =
                std::mem::transmute(get(c"nvmlDeviceGetHandleByIndex_v2")?);
            let temp_fn: unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32 =
                std::mem::transmute(get(c"nvmlDeviceGetTemperature")?);
            let power_fn: unsafe extern "C" fn(*mut c_void, *mut u32) -> i32 =
                std::mem::transmute(get(c"nvmlDeviceGetPowerUsage")?);
            if init() != 0 {
                return None;
            }
            let mut dev: *mut c_void = null_mut();
            let mut out = None;
            if by_index(0, &mut dev) == 0 {
                let (mut t, mut p) = (0u32, 0u32);
                let temp = (temp_fn(dev, 0, &mut t) == 0).then_some(t as f32);
                let power = (power_fn(dev, &mut p) == 0).then_some(p as f32 / 1000.0);
                out = Some((temp, power));
            }
            shutdown();
            out
        })();
        FreeLibrary(lib);
        result
    }
}

// ---------------------------------------------------------------- батарея, диски, память

fn battery() -> Option<Battery> {
    use windows_sys::Win32::System::Power::*;
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 || s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 {
        return None; // 128 — батареи нет
    }
    let mut b = Battery {
        percent: s.BatteryLifePercent,
        on_ac: s.ACLineStatus == 1,
        charging: s.BatteryFlag & 8 != 0,
        secs_left: (s.BatteryLifeTime != u32::MAX && s.ACLineStatus != 1).then_some(s.BatteryLifeTime as u64),
        ..Default::default()
    };
    if let Some((health, rate)) = battery_ioctl() {
        b.health = health;
        b.rate_w = rate.map(|mw| mw as f32 / 1000.0);
    }
    Some(b)
}

/// Износ и мощность через драйвер батареи (без прав администратора).
fn battery_ioctl() -> Option<(Option<f32>, Option<i32>)> {
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows_sys::Win32::Storage::FileSystem::*;
    use windows_sys::Win32::System::Power::*;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    unsafe {
        let set = SetupDiGetClassDevsW(&GUID_DEVCLASS_BATTERY, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        if set == -1 || set == 0 {
            return None;
        }
        let path = (|| {
            let mut did: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            did.cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, null(), &GUID_DEVCLASS_BATTERY, 0, &mut did) == 0 {
                return None;
            }
            let mut need = 0u32;
            SetupDiGetDeviceInterfaceDetailW(set, &did, null_mut(), 0, &mut need, null_mut());
            if need < 8 {
                return None;
            }
            let mut buf = vec![0u64; (need as usize).div_ceil(8) + 1];
            let det = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*det).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &did, det, need, &mut need, null_mut()) == 0 {
                return None;
            }
            Some(from_wide_ptr(std::ptr::addr_of!((*det).DevicePath) as *const u16))
        })();
        SetupDiDestroyDeviceInfoList(set);
        let path = wide(&path?);
        let h = CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        );
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut ret = 0u32;
        let wait = 0u32;
        let mut tag = 0u32;
        let ok = DeviceIoControl(h, IOCTL_BATTERY_QUERY_TAG, &wait as *const u32 as _, 4, &mut tag as *mut u32 as _, 4, &mut ret, null_mut()) != 0
            && tag != 0;
        let mut health = None;
        let mut rate = None;
        if ok {
            let q = BATTERY_QUERY_INFORMATION { BatteryTag: tag, InformationLevel: BatteryInformation, AtRate: 0 };
            let mut info: BATTERY_INFORMATION = std::mem::zeroed();
            if DeviceIoControl(
                h,
                IOCTL_BATTERY_QUERY_INFORMATION,
                &q as *const _ as _,
                std::mem::size_of_val(&q) as u32,
                &mut info as *mut _ as _,
                std::mem::size_of_val(&info) as u32,
                &mut ret,
                null_mut(),
            ) != 0
                && info.Capabilities & 0x4000_0000 == 0 // ёмкость в мВт·ч, а не в процентах
                && info.DesignedCapacity > 0
            {
                health = Some((info.FullChargedCapacity as f32 * 100.0 / info.DesignedCapacity as f32).min(100.0));
            }
            let ws = BATTERY_WAIT_STATUS { BatteryTag: tag, Timeout: 0, PowerState: 0, LowCapacity: 0, HighCapacity: 0 };
            let mut st: BATTERY_STATUS = std::mem::zeroed();
            if DeviceIoControl(
                h,
                IOCTL_BATTERY_QUERY_STATUS,
                &ws as *const _ as _,
                std::mem::size_of_val(&ws) as u32,
                &mut st as *mut _ as _,
                std::mem::size_of_val(&st) as u32,
                &mut ret,
                null_mut(),
            ) != 0
                && st.Rate != i32::MIN
            {
                rate = Some(st.Rate);
            }
        }
        CloseHandle(h);
        Some((health, rate))
    }
}

fn disks() -> Vec<Disk> {
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut out = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let w = wide(&root);
        let kind = unsafe { GetDriveTypeW(w.as_ptr()) };
        if kind != 3 && kind != 2 {
            continue; // только свои диски и флешки, без сети и CD
        }
        let (mut free, mut total, mut _all_free) = (0u64, 0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, &mut total, &mut _all_free) } == 0 || total == 0 {
            continue;
        }
        let mut name = [0u16; 64];
        let label = unsafe {
            if GetVolumeInformationW(w.as_ptr(), name.as_mut_ptr(), 64, null_mut(), null_mut(), null_mut(), null_mut(), 0) != 0 {
                let n = name.iter().position(|&c| c == 0).unwrap_or(0);
                String::from_utf16_lossy(&name[..n])
            } else {
                String::new()
            }
        };
        out.push(Disk { root: root.trim_end_matches('\\').to_string(), label, total, free, removable: kind == 2 });
    }
    out
}

fn memory() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::*;
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return (0, 0);
    }
    (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys)
}

// ---------------------------------------------------------------- датчики

pub struct Sensors {
    pdh: Option<Pdh>,
    adapters: Vec<(String, String, u32, u64)>,
    pub snap: Snapshot,
    pub history: History,
    last_disks: Option<Instant>,
    last_nvml: Option<Instant>,
    nvml: Option<(Option<f32>, Option<f32>)>,
}

impl Sensors {
    pub fn new() -> Sensors {
        let pdh = Pdh::new(COUNTERS);
        if let Some(p) = &pdh {
            p.collect(); // скорости считаются между двумя замерами
        }
        Sensors {
            pdh,
            adapters: adapters(),
            snap: Snapshot::default(),
            history: History::default(),
            last_disks: None,
            last_nvml: None,
            nvml: None,
        }
    }

    /// Перечитать диски на следующем замере (вставили или вынули флешку).
    pub fn refresh_disks(&mut self) {
        self.last_disks = None;
    }

    /// Новый замер. Вызывать раз в секунду.
    pub fn sample(&mut self) -> &Snapshot {
        let now = Instant::now();
        let mut s = std::mem::take(&mut self.snap);
        if let Some(p) = &self.pdh {
            p.collect();
            s.cpu = p.value("cpu").unwrap_or(0.0).clamp(0.0, 100.0) as f32;
            s.cores = core_loads(&p.array("cores"));
            s.cpu_mhz = match (p.value("freq"), p.value("perf")) {
                (Some(f), Some(pf)) if f > 0.0 => Some((f * pf / 100.0) as f32),
                _ => None,
            };
            s.disk_read = p.value("dread").unwrap_or(0.0);
            s.disk_write = p.value("dwrite").unwrap_or(0.0);
            s.disk_active = (100.0 - p.value("didle").unwrap_or(100.0)).clamp(0.0, 100.0) as f32;
            s.net_down = p.array("down").iter().map(|(_, v)| v).sum();
            s.net_up = p.array("up").iter().map(|(_, v)| v).sum();
            s.temp = p
                .array("tz")
                .iter()
                .map(|(_, k)| (*k - 273.15) as f32)
                .filter(|c| (5.0..120.0).contains(c))
                .fold(None, |m: Option<f32>, c| Some(m.map_or(c, |m| m.max(c))));
            let loads = gpu_loads(&p.array("gpu"));
            let vram: HashMap<String, u64> =
                p.array("vram").into_iter().filter_map(|(n, v)| Some((luid_of(&n)?, v as u64))).collect();
            s.gpus = self
                .adapters
                .iter()
                .map(|(name, luid, vendor, total)| Gpu {
                    name: name.clone(),
                    luid: luid.clone(),
                    nvidia: *vendor == 0x10DE,
                    load: loads.get(luid).copied().unwrap_or(0.0),
                    vram_used: vram.get(luid).copied().unwrap_or(0),
                    vram_total: *total,
                    temp: None,
                    power: None,
                })
                .collect();
        }
        // NVIDIA: только пока она уже работает, и не чаще раза в 3 секунды
        if let Some(g) = s.gpus.iter_mut().find(|g| g.nvidia) {
            if g.load >= 1.0 {
                if self.last_nvml.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(3)) {
                    self.last_nvml = Some(now);
                    self.nvml = nvml_read();
                }
                if let Some((t, p)) = self.nvml {
                    g.temp = t;
                    g.power = p;
                }
            } else {
                self.nvml = None;
            }
        }
        let (used, total) = memory();
        s.ram_used = used;
        s.ram_total = total;
        if self.last_disks.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(10)) {
            self.last_disks = Some(now);
            s.disks = disks();
        }
        s.battery = battery();
        s.fps = crate::fps::read();
        s.uptime = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 1000;

        let h = &mut self.history;
        push(&mut h.cpu, s.cpu);
        push(&mut h.ram, s.ram_pct());
        push(&mut h.down, s.net_down as f32);
        push(&mut h.up, s.net_up as f32);
        for g in &s.gpus {
            push(h.gpu.entry(g.luid.clone()).or_default(), g.load);
        }
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        track(h, "cpu", s.cpu, unix);
        track(h, "ram", s.ram_pct(), unix);
        track(h, "down", s.net_down as f32, unix);
        track(h, "up", s.net_up as f32, unix);
        for g in &s.gpus {
            track(h, &format!("gpu:{}", g.luid), g.load, unix);
        }
        self.snap = s;
        &self.snap
    }
}

impl Default for Sensors {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------- формат

/// 16 ГБ, 512 МБ, 1,5 ТБ.
pub fn fmt_bytes(b: u64) -> String {
    let b = b as f64;
    const K: f64 = 1024.0;
    if b >= K * K * K * K {
        dec(b / (K * K * K * K), "ТБ")
    } else if b >= K * K * K {
        dec(b / (K * K * K), "ГБ")
    } else if b >= K * K {
        format!("{:.0} МБ", b / (K * K))
    } else {
        format!("{:.0} КБ", b / K)
    }
}

/// Скорость: 0 КБ/с, 640 КБ/с, 1,2 МБ/с, 35 МБ/с.
pub fn fmt_rate(bps: f64) -> String {
    const K: f64 = 1024.0;
    if bps >= K * K * 1000.0 {
        dec(bps / (K * K * K), "ГБ/с")
    } else if bps >= K * 1000.0 {
        dec(bps / (K * K), "МБ/с")
    } else {
        format!("{:.0} КБ/с", bps / K)
    }
}

/// Одна цифра после запятой, пока число меньше 10.
fn dec(v: f64, unit: &str) -> String {
    if v < 9.95 {
        format!("{:.1} {unit}", v).replace('.', ",")
    } else {
        format!("{:.0} {unit}", v)
    }
}

/// 3 дн 4 ч, 5 ч 12 мин, 7 мин.
pub fn fmt_uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs % 86400 / 3600, secs % 3600 / 60);
    if d > 0 {
        format!("{d} дн {h} ч")
    } else if h > 0 {
        format!("{h} ч {m} мин")
    } else {
        format!("{m} мин")
    }
}

/// 2,9 ГГц или 900 МГц.
pub fn fmt_mhz(mhz: f32) -> String {
    if mhz >= 1000.0 {
        format!("{:.1} ГГц", mhz / 1000.0).replace('.', ",")
    } else {
        format!("{:.0} МГц", mhz)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luid_and_gpu_loads() {
        assert_eq!(luid_of("pid_2208_luid_0x00000000_0x000102D5_phys_0_eng_0_engtype_3D").as_deref(), Some("0x00000000_0x000102d5"));
        assert_eq!(luid_of("luid_0x00000000_0x0001217e_phys_0").as_deref(), Some("0x00000000_0x0001217e"));
        let items = vec![
            ("pid_1_luid_0x0_0xa_phys_0_eng_0_engtype_3D".to_string(), 30.0),
            ("pid_2_luid_0x0_0xa_phys_0_eng_0_engtype_3D".to_string(), 25.0),
            ("pid_2_luid_0x0_0xa_phys_0_eng_1_engtype_Copy".to_string(), 40.0),
            ("pid_3_luid_0x0_0xb_phys_0_eng_0_engtype_3D".to_string(), 120.0),
        ];
        let l = gpu_loads(&items);
        assert_eq!(l["0x0_0xa"], 55.0, "3D складывается по процессам и больше копирования");
        assert_eq!(l["0x0_0xb"], 100.0);
    }

    #[test]
    fn cores_in_order() {
        let items = vec![
            ("0,10".to_string(), 10.0),
            ("0,2".to_string(), 2.0),
            ("_Total".to_string(), 50.0),
            ("0,_Total".to_string(), 50.0),
            ("0,0".to_string(), 150.0),
        ];
        assert_eq!(core_loads(&items), vec![100.0, 2.0, 10.0]);
    }

    #[test]
    fn track_steps() {
        let mut t = Track::default();
        t.add(10.0, 100, 5);
        t.add(30.0, 102, 5);
        assert_eq!(t.vals, [20.0]);
        t.add(50.0, 105, 5);
        t.add(70.0, 120, 5);
        // 110 и 115 пропущены — тянем последним значением
        assert_eq!(t.vals, [20.0, 50.0, 50.0, 50.0, 70.0]);
        assert_eq!(t.time_of(0, 5), 100);
        assert_eq!(t.time_of(4, 5), 120);
    }

    #[test]
    fn formats() {
        assert_eq!(fmt_bytes(16 * 1024 * 1024 * 1024), "16 ГБ");
        assert_eq!(fmt_bytes(1536 * 1024 * 1024), "1,5 ГБ");
        assert_eq!(fmt_bytes(300 * 1024 * 1024), "300 МБ");
        assert_eq!(fmt_rate(0.0), "0 КБ/с");
        assert_eq!(fmt_rate(1.2 * 1024.0 * 1024.0), "1,2 МБ/с");
        assert_eq!(fmt_rate(35.0 * 1024.0 * 1024.0), "35 МБ/с");
        assert_eq!(fmt_uptime(3 * 86400 + 4 * 3600 + 59), "3 дн 4 ч");
        assert_eq!(fmt_uptime(5 * 3600 + 12 * 60), "5 ч 12 мин");
        assert_eq!(fmt_mhz(2873.0), "2,9 ГГц");
        assert_eq!(short_gpu_name("NVIDIA GeForce RTX 4050 Laptop GPU"), "RTX 4050 Laptop");
        assert_eq!(short_gpu_name("AMD Radeon 740M Graphics"), "Radeon 740M");
    }

    /// Настоящий замер на этом компьютере: cargo test live_sensors -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_sensors() {
        let mut s = Sensors::new();
        std::thread::sleep(Duration::from_millis(1000));
        let t = Instant::now();
        let snap = s.sample().clone();
        println!("замер за {:?}\n{snap:#?}", t.elapsed());
        let t = Instant::now();
        println!("nvml {:?} за {:?}", nvml_read(), t.elapsed());
        assert!(snap.ram_total > 0);
    }
}
