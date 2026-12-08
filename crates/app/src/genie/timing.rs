//! How long an animation took to start and how evenly its frames came, for one line in the
//! log, so that a laggy one can be told from a smooth one.

use std::time::{Duration, Instant};

/// What is gathered about one animation until it arrives.
#[derive(Default)]
pub struct Timing {
    /// Before the first movement: in all, and of that getting the picture of the window.
    ready: Duration,
    picture: Duration,
    first: Option<Instant>,
    last: Option<Instant>,
    frames: u32,
    longest_gap: Duration,
    computing: Duration,
    showing: Duration,
    reported: bool,
}

fn ms(time: Duration) -> f32 {
    time.as_secs_f32() * 1000.0
}

impl Timing {
    pub fn started(&mut self, ready: Duration, picture: Duration) {
        self.ready = ready;
        self.picture = picture;
    }

    /// A frame of the movement, on the screen `at`.
    pub fn frame(&mut self, at: Instant, computing: Duration, showing: Duration) {
        if self.reported {
            return;
        }
        if let Some(last) = self.last {
            self.longest_gap = self.longest_gap.max(at.duration_since(last));
        }
        self.first.get_or_insert(at);
        self.last = Some(at);
        self.frames += 1;
        self.computing += computing;
        self.showing += showing;
    }

    /// The summary, once; `None` after that or if nothing moved.
    pub fn report(&mut self) -> Option<String> {
        if std::mem::replace(&mut self.reported, true) {
            return None;
        }
        let (first, last) = (self.first?, self.last?);
        Some(format!(
            "ready in {:.0} ms (picture {:.0} ms), {} frames in {:.0} ms, longest gap {:.0} ms, \
             per frame {:.1} ms to draw and {:.1} ms to show",
            ms(self.ready),
            ms(self.picture),
            self.frames,
            ms(last.duration_since(first)),
            ms(self.longest_gap),
            ms(self.computing / self.frames),
            ms(self.showing / self.frames),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn millis(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_report_names_the_longest_gap_and_comes_once() {
        let mut timing = Timing::default();
        timing.started(millis(140), millis(110));
        let start = Instant::now();
        for at in [0, 16, 56] {
            timing.frame(start + millis(at), millis(6), millis(5));
        }
        assert_eq!(
            timing.report().as_deref(),
            Some(
                "ready in 140 ms (picture 110 ms), 3 frames in 56 ms, longest gap 40 ms, \
                 per frame 6.0 ms to draw and 5.0 ms to show"
            )
        );
        timing.frame(start + millis(500), millis(6), millis(5));
        assert_eq!(timing.report(), None);
    }

    #[test]
    fn nothing_moved_means_nothing_to_report() {
        assert_eq!(Timing::default().report(), None);
    }
}
