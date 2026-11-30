//! Finding apps by typing.

/// Lower is better; `None` does not match.
fn rank(name: &str, query: &str) -> Option<u8> {
    if name.starts_with(query) {
        Some(0)
    } else if name
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| word.starts_with(query))
    {
        Some(1)
    } else if name.contains(query) {
        Some(2)
    } else {
        // Initials, e.g. "vsc" for "Visual Studio Code".
        let initials: String = name
            .split_whitespace()
            .filter_map(|word| word.chars().next())
            .collect();
        initials.starts_with(query).then_some(3)
    }
}

/// Indices of the matching names, best first, otherwise in their given order.
pub fn filter<'a>(names: impl IntoIterator<Item = &'a str>, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<(u8, usize)> = names
        .into_iter()
        .enumerate()
        .filter_map(|(index, name)| {
            if query.is_empty() {
                return Some((0, index));
            }
            rank(&name.to_lowercase(), &query).map(|score| (score, index))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: [&str; 5] = [
        "Brave",
        "Command Prompt",
        "Microsoft Store",
        "Visual Studio Code",
        "Windows PowerShell",
    ];

    fn found(query: &str) -> Vec<&'static str> {
        filter(NAMES, query).into_iter().map(|i| NAMES[i]).collect()
    }

    #[test]
    fn empty_query_lists_everything_in_order() {
        assert_eq!(found("  "), NAMES);
    }

    #[test]
    fn beginnings_beat_later_words_beat_middles() {
        // A name starting with it, then a word starting with it.
        assert_eq!(found("co"), ["Command Prompt", "Visual Studio Code"]);
        // Two later words and one middle ("microsoft store", "studio"; "microsoft").
        assert_eq!(found("st"), ["Microsoft Store", "Visual Studio Code"]);
        assert_eq!(found("shell"), ["Windows PowerShell"]);
    }

    #[test]
    fn initials_and_no_match() {
        assert_eq!(found("vsc"), ["Visual Studio Code"]);
        assert!(found("zzz").is_empty());
    }
}
