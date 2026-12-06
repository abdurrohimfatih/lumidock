//! Putting text on the clipboard, and reading text from it for a history.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::core::Result;

/// Replaces the clipboard with `text`.
pub fn set_text(owner: HWND, text: &str) -> Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let bytes = wide.len() * size_of::<u16>();
    unsafe {
        OpenClipboard(Some(owner))?;
        let result = put(&wide, bytes);
        let _ = CloseClipboard();
        result
    }
}

/// SAFETY: the clipboard is open.
unsafe fn put(wide: &[u16], bytes: usize) -> Result<()> {
    unsafe {
        EmptyClipboard()?;
        let memory: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, bytes)?;
        let target = GlobalLock(memory).cast::<u16>();
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(windows::core::Error::from_thread());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
        let _ = GlobalUnlock(memory);
        // The system owns the memory once it has been handed over.
        if let Err(e) = SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0))) {
            let _ = GlobalFree(Some(memory));
            return Err(e);
        }
        Ok(())
    }
}

/// The formats with which a program says that what it put on the clipboard is not for a history:
/// password managers use them. The first is marked by being there, the second by being 0.
const EXCLUDE_FROM_MONITORING: windows::core::PCWSTR =
    windows::core::w!("ExcludeClipboardContentFromMonitorProcessing");
const CAN_INCLUDE_IN_HISTORY: windows::core::PCWSTR =
    windows::core::w!("CanIncludeInClipboardHistory");

/// Whether the program that filled the clipboard asked for it not to be kept.
///
/// SAFETY: the clipboard is open.
unsafe fn is_private() -> bool {
    unsafe {
        if IsClipboardFormatAvailable(RegisterClipboardFormatW(EXCLUDE_FROM_MONITORING)).is_ok() {
            return true;
        }
        let allowed = RegisterClipboardFormatW(CAN_INCLUDE_IN_HISTORY);
        if IsClipboardFormatAvailable(allowed).is_err() {
            return false;
        }
        let Ok(handle) = GetClipboardData(allowed) else {
            return false;
        };
        let memory = HGLOBAL(handle.0);
        let value = GlobalLock(memory).cast::<u32>();
        if value.is_null() {
            return false;
        }
        let refused = GlobalSize(memory) >= size_of::<u32>() && value.read_unaligned() == 0;
        let _ = GlobalUnlock(memory);
        refused
    }
}

/// The text now on the clipboard, for a history: `None` if there is none, if what is there is not
/// text, or if the program that put it there asked for it not to be kept. Another program may
/// hold the clipboard for a moment, so it is tried a few times.
pub fn read_for_history(owner: HWND) -> Option<String> {
    for attempt in 0..5 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if unsafe { OpenClipboard(Some(owner)) }.is_err() {
            continue;
        }
        let text = unsafe { read_text() };
        let _ = unsafe { CloseClipboard() };
        return text;
    }
    None
}

/// SAFETY: the clipboard is open.
unsafe fn read_text() -> Option<String> {
    unsafe {
        if is_private() {
            return None;
        }
        let handle = GetClipboardData(u32::from(CF_UNICODETEXT.0)).ok()?;
        let memory = HGLOBAL(handle.0);
        let source = GlobalLock(memory).cast::<u16>();
        if source.is_null() {
            return None;
        }
        let units = GlobalSize(memory) / size_of::<u16>();
        let wide = std::slice::from_raw_parts(source, units);
        let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
        let text = String::from_utf16_lossy(&wide[..end]);
        let _ = GlobalUnlock(memory);
        Some(text)
    }
}
