//! Where each icon goes, including magnification. Pure math in physical pixels,
//! with x measured from the centre of the dock.

use std::f32::consts::PI;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Metrics {
    pub icon: f32,
    /// Size of the icon directly under the pointer; equal to `icon` to disable.
    pub magnified: f32,
    pub gap: f32,
    /// Width taken by a separator.
    pub separator: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub left: f32,
    pub width: f32,
}

impl Slot {
    pub fn center(&self) -> f32 {
        self.left + self.width / 2.0
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub slots: Vec<Slot>,
    pub left: f32,
    pub right: f32,
}

/// Distance, in icon pitches, at which magnification fades out.
const REACH: f32 = 2.5;

fn place(widths: &[f32], gap: f32, start: f32) -> Layout {
    let mut x = start;
    let slots: Vec<Slot> = widths
        .iter()
        .map(|&width| {
            let slot = Slot { left: x, width };
            x += width + gap;
            slot
        })
        .collect();
    let right = slots.last().map_or(start, |s| s.left + s.width);
    Layout {
        slots,
        left: start,
        right,
    }
}

/// The magnification curve is a raised cosine: `strength * cos²(πd / 2·reach)` extra
/// size per unit of dock, `d` units away from the pointer. This is its integral from
/// the pointer to `d`, for a strength of one.
fn swell(d: f32, reach: f32) -> f32 {
    let d = d.clamp(-reach, reach);
    d / 2.0 + reach / (2.0 * PI) * (PI * d / reach).sin()
}

/// `separators[i]` marks item `i` as a separator. With a `pointer`, nearby icons grow
/// and the point of the dock under the pointer stays under it.
///
/// The dock is stretched by a smooth curve centred on the pointer: every edge moves by
/// the area under the curve between the pointer and that edge. So positions change
/// smoothly with the pointer, and away from the ends the outer edges do not move at all.
pub fn layout(separators: &[bool], metrics: &Metrics, pointer: Option<f32>) -> Layout {
    let widths: Vec<f32> = separators
        .iter()
        .map(|&s| if s { metrics.separator } else { metrics.icon })
        .collect();
    let total = widths.iter().sum::<f32>() + metrics.gap * widths.len().saturating_sub(1) as f32;
    let base = place(&widths, metrics.gap, -total / 2.0);
    let Some(pointer) = pointer else { return base };

    let reach = REACH * (metrics.icon + metrics.gap);
    // Chosen so the icon centred under the pointer reaches exactly `magnified`.
    let half_pitch = (metrics.icon + metrics.gap) / 2.0;
    let strength = (metrics.magnified - metrics.icon) / (2.0 * swell(half_pitch, reach));
    let stretched = |x: f32| x + strength * swell(x - pointer, reach);

    let slots: Vec<Slot> = base
        .slots
        .iter()
        .map(|slot| {
            // An item's stretch of dock includes half of each neighbouring gap.
            let left = stretched(slot.left - metrics.gap / 2.0) + metrics.gap / 2.0;
            let right = stretched(slot.left + slot.width + metrics.gap / 2.0) - metrics.gap / 2.0;
            Slot {
                left,
                width: right - left,
            }
        })
        .collect();
    Layout {
        left: slots.first().map_or(base.left, |s| s.left),
        right: slots.last().map_or(base.right, |s| s.left + s.width),
        slots,
    }
}

/// How long the magnification takes to swell when the pointer arrives, and to subside
/// when it leaves.
pub const RAMP: Duration = Duration::from_millis(150);

/// The strength of the magnification, `elapsed` into going `from` one `to` another:
/// quick at first, so the dock answers at once, then settling.
pub fn ramp(from: f32, to: f32, elapsed: Duration) -> f32 {
    let t = (elapsed.as_secs_f32() / RAMP.as_secs_f32()).min(1.0);
    from + (to - from) * (1.0 - (1.0 - t) * (1.0 - t))
}

/// The metrics of a magnification at `amount` (0 to 1) of its full strength. Every edge
/// in [`layout`] moves in proportion to it, so icons, gaps and glass stay in step.
pub fn scaled(metrics: &Metrics, amount: f32) -> Metrics {
    Metrics {
        magnified: metrics.icon + (metrics.magnified - metrics.icon) * amount.clamp(0.0, 1.0),
        ..*metrics
    }
}

/// The furthest from the centre any icon can reach while magnified.
pub fn max_extent(separators: &[bool], metrics: &Metrics) -> f32 {
    let base = layout(separators, metrics, None);
    base.slots
        .iter()
        .flat_map(|s| [s.left, s.center(), s.left + s.width])
        .map(|x| {
            let grown = layout(separators, metrics, Some(x));
            (-grown.left).max(grown.right)
        })
        .fold(base.right, f32::max)
}

/// The slot containing `x`.
pub fn slot_at(layout: &Layout, x: f32) -> Option<usize> {
    layout
        .slots
        .iter()
        .position(|s| x >= s.left && x < s.left + s.width)
}

/// Where a dragged item would be inserted: the number of slots left of `x`.
pub fn insertion(layout: &Layout, x: f32) -> usize {
    layout.slots.iter().filter(|s| s.center() < x).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Metrics = Metrics {
        icon: 60.0,
        magnified: 100.0,
        gap: 4.0,
        separator: 14.0,
    };

    fn row() -> Vec<bool> {
        vec![false, false, false, true, false, false, false, false]
    }

    #[test]
    fn everything_grows_in_step() {
        let at = |amount, x| layout(&row(), &scaled(&M, amount), Some(x));
        // Entering from the side as well as in the middle.
        for x in [-260.0, -10.0, 255.0] {
            let (none, half, full) = (at(0.0, x), at(0.5, x), at(1.0, x));
            assert_eq!(none, layout(&row(), &M, None));
            assert_eq!(full, layout(&row(), &M, Some(x)));
            let middle = |a: f32, b: f32| (a + b) / 2.0;
            for (i, slot) in half.slots.iter().enumerate() {
                let (a, b) = (none.slots[i], full.slots[i]);
                assert!((slot.left - middle(a.left, b.left)).abs() < 1e-2, "{x} {i}");
                assert!(
                    (slot.width - middle(a.width, b.width)).abs() < 1e-2,
                    "{x} {i}"
                );
            }
            assert!((half.left - middle(none.left, full.left)).abs() < 1e-2);
            assert!((half.right - middle(none.right, full.right)).abs() < 1e-2);
        }
    }

    #[test]
    fn the_ramp_starts_and_ends_where_asked() {
        let ms = Duration::from_millis;
        assert_eq!(ramp(0.0, 1.0, ms(0)), 0.0);
        assert_eq!(ramp(0.0, 1.0, RAMP), 1.0);
        assert_eq!(ramp(0.4, 0.0, ms(10_000)), 0.0);
        let mut previous = 0.0;
        for step in 1..=15 {
            let now = ramp(0.0, 1.0, ms(step * 10));
            assert!(now > previous && now <= 1.0);
            previous = now;
        }
    }

    #[test]
    fn resting_row_is_centred() {
        let l = layout(&row(), &M, None);
        assert_eq!(l.right - l.left, 7.0 * 60.0 + 14.0 + 7.0 * 4.0);
        assert!((l.left + l.right).abs() < 1e-3);
        assert!(
            l.slots
                .iter()
                .zip(row())
                .all(|(s, sep)| s.width == if sep { 14.0 } else { 60.0 })
        );
    }

    #[test]
    fn icon_under_pointer_is_largest_and_stays_there() {
        let base = layout(&row(), &M, None);
        for (index, slot) in base.slots.iter().enumerate() {
            if row()[index] {
                continue;
            }
            let x = slot.center();
            let grown = layout(&row(), &M, Some(x));
            assert!((grown.slots[index].width - 100.0).abs() < 1e-3);
            assert!(
                (grown.slots[index].center() - x).abs() < 1e-2,
                "item {index} moved"
            );
            assert_eq!(slot_at(&grown, x), Some(index));
        }
    }

    #[test]
    fn sizes_stay_in_range() {
        let l = layout(&row(), &M, Some(10.0));
        for (slot, separator) in l.slots.iter().zip(row()) {
            let smallest = if separator { 14.0 } else { 60.0 };
            assert!(slot.width >= smallest - 1e-3 && slot.width <= 100.0 + 1e-3);
        }
    }

    #[test]
    fn motion_is_continuous() {
        let mut previous = layout(&row(), &M, Some(-600.0));
        let mut x = -600.0;
        while x < 600.0 {
            x += 1.0;
            let next = layout(&row(), &M, Some(x));
            for (a, b) in previous.slots.iter().zip(&next.slots) {
                assert!(
                    (a.left - b.left).abs() < 4.0,
                    "jump at {x}: {} -> {}",
                    a.left,
                    b.left
                );
            }
            previous = next;
        }
    }

    #[test]
    fn far_pointer_leaves_sizes_alone() {
        let far = layout(&row(), &M, Some(5000.0));
        let resting = layout(&row(), &M, None);
        for (a, b) in far.slots.iter().zip(&resting.slots) {
            assert!((a.width - b.width).abs() < 1e-3);
        }
    }

    #[test]
    fn extent_covers_every_pointer_position() {
        let extent = max_extent(&row(), &M);
        let mut x = -400.0;
        while x < 400.0 {
            let l = layout(&row(), &M, Some(x));
            assert!((-l.left).max(l.right) <= extent + 2.0, "at {x}");
            x += 3.0;
        }
    }

    #[test]
    fn insertion_index_and_empty_row() {
        let l = layout(&[false, false, false], &M, None);
        assert_eq!(insertion(&l, -1000.0), 0);
        assert_eq!(insertion(&l, 0.1), 2);
        assert_eq!(insertion(&l, 1000.0), 3);
        let empty = layout(&[], &M, Some(0.0));
        assert!(empty.slots.is_empty());
    }

    #[test]
    fn edges_hold_still_while_the_pointer_sweeps_a_long_row() {
        let row = vec![false; 14];
        let at = |x: f32| layout(&row, &M, Some(x));
        let first = at(-150.0);
        let mut x = -150.0;
        while x <= 150.0 {
            let next = at(x);
            assert!(
                (next.left - first.left).abs() < 0.01,
                "left edge moved at {x}"
            );
            assert!(
                (next.right - first.right).abs() < 0.01,
                "right edge moved at {x}"
            );
            x += 0.5;
        }
    }

    #[test]
    fn no_sudden_steps() {
        // The speed of every icon changes gradually as the pointer moves evenly.
        let mut speed: Option<Vec<f32>> = None;
        let mut previous = layout(&row(), &M, Some(-300.0));
        let mut x = -299.0;
        while x <= 300.0 {
            let next = layout(&row(), &M, Some(x));
            let now: Vec<f32> = previous
                .slots
                .iter()
                .zip(&next.slots)
                .map(|(a, b)| b.left - a.left)
                .collect();
            if let Some(before) = &speed {
                for (a, b) in before.iter().zip(&now) {
                    assert!((a - b).abs() < 0.05, "jerk at {x}: {a} -> {b}");
                }
            }
            speed = Some(now);
            previous = next;
            x += 1.0;
        }
    }
}
