//! Finding files and folders by name: a list of what lies in the usual folders, made on a
//! thread of its own, and a search in that list. Names only, no contents.

use std::collections::VecDeque;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::SystemTime;

use system::Notify;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};

use crate::stack::listing::is_noise;

/// The most entries kept. The shallowest come first, so it is the depths that are cut off.
pub const MAX_ENTRIES: usize = 60_000;
/// How many folders deep the list goes below each starting folder.
const MAX_DEPTH: usize = 8;
const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
/// Folders that are only looked at, never entered: they hold thousands of files nobody is
/// looking for by name.
const NOT_ENTERED: [&str; 8] = [
    "node_modules",
    ".git",
    ".svn",
    ".venv",
    "venv",
    "__pycache__",
    ".gradle",
    "$RECYCLE.BIN",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: String,
    /// Where the name starts in `path`.
    name_at: usize,
    pub is_dir: bool,
    pub modified: SystemTime,
}

impl Entry {
    pub fn new(path: String, is_dir: bool, modified: SystemTime) -> Self {
        let name_at = path.rfind(['\\', '/']).map_or(0, |i| i + 1);
        Self {
            path,
            name_at,
            is_dir,
            modified,
        }
    }

    pub fn name(&self) -> &str {
        &self.path[self.name_at..]
    }

    /// The folder it is in, without the last separator.
    pub fn folder(&self) -> &str {
        self.path[..self.name_at].trim_end_matches(['\\', '/'])
    }
}

/// Everything found by a scan.
#[derive(Debug, Default, PartialEq)]
pub struct Index {
    entries: Vec<Entry>,
}

impl Index {
    pub fn new(entries: Vec<Entry>) -> Self {
        Self { entries }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// The `limit` files changed last, newest first; no folders.
    pub fn recent(&self, limit: usize) -> Vec<&Entry> {
        let mut found: Vec<&Entry> = self.entries.iter().filter(|e| !e.is_dir).collect();
        found.sort_by_key(|e| std::cmp::Reverse(e.modified));
        found.truncate(limit);
        found
    }

    /// The best `limit` entries for `query`: a name that starts with it, then a name with a
    /// word that starts with it, then a name that contains it; of equal rank, the most
    /// recently changed first. Words in the query (`report 2024`) must all be in the name.
    pub fn find(&self, query: &str, limit: usize) -> Vec<&Entry> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() || limit == 0 {
            return Vec::new();
        }
        let mut found: Vec<(u8, std::cmp::Reverse<SystemTime>, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                rank(&entry.name().to_lowercase(), &words)
                    .map(|rank| (rank, std::cmp::Reverse(entry.modified), index))
            })
            .collect();
        found.sort();
        found.truncate(limit);
        found
            .into_iter()
            .map(|(_, _, index)| &self.entries[index])
            .collect()
    }
}

/// How well `name` (in lowercase) fits `words`: the worst of the words; `None` if one is
/// not in it.
fn rank(name: &str, words: &[String]) -> Option<u8> {
    words
        .iter()
        .map(|word| {
            if name.starts_with(word.as_str()) {
                Some(0)
            } else if name
                .split(|c: char| !c.is_alphanumeric())
                .any(|part| part.starts_with(word.as_str()))
            {
                Some(1)
            } else if name.contains(word.as_str()) {
                Some(2)
            } else {
                None
            }
        })
        .try_fold(0u8, |worst, rank| rank.map(|rank| worst.max(rank)))
}

/// The folders searched by default, the ones that exist.
pub fn usual_folders() -> Vec<PathBuf> {
    let ids = [
        &FOLDERID_Desktop,
        &FOLDERID_Documents,
        &FOLDERID_Downloads,
        &FOLDERID_Pictures,
        &FOLDERID_Videos,
        &FOLDERID_Music,
    ];
    ids.into_iter()
        .filter_map(|id| {
            let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
            let folder = unsafe { path.to_string() }.ok().map(PathBuf::from);
            unsafe { CoTaskMemFree(Some(path.0 as _)) };
            folder
        })
        .filter(|path| path.is_dir())
        .collect()
}

/// `roots` without the ones that lie inside another, or come twice.
pub fn distinct(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    let mut kept: Vec<PathBuf> = Vec::new();
    for root in roots {
        let mine = lower(&root);
        let inside = |other: &PathBuf| {
            let other = lower(other);
            mine == other || mine.starts_with(&format!("{}\\", other.trim_end_matches('\\')))
        };
        if kept.iter().any(inside) {
            continue;
        }
        // A folder that was kept and lies inside this one is now covered by it.
        let covers = |other: &PathBuf| {
            lower(other).starts_with(&format!("{}\\", mine.trim_end_matches('\\')))
        };
        kept.retain(|other| !covers(other));
        kept.push(root);
    }
    kept
}

/// Lists what is in `roots`, level by level (so that a cut-off at `max_entries` takes the
/// deepest), without hidden and system items and the noise of Windows and Office.
pub fn scan(roots: &[PathBuf], max_entries: usize) -> Index {
    let mut entries = Vec::new();
    let mut queue: VecDeque<(PathBuf, usize)> =
        roots.iter().cloned().map(|root| (root, 0)).collect();
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        for item in read.flatten() {
            if entries.len() >= max_entries {
                return Index::new(entries);
            }
            let Ok(meta) = item.metadata() else {
                continue;
            };
            if meta.file_attributes() & (HIDDEN | SYSTEM) != 0 {
                continue;
            }
            let name = item.file_name();
            let Some(name) = name.to_str().filter(|name| !is_noise(name)) else {
                continue;
            };
            let path = item.path();
            let Some(text) = path.to_str() else {
                continue;
            };
            let is_dir = meta.is_dir();
            let enter = is_dir
                && depth + 1 < MAX_DEPTH
                && !meta.file_type().is_symlink()
                && !NOT_ENTERED.iter().any(|n| n.eq_ignore_ascii_case(name));
            entries.push(Entry::new(
                text.to_string(),
                is_dir,
                meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            ));
            if enter {
                queue.push_back((path, depth + 1));
            }
        }
    }
    Index::new(entries)
}

/// A scan on its way.
pub struct Scan {
    done: Receiver<Index>,
}

impl Scan {
    /// Starts listing `roots` on a thread that gives way to everything else, and posts a
    /// notice when it is done.
    pub fn start(roots: Vec<PathBuf>, notify: Notify) -> std::io::Result<Self> {
        let (sender, done) = channel();
        std::thread::Builder::new()
            .name("file-index".into())
            .spawn(move || {
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                let started = std::time::Instant::now();
                let index = scan(&roots, MAX_ENTRIES);
                log::info!(
                    "spotlight: {} files and folders in {} places, in {} ms",
                    index.len(),
                    roots.len(),
                    started.elapsed().as_millis()
                );
                if sender.send(index).is_ok() {
                    notify.post(0);
                }
            })?;
        Ok(Self { done })
    }

    /// The result, once it is there.
    pub fn take(&self) -> Option<Index> {
        self.done.try_recv().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("lumidock-files-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, relative: &str) {
            let path = self.0.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn at(age: u64) -> SystemTime {
        SystemTime::now() - Duration::from_secs(age)
    }

    fn index(names: &[(&str, u64)]) -> Index {
        Index::new(
            names
                .iter()
                .map(|(name, age)| {
                    Entry::new(format!(r"C:\Users\x\Documents\{name}"), false, at(*age))
                })
                .collect(),
        )
    }

    fn names<'a>(found: &[&'a Entry]) -> Vec<&'a str> {
        found.iter().map(|e| e.name()).collect()
    }

    #[test]
    fn an_entry_knows_its_name_and_its_folder() {
        let entry = Entry::new(r"C:\Users\x\Documents\Plan.docx".into(), false, at(0));
        assert_eq!(entry.name(), "Plan.docx");
        assert_eq!(entry.folder(), r"C:\Users\x\Documents");
    }

    #[test]
    fn beginnings_beat_later_words_beat_middles() {
        let index = index(&[
            ("my-budget.xlsx", 10),
            ("budgetary.txt", 20),
            ("annual budget.pdf", 5),
            ("overbudgeted.txt", 1),
        ]);
        let found = index.find("budget", 10);
        assert_eq!(
            names(&found),
            [
                "budgetary.txt",
                "annual budget.pdf",
                "my-budget.xlsx",
                "overbudgeted.txt"
            ]
        );
    }

    #[test]
    fn of_equal_rank_the_newest_comes_first() {
        let index = index(&[
            ("report a.txt", 900),
            ("report b.txt", 30),
            ("report c.txt", 400),
        ]);
        assert_eq!(
            names(&index.find("report", 10)),
            ["report b.txt", "report c.txt", "report a.txt"]
        );
    }

    #[test]
    fn every_word_of_the_query_must_be_in_the_name() {
        let index = index(&[
            ("report 2024.pdf", 1),
            ("report 2023.pdf", 2),
            ("notes 2024.txt", 3),
        ]);
        assert_eq!(names(&index.find("report 2024", 10)), ["report 2024.pdf"]);
        assert_eq!(names(&index.find("2024 report", 10)), ["report 2024.pdf"]);
        assert!(index.find("report 2022", 10).is_empty());
    }

    #[test]
    fn case_does_not_matter_and_the_limit_holds() {
        let index = index(&[("Alpha.txt", 1), ("ALPHA2.txt", 2), ("alpha3.txt", 3)]);
        assert_eq!(index.find("AlPhA", 2).len(), 2);
        assert!(index.find("   ", 5).is_empty());
        assert!(index.find("alpha", 0).is_empty());
        assert!(index.find("zzz", 5).is_empty());
    }

    #[test]
    fn a_scan_lists_files_and_folders_level_by_level() {
        let dir = Scratch::new("levels");
        dir.file("top.txt");
        dir.file("sub/inner.txt");
        dir.file("sub/deeper/bottom.txt");
        let index = scan(std::slice::from_ref(&dir.0), 100);
        let all: Vec<&str> = index.entries.iter().map(|e| e.name()).collect();
        assert_eq!(all.len(), 5, "{all:?}");
        let position = |name: &str| all.iter().position(|n| *n == name).unwrap();
        assert!(position("top.txt") < position("inner.txt"));
        assert!(position("inner.txt") < position("bottom.txt"));
        assert!(index.entries[position("sub")].is_dir);
    }

    #[test]
    fn a_scan_leaves_out_noise_and_does_not_enter_what_is_not_wanted() {
        let dir = Scratch::new("noise");
        dir.file("keep.txt");
        dir.file("desktop.ini");
        dir.file("~$lock.docx");
        dir.file("half.zip.crdownload");
        dir.file("node_modules/pkg/index.js");
        let index = scan(std::slice::from_ref(&dir.0), 100);
        let mut all: Vec<&str> = index.entries.iter().map(|e| e.name()).collect();
        all.sort();
        // The folder itself is listed; what is inside it is not.
        assert_eq!(all, ["keep.txt", "node_modules"]);
    }

    #[test]
    fn a_scan_stops_at_the_limit_and_keeps_the_shallowest() {
        let dir = Scratch::new("limit");
        dir.file("a.txt");
        dir.file("b.txt");
        dir.file("deep/er/c.txt");
        let index = scan(std::slice::from_ref(&dir.0), 3);
        assert_eq!(index.len(), 3);
        assert!(index.entries.iter().all(|e| e.name() != "c.txt"));
    }

    #[test]
    fn a_missing_folder_is_skipped() {
        let dir = Scratch::new("missing");
        dir.file("here.txt");
        let index = scan(&[dir.0.join("nope"), dir.0.clone()], 10);
        assert_eq!(index.len(), 1);
    }

    #[test]
    fn a_folder_inside_another_or_listed_twice_is_searched_once() {
        let roots = vec![
            PathBuf::from(r"C:\Users\x\Pictures\Trips"),
            PathBuf::from(r"C:\Users\x\Pictures"),
            PathBuf::from(r"c:\users\x\pictures"),
            PathBuf::from(r"C:\Users\x\Pictures2"),
            PathBuf::from(r"D:\Work"),
        ];
        assert_eq!(
            distinct(roots),
            [
                PathBuf::from(r"C:\Users\x\Pictures"),
                PathBuf::from(r"C:\Users\x\Pictures2"),
                PathBuf::from(r"D:\Work")
            ]
        );
    }
}
