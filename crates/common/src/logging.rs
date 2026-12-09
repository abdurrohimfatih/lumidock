//! Small file logger behind the `log` facade. Keeps one previous file.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Mutex;

use windows::Win32::System::SystemInformation::GetLocalTime;

const MAX_BYTES: u64 = 1024 * 1024;
/// `FILE_SHARE_READ | FILE_SHARE_WRITE`: others may read and write the log, not move or delete it.
const SHARE_READ_WRITE: u32 = 0x1 | 0x2;

struct FileLogger(Mutex<File>);

impl log::Log for FileLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let t = unsafe { GetLocalTime() };
        // A poisoned lock still holds a usable file, and we want the panic message in it.
        let mut file = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(
            file,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {:5} [{}] {}",
            t.wYear,
            t.wMonth,
            t.wDay,
            t.wHour,
            t.wMinute,
            t.wSecond,
            t.wMilliseconds,
            record.level(),
            std::process::id(),
            record.args()
        );
    }

    fn flush(&self) {
        let _ = self.0.lock().unwrap_or_else(|e| e.into_inner()).flush();
    }
}

pub fn init(directory: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)?;
    let path = directory.join("lumidock.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        // Fails harmlessly if another process (the dock, the watchdog) holds the file: it is
        // opened below without sharing delete, or a helper such as `--settings` would move the
        // file from under the running dock, which would go on writing to the moved one.
        let _ = std::fs::rename(&path, directory.join("lumidock.old.log"));
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .share_mode(SHARE_READ_WRITE)
        .open(path)?;
    if log::set_boxed_logger(Box::new(FileLogger(Mutex::new(file)))).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    Ok(())
}
