//! Notices Win+D and Win+M before Windows acts on them.
//!
//! Windows tells no one in advance: by the time a window hears of it, it already counts
//! as minimized, Store apps show their splash screen and File Explorer redraws. So a
//! low-level keyboard hook is the only point early enough to picture the front window.
//!
//! **Such a hook is passed every keystroke of the session.** This one looks at whether
//! the key is D or M with only the Windows key held, passes everything on unchanged,
//! stores and logs nothing, and exists only while `animate_show_desktop` is on. It runs
//! on a thread of its own, so that other keys are never held up by an animation.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::mpsc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_UP, MSG, PostThreadMessageW,
    SMTO_ABORTIFHUNG, SendMessageTimeoutW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WM_APP, WM_QUIT,
};

/// Sent to the animation window: the desktop is about to be shown, or brought back.
pub const SHOW_DESKTOP: u32 = WM_APP + 0x22;
/// The longest the keystroke is held back while the window is pictured.
const PATIENCE_MS: u32 = 600;

static SERVER: AtomicIsize = AtomicIsize::new(0);
/// D or M is down, so that auto-repeat is not taken for new presses.
static HELD: AtomicBool = AtomicBool::new(false);

fn down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(i32::from(key.0)) < 0 }
}

extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for this hook `lparam` points to a `KBDLLHOOKSTRUCT`.
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if key.vkCode == u32::from(b'D') || key.vkCode == u32::from(b'M') {
            if key.flags.0 & LLKHF_UP.0 != 0 {
                HELD.store(false, Relaxed);
            } else if !HELD.swap(true, Relaxed)
                && (down(VK_LWIN) || down(VK_RWIN))
                && !down(VK_CONTROL)
                && !down(VK_MENU)
                && !down(VK_SHIFT)
            {
                let server = HWND(SERVER.load(Relaxed) as *mut _);
                // Windows gets the key once the window is covered by its picture.
                unsafe {
                    SendMessageTimeoutW(
                        server,
                        SHOW_DESKTOP,
                        WPARAM(0),
                        LPARAM(0),
                        SMTO_ABORTIFHUNG,
                        PATIENCE_MS,
                        None,
                    );
                }
            }
        }
    }
    // SAFETY: passing the key on, always.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Watches until [`stop`] is called with the returned thread.
pub fn start(server: isize) -> Option<u32> {
    SERVER.store(server, Relaxed);
    let (ready, started) = mpsc::channel();
    std::thread::Builder::new()
        .name("show-desktop".into())
        .spawn(move || unsafe {
            let hook = GetModuleHandleW(None).and_then(|instance| {
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(instance.into()), 0)
            });
            match hook {
                Ok(hook) => {
                    let _ = ready.send(Some(GetCurrentThreadId()));
                    // The hook is called from inside this wait.
                    let mut message = MSG::default();
                    while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
                    let _ = UnhookWindowsHookEx(hook);
                }
                Err(e) => {
                    log::warn!("Win+D is not animated: {e}");
                    let _ = ready.send(None);
                }
            }
        })
        .ok()?;
    started.recv().ok().flatten()
}

pub fn stop(thread: u32) {
    unsafe {
        let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
    }
}
