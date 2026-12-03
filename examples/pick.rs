//! Проверка пипетки: открыть, выбрать цвет, напечатать его.
fn main() {
    unsafe { windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    match claudecat::pick::run() {
        Some(c) => println!("{} ({})", claudecat::pick::hex(c), claudecat::pick::rgb_text(c)),
        None => println!("отмена"),
    }
}
