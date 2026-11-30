//! Lock, sleep, sign out, restart and shut down.

use std::os::windows::process::CommandExt;
use std::process::Command;

use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    EWX_LOGOFF, ExitWindowsEx, LockWorkStation, SHUTDOWN_REASON,
};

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
        Action::Sleep => {
            if unsafe { SetSuspendState(false, false, false) } {
                Ok(())
            } else {
                Err("Windows refused to sleep".into())
            }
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

fn shutdown(how: &str) -> Result<(), String> {
    Command::new("shutdown.exe")
        .args([how, "/t", "0"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}
