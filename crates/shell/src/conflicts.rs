//! Other taskbar replacements that would fight with us.

use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::w;

pub fn mydockfinder_running() -> bool {
    [w!("MyDockIconsCwnd"), w!("MyFinderApp")]
        .into_iter()
        .any(|class| unsafe { FindWindowW(class, None) }.is_ok())
}
