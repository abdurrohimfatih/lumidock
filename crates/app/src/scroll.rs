//! Wheel and touchpad deltas turned into page turns.
//!
//! A mouse wheel sends whole notches of 120. A precision touchpad sends a stream of
//! small values, vertical or horizontal, that goes on after the fingers lift. One swipe
//! must turn one page, not one page per message.

/// A silence this long ends a gesture.
const QUIET_MS: u64 = 180;
/// How far a swipe must travel to count.
const THRESHOLD: i32 = 80;
const NOTCH: i32 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
}

#[derive(Debug, Default)]
pub struct Swipe {
    /// Travel so far on each axis.
    travel: [i32; 2],
    /// Direction already turned in this gesture, or zero.
    turned: i32,
    /// This gesture has sent something other than whole notches: it is a touchpad.
    smooth: bool,
    last_ms: Option<u64>,
}

impl Swipe {
    /// `delta` is the raw value of `WM_MOUSEWHEEL` or `WM_MOUSEHWHEEL`. Returns +1 to
    /// go forward a page and -1 to go back: down and right are forward.
    pub fn feed(&mut self, axis: Axis, delta: i32, now_ms: u64) -> Option<i32> {
        let quiet = self
            .last_ms
            .is_none_or(|last| now_ms.saturating_sub(last) > QUIET_MS);
        if quiet {
            *self = Self::default();
        }
        self.last_ms = Some(now_ms);
        let (slot, forward) = match axis {
            Axis::Vertical => (0, -delta),
            Axis::Horizontal => (1, delta),
        };
        if forward == 0 {
            return None;
        }
        self.smooth |= forward % NOTCH != 0;
        if !self.smooth {
            return Some(forward.signum());
        }
        if self.turned == forward.signum() {
            return None;
        }
        // Changing direction starts the count again.
        if self.travel[slot].signum() == -forward.signum() {
            self.travel[slot] = 0;
        }
        self.travel[slot] += forward;
        if self.travel[slot].abs() < THRESHOLD {
            return None;
        }
        self.turned = self.travel[slot].signum();
        self.travel = [0; 2];
        Some(self.turned)
    }
}

/// For sliders: movement in proportion, saved up until it is worth applying.
#[derive(Debug, Default)]
pub struct Fine(i32);

impl Fine {
    /// Smallest movement applied, a quarter of a wheel notch.
    const STEP: i32 = NOTCH / 4;

    /// Returns the movement so far in notches once it amounts to something.
    pub fn take(&mut self, delta: i32) -> Option<f32> {
        // Turning back discards what was saved the other way.
        if self.0.signum() == -delta.signum() {
            self.0 = 0;
        }
        self.0 += delta;
        (self.0.abs() >= Self::STEP).then(|| std::mem::take(&mut self.0) as f32 / NOTCH as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Axis::{Horizontal, Vertical};

    fn run(events: &[(Axis, i32, u64)]) -> Vec<i32> {
        let mut swipe = Swipe::default();
        events
            .iter()
            .filter_map(|&(axis, delta, at)| swipe.feed(axis, delta, at))
            .collect()
    }

    #[test]
    fn one_touchpad_swipe_turns_one_page() {
        // Fingers, then a long tail of momentum.
        let events: Vec<_> = (0..60).map(|i| (Horizontal, 23, i * 8)).collect();
        assert_eq!(run(&events), [1]);
        let back: Vec<_> = (0..60).map(|i| (Horizontal, -23, i * 8)).collect();
        assert_eq!(run(&back), [-1]);
    }

    #[test]
    fn a_second_swipe_after_a_pause_turns_again() {
        let mut events: Vec<_> = (0..10).map(|i| (Horizontal, 31, i * 8)).collect();
        events.extend((0..10).map(|i| (Horizontal, 31, 600 + i * 8)));
        assert_eq!(run(&events), [1, 1]);
    }

    #[test]
    fn reversing_without_a_pause_goes_back() {
        let mut events: Vec<_> = (0..10).map(|i| (Horizontal, 31, i * 8)).collect();
        events.extend((10..20).map(|i| (Horizontal, -31, i * 8)));
        assert_eq!(run(&events), [1, -1]);
    }

    #[test]
    fn tiny_movements_do_nothing_and_stray_vertical_noise_is_harmless() {
        assert!(run(&[(Horizontal, 7, 0), (Horizontal, 9, 8), (Vertical, -3, 16)]).is_empty());
        let mixed: Vec<_> = (0..20)
            .flat_map(|i| {
                [
                    (Horizontal, 17, i * 8),
                    (Vertical, if i % 2 == 0 { 3 } else { -3 }, i * 8),
                ]
            })
            .collect();
        assert_eq!(run(&mixed), [1]);
    }

    #[test]
    fn every_wheel_notch_counts() {
        // Wheel towards the user (negative) is forward.
        assert_eq!(
            run(&[
                (Vertical, -120, 0),
                (Vertical, -120, 40),
                (Vertical, 120, 80)
            ]),
            [1, 1, -1]
        );
    }

    #[test]
    fn small_touchpad_steps_add_up_for_sliders() {
        let mut fine = Fine::default();
        assert_eq!(fine.take(12), None);
        assert_eq!(fine.take(12), None);
        assert_eq!(fine.take(12), Some(0.3));
        assert_eq!(fine.take(-120), Some(-1.0));
        assert_eq!(fine.take(20), None);
        assert_eq!(fine.take(-30), Some(-0.25));
    }
}
