//! What a stack shows: the newest things in a folder.

use std::cmp::Ordering;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

use common::dock_file::StackSort;

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub modified: SystemTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    /// In the order asked for, at most as many as were asked for.
    pub entries: Vec<Entry>,
    /// How many there are in the folder (of the kind that is shown).
    pub total: usize,
}

/// Files nobody wants to see in a list of recent things: the bookkeeping of Windows and
/// of Office, and downloads that are not finished.
pub fn is_noise(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "desktop.ini"
        || lower == "thumbs.db"
        || lower.starts_with("~$")
        || [".tmp", ".crdownload", ".part", ".partial", ".download"]
            .iter()
            .any(|ext| lower.ends_with(ext))
}

/// The first `limit` files and folders directly in `dir`, in the order `sort` says (all of
/// them are put in that order before the first ones are taken). Hidden and system items and
/// [`is_noise`] are left out.
pub fn list(dir: &Path, limit: usize, sort: StackSort) -> std::io::Result<Listing> {
    let mut all = Vec::new();
    for item in std::fs::read_dir(dir)?.flatten() {
        let Ok(meta) = item.metadata() else {
            continue;
        };
        if meta.file_attributes() & (HIDDEN | SYSTEM) != 0 {
            continue;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if is_noise(&name) {
            continue;
        }
        all.push(Entry {
            name,
            path: item.path().to_string_lossy().into_owned(),
            is_dir: meta.is_dir(),
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }
    let total = all.len();
    all.sort_by(|a, b| compare(a, b, sort));
    all.truncate(limit);
    Ok(Listing {
        entries: all,
        total,
    })
}

/// Names in the order a person reads them: case does not matter, and a number is a number
/// (`file2` before `file10`).
fn natural(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(d) = chars.next_if(char::is_ascii_digit) {
                        digits.push(d);
                    }
                    digits.trim_start_matches('0').to_string()
                };
                let (n, m) = (number(&mut x), number(&mut y));
                // A longer number (without its leading zeros) is the larger.
                let order = n.len().cmp(&m.len()).then_with(|| n.cmp(&m));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(p), Some(q)) => {
                if p != q {
                    return p.cmp(&q);
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The extension in lowercase, without the dot; a folder has none of its own.
fn extension(entry: &Entry) -> String {
    if entry.is_dir {
        return String::new();
    }
    Path::new(&entry.name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// The order of two entries. Whatever comes first is then decided by the name, so the order
/// is steady: a copied batch has one moment, and files of one kind have one extension.
pub fn compare(a: &Entry, b: &Entry, sort: StackSort) -> Ordering {
    let by_name = || natural(&a.name, &b.name);
    match sort {
        // The newest first.
        StackSort::Date => b.modified.cmp(&a.modified).then_with(by_name),
        StackSort::Name => by_name(),
        // Folders first, then by extension.
        StackSort::Kind => b
            .is_dir
            .cmp(&a.is_dir)
            .then_with(|| extension(a).cmp(&extension(b)))
            .then_with(by_name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// A folder of its own that goes away with the test.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("lumidock-stack-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// A file last written `age` seconds ago.
        fn file(&self, name: &str, age: u64) {
            let file = std::fs::File::create(self.0.join(name)).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(age))
                .unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn names(listing: &Listing) -> Vec<&str> {
        listing.entries.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn the_newest_come_first() {
        let dir = Scratch::new("order");
        dir.file("old.txt", 3000);
        dir.file("new.txt", 10);
        dir.file("middle.txt", 500);
        let listing = list(&dir.0, 10, StackSort::Date).unwrap();
        assert_eq!(names(&listing), ["new.txt", "middle.txt", "old.txt"]);
        assert_eq!(listing.total, 3);
    }

    #[test]
    fn only_as_many_as_asked_for_but_all_are_counted() {
        let dir = Scratch::new("limit");
        for i in 0..7 {
            dir.file(&format!("f{i}.txt"), 100 * (i + 1));
        }
        let listing = list(&dir.0, 3, StackSort::Date).unwrap();
        assert_eq!(names(&listing), ["f0.txt", "f1.txt", "f2.txt"]);
        assert_eq!(listing.total, 7);
    }

    #[test]
    fn folders_are_listed_and_known() {
        let dir = Scratch::new("dirs");
        dir.file("a.txt", 300);
        std::fs::create_dir(dir.0.join("sub")).unwrap();
        let listing = list(&dir.0, 10, StackSort::Date).unwrap();
        let sub = listing.entries.iter().find(|e| e.name == "sub").unwrap();
        assert!(sub.is_dir);
        assert!(
            !listing
                .entries
                .iter()
                .find(|e| e.name == "a.txt")
                .unwrap()
                .is_dir
        );
        assert!(sub.path.ends_with("sub"));
    }

    #[test]
    fn noise_and_hidden_things_are_left_out() {
        let dir = Scratch::new("noise");
        dir.file("report.docx", 100);
        dir.file("~$report.docx", 90);
        dir.file("desktop.ini", 80);
        dir.file("Thumbs.db", 70);
        dir.file("movie.mkv.crdownload", 60);
        dir.file("big.zip.part", 50);
        dir.file("scratch.tmp", 40);
        let listing = list(&dir.0, 10, StackSort::Date).unwrap();
        assert_eq!(names(&listing), ["report.docx"]);
        assert_eq!(listing.total, 1);
    }

    #[test]
    fn a_hidden_file_is_left_out() {
        let dir = Scratch::new("hidden");
        dir.file("shown.txt", 100);
        dir.file("secret.txt", 50);
        let status = std::process::Command::new("attrib")
            .arg("+h")
            .arg(dir.0.join("secret.txt"))
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(
            names(&list(&dir.0, 10, StackSort::Date).unwrap()),
            ["shown.txt"]
        );
    }

    #[test]
    fn by_name_a_number_is_a_number_and_case_does_not_matter() {
        let dir = Scratch::new("names");
        for name in [
            "file10.txt",
            "File2.txt",
            "file1.txt",
            "Apple.txt",
            "zebra.txt",
        ] {
            dir.file(name, 100);
        }
        assert_eq!(
            names(&list(&dir.0, 10, StackSort::Name).unwrap()),
            [
                "Apple.txt",
                "file1.txt",
                "File2.txt",
                "file10.txt",
                "zebra.txt"
            ]
        );
    }

    #[test]
    fn by_kind_folders_come_first_and_then_one_extension_after_another() {
        let dir = Scratch::new("kinds");
        for name in ["b.txt", "a.png", "z.PNG", "a.txt", "noext"] {
            dir.file(name, 100);
        }
        std::fs::create_dir(dir.0.join("sub")).unwrap();
        // No extension, then png, then txt; each by name; the folder before them all.
        assert_eq!(
            names(&list(&dir.0, 10, StackSort::Kind).unwrap()),
            ["sub", "noext", "a.png", "z.PNG", "a.txt", "b.txt"]
        );
    }

    #[test]
    fn the_order_is_chosen_before_the_first_ones_are_taken() {
        let dir = Scratch::new("take");
        dir.file("a-old.txt", 5000);
        dir.file("m-mid.txt", 500);
        dir.file("z-new.txt", 5);
        // The newest two are not the first two by name.
        assert_eq!(
            names(&list(&dir.0, 2, StackSort::Date).unwrap()),
            ["z-new.txt", "m-mid.txt"]
        );
        let by_name = list(&dir.0, 2, StackSort::Name).unwrap();
        assert_eq!(names(&by_name), ["a-old.txt", "m-mid.txt"]);
        assert_eq!(by_name.total, 3);
    }

    #[test]
    fn leading_zeros_and_long_numbers_compare_as_numbers() {
        assert_eq!(natural("a007", "a7"), Ordering::Equal);
        assert_eq!(natural("a9", "a10"), Ordering::Less);
        assert_eq!(
            natural("a99999999999999999999", "a100000000000000000000"),
            Ordering::Less
        );
        assert_eq!(natural("ab", "abc"), Ordering::Less);
        assert_eq!(natural("", "a"), Ordering::Less);
    }

    #[test]
    fn the_same_moment_is_ordered_by_name() {
        let dir = Scratch::new("ties");
        let moment = SystemTime::now() - Duration::from_secs(60);
        for name in ["b.txt", "A.txt", "c.txt"] {
            let file = std::fs::File::create(dir.0.join(name)).unwrap();
            file.set_modified(moment).unwrap();
        }
        assert_eq!(
            names(&list(&dir.0, 10, StackSort::Date).unwrap()),
            ["A.txt", "b.txt", "c.txt"]
        );
    }

    #[test]
    fn an_empty_or_missing_folder() {
        let dir = Scratch::new("empty");
        assert_eq!(
            list(&dir.0, 10, StackSort::Date).unwrap(),
            Listing::default()
        );
        assert!(list(&dir.0.join("nothing here"), 10, StackSort::Date).is_err());
    }

    #[test]
    fn noise_is_told_by_name_in_any_case() {
        assert!(is_noise("DESKTOP.INI"));
        assert!(is_noise("Setup.EXE.CRDOWNLOAD"));
        assert!(!is_noise("notes.txt"));
        // Not merely containing it.
        assert!(!is_noise("tmp-notes.txt"));
        assert!(!is_noise("my~$.txt"));
    }
}
