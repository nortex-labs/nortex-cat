//! Где на панели задач стоят значки программ.
//!
//! Windows 11 сообщает размер области значков (ReBarWindow32) с опозданием
//! и неточно: открыли ещё программы — значков больше, а окно прежнего
//! размера. Поэтому раз в секунду в фоновом потоке спрашиваем UI Automation,
//! где реально стоят кнопки, и отдаём края в атомиках. Не нашли — котик
//! пользуется старой оценкой по окнам панели.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::Once;
use std::time::Duration;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, FindWindowW, GetWindowRect, IsWindowVisible};

const CLSID_CUIAUTOMATION: GUID = GUID::from_u128(0xff48dba4_60ef_4201_aa87_54103eef594e);
const IID_IUIAUTOMATION: GUID = GUID::from_u128(0x30cbe57d_d9d0_452a_ab13_7ac5ac4825ee);
const UIA_CONTROL_TYPE: i32 = 30003;
const UIA_BUTTON: i32 = 50000;
const TREE_DESCENDANTS: i32 = 4;

/// Для какого окна панели посчитано (0 — нет данных).
static FOR_TB: AtomicIsize = AtomicIsize::new(0);
/// Левый и правый край значков вместе с «Пуском», физические пиксели.
static LO: AtomicI32 = AtomicI32::new(0);
static HI: AtomicI32 = AtomicI32::new(0);
/// Правый край кнопок левее «Пуска» (виджеты и т.п.), i32::MIN — их нет.
static LEFT_END: AtomicI32 = AtomicI32::new(i32::MIN);
/// Котик на экране — тогда стоит считать.
static WANT: AtomicBool = AtomicBool::new(false);

/// Значки на панели: где они и что левее них.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Icons {
    pub lo: i32,
    pub hi: i32,
    pub left_end: Option<i32>,
}

/// Последние известные края значков для этой панели.
pub fn icons(tb: HWND) -> Option<Icons> {
    if tb.is_null() || FOR_TB.load(Ordering::Acquire) != tb as isize {
        return None;
    }
    let left = LEFT_END.load(Ordering::Relaxed);
    Some(Icons {
        lo: LO.load(Ordering::Relaxed),
        hi: HI.load(Ordering::Relaxed),
        left_end: (left != i32::MIN).then_some(left),
    })
}

/// Запускает фоновый подсчёт (один раз) и говорит, нужен ли он сейчас.
pub fn watch(on: bool) {
    WANT.store(on, Ordering::Relaxed);
    static START: Once = Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new().name("taskbar".into()).spawn(run);
    });
}

type Release = unsafe extern "system" fn(*mut c_void) -> u32;

unsafe fn method<T: Copy>(obj: *mut c_void, slot: usize) -> T {
    let vtbl = *(obj as *const *const usize);
    std::mem::transmute_copy(&*vtbl.add(slot))
}

struct Com(*mut c_void);

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { method::<Release>(self.0, 2)(self.0) };
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Variant {
    vt: u16,
    r: [u16; 3],
    val: i64,
    pad: i64,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn rect_of(h: HWND) -> Option<RECT> {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    (!h.is_null() && unsafe { GetWindowRect(h, &mut r) } != 0 && r.right > r.left).then_some(r)
}

/// UI Automation и условие «это кнопка».
unsafe fn session() -> Option<(Com, Com)> {
    CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32);
    let mut p = null_mut();
    if CoCreateInstance(&CLSID_CUIAUTOMATION, null_mut(), CLSCTX_INPROC_SERVER, &IID_IUIAUTOMATION, &mut p) < 0 || p.is_null() {
        return None;
    }
    let ua = Com(p);
    type CreateProp = unsafe extern "system" fn(*mut c_void, i32, Variant, *mut *mut c_void) -> i32;
    let v = Variant { vt: 3 /* VT_I4 */, r: [0; 3], val: UIA_BUTTON as i64, pad: 0 };
    let mut c = null_mut();
    if method::<CreateProp>(ua.0, 23)(ua.0, UIA_CONTROL_TYPE, v, &mut c) < 0 || c.is_null() {
        return None;
    }
    Some((ua, Com(c)))
}

fn taskbar() -> Option<HWND> {
    let cls = wide("Shell_TrayWnd");
    let tb = unsafe { FindWindowW(cls.as_ptr(), std::ptr::null()) };
    (!tb.is_null() && unsafe { IsWindowVisible(tb) } != 0).then_some(tb)
}

/// Посчитать прямо сейчас (для проверки).
pub fn probe() -> Option<Icons> {
    unsafe {
        let (ua, cond) = session()?;
        measure(&ua, &cond, taskbar()?, &wide("Start"), &wide("TrayNotifyWnd"))
    }
}

fn run() {
    unsafe {
        let Some((ua, cond)) = session() else { return };
        let (start, tray) = (wide("Start"), wide("TrayNotifyWnd"));
        loop {
            std::thread::sleep(Duration::from_millis(1000));
            if !WANT.load(Ordering::Relaxed) {
                continue;
            }
            let Some(tb) = taskbar() else {
                FOR_TB.store(0, Ordering::Release);
                continue;
            };
            match measure(&ua, &cond, tb, &start, &tray) {
                Some(i) => {
                    LO.store(i.lo, Ordering::Relaxed);
                    HI.store(i.hi, Ordering::Relaxed);
                    LEFT_END.store(i.left_end.unwrap_or(i32::MIN), Ordering::Relaxed);
                    FOR_TB.store(tb as isize, Ordering::Release);
                }
                None => FOR_TB.store(0, Ordering::Release),
            }
        }
    }
}

unsafe fn measure(ua: &Com, cond: &Com, tb: HWND, start: &[u16], tray: &[u16]) -> Option<Icons> {
    let r = rect_of(tb)?;
    let start = rect_of(FindWindowExW(tb, null_mut(), start.as_ptr(), std::ptr::null()))?;
    let tray_left = rect_of(FindWindowExW(tb, null_mut(), tray.as_ptr(), std::ptr::null()))
        .map(|t| t.left)
        .unwrap_or(r.right);
    type FromHandle = unsafe extern "system" fn(*mut c_void, HWND, *mut *mut c_void) -> i32;
    type FindAll = unsafe extern "system" fn(*mut c_void, i32, *mut c_void, *mut *mut c_void) -> i32;
    type Len = unsafe extern "system" fn(*mut c_void, *mut i32) -> i32;
    type Get = unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> i32;
    type Bounds = unsafe extern "system" fn(*mut c_void, *mut RECT) -> i32;
    let mut e = null_mut();
    if method::<FromHandle>(ua.0, 6)(ua.0, tb, &mut e) < 0 || e.is_null() {
        return None;
    }
    let root = Com(e);
    let mut a = null_mut();
    if method::<FindAll>(root.0, 6)(root.0, TREE_DESCENDANTS, cond.0, &mut a) < 0 || a.is_null() {
        return None;
    }
    let arr = Com(a);
    let mut n = 0;
    method::<Len>(arr.0, 3)(arr.0, &mut n);
    let mut spans = Vec::new();
    for i in 0..n.min(500) {
        let mut el = null_mut();
        if method::<Get>(arr.0, 4)(arr.0, i, &mut el) < 0 || el.is_null() {
            continue;
        }
        let el = Com(el);
        let mut b = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // get_CurrentBoundingRectangle
        if method::<Bounds>(el.0, 43)(el.0, &mut b) < 0 {
            continue;
        }
        // только видимые кнопки на самой панели, без области уведомлений
        if b.right <= b.left || b.left < r.left || b.right > tray_left || b.bottom <= r.top || b.top >= r.bottom {
            continue;
        }
        spans.push((b.left, b.right));
    }
    Some(group(&spans, (start.left, start.right), r.left))
}

/// Склеивает кнопки, стоящие рядом с «Пуском», в одну полосу значков.
fn group(spans: &[(i32, i32)], start: (i32, i32), tb_left: i32) -> Icons {
    const GAP: i32 = 24;
    let mut v: Vec<(i32, i32)> = spans.to_vec();
    v.push(start);
    v.sort();
    let (mut lo, mut hi) = start;
    // растим полосу в обе стороны, пока кнопки идут почти вплотную
    loop {
        let mut grew = false;
        for &(l, r) in &v {
            if r >= lo - GAP && l <= hi + GAP && (l < lo || r > hi) {
                lo = lo.min(l);
                hi = hi.max(r);
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    let left_end = v.iter().filter(|&&(_, r)| r < lo && r > tb_left).map(|&(_, r)| r).max();
    Icons { lo, hi, left_end }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Настоящая панель: `cargo test live_taskbar -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_taskbar() {
        let i = probe().expect("панель не прочиталась");
        println!("значки {}–{}, левее: {:?}", i.lo, i.hi, i.left_end);
        assert!(i.hi > i.lo);
    }

    #[test]
    fn groups_buttons_next_to_start() {
        // как на панели Windows 11: Пуск 849–905, три значка, справа область уведомлений
        let spans = [(849, 905), (905, 960), (960, 1015), (1015, 1070)];
        let i = group(&spans, (849, 905), 0);
        assert_eq!((i.lo, i.hi, i.left_end), (849, 1070, None));
    }

    #[test]
    fn widgets_on_the_left_are_separate() {
        let spans = [(0, 150), (700, 760), (760, 820)];
        let i = group(&spans, (640, 700), 0);
        assert_eq!((i.lo, i.hi, i.left_end), (640, 820, Some(150)));
    }
}
