//! The right-click menu Windows gives an app in the Start menu ("Open file location", "Open new
//! window", "Uninstall", ...), taken from the shell's own menu for the app, so it is what
//! Windows would offer for that app and in the user's language.
//!
//! The entries are asked for by name (a "verb"), and one is carried out by that name.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, PSTR};

/// One entry of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The words to show, without the key mark (`&`).
    pub label: String,
    /// What Windows calls it: `OpenFileLocation`, `Uninstall`, ...
    pub verb: String,
}

/// Entries the caller has its own for, or that are of no use in a list of apps.
const SKIPPED: [&str; 4] = [
    // The caller opens apps and runs them as administrator itself.
    "open", "runas", // Makes a shortcut on the desktop; not in the Start menu.
    "link", "delete",
];

/// Whether the entry with this verb is worth showing.
fn is_wanted(verb: &str, label: &str) -> bool {
    !verb.is_empty() && !label.is_empty() && !SKIPPED.iter().any(|s| s.eq_ignore_ascii_case(verb))
}

/// The label without the key mark: `Unpi&n from Start` is `Unpin from Start`, `A&&B` is `A&B`.
pub fn plain_label(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out
}

fn context_menu(app_id: &str) -> Option<IContextMenu> {
    let source = format!("{}{app_id}", crate::apps::APPS_FOLDER);
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(source), None).ok()?;
        item.BindToHandler(None, &BHID_SFUIObject).ok()
    }
}

const FIRST_ID: u32 = 1;
const LAST_ID: u32 = 0x7FFF;

/// What the shell offers for the app `app_id` (its id in the apps folder), in its order.
pub fn entries(app_id: &str) -> Vec<Entry> {
    let Some(menu) = context_menu(app_id) else {
        return Vec::new();
    };
    unsafe {
        let Ok(popup) = CreatePopupMenu() else {
            return Vec::new();
        };
        let mut found = Vec::new();
        if menu
            .QueryContextMenu(popup, 0, FIRST_ID, LAST_ID, CMF_NORMAL)
            .is_ok()
        {
            for position in 0..GetMenuItemCount(Some(popup)).max(0) {
                if let Some(entry) = entry_at(&menu, popup, position as u32) {
                    found.push(entry);
                }
            }
        }
        let _ = DestroyMenu(popup);
        found
    }
}

unsafe fn entry_at(menu: &IContextMenu, popup: HMENU, position: u32) -> Option<Entry> {
    let mut text = [0u16; 160];
    let mut info = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STRING | MIIM_ID | MIIM_FTYPE | MIIM_SUBMENU | MIIM_STATE,
        dwTypeData: windows::core::PWSTR(text.as_mut_ptr()),
        cch: text.len() as u32 - 1,
        ..Default::default()
    };
    unsafe { GetMenuItemInfoW(popup, position, true, &mut info) }.ok()?;
    // A submenu cannot be carried out as one command, and a separator is not one.
    if info.fType.0 & MFT_SEPARATOR.0 != 0
        || !info.hSubMenu.is_invalid()
        || info.fState.0 & (MFS_DISABLED.0 | MFS_GRAYED.0) != 0
        || info.wID < FIRST_ID
    {
        return None;
    }
    let label = plain_label(&String::from_utf16_lossy(&text[..info.cch as usize]));
    let mut verb = [0u16; 128];
    unsafe {
        menu.GetCommandString(
            (info.wID - FIRST_ID) as usize,
            GCS_VERBW,
            None,
            PSTR(verb.as_mut_ptr().cast()),
            verb.len() as u32 - 1,
        )
    }
    .ok()?;
    let end = verb.iter().position(|&u| u == 0).unwrap_or(verb.len());
    let verb = String::from_utf16_lossy(&verb[..end]);
    is_wanted(&verb, &label).then_some(Entry { label, verb })
}

/// The id in the apps folder of the app whose Start menu shortcut starts this program, for a
/// running or pinned program that is known by its exe and not by that id. The apps are listed
/// once and again when one is missed after a minute, as apps get installed.
pub fn id_for_exe(exe: &str) -> Option<String> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static KNOWN: Mutex<Option<(Instant, HashMap<String, String>)>> = Mutex::new(None);
    let key = exe.to_ascii_lowercase();
    let mut known = KNOWN.lock().ok()?;
    let stale = known
        .as_ref()
        .is_none_or(|(at, map)| !map.contains_key(&key) && at.elapsed() > Duration::from_secs(60));
    if stale {
        let mut map = HashMap::new();
        for app in crate::catalog::list().unwrap_or_default() {
            if let Some(program) = crate::apps::program_behind(&app.target()) {
                map.entry(program.to_ascii_lowercase()).or_insert(app.id);
            }
        }
        *known = Some((Instant::now(), map));
    }
    known.as_ref()?.1.get(&key).cloned()
}

/// Carries out the entry with this verb for the app. Windows asks what it has to ask (the
/// Uninstall of a Store app asks to confirm). Returns whether Windows took the command.
pub fn invoke(owner: HWND, app_id: &str, verb: &str) -> bool {
    let Some(menu) = context_menu(app_id) else {
        return false;
    };
    let Ok(ansi) = std::ffi::CString::new(verb) else {
        return false;
    };
    let wide = HSTRING::from(verb);
    unsafe {
        let Ok(popup) = CreatePopupMenu() else {
            return false;
        };
        // Some handlers only know their commands once they have been asked for the menu.
        let _ = menu.QueryContextMenu(popup, 0, FIRST_ID, LAST_ID, CMF_NORMAL);
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: SEE_MASK_UNICODE,
            hwnd: owner,
            lpVerb: PCSTR(ansi.as_ptr().cast()),
            lpVerbW: PCWSTR(wide.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let result = menu.InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>());
        let _ = DestroyMenu(popup);
        if let Err(e) = &result {
            log::warn!("the shell did not take the command {verb}: {e}");
        }
        result.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::*;

    #[test]
    fn the_key_mark_is_taken_out_of_a_label() {
        assert_eq!(plain_label("Unpi&n from Start"), "Unpin from Start");
        assert_eq!(plain_label("&Pin to Start"), "Pin to Start");
        assert_eq!(plain_label("Save && close"), "Save & close");
        assert_eq!(plain_label("Open file location"), "Open file location");
        assert_eq!(plain_label(""), "");
    }

    #[test]
    fn what_the_caller_has_of_its_own_is_left_out() {
        assert!(is_wanted("Uninstall", "Uninstall"));
        assert!(is_wanted("OpenFileLocation", "Open file location"));
        assert!(is_wanted("OpenNewWindow", "Open new window"));
        assert!(!is_wanted("open", "Open"));
        assert!(!is_wanted("RunAs", "Run as administrator"));
        assert!(!is_wanted("runas", "Run as administrator"));
        assert!(!is_wanted("link", "Create shortcut"));
        assert!(!is_wanted("", "Something"));
        assert!(!is_wanted("Verb", ""));
    }

    #[test]
    fn an_app_that_is_not_there_has_no_menu() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        assert!(entries("No.Such.App_0000!Nothing").is_empty());
        assert!(!invoke(
            HWND::default(),
            "No.Such.App_0000!Nothing",
            "Uninstall"
        ));
    }

    /// Opens an Explorer window on the screen, so it is run by hand:
    /// `cargo test -p shell carries_out_open_file_location -- --ignored`.
    #[test]
    #[ignore]
    fn carries_out_open_file_location() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let app = "ZedIndustries.Zed";
        let found = entries(app);
        eprintln!("entries: {found:?}");
        let verb = found
            .iter()
            .find(|e| e.verb == "OpenFileLocation")
            .expect("this app has an Open file location entry");
        assert!(invoke(HWND::default(), app, &verb.verb));
    }

    #[test]
    fn the_shell_menu_of_a_real_app_has_entries() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        // Explorer is on every machine. Only the asking is tested, never an entry carried out.
        let found = entries("Microsoft.Windows.Explorer");
        eprintln!("entries of Explorer: {found:?}");
        assert!(
            found
                .iter()
                .all(|e| !e.label.is_empty() && !e.verb.is_empty())
        );
        assert!(found.iter().all(|e| !e.verb.eq_ignore_ascii_case("open")));
    }
}
