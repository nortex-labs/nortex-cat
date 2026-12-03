//! Кот на клавиатуре: компьютер не засыпает и экран не гаснет.
//!
//! Home — включить, End — выключить (сами по себе, без Ctrl, Shift, Alt и Win).
//! Клавиши не перехватываются: в тексте они работают как обычно, котик только
//! слышит нажатие. Перехват клавиатуры свой, лёгкий, и стоит только пока
//! игрушка включена. Не засыпать — `SetThreadExecutionState`, без админа.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Окно котика и его сообщение: wParam 1 — Home (включить), 0 — End (выключить).
static TARGET: AtomicIsize = AtomicIsize::new(0);
static TARGET_MSG: AtomicU32 = AtomicU32::new(0);
/// Поток перехвата (0 — не запущен).
static THREAD: AtomicU32 = AtomicU32::new(0);
/// Нажатая сейчас клавиша — чтобы автоповтор не считался новым нажатием.
static HELD: AtomicU32 = AtomicU32::new(0);
static ON: AtomicBool = AtomicBool::new(false);
/// Игрушка включена — перехват нужен.
static WANT: AtomicBool = AtomicBool::new(false);

/// Слушать Home и End (игрушка включена) или перестать.
pub fn listen(hwnd: HWND, msg: u32, on: bool) {
    TARGET.store(hwnd as isize, Ordering::Relaxed);
    TARGET_MSG.store(msg, Ordering::Relaxed);
    WANT.store(on, Ordering::Relaxed);
    let tid = THREAD.load(Ordering::Relaxed);
    if on && tid == 0 {
        // u32::MAX — «запускается»: второй раз не запускать
        if THREAD.compare_exchange(0, u32::MAX, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            std::thread::spawn(hook_main);
        }
    } else if !on && tid != 0 && tid != u32::MAX {
        unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) };
    }
}

/// Компьютер не засыпает (true) или снова как обычно.
pub fn keep_awake(on: bool) {
    ON.store(on, Ordering::Relaxed);
    let flags = if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS };
    unsafe { SetThreadExecutionState(flags) };
}

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Что сделать по нажатию: Some(true) — включить, Some(false) — выключить.
pub fn decide(vk: u32, down: bool, mods: bool, injected: bool) -> Option<bool> {
    if injected || !(vk == VK_HOME as u32 || vk == VK_END as u32) {
        return None;
    }
    if !down {
        HELD.store(0, Ordering::Relaxed);
        return None;
    }
    // автоповтор: клавишу держат
    if HELD.swap(vk, Ordering::Relaxed) == vk || mods {
        return None;
    }
    Some(vk == VK_HOME as u32)
}

unsafe extern "system" fn kb_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lp as *const KBDLLHOOKSTRUCT);
        let down = wp as u32 == WM_KEYDOWN || wp as u32 == WM_SYSKEYDOWN;
        let injected = k.flags & LLKHF_INJECTED != 0;
        let mods = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|v| GetAsyncKeyState(*v as i32) < 0);
        if let Some(on) = decide(k.vkCode, down, mods, injected) {
            PostMessageW(TARGET.load(Ordering::Relaxed) as HWND, TARGET_MSG.load(Ordering::Relaxed), on as usize, 0);
        }
    }
    // нажатие идёт дальше как обычно
    CallNextHookEx(std::ptr::null_mut(), code, wp, lp)
}

fn hook_main() {
    use windows_sys::Win32::System::Threading::*;
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let mut m: MSG = std::mem::zeroed();
        PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
        let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let mut hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), hinst, 0);
        // Windows иногда молча снимает перехват — раз в 10 минут ставим заново
        SetTimer(std::ptr::null_mut(), 0, 600_000, None);
        // выключили, пока поток запускался
        if !WANT.load(Ordering::Relaxed) {
            PostQuitMessage(0);
        }
        while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
            if m.message == WM_TIMER {
                UnhookWindowsHookEx(hook);
                hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_proc), hinst, 0);
            }
            DispatchMessageW(&m);
        }
        UnhookWindowsHookEx(hook);
        THREAD.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_on_end_off() {
        let (home, end, a) = (VK_HOME as u32, VK_END as u32, 0x41);
        assert_eq!(decide(home, true, false, false), Some(true));
        // автоповтор, пока держат
        assert_eq!(decide(home, true, false, false), None);
        assert_eq!(decide(home, false, false, false), None);
        assert_eq!(decide(end, true, false, false), Some(false));
        decide(end, false, false, false);
        // Ctrl+Home, Shift+End в тексте — не про котика
        assert_eq!(decide(home, true, true, false), None);
        decide(home, false, false, false);
        // чужие программы-автонаборщики и другие клавиши — тоже
        assert_eq!(decide(home, true, false, true), None);
        assert_eq!(decide(a, true, false, false), None);
    }
}
