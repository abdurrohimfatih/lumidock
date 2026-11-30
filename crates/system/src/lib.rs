//! State of the machine, for the menu bar. Changes are announced by posting a message to
//! a window, so nothing needs to poll.

pub mod audio;
pub mod bluetooth;
pub mod brightness;
pub mod display;
pub mod media;
pub mod network;
pub mod power;
pub mod radios;
pub mod time;
pub mod wifi;
pub mod worker;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Where change notices go. Safe to use from any thread.
#[derive(Debug, Clone, Copy)]
pub struct Notify {
    window: isize,
    message: u32,
}

impl Notify {
    pub fn new(window: HWND, message: u32) -> Self {
        Self {
            window: window.0 as isize,
            message,
        }
    }

    pub fn post(&self, value: usize) {
        let window = HWND(self.window as *mut _);
        if let Err(e) =
            unsafe { PostMessageW(Some(window), self.message, WPARAM(value), LPARAM(0)) }
        {
            log::warn!("could not announce a system change: {e}");
        }
    }
}
