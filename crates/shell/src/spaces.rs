//! The virtual desktops ("spaces"): how many there are, which one is showing, and moving
//! between them.
//!
//! Windows has no documented way to list or switch desktops (the interface that does is not
//! stable from one build to the next), so this reads what Explorer keeps in the registry and
//! presses the shortcuts Windows itself offers. Moving a window to another desktop is not
//! possible that way and is not offered.

use std::ffi::c_void;
use std::time::Duration;

use windows::Win32::System::Registry::*;
use windows::core::{HSTRING, PCWSTR};

use crate::keys;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

/// What is on the machine now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spaces {
    /// The name of each desktop, in order: the one the user gave, or "Desktop 2".
    pub names: Vec<String>,
    /// Index of the desktop that is showing.
    pub current: usize,
}

type Id = [u8; 16];

/// The desktops Explorer lists, and the one showing, in the form the registry holds them (the
/// GUIDs as 16 bytes each).
fn split(ids: &[u8]) -> Vec<Id> {
    ids.as_chunks::<16>().0.to_vec()
}

/// The text of a GUID as the registry names a key: `{30534889-A7F0-4970-9803-26F8781FF62C}`.
fn guid_text(id: &Id) -> String {
    let u32_at = |i: usize| u32::from_le_bytes([id[i], id[i + 1], id[i + 2], id[i + 3]]);
    let u16_at = |i: usize| u16::from_le_bytes([id[i], id[i + 1]]);
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{}}}",
        u32_at(0),
        u16_at(4),
        u16_at(6),
        id[8],
        id[9],
        id[10..]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<String>()
    )
}

/// Puts the pieces together. `name_of` is asked for the name a desktop was given, by GUID text.
fn assemble(
    ids: &[u8],
    current: &[u8],
    name_of: impl Fn(&str) -> Option<String>,
) -> Option<Spaces> {
    let list = split(ids);
    if list.is_empty() {
        return None;
    }
    let current = split(current).first().copied();
    let position = current
        .and_then(|id| list.iter().position(|other| *other == id))
        .unwrap_or(0);
    let names = list
        .iter()
        .enumerate()
        .map(|(i, id)| {
            name_of(&guid_text(id))
                .map(|name| name.trim().to_string())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| format!("Desktop {}", i + 1))
        })
        .collect();
    Some(Spaces {
        names,
        current: position,
    })
}

/// How many desktops there are and which shows; `None` if Explorer keeps no list (it writes
/// one only once a second desktop has been made, on some builds).
pub fn read() -> Option<Spaces> {
    let ids = value(KEY, "VirtualDesktopIDs", RRF_RT_REG_BINARY)?;
    let current = value(KEY, "CurrentVirtualDesktop", RRF_RT_REG_BINARY).unwrap_or_default();
    assemble(&ids, &current, |guid| {
        let bytes = value(&format!(r"{KEY}\Desktops\{guid}"), "Name", RRF_RT_REG_SZ)?;
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|&u| u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    })
}

fn value(key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let key = HSTRING::from(key);
    let name = HSTRING::from(name);
    let mut size = 0u32;
    unsafe {
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            kind,
            None,
            None,
            Some(&mut size),
        );
        if status.0 != 0 || size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        let status = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            kind,
            None,
            Some(data.as_mut_ptr().cast::<c_void>()),
            Some(&mut size),
        );
        (status.0 == 0).then(|| {
            data.truncate(size as usize);
            data
        })
    }
}

/// Windows does not take shortcuts pressed in quick succession while it slides between
/// desktops.
const BETWEEN_PRESSES: Duration = Duration::from_millis(220);

/// The shortcuts that take `from` to `to`: Ctrl+Win+Left or Right, once per step.
fn steps(from: usize, to: usize) -> Vec<&'static str> {
    let key = if to > from {
        "ctrl+win+right"
    } else {
        "ctrl+win+left"
    };
    vec![key; from.abs_diff(to)]
}

/// Goes to the desktop at index `to`, from the one at `from`. Returns at once.
pub fn go_to(from: usize, to: usize) {
    let steps = steps(from, to);
    if steps.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for (i, shortcut) in steps.iter().enumerate() {
            if i > 0 {
                std::thread::sleep(BETWEEN_PRESSES);
            }
            keys::send(shortcut);
        }
    });
}

/// A new desktop, which Windows also goes to.
pub fn create() {
    keys::send("ctrl+win+d");
}

/// Closes the desktop that is showing; its windows move to the one next to it.
pub fn close_current() {
    keys::send("ctrl+win+f4");
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: Id = [
        0x89, 0x48, 0x53, 0x30, 0xF0, 0xA7, 0x70, 0x49, 0x98, 0x03, 0x26, 0xF8, 0x78, 0x1F, 0xF6,
        0x2C,
    ];

    #[test]
    fn a_guid_is_written_as_the_registry_names_its_key() {
        assert_eq!(guid_text(&FIRST), "{30534889-A7F0-4970-9803-26F8781FF62C}");
    }

    #[test]
    fn the_list_is_cut_in_sixteens_and_a_ragged_end_is_dropped() {
        let mut bytes = FIRST.to_vec();
        bytes.extend_from_slice(&[7; 16]);
        assert_eq!(split(&bytes), [FIRST, [7; 16]]);
        bytes.push(1);
        assert_eq!(split(&bytes).len(), 2);
        assert!(split(&[]).is_empty());
    }

    #[test]
    fn desktops_are_numbered_unless_they_were_named() {
        let second = [7u8; 16];
        let mut ids = FIRST.to_vec();
        ids.extend_from_slice(&second);
        let named = |guid: &str| (guid == guid_text(&second)).then(|| "  Work ".to_string());
        let spaces = assemble(&ids, &second, named).unwrap();
        assert_eq!(spaces.names, ["Desktop 1", "Work"]);
        assert_eq!(spaces.current, 1);
    }

    #[test]
    fn an_unknown_current_desktop_counts_as_the_first_and_no_list_is_no_spaces() {
        let ids = FIRST.to_vec();
        assert_eq!(assemble(&ids, &[9; 16], |_| None).unwrap().current, 0);
        assert_eq!(assemble(&ids, &[], |_| None).unwrap().current, 0);
        assert!(assemble(&[], &FIRST, |_| None).is_none());
        // A name that is only blanks is no name.
        let blank = assemble(&ids, &FIRST, |_| Some("  ".into())).unwrap();
        assert_eq!(blank.names, ["Desktop 1"]);
    }

    #[test]
    fn going_to_a_desktop_presses_one_shortcut_per_step() {
        assert_eq!(steps(0, 2), ["ctrl+win+right", "ctrl+win+right"]);
        assert_eq!(steps(3, 2), ["ctrl+win+left"]);
        assert!(steps(1, 1).is_empty());
    }

    #[test]
    fn what_this_machine_holds_makes_sense() {
        // Whatever is in the registry here: no list is fine, a list must be consistent.
        let spaces = read();
        eprintln!("spaces now: {spaces:?}");
        if let Some(spaces) = spaces {
            assert!(spaces.current < spaces.names.len());
            assert!(spaces.names.iter().all(|name| !name.is_empty()));
        }
    }

    #[test]
    fn the_shortcuts_are_ones_the_keyboard_parser_knows() {
        for shortcut in [
            "ctrl+win+right",
            "ctrl+win+left",
            "ctrl+win+d",
            "ctrl+win+f4",
        ] {
            assert!(keys::parse(shortcut).is_some(), "{shortcut}");
        }
    }
}
