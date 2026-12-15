//! «Уши» — звук через Windows Core Audio, без лишних программ и прав администратора.
//!
//! - Устройства вывода и ввода, выбор устройства по умолчанию (IPolicyConfig —
//!   тот же способ, что у «Параметров» Windows).
//! - Живой уровень каждого микрофона. Windows меряет вход, только пока его кто-то
//!   слушает, поэтому, пока открыта страница, котик сам открывает каждый микрофон
//!   (и Windows показывает значок микрофона на панели задач).
//! - Микшер: громкость программ, которые сейчас играют звук.
//!
//! Все объекты COM живут в потоке окна (STA). `Ears` существует, только пока
//! открыта страница «Уши».

use crate::sprites::Img;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows_sys::core::{GUID, HRESULT, PCWSTR, PWSTR};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED};

type P = *mut c_void;

const CLSID_MM_ENUM: GUID = GUID::from_u128(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
const IID_MM_ENUM: GUID = GUID::from_u128(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
const IID_ENDPOINT_VOLUME: GUID = GUID::from_u128(0x5CDF2C82_841E_4546_9722_0CF74078229A);
const IID_METER: GUID = GUID::from_u128(0xC02216F6_8C67_4B5B_9D00_D008E73E0064);
const IID_AUDIO_CLIENT: GUID = GUID::from_u128(0x1CB9AD4C_DBFA_4C32_B178_C2F568A703B2);
const IID_CAPTURE_CLIENT: GUID = GUID::from_u128(0xC8ADBD64_E71E_48A0_A4DE_185C395CD317);
const IID_SESSION_MANAGER2: GUID = GUID::from_u128(0x77AA99A0_1BD6_484F_8BC7_2C654C9A9B6F);
const IID_SESSION_CONTROL2: GUID = GUID::from_u128(0xBFB7FF88_7239_4FC9_8FA2_07C950BE9C6D);
const IID_SIMPLE_VOLUME: GUID = GUID::from_u128(0x87CE5498_68D6_44E5_9215_6DA47EF883D8);
const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870AF99C_171D_4F9E_AF0D_E63DF40C2BC9);
const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xF8679F50_850A_41CF_9C72_430F290290C8);

#[repr(C)]
struct PropKey {
    fmtid: GUID,
    pid: u32,
}
const DEVICE_DESC: PropKey = PropKey { fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), pid: 2 };
const DEVICE_FRIENDLY: PropKey = PropKey { fmtid: GUID::from_u128(0xA45C254E_DF1C_4EFD_8020_67D146A850E0), pid: 14 };
const INTERFACE_FRIENDLY: PropKey = PropKey { fmtid: GUID::from_u128(0x026E516E_B814_414B_83CD_856D6FEF4822), pid: 2 };

/// PROPVARIANT на x64: 24 байта, тип в начале, значение со смещения 8.
#[repr(C)]
struct PropVariant {
    vt: u16,
    _r: [u16; 3],
    val: usize,
    _x: usize,
}

#[link(name = "ole32")]
extern "system" {
    fn PropVariantClear(pv: *mut PropVariant) -> HRESULT;
}

const RENDER: i32 = 0;
const CAPTURE: i32 = 1;
const ACTIVE: u32 = 1;
const E_ACCESSDENIED: HRESULT = 0x80070005u32 as i32;

unsafe fn method<T: Copy>(obj: P, slot: usize) -> T {
    let vtbl = *(obj as *const *const usize);
    std::mem::transmute_copy(&*vtbl.add(slot))
}

/// Указатель на объект COM, отпускается сам.
struct Com(P);

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { method::<unsafe extern "system" fn(P) -> u32>(self.0, 2)(self.0) };
        }
    }
}

impl Com {
    fn qi(&self, iid: &GUID) -> Option<Com> {
        let mut out: P = null_mut();
        let f: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT = unsafe { method(self.0, 0) };
        (unsafe { f(self.0, iid, &mut out) } >= 0 && !out.is_null()).then_some(Com(out))
    }

    /// Метод, который отдаёт новый объект через последний аргумент.
    fn get(&self, slot: usize) -> Option<Com> {
        let mut out: P = null_mut();
        let f: unsafe extern "system" fn(P, *mut P) -> HRESULT = unsafe { method(self.0, slot) };
        (unsafe { f(self.0, &mut out) } >= 0 && !out.is_null()).then_some(Com(out))
    }

    fn f32(&self, slot: usize) -> Option<f32> {
        let mut v = 0f32;
        let f: unsafe extern "system" fn(P, *mut f32) -> HRESULT = unsafe { method(self.0, slot) };
        (unsafe { f(self.0, &mut v) } >= 0).then_some(v)
    }

    fn u32(&self, slot: usize) -> Option<u32> {
        let mut v = 0u32;
        let f: unsafe extern "system" fn(P, *mut u32) -> HRESULT = unsafe { method(self.0, slot) };
        (unsafe { f(self.0, &mut v) } >= 0).then_some(v)
    }

    fn set_f32(&self, slot: usize, v: f32) {
        let f: unsafe extern "system" fn(P, f32, *const GUID) -> HRESULT = unsafe { method(self.0, slot) };
        unsafe { f(self.0, v, null()) };
    }

    fn set_bool(&self, slot: usize, v: bool) {
        let f: unsafe extern "system" fn(P, i32, *const GUID) -> HRESULT = unsafe { method(self.0, slot) };
        unsafe { f(self.0, v as i32, null()) };
    }

    /// IMMDevice::Activate.
    fn activate(&self, iid: &GUID) -> Result<Com, HRESULT> {
        let mut out: P = null_mut();
        let f: unsafe extern "system" fn(P, *const GUID, u32, *const c_void, *mut P) -> HRESULT = unsafe { method(self.0, 3) };
        let hr = unsafe { f(self.0, iid, CLSCTX_ALL, null(), &mut out) };
        if hr >= 0 && !out.is_null() {
            Ok(Com(out))
        } else {
            Err(hr)
        }
    }
}

unsafe fn take_wstr(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let len = (0..).take_while(|&i| *p.add(i) != 0).count();
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
    CoTaskMemFree(p as _);
    s
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ---------------------------------------------------------------- что видит окно

/// Какой ползунок или кнопка звука.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Vol {
    Out,
    In,
    App(usize),
}

#[derive(Clone, Default, Debug)]
pub struct Dev {
    pub id: String,
    /// «Динамики», «Наушники», «Микрофон».
    pub name: String,
    /// Звуковая карта или модель: «Realtek(R) Audio».
    pub sub: String,
    pub default: bool,
    /// Устройство по умолчанию для звонков, если оно отличается от основного.
    pub calls: bool,
    /// Уровень сигнала 0..1.
    pub level: f32,
}

#[derive(Clone)]
pub struct App {
    pub key: String,
    pub name: String,
    pub icon: Option<Rc<Img>>,
    pub volume: f32,
    pub muted: bool,
    pub level: f32,
    pub system: bool,
}

#[derive(Clone, Default)]
pub struct View {
    pub ok: bool,
    pub outs: Vec<Dev>,
    pub ins: Vec<Dev>,
    /// Громкость и «без звука» устройства по умолчанию.
    pub out_vol: Option<(f32, bool)>,
    pub in_vol: Option<(f32, bool)>,
    pub apps: Vec<App>,
    /// Windows запретила программам слушать микрофон.
    pub mic_blocked: bool,
}

impl View {
    pub fn volume(&self, v: Vol) -> Option<(f32, bool)> {
        match v {
            Vol::Out => self.out_vol,
            Vol::In => self.in_vol,
            Vol::App(i) => self.apps.get(i).map(|a| (a.volume, a.muted)),
        }
    }

    fn volume_mut(&mut self, v: Vol) -> Option<(&mut f32, &mut bool)> {
        match v {
            Vol::Out => self.out_vol.as_mut().map(|(a, b)| (a, b)),
            Vol::In => self.in_vol.as_mut().map(|(a, b)| (a, b)),
            Vol::App(i) => self.apps.get_mut(i).map(|a| (&mut a.volume, &mut a.muted)),
        }
    }
}

// ---------------------------------------------------------------- живые объекты

/// Открытый микрофон: только чтобы Windows мерила уровень. Звук никуда не идёт.
struct Capture {
    client: Com,
    cc: Com,
    float: bool,
    channels: usize,
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe { method::<unsafe extern "system" fn(P) -> HRESULT>(self.client.0, 11)(self.client.0) };
    }
}

impl Capture {
    fn open(dev: &Com) -> Result<Capture, HRESULT> {
        let client = dev.activate(&IID_AUDIO_CLIENT)?;
        unsafe {
            let mut fmt: *mut u8 = null_mut();
            let get_fmt: unsafe extern "system" fn(P, *mut *mut u8) -> HRESULT = method(client.0, 8);
            let hr = get_fmt(client.0, &mut fmt);
            if hr < 0 || fmt.is_null() {
                return Err(hr);
            }
            let tag = u16::from_le_bytes([*fmt, *fmt.add(1)]);
            let channels = u16::from_le_bytes([*fmt.add(2), *fmt.add(3)]) as usize;
            let bits = u16::from_le_bytes([*fmt.add(14), *fmt.add(15)]);
            // WAVE_FORMAT_IEEE_FLOAT или EXTENSIBLE с подформатом float
            let float = bits == 32 && (tag == 3 || (tag == 0xFFFE && *fmt.add(24) == 3));
            let init: unsafe extern "system" fn(P, i32, u32, i64, i64, *const u8, *const GUID) -> HRESULT = method(client.0, 3);
            let hr = init(client.0, 0, 0, 10_000_000, 0, fmt, null());
            CoTaskMemFree(fmt as _);
            if hr < 0 {
                return Err(hr);
            }
            let mut cc: P = null_mut();
            let svc: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT = method(client.0, 14);
            let hr = svc(client.0, &IID_CAPTURE_CLIENT, &mut cc);
            if hr < 0 || cc.is_null() {
                return Err(hr);
            }
            let cc = Com(cc);
            let hr = method::<unsafe extern "system" fn(P) -> HRESULT>(client.0, 10)(client.0);
            if hr < 0 {
                return Err(hr);
            }
            Ok(Capture { client, cc, float, channels: channels.max(1) })
        }
    }

    /// Выбрасывает накопившийся звук, возвращает его пик.
    fn drain(&self) -> f32 {
        let mut peak = 0f32;
        unsafe {
            let next: unsafe extern "system" fn(P, *mut u32) -> HRESULT = method(self.cc.0, 5);
            let get: unsafe extern "system" fn(P, *mut *mut u8, *mut u32, *mut u32, *mut u64, *mut u64) -> HRESULT = method(self.cc.0, 3);
            let release: unsafe extern "system" fn(P, u32) -> HRESULT = method(self.cc.0, 4);
            for _ in 0..64 {
                let mut n = 0u32;
                if next(self.cc.0, &mut n) < 0 || n == 0 {
                    break;
                }
                let (mut data, mut frames, mut flags) = (null_mut(), 0u32, 0u32);
                if get(self.cc.0, &mut data, &mut frames, &mut flags, null_mut(), null_mut()) < 0 {
                    break;
                }
                if self.float && flags & 2 == 0 && !data.is_null() {
                    let s = std::slice::from_raw_parts(data as *const f32, frames as usize * self.channels);
                    peak = s.iter().fold(peak, |m, v| m.max(v.abs()));
                }
                release(self.cc.0, frames);
            }
        }
        peak.min(1.0)
    }
}

struct LiveDev {
    id: String,
    dev: Com,
    name: String,
    sub: String,
    meter: Option<Com>,
    cap: Option<Capture>,
    level: f32,
}

struct Session {
    key: String,
    vol: Com,
    meter: Option<Com>,
}

struct Who {
    key: String,
    name: String,
    icon: Option<Rc<Img>>,
}

pub struct Ears {
    en: Com,
    outs: Vec<LiveDev>,
    ins: Vec<LiveDev>,
    out_ep: Option<Com>,
    in_ep: Option<Com>,
    sessions: Vec<Session>,
    who: HashMap<u32, Who>,
    /// Когда программа последний раз играла звук (по ключу) и порядок строк.
    seen: HashMap<String, Instant>,
    order: Vec<String>,
    levels: HashMap<String, f32>,
    icon_px: i32,
    mic_blocked: bool,
    tick: u32,
    pub view: View,
}

/// Сколько программа остаётся в микшере после того, как замолчала.
const LINGER: Duration = Duration::from_secs(30);
const SYSTEM_KEY: &str = "system";

impl Ears {
    pub fn new(icon_px: i32) -> Option<Ears> {
        unsafe {
            CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
            let mut p: P = null_mut();
            if CoCreateInstance(&CLSID_MM_ENUM, null_mut(), CLSCTX_ALL, &IID_MM_ENUM, &mut p) < 0 || p.is_null() {
                return None;
            }
            let mut e = Ears {
                en: Com(p),
                outs: Vec::new(),
                ins: Vec::new(),
                out_ep: None,
                in_ep: None,
                sessions: Vec::new(),
                who: HashMap::new(),
                seen: HashMap::new(),
                order: Vec::new(),
                levels: HashMap::new(),
                icon_px,
                mic_blocked: false,
                tick: 0,
                view: View::default(),
            };
            e.refresh();
            Some(e)
        }
    }

    fn devices(&self, flow: i32) -> Vec<(String, Com)> {
        list_devices(&self.en, flow)
    }

    fn default_id(&self, flow: i32, role: i32) -> String {
        unsafe {
            let mut d: P = null_mut();
            let f: unsafe extern "system" fn(P, i32, i32, *mut P) -> HRESULT = method(self.en.0, 4);
            if f(self.en.0, flow, role, &mut d) < 0 || d.is_null() {
                return String::new();
            }
            device_id(&Com(d))
        }
    }

    /// Раз в секунду: какие устройства есть, какие по умолчанию, кто играет звук.
    pub fn refresh(&mut self) {
        for flow in [RENDER, CAPTURE] {
            let found = self.devices(flow);
            let old = std::mem::take(if flow == RENDER { &mut self.outs } else { &mut self.ins });
            let mut old: HashMap<String, LiveDev> = old.into_iter().map(|d| (d.id.clone(), d)).collect();
            let mut list = Vec::new();
            for (id, dev) in found {
                if let Some(d) = old.remove(&id) {
                    list.push(d);
                    continue;
                }
                let (name, sub) = names(&dev);
                let meter = dev.activate(&IID_METER).ok();
                let mut cap = None;
                if flow == CAPTURE {
                    match Capture::open(&dev) {
                        Ok(c) => cap = Some(c),
                        Err(hr) if hr == E_ACCESSDENIED => self.mic_blocked = true,
                        Err(_) => {}
                    }
                }
                list.push(LiveDev { id, dev, name, sub, meter, cap, level: 0.0 });
            }
            if flow == RENDER {
                self.outs = list;
            } else {
                self.ins = list;
            }
        }
        if self.ins.iter().any(|d| d.cap.is_some()) {
            self.mic_blocked = false;
        }

        let def_out = self.default_id(RENDER, 0);
        let def_in = self.default_id(CAPTURE, 0);
        let calls_out = self.default_id(RENDER, 2);
        let calls_in = self.default_id(CAPTURE, 2);
        let ep = |list: &[LiveDev], id: &str| list.iter().find(|d| d.id == id).and_then(|d| d.dev.activate(&IID_ENDPOINT_VOLUME).ok());
        self.out_ep = ep(&self.outs, &def_out);
        self.in_ep = ep(&self.ins, &def_in);

        self.refresh_sessions();

        let view_dev = |d: &LiveDev, def: &str, calls: &str| Dev {
            id: d.id.clone(),
            name: d.name.clone(),
            sub: d.sub.clone(),
            default: d.id == def,
            calls: d.id == calls && calls != def,
            level: d.level,
        };
        self.view.ok = true;
        self.view.outs = self.outs.iter().map(|d| view_dev(d, &def_out, &calls_out)).collect();
        self.view.ins = self.ins.iter().map(|d| view_dev(d, &def_in, &calls_in)).collect();
        self.view.out_vol = self.out_ep.as_ref().and_then(ep_volume);
        self.view.in_vol = self.in_ep.as_ref().and_then(ep_volume);
        self.view.mic_blocked = self.mic_blocked;
        self.build_apps();
    }

    fn refresh_sessions(&mut self) {
        let now = Instant::now();
        self.sessions.clear();
        for d in &self.outs {
            let Ok(mgr) = d.dev.activate(&IID_SESSION_MANAGER2) else { continue };
            let Some(en) = mgr.get(5) else { continue };
            let mut n = 0i32;
            unsafe {
                let count: unsafe extern "system" fn(P, *mut i32) -> HRESULT = method(en.0, 3);
                count(en.0, &mut n);
            }
            for i in 0..n {
                let ctl = unsafe {
                    let mut c: P = null_mut();
                    let f: unsafe extern "system" fn(P, i32, *mut P) -> HRESULT = method(en.0, 4);
                    if f(en.0, i, &mut c) < 0 || c.is_null() {
                        continue;
                    }
                    Com(c)
                };
                let state = ctl.u32(3).unwrap_or(2);
                if state == 2 {
                    continue; // сессия закончилась
                }
                let Some(ctl2) = ctl.qi(&IID_SESSION_CONTROL2) else { continue };
                let Some(vol) = ctl.qi(&IID_SIMPLE_VOLUME) else { continue };
                let system = unsafe { method::<unsafe extern "system" fn(P) -> HRESULT>(ctl2.0, 15)(ctl2.0) } == 0;
                let key = if system {
                    SYSTEM_KEY.to_string()
                } else {
                    let pid = ctl2.u32(14).unwrap_or(0);
                    if pid == 0 {
                        continue;
                    }
                    if !self.who.contains_key(&pid) {
                        let label = unsafe {
                            let mut s: PWSTR = null_mut();
                            let f: unsafe extern "system" fn(P, *mut PWSTR) -> HRESULT = method(ctl.0, 4);
                            f(ctl.0, &mut s);
                            take_wstr(s)
                        };
                        let Some(w) = who(pid, &label, self.icon_px) else { continue };
                        self.who.insert(pid, w);
                    }
                    self.who[&pid].key.clone()
                };
                if state == 1 {
                    self.seen.insert(key.clone(), now);
                }
                let meter = ctl.qi(&IID_METER);
                self.sessions.push(Session { key, vol, meter });
            }
        }
        self.seen.retain(|k, t| k == SYSTEM_KEY || now.duration_since(*t) < LINGER);
        self.order.retain(|k| self.seen.contains_key(k) && self.sessions.iter().any(|s| &s.key == k));
        for s in &self.sessions {
            if s.key != SYSTEM_KEY && self.seen.contains_key(&s.key) && !self.order.contains(&s.key) {
                self.order.push(s.key.clone());
            }
        }
        if self.who.len() > 200 {
            self.who.clear();
        }
    }

    fn build_apps(&mut self) {
        let mut keys = self.order.clone();
        if self.sessions.iter().any(|s| s.key == SYSTEM_KEY) {
            keys.push(SYSTEM_KEY.into());
        }
        self.view.apps = keys
            .into_iter()
            .filter_map(|key| {
                let s = self.sessions.iter().find(|s| s.key == key)?;
                let volume = s.vol.f32(4).unwrap_or(1.0);
                let muted = s.vol.u32(6).unwrap_or(0) != 0;
                let system = key == SYSTEM_KEY;
                let (name, icon) = if system {
                    ("Системные звуки".to_string(), None)
                } else {
                    let w = self.who.values().find(|w| w.key == key)?;
                    (w.name.clone(), w.icon.clone())
                };
                let level = self.levels.get(&key).copied().unwrap_or(0.0);
                Some(App { key, name, icon, volume, muted, level, system })
            })
            .collect();
    }

    /// Каждые ~50 мс: уровни сигнала (с плавным спадом).
    ///
    /// Микрофоны котик меряет сам по своему потоку — это почти бесплатно.
    /// Индикаторы Windows (колонки, программы) — запрос к службе звука,
    /// поэтому их спрашиваем через раз.
    pub fn poll(&mut self) {
        let fall = |old: f32, new: f32| if new >= old { new } else { (old * 0.82).max(new) };
        self.tick = self.tick.wrapping_add(1);
        let slow = self.tick.is_multiple_of(2);
        for d in self.ins.iter_mut() {
            let v = match &d.cap {
                Some(c) if c.float => c.drain(),
                Some(c) => {
                    c.drain();
                    d.meter.as_ref().and_then(|m| m.f32(3)).unwrap_or(0.0)
                }
                None => d.meter.as_ref().and_then(|m| m.f32(3)).unwrap_or(0.0),
            };
            d.level = fall(d.level, v.clamp(0.0, 1.0));
        }
        for (dv, d) in self.view.ins.iter_mut().zip(&self.ins) {
            dv.level = d.level;
        }
        if !slow {
            return;
        }
        let fall = |old: f32, new: f32| if new >= old { new } else { (old * 0.67).max(new) };
        for d in self.outs.iter_mut() {
            let v = d.meter.as_ref().and_then(|m| m.f32(3)).unwrap_or(0.0);
            d.level = fall(d.level, v.clamp(0.0, 1.0));
        }
        let mut fresh: HashMap<String, f32> = HashMap::new();
        for s in &self.sessions {
            let v = s.meter.as_ref().and_then(|m| m.f32(3)).unwrap_or(0.0);
            let e = fresh.entry(s.key.clone()).or_insert(0.0);
            *e = e.max(v);
        }
        for (k, v) in fresh {
            let old = self.levels.get(&k).copied().unwrap_or(0.0);
            self.levels.insert(k, fall(old, v.clamp(0.0, 1.0)));
        }
        for (dv, d) in self.view.outs.iter_mut().zip(&self.outs) {
            dv.level = d.level;
        }
        for a in &mut self.view.apps {
            a.level = self.levels.get(&a.key).copied().unwrap_or(0.0);
        }
    }

    /// Сделать устройство основным (для музыки, игр и звонков сразу).
    pub fn set_default(&mut self, capture: bool, idx: usize) {
        let list = if capture { &self.view.ins } else { &self.view.outs };
        let Some(d) = list.get(idx) else { return };
        let id = wide(&d.id);
        unsafe {
            let mut p: P = null_mut();
            if CoCreateInstance(&CLSID_POLICY_CONFIG, null_mut(), CLSCTX_ALL, &IID_POLICY_CONFIG, &mut p) < 0 || p.is_null() {
                return;
            }
            let pc = Com(p);
            let f: unsafe extern "system" fn(P, PCWSTR, i32) -> HRESULT = method(pc.0, 13);
            for role in 0..3 {
                f(pc.0, id.as_ptr(), role);
            }
        }
        self.refresh();
    }

    /// Ползунок: громкость 0..1. Двигаешь — звук включается, как в Windows.
    pub fn set_volume(&mut self, v: Vol, value: f32) {
        let value = value.clamp(0.0, 1.0);
        match v {
            Vol::Out | Vol::In => {
                let ep = if v == Vol::Out { &self.out_ep } else { &self.in_ep };
                if let Some(ep) = ep {
                    ep.set_f32(7, value);
                    if ep.u32(15).unwrap_or(0) != 0 {
                        ep.set_bool(14, false);
                    }
                }
            }
            Vol::App(i) => {
                let Some(key) = self.view.apps.get(i).map(|a| a.key.clone()) else { return };
                for s in self.sessions.iter().filter(|s| s.key == key) {
                    s.vol.set_f32(3, value);
                    if s.vol.u32(6).unwrap_or(0) != 0 {
                        s.vol.set_bool(5, false);
                    }
                }
            }
        }
        if let Some((vol, muted)) = self.view.volume_mut(v) {
            *vol = value;
            *muted = false;
        }
    }

    pub fn toggle_mute(&mut self, v: Vol) {
        let Some((_, muted)) = self.view.volume(v) else { return };
        let to = !muted;
        match v {
            Vol::Out => {
                if let Some(ep) = &self.out_ep {
                    ep.set_bool(14, to);
                }
            }
            Vol::In => {
                if let Some(ep) = &self.in_ep {
                    ep.set_bool(14, to);
                }
            }
            Vol::App(i) => {
                let Some(key) = self.view.apps.get(i).map(|a| a.key.clone()) else { return };
                for s in self.sessions.iter().filter(|s| s.key == key) {
                    s.vol.set_bool(5, to);
                }
            }
        }
        if let Some((_, m)) = self.view.volume_mut(v) {
            *m = to;
        }
    }
}

fn device_id(d: &Com) -> String {
    unsafe {
        let mut s: PWSTR = null_mut();
        let f: unsafe extern "system" fn(P, *mut PWSTR) -> HRESULT = method(d.0, 5);
        if f(d.0, &mut s) < 0 {
            return String::new();
        }
        take_wstr(s)
    }
}

fn prop(store: &Com, key: &PropKey) -> String {
    unsafe {
        let mut pv: PropVariant = std::mem::zeroed();
        let f: unsafe extern "system" fn(P, *const PropKey, *mut PropVariant) -> HRESULT = method(store.0, 5);
        if f(store.0, key, &mut pv) < 0 {
            return String::new();
        }
        let mut s = String::new();
        if pv.vt == 31 && pv.val != 0 {
            let p = pv.val as *const u16;
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        }
        PropVariantClear(&mut pv);
        s
    }
}

/// («Динамики», «Realtek(R) Audio»).
fn names(dev: &Com) -> (String, String) {
    let Some(store) = (unsafe {
        let mut p: P = null_mut();
        let f: unsafe extern "system" fn(P, u32, *mut P) -> HRESULT = method(dev.0, 4);
        (f(dev.0, 0, &mut p) >= 0 && !p.is_null()).then(|| Com(p))
    }) else {
        return ("Устройство".into(), String::new());
    };
    let desc = prop(&store, &DEVICE_DESC);
    let card = prop(&store, &INTERFACE_FRIENDLY);
    if !desc.is_empty() {
        return (desc, card);
    }
    let full = prop(&store, &DEVICE_FRIENDLY);
    (if full.is_empty() { "Устройство".into() } else { full }, card)
}

fn ep_volume(ep: &Com) -> Option<(f32, bool)> {
    Some((ep.f32(9)?, ep.u32(15).unwrap_or(0) != 0))
}

// ---------------------------------------------------------------- кто играет звук

/// Ключ (путь к exe), понятное имя и значок программы.
fn who(pid: u32, label: &str, icon_px: i32) -> Option<Who> {
    let path = process_path(pid)?;
    let stem = std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name = if !label.is_empty() && !label.starts_with('@') {
        label.to_string()
    } else {
        file_description(&path).unwrap_or_else(|| pretty_stem(&stem))
    };
    let icon = exe_icon(&path, icon_px).map(Rc::new);
    Some(Who { key: path.to_lowercase(), name, icon })
}

fn pretty_stem(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => "Программа".into(),
    }
}

pub(crate) fn process_path(pid: u32) -> Option<String> {
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// «Описание файла» из свойств exe: «Google Chrome», «Discord».
pub(crate) fn file_description(path: &str) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    let wpath = wide(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(wpath.as_ptr(), null_mut());
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(wpath.as_ptr(), 0, size, buf.as_mut_ptr() as _) == 0 {
            return None;
        }
        let mut langs: Vec<String> = Vec::new();
        let (mut p, mut len): (*mut c_void, u32) = (null_mut(), 0);
        let tr = wide("\\VarFileInfo\\Translation");
        if VerQueryValueW(buf.as_ptr() as _, tr.as_ptr(), &mut p, &mut len) != 0 && len >= 4 {
            let t = std::slice::from_raw_parts(p as *const u16, len as usize / 2);
            for pair in t.chunks(2).filter(|c| c.len() == 2) {
                langs.push(format!("{:04x}{:04x}", pair[0], pair[1]));
            }
        }
        langs.extend(["040904b0".into(), "041904b0".into(), "040904e4".into()]);
        for lang in langs {
            let q = wide(&format!("\\StringFileInfo\\{lang}\\FileDescription"));
            if VerQueryValueW(buf.as_ptr() as _, q.as_ptr(), &mut p, &mut len) != 0 && len > 1 && !p.is_null() {
                let s = std::slice::from_raw_parts(p as *const u16, len as usize);
                let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
                let d = String::from_utf16_lossy(&s[..end]).trim().to_string();
                if !d.is_empty() {
                    return Some(d);
                }
            }
        }
        None
    }
}

/// Значок exe нужного размера, премультиплицированный ARGB.
pub(crate) fn exe_icon(path: &str, size: i32) -> Option<Img> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, PrivateExtractIconsW, HICON, ICONINFO};
    let wpath = wide(path);
    unsafe {
        let mut icon: HICON = null_mut();
        let mut id = 0u32;
        let got = PrivateExtractIconsW(wpath.as_ptr(), 0, size, size, &mut icon, &mut id, 1, 0);
        if got == 0 || got == u32::MAX || icon.is_null() {
            return None;
        }
        let mut info: ICONINFO = std::mem::zeroed();
        let ok = GetIconInfo(icon, &mut info) != 0;
        DestroyIcon(icon);
        if !ok {
            return None;
        }
        let read = |bmp: HBITMAP| -> Option<Vec<u32>> {
            if bmp.is_null() {
                return None;
            }
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = size;
            bi.bmiHeader.biHeight = -size;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB as _;
            let mut px = vec![0u32; (size * size) as usize];
            let dc = GetDC(null_mut());
            let lines = GetDIBits(dc, bmp, 0, size as u32, px.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS);
            ReleaseDC(null_mut(), dc);
            (lines > 0).then_some(px)
        };
        let color = read(info.hbmColor);
        let mask = read(info.hbmMask);
        if !info.hbmColor.is_null() {
            DeleteObject(info.hbmColor as _);
        }
        if !info.hbmMask.is_null() {
            DeleteObject(info.hbmMask as _);
        }
        let mut px = color?;
        let has_alpha = px.iter().any(|p| p >> 24 != 0);
        for (i, p) in px.iter_mut().enumerate() {
            let a = if has_alpha {
                *p >> 24
            } else {
                // старый значок без прозрачности: берём маску (белое — прозрачно)
                match &mask {
                    Some(m) if m[i] & 0xFFFFFF != 0 => 0,
                    _ => 255,
                }
            };
            let ch = |sh: u32| ((((*p >> sh) & 0xFF) * a + 127) / 255) << sh;
            *p = (a << 24) | ch(16) | ch(8) | ch(0);
        }
        Some(Img { w: size, h: size, px, ox: 0, oy: 0 })
    }
}

/// Значок типа файла (по расширению) или папки — как в Проводнике. Файл может уже не существовать.
pub(crate) fn file_icon(name: &str, dir: bool, size: i32) -> Option<Img> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
    use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES};
    use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL};
    let ext = if dir { "folder".to_string() } else { name.rsplit_once('.').map(|(_, e)| format!("x.{e}")).unwrap_or_else(|| "x".into()) };
    let w = wide(&ext);
    unsafe {
        let mut fi: SHFILEINFOW = std::mem::zeroed();
        let attr = if dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
        let ok = SHGetFileInfoW(w.as_ptr(), attr, &mut fi, std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES);
        if ok == 0 || fi.hIcon.is_null() {
            return None;
        }
        // рисуем на чёрном и на белом: из разницы получается прозрачность
        let draw = |bg: u32| -> Option<Vec<u32>> {
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = size;
            bi.bmiHeader.biHeight = -size;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB as _;
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            ReleaseDC(null_mut(), screen);
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp as _);
            let n = (size * size) as usize;
            let px = std::slice::from_raw_parts_mut(bits as *mut u32, n);
            px.fill(bg);
            DrawIconEx(dc, 0, 0, fi.hIcon, size, size, 0, null_mut(), DI_NORMAL);
            GdiFlush();
            let out = px.to_vec();
            SelectObject(dc, old);
            DeleteObject(bmp as _);
            DeleteDC(dc);
            Some(out)
        };
        let black = draw(0);
        let white = draw(0x00FF_FFFF);
        DestroyIcon(fi.hIcon);
        let (black, white) = (black?, white?);
        let px = black
            .iter()
            .zip(&white)
            .map(|(&b, &w)| {
                let ch = |sh: u32| ((b >> sh) & 0xFF, (w >> sh) & 0xFF);
                let (bg, wg) = ch(8);
                let a = 255 - (wg.saturating_sub(bg)).min(255);
                // на чёрном цвет уже умножен на прозрачность
                (a << 24) | (ch(16).0 << 16) | (bg << 8) | ch(0).0
            })
            .collect();
        Some(Img { w: size, h: size, px, ox: 0, oy: 0 })
    }
}

// ---------------------------------------------------------------- кто сейчас звучит

thread_local! {
    static ENUM: std::cell::RefCell<Option<Com>> = const { std::cell::RefCell::new(None) };
}

/// Процессы, которые прямо сейчас играют звук (`capture = false`) или слушают
/// микрофон (`true`). Для реакций котика (кино, звонок); котик сам себя не считает.
pub fn active_pids(capture: bool) -> Vec<u32> {
    ENUM.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_none() {
            unsafe {
                CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
                let mut p: P = null_mut();
                if CoCreateInstance(&CLSID_MM_ENUM, null_mut(), CLSCTX_ALL, &IID_MM_ENUM, &mut p) >= 0 && !p.is_null() {
                    *cell = Some(Com(p));
                }
            }
        }
        let Some(en) = cell.as_ref() else { return Vec::new() };
        let me = std::process::id();
        let pids = |flow: i32| -> Vec<u32> {
            let mut out = Vec::new();
            for (_, dev) in list_devices(en, flow) {
                let Ok(mgr) = dev.activate(&IID_SESSION_MANAGER2) else { continue };
                let Some(se) = mgr.get(5) else { continue };
                let mut n = 0i32;
                unsafe {
                    let count: unsafe extern "system" fn(P, *mut i32) -> HRESULT = method(se.0, 3);
                    count(se.0, &mut n);
                }
                for i in 0..n {
                    let ctl = unsafe {
                        let mut c: P = null_mut();
                        let f: unsafe extern "system" fn(P, i32, *mut P) -> HRESULT = method(se.0, 4);
                        if f(se.0, i, &mut c) < 0 || c.is_null() {
                            continue;
                        }
                        Com(c)
                    };
                    if ctl.u32(3) != Some(1) {
                        continue; // не звучит
                    }
                    let pid = ctl.qi(&IID_SESSION_CONTROL2).and_then(|c2| c2.u32(14)).unwrap_or(0);
                    if pid != 0 && pid != me && !out.contains(&pid) {
                        out.push(pid);
                    }
                }
            }
            out
        };
        pids(if capture { CAPTURE } else { RENDER })
    })
}

/// Выключен ли звук компьютера (для пункта «Звук компьютера» в меню котика).
pub fn system_muted() -> Option<bool> {
    Ears::new(16)?.view.out_vol.map(|(_, muted)| muted)
}

/// Плеер: громкость всей системы на `delta`. Возвращает новую.
pub fn system_volume(delta: f32) -> Option<f32> {
    let mut e = Ears::new(16)?;
    let (cur, _) = e.view.out_vol?;
    e.set_volume(Vol::Out, (cur + delta).clamp(0.0, 1.0));
    Some((cur + delta).clamp(0.0, 1.0))
}

/// Плеер: громкость программы с этими exe (в микшере Windows, не всей системы)
/// на `delta` (−1…1; 0 — только узнать). Не нашли её звук — меняем тем, кто звучит сейчас.
/// Возвращает новую громкость.
pub fn app_volume(exes: &[String], delta: f32) -> Option<f32> {
    ENUM.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_none() {
            unsafe {
                CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
                let mut p: P = null_mut();
                if CoCreateInstance(&CLSID_MM_ENUM, null_mut(), CLSCTX_ALL, &IID_MM_ENUM, &mut p) >= 0 && !p.is_null() {
                    *cell = Some(Com(p));
                }
            }
        }
        let en = cell.as_ref()?;
        let me = std::process::id();
        // (громкость, звучит ли, подходит ли по имени)
        let mut all: Vec<(Com, bool, bool)> = Vec::new();
        let mut names: HashMap<u32, String> = HashMap::new();
        for (_, dev) in list_devices(en, RENDER) {
            let Ok(mgr) = dev.activate(&IID_SESSION_MANAGER2) else { continue };
            let Some(se) = mgr.get(5) else { continue };
            let mut n = 0i32;
            unsafe {
                let count: unsafe extern "system" fn(P, *mut i32) -> HRESULT = method(se.0, 3);
                count(se.0, &mut n);
            }
            for i in 0..n {
                let ctl = unsafe {
                    let mut c: P = null_mut();
                    let f: unsafe extern "system" fn(P, i32, *mut P) -> HRESULT = method(se.0, 4);
                    if f(se.0, i, &mut c) < 0 || c.is_null() {
                        continue;
                    }
                    Com(c)
                };
                let state = ctl.u32(3).unwrap_or(2);
                let pid = ctl.qi(&IID_SESSION_CONTROL2).and_then(|c2| c2.u32(14)).unwrap_or(0);
                if state == 2 || pid == 0 || pid == me {
                    continue;
                }
                let name = names
                    .entry(pid)
                    .or_insert_with(|| process_path(pid).and_then(|p| p.rsplit('\\').next().map(|s| s.to_lowercase())).unwrap_or_default())
                    .clone();
                let Some(vol) = ctl.qi(&IID_SIMPLE_VOLUME) else { continue };
                all.push((vol, state == 1, exes.iter().any(|e| e.eq_ignore_ascii_case(&name))));
            }
        }
        let mine: Vec<&Com> = if all.iter().any(|a| a.2) {
            all.iter().filter(|a| a.2).map(|a| &a.0).collect()
        } else {
            all.iter().filter(|a| a.1).map(|a| &a.0).collect()
        };
        let base = mine.first()?.f32(4).unwrap_or(1.0);
        if delta == 0.0 {
            return Some(base);
        }
        let v = (base + delta).clamp(0.0, 1.0);
        for s in mine {
            s.set_f32(3, v);
            if s.u32(6).unwrap_or(0) != 0 {
                s.set_bool(5, false);
            }
        }
        Some(v)
    })
}

fn list_devices(en: &Com, flow: i32) -> Vec<(String, Com)> {
    let mut out = Vec::new();
    unsafe {
        let mut coll: P = null_mut();
        let f: unsafe extern "system" fn(P, i32, u32, *mut P) -> HRESULT = method(en.0, 3);
        if f(en.0, flow, ACTIVE, &mut coll) < 0 || coll.is_null() {
            return out;
        }
        let coll = Com(coll);
        let n = coll.u32(3).unwrap_or(0);
        let item: unsafe extern "system" fn(P, u32, *mut P) -> HRESULT = method(coll.0, 4);
        for i in 0..n {
            let mut d: P = null_mut();
            if item(coll.0, i, &mut d) >= 0 && !d.is_null() {
                let d = Com(d);
                let id = device_id(&d);
                if !id.is_empty() {
                    out.push((id, d));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- визуализатор плеера

thread_local! {
    /// Измерители уровня звука программы: (для каких exe, когда искали, измерители).
    static PEAK: std::cell::RefCell<(Vec<String>, Option<Instant>, Vec<Com>)> = const { std::cell::RefCell::new((Vec::new(), None, Vec::new())) };
}

/// «Полоски» плеера: пик звука программы с этими exe (0..1), как полоска в микшере.
/// Измерители ищутся раз в 2 секунды, сам пик — почти бесплатно.
pub fn app_peak(exes: &[String]) -> Option<f32> {
    PEAK.with(|cell| {
        let mut st = cell.borrow_mut();
        let stale = st.0 != exes || st.1.is_none_or(|t| t.elapsed() >= Duration::from_secs(2));
        if stale {
            st.0 = exes.to_vec();
            st.1 = Some(Instant::now());
            st.2 = ENUM.with(|en| {
                let mut en = en.borrow_mut();
                if en.is_none() {
                    unsafe {
                        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
                        let mut p: P = null_mut();
                        if CoCreateInstance(&CLSID_MM_ENUM, null_mut(), CLSCTX_ALL, &IID_MM_ENUM, &mut p) >= 0 && !p.is_null() {
                            *en = Some(Com(p));
                        }
                    }
                }
                let Some(en) = en.as_ref() else { return Vec::new() };
                let me = std::process::id();
                let mut mine = Vec::new();
                let mut playing = Vec::new();
                for (_, dev) in list_devices(en, RENDER) {
                    let Ok(mgr) = dev.activate(&IID_SESSION_MANAGER2) else { continue };
                    let Some(se) = mgr.get(5) else { continue };
                    let mut n = 0i32;
                    unsafe {
                        let count: unsafe extern "system" fn(P, *mut i32) -> HRESULT = method(se.0, 3);
                        count(se.0, &mut n);
                    }
                    for i in 0..n {
                        let ctl = unsafe {
                            let mut c: P = null_mut();
                            let f: unsafe extern "system" fn(P, i32, *mut P) -> HRESULT = method(se.0, 4);
                            if f(se.0, i, &mut c) < 0 || c.is_null() {
                                continue;
                            }
                            Com(c)
                        };
                        let state = ctl.u32(3).unwrap_or(2);
                        let pid = ctl.qi(&IID_SESSION_CONTROL2).and_then(|c2| c2.u32(14)).unwrap_or(0);
                        if state == 2 || pid == 0 || pid == me {
                            continue;
                        }
                        let Some(meter) = ctl.qi(&IID_METER) else { continue };
                        let name = process_path(pid).and_then(|p| p.rsplit('\\').next().map(|s| s.to_lowercase())).unwrap_or_default();
                        if exes.iter().any(|e| e.eq_ignore_ascii_case(&name)) {
                            mine.push(meter);
                        } else if state == 1 {
                            playing.push(meter);
                        }
                    }
                }
                if mine.is_empty() {
                    playing
                } else {
                    mine
                }
            });
        }
        if st.2.is_empty() {
            return None;
        }
        Some(st.2.iter().filter_map(|m| m.f32(3)).fold(0f32, f32::max).min(1.0))
    })
}

/// «Спектр» и «Волна» плеера: то, что звучит в динамиках по умолчанию
/// (WASAPI loopback — запись выхода, микрофон не трогается). Живёт в своём потоке.
pub struct Loopback {
    client: Com,
    cc: Com,
    en: Com,
    id: String,
    channels: usize,
    pub rate: u32,
}

impl Drop for Loopback {
    fn drop(&mut self) {
        unsafe { method::<unsafe extern "system" fn(P) -> HRESULT>(self.client.0, 11)(self.client.0) };
    }
}

impl Loopback {
    /// Открыть выход по умолчанию. Поток должен быть с COM (MTA).
    pub fn open() -> Option<Loopback> {
        unsafe {
            let mut p: P = null_mut();
            if CoCreateInstance(&CLSID_MM_ENUM, null_mut(), CLSCTX_ALL, &IID_MM_ENUM, &mut p) < 0 || p.is_null() {
                return None;
            }
            let en = Com(p);
            let mut d: P = null_mut();
            let f: unsafe extern "system" fn(P, i32, i32, *mut P) -> HRESULT = method(en.0, 4);
            if f(en.0, RENDER, 0, &mut d) < 0 || d.is_null() {
                return None;
            }
            let dev = Com(d);
            let id = device_id(&dev);
            let client = dev.activate(&IID_AUDIO_CLIENT).ok()?;
            let mut fmt: *mut u8 = null_mut();
            let get_fmt: unsafe extern "system" fn(P, *mut *mut u8) -> HRESULT = method(client.0, 8);
            if get_fmt(client.0, &mut fmt) < 0 || fmt.is_null() {
                return None;
            }
            let tag = u16::from_le_bytes([*fmt, *fmt.add(1)]);
            let channels = u16::from_le_bytes([*fmt.add(2), *fmt.add(3)]) as usize;
            let rate = u32::from_le_bytes([*fmt.add(4), *fmt.add(5), *fmt.add(6), *fmt.add(7)]);
            let bits = u16::from_le_bytes([*fmt.add(14), *fmt.add(15)]);
            let float = bits == 32 && (tag == 3 || (tag == 0xFFFE && *fmt.add(24) == 3));
            // AUDCLNT_STREAMFLAGS_LOOPBACK, буфер 200 мс
            let init: unsafe extern "system" fn(P, i32, u32, i64, i64, *const u8, *const GUID) -> HRESULT = method(client.0, 3);
            let hr = if float { init(client.0, 0, 0x0002_0000, 2_000_000, 0, fmt, null()) } else { -1 };
            CoTaskMemFree(fmt as _);
            if hr < 0 {
                return None;
            }
            let mut cc: P = null_mut();
            let svc: unsafe extern "system" fn(P, *const GUID, *mut P) -> HRESULT = method(client.0, 14);
            if svc(client.0, &IID_CAPTURE_CLIENT, &mut cc) < 0 || cc.is_null() {
                return None;
            }
            let cc = Com(cc);
            if method::<unsafe extern "system" fn(P) -> HRESULT>(client.0, 10)(client.0) < 0 {
                return None;
            }
            Some(Loopback { client, cc, en, id, channels: channels.max(1), rate: rate.max(8000) })
        }
    }

    /// Дописывает в `out` накопившийся звук (моно). false — устройство пропало.
    pub fn read(&self, out: &mut Vec<f32>) -> bool {
        unsafe {
            let next: unsafe extern "system" fn(P, *mut u32) -> HRESULT = method(self.cc.0, 5);
            let get: unsafe extern "system" fn(P, *mut *mut u8, *mut u32, *mut u32, *mut u64, *mut u64) -> HRESULT = method(self.cc.0, 3);
            let release: unsafe extern "system" fn(P, u32) -> HRESULT = method(self.cc.0, 4);
            for _ in 0..64 {
                let mut n = 0u32;
                if next(self.cc.0, &mut n) < 0 {
                    return false;
                }
                if n == 0 {
                    break;
                }
                let (mut data, mut frames, mut flags) = (null_mut(), 0u32, 0u32);
                if get(self.cc.0, &mut data, &mut frames, &mut flags, null_mut(), null_mut()) < 0 {
                    return false;
                }
                let ch = self.channels;
                if flags & 2 != 0 || data.is_null() {
                    out.extend(std::iter::repeat_n(0.0, frames as usize));
                } else {
                    let s = std::slice::from_raw_parts(data as *const f32, frames as usize * ch);
                    out.extend(s.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32));
                }
                release(self.cc.0, frames);
            }
        }
        true
    }

    /// Выход по умолчанию сменился (наушники вместо динамиков) — пора открыть заново.
    pub fn moved(&self) -> bool {
        unsafe {
            let mut d: P = null_mut();
            let f: unsafe extern "system" fn(P, i32, i32, *mut P) -> HRESULT = method(self.en.0, 4);
            if f(self.en.0, RENDER, 0, &mut d) < 0 || d.is_null() {
                return true;
            }
            device_id(&Com(d)) != self.id
        }
    }
}
