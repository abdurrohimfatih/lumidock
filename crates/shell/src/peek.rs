//! Windows' own "Aero Peek": one window shown in place while the others turn to outlines,
//! as when resting on a taskbar thumbnail.
//!
//! It uses an undocumented export of `dwmapi.dll` (number 113); if a Windows update
//! removes or changes it, peeking silently stops working and nothing else is affected.
//!
//! **The peek outlives the process that started it**, so every way out must call
//! [`cancel`]: the [`Peek`] guard, the watchdog, and the next start.

use std::sync::OnceLock;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{BOOL, HRESULT, PCSTR, w};

type Activate = unsafe extern "system" fn(BOOL, HWND, HWND, u32, usize) -> HRESULT;

const ORDINAL: usize = 113;
const PEEK_WINDOW: u32 = 3;

fn export() -> Option<Activate> {
    static FOUND: OnceLock<Option<Activate>> = OnceLock::new();
    *FOUND.get_or_init(|| unsafe {
        let dwmapi = LoadLibraryW(w!("dwmapi.dll")).ok()?;
        let address = GetProcAddress(dwmapi, PCSTR(ORDINAL as *const u8));
        if address.is_none() {
            log::warn!("this Windows has no live preview export; peeking is off");
        }
        // SAFETY: the signature of this export since Windows 8.1, verified by
        // `spikes\src\bin\peek.rs` on build 26300.
        address.map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Activate>(f))
    })
}

fn activate(on: bool, target: HWND, keep: HWND) -> bool {
    let Some(call) = export() else {
        return false;
    };
    // SAFETY: handles may be stale or null; DWM validates them.
    let result = unsafe { call(on.into(), target, keep, PEEK_WINDOW, 0) };
    if result.is_err() {
        log::warn!("live preview {on}: {result:?}");
    }
    result.is_ok()
}

/// Ends any peek, whoever started it.
pub fn cancel() {
    activate(false, HWND::default(), HWND::default());
}

/// A peek in progress; ends when dropped.
pub struct Peek {
    target: isize,
    keep: HWND,
}

impl Peek {
    /// Shows `target`; `keep` (our preview) stays visible.
    pub fn show(target: isize, keep: HWND) -> Option<Self> {
        activate(true, crate::tasks::handle(target), keep).then_some(Self { target, keep })
    }

    pub fn target(&self) -> isize {
        self.target
    }

    /// Moves the peek to another window without a flash of the desktop.
    pub fn switch(&mut self, target: isize) {
        if activate(true, crate::tasks::handle(target), self.keep) {
            self.target = target;
        }
    }
}

impl Drop for Peek {
    fn drop(&mut self) {
        activate(false, crate::tasks::handle(self.target), self.keep);
    }
}
