//! Яркость мониторов: внешние — по DDC/CI (как кнопки на самом мониторе),
//! экран ноутбука — через WMI, без админа и драйверов. Каждый вызов DDC/CI идёт по проводу и занимает
//! десятки миллисекунд — поэтому всё здесь в своём потоке.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;
use windows_sys::Win32::Devices::Display::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;

/// Монитор с яркостью.
#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    pub name: String,
    /// 0–100.
    pub pct: u32,
}

#[path = "bright_wmi.rs"]
mod wmi;

/// Название встроенного экрана.
pub const LAPTOP: &str = "Экран ноутбука";

/// VCP-код яркости в DDC/CI.
const VCP_BRIGHTNESS: u8 = 0x10;

struct Phys {
    handle: HANDLE,
    name: String,
    max: u32,
}

/// Все физические мониторы. Закрывать — `close`.
fn open() -> Vec<Phys> {
    unsafe extern "system" fn each(mon: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> windows_sys::core::BOOL {
        let out = &mut *(lp as *mut Vec<HMONITOR>);
        out.push(mon);
        1
    }
    let mut mons: Vec<HMONITOR> = Vec::new();
    let mut out = Vec::new();
    unsafe {
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut mons as *mut _ as LPARAM);
        for m in mons {
            let mut n = 0u32;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n) == 0 || n == 0 {
                continue;
            }
            let mut arr = vec![PHYSICAL_MONITOR::default(); n as usize];
            if GetPhysicalMonitorsFromHMONITOR(m, n, arr.as_mut_ptr()) == 0 {
                continue;
            }
            for p in arr {
                // структура упакована: сначала копии полей
                let desc = p.szPhysicalMonitorDescription;
                let handle = p.hPhysicalMonitor;
                let len = desc.iter().position(|c| *c == 0).unwrap_or(128);
                let name = String::from_utf16_lossy(&desc[..len]);
                out.push(Phys { handle, name, max: 0 });
            }
        }
    }
    out
}

fn close(v: Vec<Phys>) {
    let arr: Vec<PHYSICAL_MONITOR> = v.iter().map(|p| PHYSICAL_MONITOR { hPhysicalMonitor: p.handle, szPhysicalMonitorDescription: [0; 128] }).collect();
    if !arr.is_empty() {
        unsafe { DestroyPhysicalMonitors(arr.len() as u32, arr.as_ptr()) };
    }
}

/// Текущая яркость (0–100), None — монитор не отвечает по DDC/CI.
fn get(p: &mut Phys) -> Option<u32> {
    let (mut kind, mut cur, mut max) = (0, 0u32, 0u32);
    // мониторы иногда пропускают ответ — пробуем ещё раз
    for _ in 0..2 {
        if unsafe { GetVCPFeatureAndVCPFeatureReply(p.handle, VCP_BRIGHTNESS, &mut kind, &mut cur, &mut max) } != 0 && max > 0 {
            p.max = max;
            return Some((cur * 100 + max / 2) / max);
        }
    }
    None
}

fn put(p: &Phys, pct: u32) -> bool {
    let max = if p.max > 0 { p.max } else { 100 };
    let v = (pct.min(100) * max + 50) / 100;
    unsafe { SetVCPFeature(p.handle, VCP_BRIGHTNESS, v) != 0 }
}

/// Мониторы, которые умеют яркость (медленно: ~0,1 с на монитор).
pub fn read() -> Vec<Screen> {
    let mut v = open();
    let mut out: Vec<Screen> = wmi::read().map(|pct| Screen { name: LAPTOP.into(), pct }).into_iter().collect();
    out.extend(v.iter_mut().filter_map(|p| get(p).map(|pct| Screen { name: nice_name(&p.name), pct })));
    close(v);
    out
}

/// «Generic PnP Monitor» ничего не говорит — тогда просто «Монитор».
fn nice_name(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() || s.contains("Generic") || s.contains("PnP") {
        "Монитор".into()
    } else {
        s.to_string()
    }
}

/// Что известно котику: мониторы с яркостью (после первой проверки).
static KNOWN: Mutex<Option<Vec<Screen>>> = Mutex::new(None);
/// Куда крутим сейчас (−1 — никуда): поток догоняет последнее значение.
static WANT: AtomicI32 = AtomicI32::new(-1);
static WORKER: Mutex<bool> = Mutex::new(false);

/// Что известно о мониторах (None — ещё не проверяли).
pub fn known() -> Option<Vec<Screen>> {
    KNOWN.lock().ok()?.clone()
}

/// Запомнить прочитанное.
pub fn store(v: Vec<Screen>) {
    if let Ok(mut k) = KNOWN.lock() {
        *k = Some(v);
    }
}

/// Поставить яркость всем мониторам. Частые вызовы (колесо мыши) не копятся:
/// поток ставит самое свежее значение.
pub fn set_all(pct: u32) {
    let pct = pct.min(100);
    WANT.store(pct as i32, Ordering::Relaxed);
    if let Ok(mut k) = KNOWN.lock() {
        if let Some(v) = k.as_mut() {
            for s in v {
                s.pct = pct;
            }
        }
    }
    let mut busy = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if *busy {
        return;
    }
    *busy = true;
    let laptop = known().is_none_or(|v| v.iter().any(|s| s.name == LAPTOP));
    std::thread::spawn(move || {
        let mut v = open();
        for p in v.iter_mut() {
            get(p);
        }
        loop {
            let want = WANT.swap(-1, Ordering::Relaxed);
            if want < 0 {
                let mut busy = WORKER.lock().unwrap_or_else(|e| e.into_inner());
                // проверяем ещё раз под замком: вдруг успели попросить
                if WANT.load(Ordering::Relaxed) < 0 {
                    *busy = false;
                    break;
                }
                continue;
            }
            if laptop {
                wmi::set(want as u32);
            }
            for p in &v {
                put(p, want as u32);
            }
        }
        close(v);
    });
}

/// Средняя яркость известных мониторов.
pub fn average(v: &[Screen]) -> Option<u32> {
    (!v.is_empty()).then(|| v.iter().map(|s| s.pct).sum::<u32>() / v.len() as u32)
}

/// Шаг колеса: 5% за щелчок, в пределах 0–100.
pub fn step(cur: u32, notches: i32) -> u32 {
    (cur as i32 + notches * 5).clamp(0, 100) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_steps() {
        assert_eq!(step(50, 1), 55);
        assert_eq!(step(98, 1), 100);
        assert_eq!(step(3, -1), 0);
        assert_eq!(average(&[Screen { name: "a".into(), pct: 40 }, Screen { name: "b".into(), pct: 60 }]), Some(50));
        assert_eq!(average(&[]), None);
        assert_eq!(nice_name("Generic PnP Monitor"), "Монитор");
    }

    /// Настоящие мониторы: только читает.
    #[test]
    #[ignore]
    fn live_read() {
        let v = open();
        for p in &v {
            println!("найден: {}", p.name);
        }
        close(v);
        println!("{:?}", read());
        // ставим ту же яркость, что сейчас: вызов проверен, экран не меняется
        if let Some(cur) = wmi::read() {
            assert!(wmi::set(cur), "WMI не дал поставить яркость");
            println!("экран ноутбука: поставил {cur}%");
        }
    }
}
