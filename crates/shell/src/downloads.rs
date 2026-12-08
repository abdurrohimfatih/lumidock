//! Downloads that are under way in a folder, found by the half-written files the browsers leave
//! there (`.crdownload`, `.part`, ...), and a watch that tells when that changes.
//!
//! How much of a file has been fetched is not known: the browsers do not write the size of the
//! whole file anywhere a program can read it. So this is "something is downloading" and how many.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::core::HSTRING;

/// Extensions of the file a browser writes until the download is done: Chrome, Edge, Brave and
/// the others built on them (`crdownload`), Opera, Firefox, and a generic `download`.
const UNFINISHED: [&str; 5] = ["crdownload", "opdownload", "part", "download", "partial"];

/// Whether a file of this name is a download under way.
pub fn is_unfinished(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, extension)| {
        !stem.is_empty()
            && UNFINISHED
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
    })
}

/// How many downloads are under way in `folder`.
pub fn count(folder: &Path) -> usize {
    std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| is_unfinished(&entry.file_name().to_string_lossy()))
                .count()
        })
        .unwrap_or(0)
}

/// The Downloads folder of the user. For the end-to-end test, `LUMIDOCK_DOWNLOADS_DIR` names
/// another one, so that nothing is written to the user's own.
pub fn folder() -> Option<PathBuf> {
    if let Some(other) = std::env::var_os("LUMIDOCK_DOWNLOADS_DIR").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(other));
    }
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        text.map(PathBuf::from)
    }
}

/// Whether two paths name the same folder (case and a closing backslash do not matter).
pub fn same_folder(a: &str, b: &str) -> bool {
    let plain = |p: &str| p.trim_end_matches(['\\', '/']).to_lowercase();
    !a.is_empty() && plain(a) == plain(b)
}

/// How long to wait after a change before looking: a download changes its file all the time.
const SETTLE: Duration = Duration::from_millis(500);

/// Looks at a folder in the background and says when the number of downloads in it changes.
pub struct Watch {
    folder: String,
    active: Arc<AtomicUsize>,
    /// An event (as an `isize`, to cross threads) that ends the thread.
    stop: isize,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    /// `changed` runs on the watch's thread each time the number changes.
    pub fn start(folder: &str, changed: impl Fn() + Send + 'static) -> Option<Self> {
        let active = Arc::new(AtomicUsize::new(count(Path::new(folder))));
        let stop = unsafe { CreateEventW(None, true, false, None) }.ok()?;
        let name = HSTRING::from(folder);
        let notice = unsafe {
            FindFirstChangeNotificationW(
                &name,
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_SIZE
                    | FILE_NOTIFY_CHANGE_LAST_WRITE,
            )
        };
        let Ok(notice) = notice else {
            unsafe {
                let _ = CloseHandle(stop);
            }
            return None;
        };
        let (stop_id, notice_id) = (stop.0 as isize, notice.0 as isize);
        let (shared, path) = (active.clone(), PathBuf::from(folder));
        let thread = std::thread::Builder::new()
            .name("downloads".into())
            .spawn(move || run(&path, &shared, stop_id, notice_id, &changed))
            .ok()?;
        Some(Self {
            folder: folder.to_string(),
            active,
            stop: stop_id,
            thread: Some(thread),
        })
    }

    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// How many downloads are under way now.
    pub fn active(&self) -> usize {
        self.active.load(Ordering::Relaxed)
    }
}

fn run(path: &Path, active: &AtomicUsize, stop: isize, notice: isize, changed: &dyn Fn()) {
    let stop = HANDLE(stop as *mut _);
    let notice = HANDLE(notice as *mut _);
    loop {
        let woken = unsafe { WaitForMultipleObjects(&[stop, notice], false, INFINITE) };
        if woken.0 != WAIT_OBJECT_0.0 + 1 {
            break;
        }
        // Wait for the stream of changes to pause, unless told to stop meanwhile.
        if unsafe { WaitForSingleObject(stop, SETTLE.as_millis() as u32) } == WAIT_OBJECT_0 {
            break;
        }
        unsafe {
            let _ = FindNextChangeNotification(notice);
        }
        let now = count(path);
        if active.swap(now, Ordering::Relaxed) != now {
            changed();
        }
    }
    unsafe {
        let _ = FindCloseChangeNotification(notice);
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let stop = HANDLE(self.stop as *mut _);
        unsafe {
            let _ = SetEvent(stop);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        unsafe {
            let _ = CloseHandle(stop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_written_files_are_downloads_under_way() {
        for name in [
            "setup.exe.crdownload",
            "video.mp4.part",
            "A.PART",
            "x.opdownload",
            "y.Download",
            "z.partial",
        ] {
            assert!(is_unfinished(name), "{name}");
        }
        for name in [
            "setup.exe",
            "notes.txt",
            "part",
            ".part",
            "partial",
            "a.partx",
            "",
        ] {
            assert!(!is_unfinished(name), "{name}");
        }
    }

    #[test]
    fn folders_are_compared_by_what_they_name() {
        assert!(same_folder(
            r"C:\Users\A\Downloads",
            r"c:\users\a\downloads\"
        ));
        assert!(!same_folder(
            r"C:\Users\A\Downloads",
            r"C:\Users\A\Documents"
        ));
        assert!(!same_folder("", ""));
    }

    #[test]
    fn a_folder_is_counted_and_watched() {
        let dir = std::env::temp_dir().join(format!("lumidock-downloads-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.zip.crdownload"), b"x").unwrap();
        std::fs::write(dir.join("b.txt"), b"x").unwrap();
        assert_eq!(count(&dir), 1);
        assert_eq!(count(&dir.join("missing")), 0);

        let (sender, receiver) = std::sync::mpsc::channel();
        let watch = Watch::start(dir.to_str().unwrap(), move || {
            let _ = sender.send(());
        })
        .expect("a folder that exists can be watched");
        assert_eq!(watch.active(), 1);
        // A second download starts, and the first one finishes.
        std::fs::write(dir.join("c.iso.part"), b"x").unwrap();
        std::fs::write(dir.join("c.iso.part2"), b"x").unwrap();
        assert!(receiver.recv_timeout(Duration::from_secs(5)).is_ok());
        assert_eq!(watch.active(), 2);
        std::fs::rename(dir.join("a.zip.crdownload"), dir.join("a.zip")).unwrap();
        assert!(receiver.recv_timeout(Duration::from_secs(5)).is_ok());
        assert_eq!(watch.active(), 1);
        // Dropping stops the thread without waiting for another change.
        drop(watch);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
