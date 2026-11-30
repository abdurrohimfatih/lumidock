//! The Recycle Bin.

use std::path::Path;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::*;
use windows::core::{PCWSTR, w};

pub fn is_empty() -> bool {
    let mut info = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    // If it cannot be queried, show it as empty.
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_err() || info.i64NumItems == 0
}

/// Windows asks for confirmation.
pub fn empty(owner: HWND) {
    if let Err(e) = unsafe { SHEmptyRecycleBinW(Some(owner), PCWSTR::null(), 0) } {
        log::info!("recycle bin not emptied: {e}");
    }
}

/// Moves files to the bin; Windows warns if something would be deleted for good.
pub fn discard(owner: HWND, paths: &[impl AsRef<Path>]) {
    // A list of NUL-terminated paths, ended by an extra NUL.
    let mut list: Vec<u16> = Vec::new();
    for path in paths {
        list.extend(path.as_ref().as_os_str().to_string_lossy().encode_utf16());
        list.push(0);
    }
    if list.is_empty() {
        return;
    }
    list.push(0);
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: owner,
        wFunc: FO_DELETE,
        pFrom: PCWSTR(list.as_ptr()),
        pTo: w!(""),
        fFlags: (FOF_ALLOWUNDO | FOF_WANTNUKEWARNING).0 as u16,
        ..Default::default()
    };
    let result = unsafe { SHFileOperationW(&mut operation) };
    if result != 0 {
        log::warn!("moving to the recycle bin failed with code {result}");
    }
}

/// Posts `message` to `window` when files change anywhere in the shell, which includes
/// deletions and the bin being emptied. The registration ends with the process.
pub fn watch(window: HWND, message: u32) {
    let events = SHCNE_DELETE
        | SHCNE_RMDIR
        | SHCNE_RENAMEITEM
        | SHCNE_RENAMEFOLDER
        | SHCNE_UPDATEDIR
        | SHCNE_UPDATEIMAGE;
    // A null item list means the desktop, and so everything below it.
    let entry = SHChangeNotifyEntry {
        pidl: std::ptr::null_mut(),
        fRecursive: true.into(),
    };
    let id = unsafe {
        SHChangeNotifyRegister(
            window,
            SHCNRF_ShellLevel,
            events.0 as i32,
            message,
            1,
            &entry,
        )
    };
    if id == 0 {
        log::warn!("recycle bin icon will not update by itself");
    }
}
