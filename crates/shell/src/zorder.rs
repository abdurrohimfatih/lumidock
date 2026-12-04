//! Whether another program's window keeps the pointer from reaching one of ours.
//!
//! Our bars are "always on top", but so can anything else be, and the latest one wins.
//! Like the Windows taskbar, a bar that finds itself covered goes back to the front.
//! Small windows kept on top (notch and clock widgets, video overlays) are meant to float
//! over everything and are left there.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::monitors;
use crate::tasks::handle;

/// Whether a window with this rectangle and extended style hides `bar`.
fn hides(window: RECT, bar: RECT, screen: RECT, ex_style: u32) -> bool {
    let area =
        |r: RECT| i64::from((r.right - r.left).max(0)) * i64::from((r.bottom - r.top).max(0));
    let overlaps = window.left < bar.right
        && bar.left < window.right
        && window.top < bar.bottom
        && bar.top < window.bottom;
    // Click-through windows do not keep the pointer from anything.
    let click_through = ex_style & WS_EX_TRANSPARENT.0 != 0;
    overlaps && !click_through && area(window) * 4 >= area(screen)
}

/// The first window of another program above `own` that hides `bar` (screen pixels).
pub fn covering(own: isize, bar: RECT) -> Option<isize> {
    // The monitor the bar is on: a window is big enough to hide it by its share of that one.
    let screen = monitors::at_point((bar.left + bar.right) / 2, (bar.top + bar.bottom) / 2).rect;
    let ours = std::process::id();
    let mut next = unsafe { GetWindow(handle(own), GW_HWNDPREV) };
    // Bounded: the order can change under our feet.
    for _ in 0..200 {
        let Ok(window) = next else {
            break;
        };
        if blocks(window, bar, screen, ours) {
            return Some(window.0 as isize);
        }
        next = unsafe { GetWindow(window, GW_HWNDPREV) };
    }
    None
}

fn blocks(window: HWND, bar: RECT, screen: RECT, ours: u32) -> bool {
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return false;
        }
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let mut cloaked = 0u32;
        let read = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        let mut rect = RECT::default();
        process != ours
            && !(read.is_ok() && cloaked != 0)
            && GetWindowRect(window, &mut rect).is_ok()
            && hides(
                rect,
                bar,
                screen,
                GetWindowLongW(window, GWL_EXSTYLE) as u32,
            )
    }
}

/// Raises our windows when covered, without fighting a program that insists.
#[derive(Default)]
pub struct Raiser {
    /// The window last gone over, when, and how often in a row.
    last: Option<(isize, Instant, u32)>,
}

const AGAIN_WITHIN: Duration = Duration::from_secs(10);
const AT_MOST: u32 = 3;

impl Raiser {
    /// Whether to go over `other` once more at `now`.
    fn allowed(&mut self, other: isize, now: Instant) -> bool {
        let times = match self.last {
            Some((window, at, times)) if window == other && now - at < AGAIN_WITHIN => times + 1,
            _ => 1,
        };
        self.last = Some((other, now, times.min(AT_MOST + 1)));
        times <= AT_MOST
    }

    /// Puts `own` back on top if a large window hides `bar`; returns the window it went
    /// over.
    pub fn keep_reachable(&mut self, own: isize, bar: RECT) -> Option<isize> {
        let other = covering(own, bar)?;
        if !self.allowed(other, Instant::now()) {
            return None;
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // SAFETY: our own window.
        match unsafe { SetWindowPos(handle(own), Some(HWND_TOPMOST), 0, 0, 0, 0, flags) } {
            Ok(()) => Some(other),
            Err(e) => {
                log::warn!("could not come back to the front: {e}");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn only_large_windows_over_the_bar_count() {
        let screen = rect(0, 0, 1920, 1080);
        let bar = rect(500, 1000, 1400, 1080);
        assert!(hides(screen, bar, screen, 0));
        assert!(hides(rect(0, 100, 1920, 1080), bar, screen, 0));
        // A gadget, even right over the bar.
        assert!(!hides(rect(800, 900, 1100, 1080), bar, screen, 0));
        // Large, but not where the bar is.
        assert!(!hides(rect(0, 0, 1920, 900), bar, screen, 0));
        // An overlay that lets the pointer through.
        assert!(!hides(screen, bar, screen, WS_EX_TRANSPARENT.0));
    }

    #[test]
    fn a_window_that_insists_is_let_be_for_a_while() {
        let mut raiser = Raiser::default();
        let start = Instant::now();
        let second = Duration::from_secs(1);
        assert!(raiser.allowed(1, start));
        assert!(raiser.allowed(1, start + second));
        assert!(raiser.allowed(1, start + second * 2));
        assert!(!raiser.allowed(1, start + second * 3));
        // Another window, or quiet for long enough: again.
        assert!(raiser.allowed(2, start + second * 4));
        assert!(raiser.allowed(1, start + second * 5));
        assert!(raiser.allowed(1, start + second * 30));
    }
}
