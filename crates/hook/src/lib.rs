//! `lumidock_hook.dll`: loaded by Windows into the applications whose window threads
//! lumidock hooks. It does one thing: before a window is minimized or restored, tell
//! lumidock and wait (briefly) until it is ready.
//!
//! This code runs inside other people's programs. It must never panic, start threads or
//! touch anything beyond the one message. The pictures, the animation and every setting
//! stay in lumidock.

mod protocol;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, FindWindowExW, GA_ROOT, GetAncestor, HCBT_MINMAX, HWND_MESSAGE, IsIconic,
    IsWindowVisible, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
};
use windows::core::PCWSTR;

/// The `WH_CBT` hook procedure: sees a window about to be restored, or about to be
/// minimized by `ShowWindow` (a caption button, the dock). That is before Windows starts
/// moving anything, so its own animation can still be stopped.
#[unsafe(no_mangle)]
pub extern "system" fn lumidock_cbt(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HCBT_MINMAX as i32 {
        let window = HWND(wparam.0 as *mut _);
        // The low word of `lparam` is the show command.
        let command = i32::from(lparam.0 as u16);
        // SAFETY: a query about the window Windows handed us.
        let minimized = unsafe { IsIconic(window) }.as_bool();
        if minimized && protocol::restores(command) {
            announce(window, protocol::RESTORE);
        } else if !minimized && protocol::minimize_command(command) {
            announce(window, protocol::MINIMIZE);
        }
    }
    // SAFETY: passing the call on, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn announce(window: HWND, kind: isize) {
    // SAFETY: only queries about the window Windows handed us, and one message.
    unsafe {
        if !IsWindowVisible(window).as_bool() || GetAncestor(window, GA_ROOT) != window {
            return;
        }
        let Ok(server) = FindWindowExW(
            Some(HWND_MESSAGE),
            None,
            protocol::SERVER_CLASS,
            PCWSTR::null(),
        ) else {
            return;
        };
        // Not `SMTO_BLOCK`: this thread must keep handling what is sent to it.
        SendMessageTimeoutW(
            server,
            protocol::MESSAGE,
            WPARAM(window.0 as usize),
            LPARAM(kind),
            SMTO_ABORTIFHUNG,
            protocol::TIMEOUT_MS,
            None,
        );
    }
}
