//! `lumidock-hook32.exe` (built as `lumidock-hookhost` for 32-bit): a 32-bit application can only be hooked with a 32-bit DLL,
//! installed by a 32-bit process. lumidock starts this one and tells it which threads.
//!
//! Usage: `lumidock-hook32 <dll>`, then lines on standard input: `+<thread>` hooks and
//! `-<thread>` unhooks. It exits when the input closes (lumidock quit or died), and
//! Windows removes the hooks of a process that ends.

#![windows_subsystem = "windows"]

use std::collections::HashMap;
use std::io::BufRead;

use windows::Win32::Foundation::{HINSTANCE, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{
    HHOOK, HOOKPROC, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_CBT, WM_NULL,
};
use windows::core::{HSTRING, PCSTR, s};

fn load(path: &str) -> Option<(HINSTANCE, HOOKPROC)> {
    unsafe {
        let module = LoadLibraryW(&HSTRING::from(path)).ok()?;
        // 32-bit exports of `extern "system"` functions may carry the stdcall name.
        let names: [PCSTR; 2] = [s!("lumidock_cbt"), s!("_lumidock_cbt@12")];
        let address = names
            .iter()
            .find_map(|&name| GetProcAddress(module, name))?;
        // SAFETY: the export has the `HOOKPROC` signature (see the hook crate).
        let procedure: HOOKPROC = Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            unsafe extern "system" fn(i32, WPARAM, LPARAM) -> windows::Win32::Foundation::LRESULT,
        >(address));
        Some((module.into(), procedure))
    }
}

/// Lets the thread notice the change, so that the DLL is loaded or released.
fn nudge(thread: u32) {
    unsafe {
        let _ = PostThreadMessageW(thread, WM_NULL, WPARAM(0), LPARAM(0));
    }
}

fn unhook(thread: u32, hook: HHOOK) {
    unsafe {
        let _ = UnhookWindowsHookEx(hook);
    }
    nudge(thread);
}

fn main() {
    let Some((module, procedure)) = std::env::args().nth(1).and_then(|path| load(&path)) else {
        std::process::exit(2);
    };
    let mut hooks: HashMap<u32, HHOOK> = HashMap::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let Some((action, thread)) = line.split_at_checked(1) else {
            continue;
        };
        let Ok(thread) = thread.trim().parse::<u32>() else {
            continue;
        };
        match action {
            "+" if !hooks.contains_key(&thread) => {
                // Fails for elevated programs, which stay unanimated.
                if let Ok(hook) =
                    unsafe { SetWindowsHookExW(WH_CBT, procedure, Some(module), thread) }
                {
                    hooks.insert(thread, hook);
                }
            }
            "-" => {
                if let Some(installed) = hooks.remove(&thread) {
                    unhook(thread, installed);
                }
            }
            _ => {}
        }
    }
    for (thread, installed) in hooks {
        unhook(thread, installed);
    }
}
