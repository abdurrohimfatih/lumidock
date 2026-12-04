//! The monitors, and which one something is on. The one place that asks Windows, so that no
//! other code assumes the screen starts at (0, 0) or that there is only one.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::core::BOOL;

/// One monitor, in virtual screen pixels (a monitor left of or above the primary one has
/// negative coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Monitor {
    /// The `HMONITOR`; stays the same while the monitor stays connected.
    pub handle: isize,
    /// The whole monitor.
    pub rect: RECT,
    /// The monitor without what other bars reserve (the menu bar, the dock).
    pub work: RECT,
    /// Effective DPI (96 = 100%).
    pub dpi: u32,
    pub primary: bool,
}

impl Monitor {
    pub fn scale(&self) -> f32 {
        self.dpi.max(96) as f32 / 96.0
    }

    pub fn width(&self) -> i32 {
        self.rect.right - self.rect.left
    }

    pub fn height(&self) -> i32 {
        self.rect.bottom - self.rect.top
    }
}

fn hmonitor(handle: isize) -> HMONITOR {
    HMONITOR(handle as *mut _)
}

/// What Windows says about one monitor.
pub fn info(handle: isize) -> Option<Monitor> {
    let mut data = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut x, mut y) = (0, 0);
    unsafe {
        if !GetMonitorInfoW(hmonitor(handle), &mut data).as_bool() {
            return None;
        }
        // Unknown for a moment while the monitor is being connected: assume 100%.
        if GetDpiForMonitor(hmonitor(handle), MDT_EFFECTIVE_DPI, &mut x, &mut y).is_err() {
            x = 96;
        }
    }
    Some(Monitor {
        handle,
        rect: data.rcMonitor,
        work: data.rcWork,
        dpi: x,
        primary: data.dwFlags & windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY != 0,
    })
}

/// Every connected monitor: the primary one first, then the others from left to right.
pub fn list() -> Vec<Monitor> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        found: LPARAM,
    ) -> BOOL {
        let found = unsafe { &mut *(found.0 as *mut Vec<isize>) };
        found.push(monitor.0 as isize);
        TRUE
    }
    let mut handles: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&raw mut handles as isize),
        );
    }
    let mut monitors: Vec<Monitor> = handles.into_iter().filter_map(info).collect();
    order(&mut monitors);
    monitors
}

/// The primary monitor. If Windows cannot say (it always can), a 1080p screen at (0, 0).
pub fn primary() -> Monitor {
    let handle = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    info(handle.0 as isize).unwrap_or(Monitor {
        handle: 0,
        rect: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        work: RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 96,
        primary: true,
    })
}

/// The monitor most of `window` is on (the nearest one if it is on none).
pub fn of_window(window: HWND) -> Option<Monitor> {
    info(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) }.0 as isize)
}

/// The monitor holding the point (the nearest one if it is outside all of them).
pub fn at_point(x: i32, y: i32) -> Monitor {
    let handle = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    info(handle.0 as isize).unwrap_or_else(primary)
}

/// The monitor the mouse pointer is on.
pub fn at_cursor() -> Monitor {
    let mut at = POINT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut at);
    }
    at_point(at.x, at.y)
}

/// The primary monitor first, the rest from left to right (then top to bottom), so the
/// order does not depend on what Windows happens to enumerate first.
fn order(monitors: &mut [Monitor]) {
    monitors.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
}

/// What has to happen so that what exists for the monitors `have` matches the monitors
/// `want` (handles).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Wanted and not there yet.
    pub add: Vec<isize>,
    /// There and no longer wanted: unplugged, or not the primary monitor any more.
    pub remove: Vec<isize>,
}

pub fn changes(have: &[isize], want: &[isize]) -> Changes {
    Changes {
        add: want.iter().copied().filter(|m| !have.contains(m)).collect(),
        remove: have.iter().copied().filter(|m| !want.contains(m)).collect(),
    }
}

/// How many pixels of `rect` lie inside `monitor`, width and height separately.
pub fn visible_part(rect: RECT, monitor: RECT) -> (i32, i32) {
    (
        (rect.right.min(monitor.right) - rect.left.max(monitor.left)).max(0),
        (rect.bottom.min(monitor.bottom) - rect.top.max(monitor.top)).max(0),
    )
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

    fn monitor(handle: isize, area: RECT, primary: bool) -> Monitor {
        Monitor {
            handle,
            rect: area,
            work: area,
            dpi: 96,
            primary,
        }
    }

    #[test]
    fn primary_comes_first_then_left_to_right() {
        let mut monitors = [
            monitor(1, rect(1920, 0, 3840, 1080), false),
            monitor(2, rect(-1280, 0, 0, 1024), false),
            monitor(3, rect(0, 0, 1920, 1080), true),
        ];
        order(&mut monitors);
        let handles: Vec<isize> = monitors.iter().map(|m| m.handle).collect();
        assert_eq!(handles, [3, 2, 1]);
    }

    #[test]
    fn monitors_stacked_vertically_go_top_down() {
        let mut monitors = [
            monitor(1, rect(0, 1080, 1920, 2160), false),
            monitor(2, rect(0, -1080, 1920, 0), false),
            monitor(3, rect(0, 0, 1920, 1080), true),
        ];
        order(&mut monitors);
        let handles: Vec<isize> = monitors.iter().map(|m| m.handle).collect();
        assert_eq!(handles, [3, 2, 1]);
    }

    #[test]
    fn size_and_scale() {
        let mut m = monitor(1, rect(-2560, -200, 0, 1240), false);
        m.dpi = 144;
        assert_eq!((m.width(), m.height()), (2560, 1440));
        assert_eq!(m.scale(), 1.5);
        // A DPI of 0 (not known yet) must not shrink anything.
        m.dpi = 0;
        assert_eq!(m.scale(), 1.0);
    }

    #[test]
    fn visible_part_counts_only_what_is_inside() {
        let screen = rect(0, 0, 1920, 1080);
        assert_eq!(visible_part(rect(100, 100, 500, 400), screen), (400, 300));
        // Half of it on the monitor to the left.
        assert_eq!(visible_part(rect(-300, 0, 300, 200), screen), (300, 200));
        // Entirely on another monitor.
        assert_eq!(visible_part(rect(2000, 0, 2400, 300), screen), (0, 300));
        assert_eq!(visible_part(rect(-500, 0, -100, 300), screen), (0, 300));
    }

    #[test]
    fn changes_find_what_to_add_and_what_to_remove() {
        // Nothing changed.
        assert_eq!(changes(&[1, 2], &[1, 2]), Changes::default());
        // A monitor is plugged in, then unplugged.
        assert_eq!(
            changes(&[1], &[1, 2]),
            Changes {
                add: vec![2],
                remove: vec![]
            }
        );
        assert_eq!(
            changes(&[1, 2], &[1]),
            Changes {
                add: vec![],
                remove: vec![2]
            }
        );
        // Only the primary one is wanted and another monitor became the primary one.
        assert_eq!(
            changes(&[1], &[2]),
            Changes {
                add: vec![2],
                remove: vec![1]
            }
        );
        // Nothing there yet.
        assert_eq!(
            changes(&[], &[1, 2]),
            Changes {
                add: vec![1, 2],
                remove: vec![]
            }
        );
    }

    /// The machine running the tests has at least one monitor, and exactly one primary.
    #[test]
    fn this_machine_has_a_primary_monitor() {
        let monitors = list();
        if monitors.is_empty() {
            // A session without a display (a service, remote desktop that is closed).
            return;
        }
        assert!(monitors[0].primary);
        assert_eq!(monitors.iter().filter(|m| m.primary).count(), 1);
        assert_eq!(primary().handle, monitors[0].handle);
        assert!(monitors[0].width() > 0 && monitors[0].height() > 0);
    }
}
