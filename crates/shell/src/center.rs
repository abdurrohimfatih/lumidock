//! Puts a window in the middle of the screen once it has settled where it first appears.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::tasks;

/// How long a new window must stay where it is before it is moved. Many programs (Qt,
/// Electron) size and place their window themselves a moment after showing it, and would
/// undo a move made earlier.
const SETTLE: Duration = Duration::from_millis(300);
/// A window that keeps moving about this long is left alone.
const GIVE_UP: Duration = Duration::from_secs(4);

struct Waiting {
    pid: u32,
    frame: RECT,
    /// When the window was first seen, and when it last changed.
    first: Instant,
    changed: Instant,
}

/// Remembers which windows it has met, so each one is placed once and never again: a
/// window the user drags away, or that comes back from the tray, stays where it is.
#[derive(Default)]
pub struct Centerer {
    /// Window handle and the process it belonged to (handles are recycled).
    seen: HashMap<isize, u32>,
    /// New windows that have not stopped moving yet.
    waiting: HashMap<isize, Waiting>,
}

/// Where the top left corner of a `size` area goes to sit in the middle of `area`; never
/// above or left of it, so that the title bar of a window taller than the screen stays reachable.
pub fn centered_in(area: RECT, width: i32, height: i32) -> (i32, i32) {
    let left = area.left + (area.right - area.left - width) / 2;
    let top = area.top + (area.bottom - area.top - height) / 2;
    (left.max(area.left), top.max(area.top))
}

impl Centerer {
    /// Takes note of every window there is now, which are not to be moved.
    pub fn new() -> Self {
        let mut centerer = Self::default();
        centerer.scan(true, |_| false);
        centerer
    }

    /// Notes the windows that appeared since the last call and centers those for which
    /// `wanted(exe)` is true, once they have stopped moving. Returns how many are still
    /// waiting for that, so the caller knows to ask again soon.
    pub fn poll(&mut self, wanted: impl Fn(&str) -> bool) -> usize {
        self.scan(false, wanted);
        self.waiting.len()
    }

    fn scan(&mut self, seeding: bool, wanted: impl Fn(&str) -> bool) {
        // Windows that are gone no longer count, which also frees their handles.
        let alive = |hwnd: isize| unsafe { IsWindow(Some(tasks::handle(hwnd))).as_bool() };
        self.seen.retain(|&hwnd, _| alive(hwnd));
        let own = std::process::id();
        let now = Instant::now();
        let mut present = Vec::new();
        for hwnd in tasks::top_level_windows() {
            let mut facts = tasks::facts_of(hwnd);
            let cloaked = std::mem::take(&mut facts.cloaked);
            if !tasks::is_app_window(&facts) {
                continue;
            }
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            let key = hwnd.0 as isize;
            if self.seen.get(&key) == Some(&pid) {
                continue;
            }
            if cloaked {
                // Hidden by DWM: on another virtual desktop, or a Store app that has not
                // shown itself yet. Windows there when we started are known; a later one
                // is waited for until it shows.
                if seeding {
                    self.seen.insert(key, pid);
                }
                continue;
            }
            present.push(key);
            let Some(frame) = frame_of(hwnd) else {
                continue;
            };
            match self.waiting.get_mut(&key) {
                Some(entry) if entry.pid == pid => {
                    if !same(entry.frame, frame) {
                        entry.frame = frame;
                        entry.changed = now;
                    }
                    let settled = now.duration_since(entry.changed) >= SETTLE;
                    let hopeless = now.duration_since(entry.first) >= GIVE_UP;
                    if settled || hopeless {
                        self.waiting.remove(&key);
                        self.seen.insert(key, pid);
                        if settled && suitable(hwnd) && center(hwnd) {
                            log::info!(
                                "centered a window of {}",
                                file_name(&tasks::executable_of(pid))
                            );
                        }
                    }
                }
                _ => {
                    // Only now is the program known, which costs a little to find out.
                    let exe = tasks::executable_of(pid);
                    if seeding || pid == own || !suitable(hwnd) || !wanted(&exe) {
                        self.seen.insert(key, pid);
                    } else {
                        self.waiting.insert(
                            key,
                            Waiting {
                                pid,
                                frame,
                                first: now,
                                changed: now,
                            },
                        );
                    }
                }
            }
        }
        // One that hid or closed before it settled is not waited for.
        self.waiting.retain(|key, _| present.contains(key));
    }
}

fn same(a: RECT, b: RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

fn frame_of(hwnd: HWND) -> Option<RECT> {
    let mut frame = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut frame) }.ok()?;
    Some(frame)
}

fn file_name(exe: &str) -> &str {
    exe.rsplit('\\').next().unwrap_or(exe)
}

/// Windows that are shown at their own size and may be moved: not minimized, maximized or
/// filling the screen, and not an overlay larger than the work area.
fn suitable(hwnd: HWND) -> bool {
    unsafe {
        !IsIconic(hwnd).as_bool()
            && !IsZoomed(hwnd).as_bool()
            && !tasks::is_fullscreen(hwnd.0 as isize)
    }
}

/// What the user sees of the window, without the invisible resize border and shadow.
fn visible_bounds(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
        .ok()
        .or_else(|| GetWindowRect(hwnd, &mut rect).ok())?;
    }
    Some(rect)
}

/// Moves the window so that what is visible of it is in the middle of its monitor's work
/// area (the screen minus the menu bar and the dock). Returns whether it moved.
fn center(hwnd: HWND) -> bool {
    let Some(visible) = visible_bounds(hwnd) else {
        return false;
    };
    let mut frame = RECT::default();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        if GetWindowRect(hwnd, &mut frame).is_err()
            || !GetMonitorInfoW(
                MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            )
            .as_bool()
        {
            return false;
        }
    }
    let (width, height) = (visible.right - visible.left, visible.bottom - visible.top);
    let work = monitor.rcWork;
    // Not yet sized, or as large as the screen: nothing to center.
    if width <= 0
        || height <= 0
        || (width >= work.right - work.left && height >= work.bottom - work.top)
    {
        return false;
    }
    let (left, top) = centered_in(work, width, height);
    let (dx, dy) = (left - visible.left, top - visible.top);
    if dx.abs() < 2 && dy.abs() < 2 {
        return false;
    }
    // Asynchronous: a window whose program is hung must not freeze the dock.
    let result = unsafe {
        SetWindowPos(
            hwnd,
            None,
            frame.left + dx,
            frame.top + dy,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        )
    };
    if let Err(ref e) = result {
        log::warn!("window was not centered: {e}");
    }
    result.is_ok()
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
    fn small_windows_sit_in_the_middle() {
        assert_eq!(centered_in(rect(0, 28, 1920, 1080), 800, 600), (560, 254));
        // Another monitor, to the left of the primary one.
        assert_eq!(
            centered_in(rect(-1280, 0, 0, 1024), 400, 200),
            (-840, 412)
        );
    }

    #[test]
    fn large_windows_keep_their_title_bar_on_screen() {
        assert_eq!(centered_in(rect(0, 28, 1920, 1080), 1920, 2000), (0, 28));
        assert_eq!(centered_in(rect(0, 28, 1920, 1080), 3000, 500), (0, 304));
    }
}
