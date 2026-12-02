//! Other taskbar replacements that would fight with us.

use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::w;

/// Whether a known third-party dock is running, judged by the window classes it creates.
pub fn other_dock_running() -> bool {
    [w!("MyDockIconsCwnd"), w!("MyFinderApp")]
        .into_iter()
        .any(|class| unsafe { FindWindowW(class, None) }.is_ok())
}
