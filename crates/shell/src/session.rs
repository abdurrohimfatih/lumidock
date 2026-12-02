//! Lock, sleep, sign out, restart and shut down.

use std::os::windows::process::CommandExt;
use std::process::Command;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Power::{
    GetPwrCapabilities, SYSTEM_POWER_CAPABILITIES, SetSuspendState,
};
use windows::Win32::System::Shutdown::{
    EWX_LOGOFF, ExitWindowsEx, LockWorkStation, SHUTDOWN_REASON,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Keeps `shutdown.exe` from flashing a console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

pub fn perform(action: Action) {
    let result = match action {
        Action::Lock => unsafe { LockWorkStation() }.map_err(|e| e.to_string()),
        // The classic call returns only after the computer has woken up again.
        Action::Sleep => {
            std::thread::spawn(|| {
                if let Err(e) = sleep() {
                    log::error!("Sleep failed: {e}");
                }
            });
            Ok(())
        }
        Action::SignOut => {
            unsafe { ExitWindowsEx(EWX_LOGOFF, SHUTDOWN_REASON(0)) }.map_err(|e| e.to_string())
        }
        Action::Restart => shutdown("/r"),
        Action::ShutDown => shutdown("/s"),
    };
    if let Err(e) = result {
        log::error!("{action:?} failed: {e}");
    }
}

/// Whether the computer sleeps by Modern Standby (S0 low power idle) rather than by S3.
pub fn has_modern_standby() -> bool {
    let mut caps = SYSTEM_POWER_CAPABILITIES::default();
    // `GetPwrCapabilities` fills `caps` in; its own result is `true` on success.
    let known = unsafe { GetPwrCapabilities(&mut caps) };
    known && caps.AoAc && !caps.SystemS3
}

/// Sleeps the way the computer sleeps.
///
/// With Modern Standby the legacy `SetSuspendState` cannot: it asks for S3, which is not
/// there, and Windows falls back to hibernating, so the power button is needed to wake it.
/// What the Start menu's Sleep does there is lock and turn the display off, which is what
/// puts the whole system into Modern Standby (the log says "entering Modern Standby, reason
/// SC_MONITORPOWER"), and any key wakes it.
fn sleep() -> Result<(), String> {
    if has_modern_standby() {
        // Locked first, so that waking asks for the password, as Windows' Sleep does.
        unsafe { LockWorkStation() }.map_err(|e| e.to_string())?;
        std::thread::sleep(std::time::Duration::from_millis(700));
        turn_display_off();
        return Ok(());
    }
    if unsafe { SetSuspendState(false, false, false) } {
        Ok(())
    } else {
        Err("Windows refused to sleep".into())
    }
}

/// `WM_SYSCOMMAND` with `SC_MONITORPOWER` and 2 (off), sent to the shell's window.
fn turn_display_off() {
    const SC_MONITORPOWER: usize = 0xF170;
    let target = unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }
        .unwrap_or_else(|_| unsafe { GetDesktopWindow() });
    let mut result = 0;
    unsafe {
        SendMessageTimeoutW(
            target,
            WM_SYSCOMMAND,
            WPARAM(SC_MONITORPOWER),
            LPARAM(2),
            SMTO_ABORTIFHUNG,
            2000,
            Some(&mut result),
        );
    }
}

fn shutdown(how: &str) -> Result<(), String> {
    Command::new("shutdown.exe")
        .args([how, "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}
