//! What the DLL and lumidock say to each other. lumidock includes this file too, so keep it
//! free of dependencies beyond the `windows` crate.

use windows::Win32::UI::WindowsAndMessaging::{
    SW_FORCEMINIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWDEFAULT, SW_SHOWMAXIMIZED,
    SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WM_APP,
};
use windows::core::{PCWSTR, w};

/// Class of the message-only window in lumidock that answers.
pub const SERVER_CLASS: PCWSTR = w!("Lumidock.Genie");
/// `wParam` is the window, `lParam` one of the kinds below.
pub const MESSAGE: u32 = WM_APP + 0x21;
pub const MINIMIZE: isize = 1;
pub const RESTORE: isize = 2;
/// The longest an application is kept waiting for lumidock.
pub const TIMEOUT_MS: u32 = 1500;
/// Name of the hook procedure (`WH_CBT`) the DLL exports.
#[allow(dead_code)] // The DLL defines it; only lumidock looks it up.
pub const EXPORT: &str = "lumidock_cbt";

/// Whether a `ShowWindow` command minimizes.
pub fn minimize_command(command: i32) -> bool {
    [
        SW_MINIMIZE,
        SW_SHOWMINIMIZED,
        SW_SHOWMINNOACTIVE,
        SW_FORCEMINIMIZE,
    ]
    .iter()
    .any(|c| c.0 == command)
}

/// Whether a `ShowWindow` command brings a minimized window back.
pub fn restores(command: i32) -> bool {
    [
        SW_RESTORE,
        SW_SHOWNORMAL,
        SW_SHOWNOACTIVATE,
        SW_SHOW,
        SW_SHOWMAXIMIZED,
        SW_SHOWDEFAULT,
    ]
    .iter()
    .any(|c| c.0 == command)
}
