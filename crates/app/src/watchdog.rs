//! A second, tiny copy of the executable that only waits for the main one to end.
//! If the main process crashed or was killed, the taskbar state file is still there.

use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::*;

pub fn spawn() -> std::io::Result<()> {
    Command::new(std::env::current_exe()?)
        .arg("--watchdog")
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Its own process group, so closing a parent console does not take it down.
        .creation_flags(CREATE_NEW_PROCESS_GROUP.0)
        .spawn()
        .map(drop)
}

pub fn run(pid: u32) {
    match unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) } {
        Ok(process) => unsafe {
            WaitForSingleObject(process, INFINITE);
            let _ = CloseHandle(process);
        },
        // Already gone, so restore right away.
        Err(e) => log::warn!("watchdog cannot open {pid}: {e}"),
    }
    // A window peek survives the process that asked for it.
    shell::peek::cancel();
    shell::transitions::restore_all();
    let state = common::taskbar_state_file();
    if state.exists() {
        log::warn!("process {pid} ended without restoring the taskbar");
        shell::taskbar::restore(&state);
    }
    // Explorer may still be settling as the main process leaves: look again a moment later.
    std::thread::sleep(std::time::Duration::from_millis(1200));
    shell::taskbar::verify_after_exit(crate::app::is_running());
}
