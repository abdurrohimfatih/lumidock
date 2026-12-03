//! Windows' own animations of other programs' windows, switched off while lumidock draws
//! its own. Each window switched off carries a mark, so that any later run, or the
//! watchdog, can switch them back on even if this one was killed.

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, RemovePropW, SetPropW};
use windows::core::{BOOL, PCWSTR, w};

use crate::tasks::handle;

const MARK: PCWSTR = w!("Lumidock.NoTransitions");

fn set(window: HWND, disabled: bool) {
    let value = BOOL::from(disabled);
    // SAFETY: a stale handle is rejected by DWM.
    unsafe {
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const value).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

pub fn disable(window: isize) {
    let window = handle(window);
    // Marked first: better a mark too many than a window nobody restores.
    unsafe {
        let _ = SetPropW(
            window,
            MARK,
            Some(HANDLE(std::ptr::without_provenance_mut(1))),
        );
    }
    set(window, true);
}

/// Switches the animations back on, if it was us who switched them off.
pub fn enable(window: isize) {
    enable_marked(handle(window));
}

fn enable_marked(window: HWND) {
    if unsafe { RemovePropW(window, MARK) }.is_ok_and(|mark| !mark.is_invalid()) {
        set(window, false);
    }
}

unsafe extern "system" fn each(window: HWND, _: LPARAM) -> BOOL {
    enable_marked(window);
    true.into()
}

/// Restores every window any run of lumidock switched off.
pub fn restore_all() {
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(0));
    }
}
