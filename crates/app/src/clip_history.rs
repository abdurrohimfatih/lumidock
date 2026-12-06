//! What was copied lately, for the clipboard history. It lives in memory only: nothing is
//! written to disk, and it is gone when lumidock quits or the history is turned off. Pure; the
//! listening and the reading of the clipboard are done elsewhere.

use std::time::{Duration, SystemTime};

/// The longest text kept. Something longer is a document, not a clip.
const MAX_CHARS: usize = 20_000;
/// The fewest and the most items a history may be set to hold.
const LEAST: usize = 5;
const MOST: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clip {
    pub text: String,
    pub at: SystemTime,
}

#[derive(Debug, Default)]
pub struct History {
    /// Newest first.
    items: Vec<Clip>,
    max: usize,
}

impl History {
    pub fn new(max: usize) -> Self {
        Self {
            items: Vec::new(),
            max: max.clamp(LEAST, MOST),
        }
    }

    /// Changes how many it holds; the oldest go if there are too many.
    pub fn set_max(&mut self, max: usize) {
        self.max = max.clamp(LEAST, MOST);
        self.items.truncate(self.max);
    }

    /// Remembers `text`, newest. Nothing for text that is only blank or too long; a text that
    /// is there already moves to the front instead of appearing twice. Whether it was kept.
    pub fn push(&mut self, text: &str, at: SystemTime) -> bool {
        if text.trim().is_empty() || text.chars().count() > MAX_CHARS {
            return false;
        }
        self.items.retain(|clip| clip.text != text);
        self.items.insert(
            0,
            Clip {
                text: text.to_string(),
                at,
            },
        );
        self.items.truncate(self.max.max(LEAST));
        true
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn items(&self) -> &[Clip] {
        &self.items
    }
}

/// The first line that has anything on it, its white space made single spaces, cut to `max`
/// characters with an ellipsis.
pub fn title(text: &str, max: usize) -> String {
    let line = text
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();
    let flat = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let kept: String = flat.chars().take(max.saturating_sub(1)).collect();
    format!("{}\u{2026}", kept.trim_end())
}

/// How long ago, roughly: `now`, `5 min`, `2 h`, `3 d`.
pub fn ago(age: Duration) -> String {
    let seconds = age.as_secs();
    match seconds {
        0..60 => "now".into(),
        60..3600 => format!("{} min", seconds / 60),
        3600..86_400 => format!("{} h", seconds / 3600),
        _ => format!("{} d", seconds / 86_400),
    }
}

/// The line under a clip's title: how many lines, if more than one, and how long ago.
pub fn detail(clip: &Clip, now: SystemTime) -> String {
    let lines = clip.text.lines().filter(|l| !l.trim().is_empty()).count();
    let age = ago(now.duration_since(clip.at).unwrap_or_default());
    if lines > 1 {
        format!("{lines} lines \u{00B7} {age}")
    } else {
        age
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn texts(history: &History) -> Vec<&str> {
        history.items().iter().map(|c| c.text.as_str()).collect()
    }

    #[test]
    fn the_newest_comes_first() {
        let mut history = History::new(10);
        history.push("one", at(1));
        history.push("two", at(2));
        history.push("three", at(3));
        assert_eq!(texts(&history), ["three", "two", "one"]);
    }

    #[test]
    fn a_text_copied_again_moves_to_the_front_and_is_not_doubled() {
        let mut history = History::new(10);
        history.push("one", at(1));
        history.push("two", at(2));
        history.push("one", at(3));
        assert_eq!(texts(&history), ["one", "two"]);
        assert_eq!(history.items()[0].at, at(3));
    }

    #[test]
    fn blank_and_huge_texts_are_not_kept() {
        let mut history = History::new(10);
        assert!(!history.push("", at(1)));
        assert!(!history.push("  \n\t ", at(1)));
        assert!(!history.push(&"x".repeat(MAX_CHARS + 1), at(1)));
        assert!(history.push(&"x".repeat(MAX_CHARS), at(1)));
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn the_oldest_go_when_there_are_too_many() {
        let mut history = History::new(5);
        for i in 0..8 {
            history.push(&format!("clip {i}"), at(i));
        }
        assert_eq!(history.len(), 5);
        assert_eq!(history.items()[0].text, "clip 7");
        assert_eq!(history.items()[4].text, "clip 3");
        history.set_max(5);
        history.set_max(100);
        assert_eq!(history.len(), 5);
    }

    #[test]
    fn the_size_is_kept_within_bounds() {
        let mut history = History::new(0);
        for i in 0..20 {
            history.push(&format!("clip {i}"), at(i));
        }
        assert_eq!(history.len(), LEAST);
        let mut big = History::new(100_000);
        for i in 0..300 {
            big.push(&format!("clip {i}"), at(i));
        }
        assert_eq!(big.len(), MOST);
    }

    #[test]
    fn clearing_forgets_everything() {
        let mut history = History::new(10);
        history.push("secret", at(1));
        history.clear();
        assert_eq!(history.len(), 0);
        assert!(history.items().is_empty());
    }

    #[test]
    fn a_title_is_the_first_line_made_flat_and_cut_short() {
        assert_eq!(title("  \n\n  hello \t  world \nsecond", 44), "hello world");
        assert_eq!(title("", 44), "");
        let cut = title(&"word ".repeat(30), 20);
        assert_eq!(cut.chars().count(), 20);
        assert!(cut.ends_with('\u{2026}'));
        assert_eq!(title("exactly ten", 11), "exactly ten");
    }

    #[test]
    fn age_reads_in_the_largest_unit() {
        assert_eq!(ago(Duration::from_secs(5)), "now");
        assert_eq!(ago(Duration::from_secs(60)), "1 min");
        assert_eq!(ago(Duration::from_secs(59 * 60)), "59 min");
        assert_eq!(ago(Duration::from_secs(3600)), "1 h");
        assert_eq!(ago(Duration::from_secs(86_400 * 3 + 5)), "3 d");
    }

    #[test]
    fn the_detail_counts_lines_only_when_there_are_several() {
        let one = Clip {
            text: "just one".into(),
            at: at(0),
        };
        assert_eq!(detail(&one, at(300)), "5 min");
        let many = Clip {
            text: "a\n\nb\nc\n".into(),
            at: at(0),
        };
        assert_eq!(detail(&many, at(7200)), "3 lines \u{00B7} 2 h");
        // A clock that went back is "now", not a panic.
        assert_eq!(detail(&one, SystemTime::UNIX_EPOCH), "now");
    }
}
