//! Reserving a strip of the screen so maximized windows stop short of it.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
}

/// The reservation lasts until dropped (Windows also drops it if the window dies).
pub struct Strip(HWND);

fn data(window: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: window,
        ..Default::default()
    }
}

impl Strip {
    pub fn reserve(window: HWND, monitor: RECT, edge: Edge, thickness: i32) -> Self {
        let mut bar = data(window);
        unsafe {
            SHAppBarMessage(ABM_NEW, &mut bar);
        }
        bar.uEdge = match edge {
            Edge::Top => ABE_TOP,
            Edge::Bottom => ABE_BOTTOM,
        };
        bar.rc = match edge {
            Edge::Top => RECT {
                bottom: monitor.top + thickness,
                ..monitor
            },
            Edge::Bottom => RECT {
                top: monitor.bottom - thickness,
                ..monitor
            },
        };
        unsafe {
            SHAppBarMessage(ABM_QUERYPOS, &mut bar);
            // Windows may move the strip past other bars; keep its thickness.
            match edge {
                Edge::Top => bar.rc.bottom = bar.rc.top + thickness,
                Edge::Bottom => bar.rc.top = bar.rc.bottom - thickness,
            }
            SHAppBarMessage(ABM_SETPOS, &mut bar);
        }
        Self(window)
    }
}

impl Drop for Strip {
    fn drop(&mut self) {
        unsafe {
            SHAppBarMessage(ABM_REMOVE, &mut data(self.0));
        }
    }
}
