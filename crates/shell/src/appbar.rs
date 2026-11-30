//! Reserving a strip of the screen so maximized windows stop short of it.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::*;

/// The reservation lasts until dropped (Windows also drops it if the window dies).
pub struct BottomStrip(HWND);

fn data(window: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: window,
        ..Default::default()
    }
}

impl BottomStrip {
    pub fn reserve(window: HWND, monitor: RECT, height: i32) -> Self {
        let mut bar = data(window);
        unsafe {
            SHAppBarMessage(ABM_NEW, &mut bar);
        }
        bar.uEdge = ABE_BOTTOM;
        bar.rc = RECT {
            top: monitor.bottom - height,
            ..monitor
        };
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut bar);
            bar.rc.top = bar.rc.bottom - height;
            SHAppBarMessage(ABM_SETPOS, &mut bar);
        }
        Self(window)
    }
}

impl Drop for BottomStrip {
    fn drop(&mut self) {
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &mut data(self.0));
        }
    }
}
