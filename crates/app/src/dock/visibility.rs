//! Whether the dock is on screen. Pure logic.

use std::time::Duration;

use common::config::AutoHide;
use shell::tasks::{Foreground, Passing};
use windows::Win32::Foundation::RECT;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Shown,
    /// Slid off the edge; touching the edge brings it back.
    Tucked,
    /// Not there at all, for fullscreen video and games.
    Gone,
}

fn overlap(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// How long having no active window counts as the focus changing hands, not as the desktop.
pub const NO_WINDOW_WAIT: Duration = Duration::from_millis(200);

/// What to judge by, given what is active `now` and what was judged `before`. A panel of
/// Windows leaves the dock where it was; so does having no window, unless that lasts
/// (`empty_for`).
pub fn judged(now: Foreground, before: Foreground, empty_for: Duration) -> Foreground {
    match now.passing {
        Some(Passing::SystemPanel) => before,
        Some(Passing::NoWindow) if empty_for < NO_WINDOW_WAIT => before,
        _ => now,
    }
}

/// `in_use`: the pointer is on the dock, or a menu or drag of it is in progress.
/// `dock`: the screen area the resting dock occupies.
pub fn presence(mode: AutoHide, in_use: bool, active: Foreground, dock: RECT) -> Presence {
    let covered = active.rect.is_some_and(|window| overlap(window, dock));
    if active.fullscreen && covered {
        return Presence::Gone;
    }
    if in_use {
        return Presence::Shown;
    }
    match mode {
        AutoHide::Never => Presence::Shown,
        AutoHide::Always => Presence::Tucked,
        AutoHide::Smart if covered => Presence::Tucked,
        AutoHide::Smart => Presence::Shown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCK: RECT = RECT {
        left: 500,
        top: 1000,
        right: 1400,
        bottom: 1080,
    };

    fn window(bottom: i32, fullscreen: bool) -> Foreground {
        Foreground {
            rect: Some(RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom,
            }),
            fullscreen,
            passing: None,
        }
    }

    fn passing(why: Passing) -> Foreground {
        Foreground {
            passing: Some(why),
            ..Default::default()
        }
    }

    #[test]
    fn a_system_panel_leaves_the_dock_where_it_was() {
        let panel = passing(Passing::SystemPanel);
        for (before, stays) in [
            (window(1080, false), Presence::Tucked),
            (Foreground::default(), Presence::Shown),
        ] {
            let by = judged(panel, before, Duration::ZERO);
            assert_eq!(presence(AutoHide::Smart, false, by, DOCK), stays);
        }
    }

    #[test]
    fn no_window_counts_as_the_desktop_only_when_it_lasts() {
        let none = passing(Passing::NoWindow);
        let before = window(1080, false);
        let at = |empty_for| {
            let by = judged(none, before, empty_for);
            presence(AutoHide::Smart, false, by, DOCK)
        };
        assert_eq!(at(Duration::ZERO), Presence::Tucked);
        assert_eq!(at(NO_WINDOW_WAIT), Presence::Shown);
    }

    #[test]
    fn smart_hides_only_under_a_window() {
        let at = |active| presence(AutoHide::Smart, false, active, DOCK);
        assert_eq!(at(window(900, false)), Presence::Shown);
        assert_eq!(at(window(1080, false)), Presence::Tucked);
        assert_eq!(at(Foreground::default()), Presence::Shown);
    }

    #[test]
    fn use_keeps_it_shown_and_fullscreen_removes_it() {
        for mode in [AutoHide::Never, AutoHide::Smart, AutoHide::Always] {
            assert_eq!(
                presence(mode, true, window(1080, false), DOCK),
                Presence::Shown
            );
            assert_eq!(
                presence(mode, true, window(1080, true), DOCK),
                Presence::Gone
            );
        }
        assert_eq!(
            presence(AutoHide::Always, false, Foreground::default(), DOCK),
            Presence::Tucked
        );
    }
}
