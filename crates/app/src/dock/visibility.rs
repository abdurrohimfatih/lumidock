//! Whether the dock is on screen. Pure logic.

use common::config::AutoHide;
use shell::tasks::Foreground;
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
        }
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
