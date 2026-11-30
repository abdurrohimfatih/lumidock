//! Context menus. Native for now; the glass menu arrives with the menu bar.

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, Result};

pub enum Entry<T> {
    Item(String, T),
    Separator,
}

pub fn item<T>(label: impl Into<String>, value: T) -> Entry<T> {
    Entry::Item(label.into(), value)
}

/// Shows the menu at the pointer and returns what was chosen. Blocks while open.
pub fn show<T: Copy>(owner: HWND, entries: &[Entry<T>]) -> Result<Option<T>> {
    unsafe {
        let menu = CreatePopupMenu()?;
        let mut values = Vec::new();
        for entry in entries {
            match entry {
                Entry::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null())?,
                Entry::Item(label, value) => {
                    values.push(*value);
                    // Command 0 means "nothing chosen", so numbering starts at 1.
                    // A single `&` would turn into an underline.
                    let text = HSTRING::from(label.replace('&', "&&"));
                    AppendMenuW(menu, MF_STRING, values.len(), &text)?;
                }
            }
        }
        let mut at = POINT::default();
        GetCursorPos(&mut at)?;
        // Without a foreground window the menu would not close on an outside click.
        let _ = SetForegroundWindow(owner);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN;
        let choice = TrackPopupMenu(menu, flags, at.x, at.y, None, owner, None).0;
        let _ = PostMessageW(Some(owner), WM_NULL, Default::default(), Default::default());
        DestroyMenu(menu)?;
        Ok((choice as usize)
            .checked_sub(1)
            .and_then(|i| values.get(i).copied()))
    }
}
