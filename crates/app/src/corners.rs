//! Hot corners: the pointer rests in a corner of the screen and something happens.
//!
//! This is only the arithmetic: which corner the pointer is in, and how long it has been
//! there. Looking at the pointer and doing the action belong to the application.

use windows::Win32::Foundation::RECT;

/// How far from both edges of a monitor still counts as its corner, in pixels. The pointer
/// stops at the edge, so a few pixels are easy to reach and hard to touch by accident.
pub const ZONE: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

fn inside(rect: &RECT, x: i32, y: i32) -> bool {
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

/// The corner of the screen that the point is in, if any. A corner counts only where the
/// screen really ends: where the pointer could carry on into another monitor, it is passing
/// through, not stopping.
pub fn at(monitors: &[RECT], x: i32, y: i32) -> Option<Corner> {
    let monitor = monitors.iter().find(|m| inside(m, x, y))?;
    let left = x - monitor.left < ZONE;
    let right = monitor.right - 1 - x < ZONE;
    let top = y - monitor.top < ZONE;
    let bottom = monitor.bottom - 1 - y < ZONE;
    let (corner, dx, dy) = match (left, right, top, bottom) {
        (true, _, true, _) => (Corner::TopLeft, -1, -1),
        (_, true, true, _) => (Corner::TopRight, 1, -1),
        (true, _, _, true) => (Corner::BottomLeft, -1, 1),
        (_, true, _, true) => (Corner::BottomRight, 1, 1),
        _ => return None,
    };
    // Just beyond the corner, along each edge and diagonally, there must be no monitor.
    let (edge_x, edge_y) = (
        if dx < 0 {
            monitor.left
        } else {
            monitor.right - 1
        },
        if dy < 0 {
            monitor.top
        } else {
            monitor.bottom - 1
        },
    );
    let open = [
        (edge_x + dx, edge_y),
        (edge_x, edge_y + dy),
        (edge_x + dx, edge_y + dy),
    ]
    .iter()
    .all(|&(px, py)| !monitors.iter().any(|m| inside(m, px, py)));
    open.then_some(corner)
}

/// How long the pointer has been in a corner, and whether that already did its action.
#[derive(Debug, Default)]
pub struct Dwell {
    corner: Option<Corner>,
    since_ms: u64,
    done: bool,
}

impl Dwell {
    /// Looks at the pointer: `corner` is where it is now, `now_ms` any clock that only goes
    /// forward. Returns the corner once it has been held for `delay_ms`, and then not again
    /// until the pointer has left it.
    pub fn feed(&mut self, now_ms: u64, corner: Option<Corner>, delay_ms: u64) -> Option<Corner> {
        if corner != self.corner {
            *self = Self {
                corner,
                since_ms: now_ms,
                done: false,
            };
        }
        let held = corner?;
        if self.done || now_ms.saturating_sub(self.since_ms) < delay_ms {
            return None;
        }
        self.done = true;
        Some(held)
    }

    /// The pointer is in `corner` (or none) at a time when it must not count, such as with a
    /// button down while dragging a window: the corner stays spent until the pointer leaves it,
    /// so that letting go there does not set it off.
    pub fn spent(&mut self, now_ms: u64, corner: Option<Corner>) {
        *self = Self {
            corner,
            since_ms: now_ms,
            done: corner.is_some(),
        };
    }

    /// Forgets the pointer being anywhere.
    #[cfg(test)]
    pub fn reset(&mut self) {
        *self = Self::default();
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

    const ONE: [RECT; 1] = [RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    }];

    #[test]
    fn the_four_corners_of_one_monitor() {
        assert_eq!(at(&ONE, 0, 0), Some(Corner::TopLeft));
        assert_eq!(at(&ONE, 1919, 0), Some(Corner::TopRight));
        assert_eq!(at(&ONE, 0, 1079), Some(Corner::BottomLeft));
        assert_eq!(at(&ONE, 1919, 1079), Some(Corner::BottomRight));
    }

    #[test]
    fn a_few_pixels_in_still_count_but_the_edges_alone_do_not() {
        assert_eq!(at(&ONE, ZONE - 1, ZONE - 1), Some(Corner::TopLeft));
        assert_eq!(at(&ONE, ZONE, ZONE), None);
        // Along an edge, away from the corners.
        assert_eq!(at(&ONE, 900, 0), None);
        assert_eq!(at(&ONE, 0, 500), None);
        assert_eq!(at(&ONE, 1919, 500), None);
        assert_eq!(at(&ONE, 900, 1079), None);
        // One edge close and the other not.
        assert_eq!(at(&ONE, 0, ZONE), None);
        assert_eq!(at(&ONE, ZONE, 0), None);
    }

    #[test]
    fn a_point_on_no_monitor_is_in_no_corner() {
        assert_eq!(at(&ONE, -1, -1), None);
        assert_eq!(at(&ONE, 1920, 1080), None);
        assert_eq!(at(&[], 0, 0), None);
    }

    #[test]
    fn the_middle_of_the_screen_is_in_no_corner() {
        assert_eq!(at(&ONE, 960, 540), None);
    }

    #[test]
    fn a_monitor_left_of_the_primary_has_negative_coordinates() {
        let two = [rect(0, 0, 1920, 1080), rect(-1280, 0, 0, 1024)];
        // The far corners of the pair are real, and so is the bottom of the left one, where
        // the screen ends.
        assert_eq!(at(&two, -1280, 0), Some(Corner::TopLeft));
        assert_eq!(at(&two, 1919, 0), Some(Corner::TopRight));
        assert_eq!(at(&two, -1280, 1023), Some(Corner::BottomLeft));
        assert_eq!(at(&two, 1919, 1079), Some(Corner::BottomRight));
    }

    #[test]
    fn where_two_monitors_meet_is_not_a_corner() {
        let two = [rect(0, 0, 1920, 1080), rect(1920, 0, 3840, 1080)];
        // The top of the seam: the pointer carries on into the other monitor.
        assert_eq!(at(&two, 1919, 0), None);
        assert_eq!(at(&two, 1920, 0), None);
        assert_eq!(at(&two, 1919, 1079), None);
        assert_eq!(at(&two, 1920, 1079), None);
        // The outer corners still are.
        assert_eq!(at(&two, 0, 0), Some(Corner::TopLeft));
        assert_eq!(at(&two, 3839, 1079), Some(Corner::BottomRight));
    }

    #[test]
    fn a_shorter_neighbour_leaves_the_taller_ones_corner_open_below_it() {
        // The left monitor is shorter. From its bottom right corner the pointer still carries
        // on into the right monitor, so that is no corner; the right monitor's bottom left
        // corner is, since below the left monitor there is nothing.
        let two = [rect(0, 0, 1920, 800), rect(1920, 0, 3840, 1080)];
        assert_eq!(at(&two, 1919, 799), None);
        assert_eq!(at(&two, 1920, 1079), Some(Corner::BottomLeft));
        assert_eq!(at(&two, 1920, 0), None);
    }

    #[test]
    fn a_corner_is_acted_on_after_the_delay_and_once() {
        let mut dwell = Dwell::default();
        let corner = Some(Corner::TopLeft);
        assert_eq!(dwell.feed(1000, corner, 300), None);
        assert_eq!(dwell.feed(1200, corner, 300), None);
        assert_eq!(dwell.feed(1300, corner, 300), Some(Corner::TopLeft));
        // Staying does not repeat it.
        assert_eq!(dwell.feed(1400, corner, 300), None);
        assert_eq!(dwell.feed(5000, corner, 300), None);
    }

    #[test]
    fn leaving_and_coming_back_starts_again() {
        let mut dwell = Dwell::default();
        let corner = Some(Corner::TopRight);
        assert_eq!(dwell.feed(0, corner, 300), None);
        assert_eq!(dwell.feed(300, corner, 300), Some(Corner::TopRight));
        assert_eq!(dwell.feed(400, None, 300), None);
        assert_eq!(dwell.feed(500, corner, 300), None);
        assert_eq!(dwell.feed(799, corner, 300), None);
        assert_eq!(dwell.feed(800, corner, 300), Some(Corner::TopRight));
    }

    #[test]
    fn passing_through_a_corner_does_nothing() {
        let mut dwell = Dwell::default();
        assert_eq!(dwell.feed(0, Some(Corner::TopLeft), 300), None);
        assert_eq!(dwell.feed(100, None, 300), None);
        assert_eq!(dwell.feed(200, Some(Corner::TopLeft), 300), None);
        assert_eq!(dwell.feed(450, Some(Corner::TopLeft), 300), None);
    }

    #[test]
    fn going_from_one_corner_to_another_starts_the_new_one() {
        let mut dwell = Dwell::default();
        assert_eq!(dwell.feed(0, Some(Corner::TopLeft), 300), None);
        assert_eq!(dwell.feed(200, Some(Corner::BottomLeft), 300), None);
        assert_eq!(dwell.feed(400, Some(Corner::BottomLeft), 300), None);
        assert_eq!(
            dwell.feed(500, Some(Corner::BottomLeft), 300),
            Some(Corner::BottomLeft)
        );
    }

    #[test]
    fn a_reset_forgets_the_time_already_spent() {
        let mut dwell = Dwell::default();
        let corner = Some(Corner::BottomRight);
        assert_eq!(dwell.feed(0, corner, 300), None);
        dwell.reset();
        assert_eq!(dwell.feed(250, corner, 300), None);
        assert_eq!(dwell.feed(500, corner, 300), None);
        assert_eq!(dwell.feed(550, corner, 300), Some(Corner::BottomRight));
    }

    #[test]
    fn letting_go_in_a_corner_does_not_set_it_off_but_leaving_and_returning_does() {
        let mut dwell = Dwell::default();
        let corner = Some(Corner::TopLeft);
        // A window is dragged into the corner and dropped there.
        dwell.spent(0, corner);
        dwell.spent(200, corner);
        assert_eq!(dwell.feed(300, corner, 300), None);
        assert_eq!(dwell.feed(5000, corner, 300), None);
        // Out and back in, with nothing held, counts as usual.
        assert_eq!(dwell.feed(5100, None, 300), None);
        assert_eq!(dwell.feed(5200, corner, 300), None);
        assert_eq!(dwell.feed(5500, corner, 300), Some(Corner::TopLeft));
    }

    #[test]
    fn a_button_down_outside_the_corners_leaves_nothing_spent() {
        let mut dwell = Dwell::default();
        dwell.spent(0, None);
        assert_eq!(dwell.feed(10, Some(Corner::TopRight), 300), None);
        assert_eq!(
            dwell.feed(310, Some(Corner::TopRight), 300),
            Some(Corner::TopRight)
        );
    }

    #[test]
    fn no_delay_acts_at_once() {
        let mut dwell = Dwell::default();
        assert_eq!(
            dwell.feed(7, Some(Corner::TopLeft), 0),
            Some(Corner::TopLeft)
        );
    }
}
