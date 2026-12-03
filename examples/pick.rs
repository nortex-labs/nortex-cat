//! Проверка замершего экрана: `pick` — пипетка, `pick area` — рамка с распознаванием.
use claudecat::pick::{run, Got, Mode};
fn main() {
    unsafe { windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let area = std::env::args().nth(1).as_deref() == Some("area");
    match run(if area { Mode::Area } else { Mode::Color }) {
        Some(Got::Color(c)) => println!("{} ({})", claudecat::pick::hex(c), claudecat::pick::rgb_text(c)),
        Some(Got::Area(w, h, px)) => println!("{w}x{h}: {:?}", claudecat::ocr::read(&px, w, h)),
        None => println!("отмена"),
    }
}
