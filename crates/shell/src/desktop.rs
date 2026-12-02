//! The desktop: its folder, new items on it, and whether its icons are shown.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

/// What the "New" entries create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Folder,
    TextDocument,
}

impl Item {
    fn name(self) -> (&'static str, &'static str) {
        match self {
            Item::Folder => ("New folder", ""),
            Item::TextDocument => ("New Text Document", ".txt"),
        }
    }
}

/// The folder whose files the desktop shows.
pub fn folder() -> Option<PathBuf> {
    let path = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) }.ok()?;
    let folder = unsafe { path.to_string() }.ok().map(PathBuf::from);
    unsafe { CoTaskMemFree(Some(path.0 as _)) };
    folder
}

/// The first of "name", "name (2)", "name (3)", ... that is not taken.
fn free_name(stem: &str, extension: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|n| match n {
            1 => format!("{stem}{extension}"),
            _ => format!("{stem} ({n}){extension}"),
        })
        .find(|name| !taken(name))
        .unwrap_or_default()
}

/// Creates a folder or an empty text file on the desktop and lets the shell know.
pub fn create(item: Item) -> io::Result<PathBuf> {
    let dir = folder().ok_or_else(|| io::Error::other("the desktop folder is unknown"))?;
    let (stem, extension) = item.name();
    let path = dir.join(free_name(stem, extension, |name| dir.join(name).exists()));
    let event = match item {
        Item::Folder => {
            fs::create_dir(&path)?;
            SHCNE_MKDIR
        }
        Item::TextDocument => {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?;
            SHCNE_CREATE
        }
    };
    notify(event, &path);
    Ok(path)
}

fn notify(event: SHCNE_ID, path: &Path) {
    let wide: Vec<u16> = path
        .as_os_str()
        .to_string_lossy()
        .encode_utf16()
        .chain(Some(0))
        .collect();
    unsafe { SHChangeNotify(event, SHCNF_PATHW, Some(wide.as_ptr().cast()), None) };
}

/// The window that holds the icons: below `Progman`, or below a `WorkerW` when a wallpaper
/// slideshow or an animated one has moved it there.
fn default_view() -> Option<HWND> {
    unsafe {
        if let Ok(progman) = FindWindowW(w!("Progman"), PCWSTR::null())
            && let Ok(view) =
                FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null())
        {
            return Some(view);
        }
        let mut previous = None;
        while let Ok(worker) = FindWindowExW(None, previous, w!("WorkerW"), PCWSTR::null()) {
            if let Ok(view) =
                FindWindowExW(Some(worker), None, w!("SHELLDLL_DefView"), PCWSTR::null())
            {
                return Some(view);
            }
            previous = Some(worker);
        }
    }
    None
}

/// Whether the icons on the desktop are hidden ("Show desktop icons" is off).
pub fn icons_hidden() -> bool {
    let Some(view) = default_view() else {
        return false;
    };
    unsafe {
        FindWindowExW(Some(view), None, w!("SysListView32"), PCWSTR::null())
            .is_ok_and(|list| !IsWindowVisible(list).as_bool())
    }
}

/// Hides the icons, or shows them again: what the desktop's own "Show desktop icons" does.
pub fn toggle_icons() {
    // The command the shell's menu sends to the view.
    const TOGGLE_DESKTOP_ICONS: usize = 0x7402;
    match default_view() {
        Some(view) => {
            if let Err(e) = unsafe {
                PostMessageW(
                    Some(view),
                    WM_COMMAND,
                    WPARAM(TOGGLE_DESKTOP_ICONS),
                    LPARAM(0),
                )
            } {
                log::warn!("desktop icons not toggled: {e}");
            }
        }
        None => log::warn!("desktop icons not toggled: the desktop view was not found"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_item_takes_the_first_free_name() {
        let none = |_: &str| false;
        assert_eq!(free_name("New folder", "", none), "New folder");
        let taken = ["New folder", "New folder (2)"];
        let busy = |name: &str| taken.contains(&name);
        assert_eq!(free_name("New folder", "", busy), "New folder (3)");
        // The number goes before the extension.
        let busy = |name: &str| name == "New Text Document.txt";
        assert_eq!(
            free_name("New Text Document", ".txt", busy),
            "New Text Document (2).txt"
        );
    }
}
