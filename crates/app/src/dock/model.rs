//! What is on the dock: pins and running windows merged into one row. Pure logic.

use common::dock_file::Pin;
use shell::tasks::WindowInfo;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Launchpad,
    App(String),
    Folder(String),
    Separator(usize),
    Trash,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Launchpad,
    App,
    Folder,
    Separator,
    Trash,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub key: Key,
    pub kind: Kind,
    /// Index into the pins; `None` for running-only apps and automatic items.
    pub pin: Option<usize>,
    /// This app's windows, most recently used first.
    pub windows: Vec<WindowInfo>,
}

const BEFORE_RUNNING: usize = usize::MAX;
const BEFORE_TRASH: usize = usize::MAX - 1;

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

fn split_path(path: &str) -> (String, String) {
    let lower = path.to_lowercase();
    match lower.rsplit_once('\\') {
        Some((dir, name)) => (dir.to_string(), name.to_string()),
        None => (String::new(), lower),
    }
}

/// Web apps share their browser's executable but are applications of their own.
pub fn is_web_app(aumid: &str) -> bool {
    aumid.to_lowercase().contains("_crx_")
}

/// The pin a window belongs to: by Application User Model ID first, then executable.
pub fn pin_for(window: &WindowInfo, pins: &[Pin]) -> Option<usize> {
    let apps = || {
        pins.iter().enumerate().filter_map(|(i, pin)| match pin {
            Pin::App(app) => Some((i, app)),
            _ => None,
        })
    };
    if let Some(aumid) = &window.aumid {
        if let Some((i, _)) = apps().find(|(_, app)| app.ids.iter().any(|id| same(id, aumid))) {
            return Some(i);
        }
        if is_web_app(aumid) {
            return None;
        }
    }
    if window.exe.is_empty() {
        return None;
    }
    if let Some((i, _)) = apps().find(|(_, app)| same(&app.exe, &window.exe)) {
        return Some(i);
    }
    // Launcher stubs start the real program from a folder below their own.
    let (dir, name) = split_path(&window.exe);
    apps()
        .find(|(_, app)| {
            let (pin_dir, pin_name) = split_path(&app.exe);
            !pin_dir.is_empty() && pin_name == name && dir.starts_with(&format!("{pin_dir}\\"))
        })
        .map(|(i, _)| i)
}

/// Groups the windows of apps that are not pinned.
pub fn running_id(window: &WindowInfo) -> String {
    match &window.aumid {
        Some(aumid) => aumid.to_lowercase(),
        None if !window.exe.is_empty() => window.exe.to_lowercase(),
        // Unreadable process (it runs as administrator): each window stands alone.
        None => format!("window:{}", window.hwnd),
    }
}

/// Builds the row: the pins in order, then running apps (in the order first seen), then
/// the trash. `order` carries that first-seen order from one call to the next.
///
/// The first `pins.len()` items correspond to the pins, index for index.
/// Prepend [`launchpad`] afterwards if it is wanted.
pub fn build(
    pins: &[Pin],
    windows: &[WindowInfo],
    order: &mut Vec<String>,
    show_trash: bool,
) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for (index, pin) in pins.iter().enumerate() {
        let (key, kind) = match pin {
            Pin::App(app) => {
                let mut id = format!("pin:{}|{}", app.target, app.args);
                while items.iter().any(|i| i.key == Key::App(id.clone())) {
                    id.push('+');
                }
                (Key::App(id), Kind::App)
            }
            Pin::Folder { path, .. } => (Key::Folder(format!("{path}#{index}")), Kind::Folder),
            Pin::Separator => (Key::Separator(index), Kind::Separator),
        };
        items.push(Item {
            key,
            kind,
            pin: Some(index),
            windows: Vec::new(),
        });
    }

    let mut running: Vec<(String, Vec<WindowInfo>)> = Vec::new();
    for window in windows {
        if let Some(index) = pin_for(window, pins) {
            items[index].windows.push(window.clone());
            continue;
        }
        let id = running_id(window);
        match running.iter_mut().find(|(other, _)| *other == id) {
            Some((_, list)) => list.push(window.clone()),
            None => running.push((id, vec![window.clone()])),
        }
    }
    order.retain(|id| running.iter().any(|(other, _)| other == id));
    for (id, _) in running.iter().rev() {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    running.sort_by_key(|(id, _)| order.iter().position(|other| other == id));

    let automatic = |index| Item {
        key: Key::Separator(index),
        kind: Kind::Separator,
        pin: None,
        windows: Vec::new(),
    };
    if !running.is_empty() {
        if !items.is_empty() {
            items.push(automatic(BEFORE_RUNNING));
        }
        items.extend(running.into_iter().map(|(id, windows)| Item {
            key: Key::App(id),
            kind: Kind::App,
            pin: None,
            windows,
        }));
    }
    if show_trash {
        if !items.is_empty() {
            items.push(automatic(BEFORE_TRASH));
        }
        items.push(Item {
            key: Key::Trash,
            kind: Kind::Trash,
            pin: None,
            windows: Vec::new(),
        });
    }
    items
}

/// The fixed item that opens Launchpad, left of the pins.
pub fn launchpad() -> Item {
    Item {
        key: Key::Launchpad,
        kind: Kind::Launchpad,
        pin: None,
        windows: Vec::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Launch,
    Activate(isize),
    Minimize(isize),
}

/// What a left click does, as on a taskbar: start, bring forward, minimize, or cycle.
pub fn click(windows: &[WindowInfo], foreground: isize) -> Click {
    let Some(most_recent) = windows.first() else {
        return Click::Launch;
    };
    let active = windows.iter().any(|w| w.hwnd == foreground && !w.minimized);
    if !active {
        return Click::Activate(most_recent.hwnd);
    }
    match windows {
        [only] => Click::Minimize(only.hwnd),
        // Raising the least recent one walks through all of them on repeated clicks.
        [.., last] => Click::Activate(last.hwnd),
        [] => Click::Launch,
    }
}

/// The windows of the item at `index` that are in view: what "Hide" puts away.
pub fn to_hide(items: &[Item], index: usize) -> Vec<isize> {
    items
        .get(index)
        .map(|item| in_view(&item.windows))
        .unwrap_or_default()
}

/// The windows in view of every app but the one at `index`: what "Hide Others" puts away.
pub fn to_hide_others(items: &[Item], index: usize) -> Vec<isize> {
    items
        .iter()
        .enumerate()
        .filter(|&(i, item)| i != index && item.kind == Kind::App)
        .flat_map(|(_, item)| in_view(&item.windows))
        .collect()
}

fn in_view(windows: &[WindowInfo]) -> Vec<isize> {
    windows
        .iter()
        .filter(|w| !w.minimized)
        .map(|w| w.hwnd)
        .collect()
}

/// Moves the pin at `from` so that it ends up at index `to` of the resulting list.
pub fn move_pin(pins: &mut Vec<Pin>, from: usize, to: usize) {
    if from < pins.len() {
        let pin = pins.remove(from);
        pins.insert(to.min(pins.len()), pin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::dock_file::AppPin;

    fn pin(target: &str, exe: &str, ids: &[&str]) -> Pin {
        Pin::App(AppPin {
            name: target.into(),
            target: target.into(),
            exe: exe.into(),
            ids: ids.iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        })
    }

    fn window(hwnd: isize, exe: &str, aumid: Option<&str>) -> WindowInfo {
        WindowInfo {
            hwnd,
            exe: exe.into(),
            aumid: aumid.map(Into::into),
            ..Default::default()
        }
    }

    fn pins() -> Vec<Pin> {
        vec![
            pin("brave", r"c:\brave\brave.exe", &["brave.profile2"]),
            pin("whatsapp", r"c:\brave\chrome_proxy.exe", &["brave._crx_wa"]),
            pin("capcut", r"c:\capcut\apps\capcut.exe", &[]),
        ]
    }

    #[test]
    fn matches_by_id_before_executable() {
        let web = window(1, r"C:\Brave\brave.exe", Some("Brave._crx_WA"));
        assert_eq!(pin_for(&web, &pins()), Some(1));
        let browser = window(2, r"C:\Brave\brave.exe", Some("Brave.Other"));
        assert_eq!(pin_for(&browser, &pins()), Some(0));
    }

    #[test]
    fn unpinned_web_app_does_not_join_its_browser() {
        let web = window(1, r"c:\brave\brave.exe", Some("brave._crx_mail"));
        assert_eq!(pin_for(&web, &pins()), None);
    }

    #[test]
    fn versioned_subfolder_matches_the_stub() {
        let real = window(1, r"c:\capcut\apps\9.6.0\capcut.exe", None);
        assert_eq!(pin_for(&real, &pins()), Some(2));
        let other = window(2, r"c:\elsewhere\capcut.exe", None);
        assert_eq!(pin_for(&other, &pins()), None);
    }

    #[test]
    fn row_has_pins_then_running_then_trash() {
        let windows = [
            window(1, r"c:\notepad.exe", None),
            window(2, r"c:\brave\brave.exe", None),
        ];
        let items = build(&pins(), &windows, &mut Vec::new(), true);
        let kinds: Vec<Kind> = items.iter().map(|i| i.kind).collect();
        use Kind::{App, Separator, Trash};
        assert_eq!(kinds, [App, App, App, Separator, App, Separator, Trash]);
        assert_eq!(items[0].windows.len(), 1);
        assert_eq!(items[4].key, Key::App(r"c:\notepad.exe".into()));
    }

    #[test]
    fn running_apps_keep_their_place_when_focus_changes() {
        let (a, b) = (window(1, "a.exe", None), window(2, "b.exe", None));
        let mut order = Vec::new();
        let ids = |items: Vec<Item>| items.into_iter().map(|i| i.key).collect::<Vec<_>>();
        let first = ids(build(&[], &[a.clone(), b.clone()], &mut order, false));
        let second = ids(build(&[], &[b.clone(), a.clone()], &mut order, false));
        assert_eq!(first, second);
        let after_close = ids(build(&[], &[b], &mut order, false));
        assert_eq!(after_close, [Key::App("b.exe".into())]);
        assert_eq!(order, ["b.exe"]);
    }

    #[test]
    fn click_starts_raises_minimizes_and_cycles() {
        let one = [window(1, "a.exe", None)];
        assert_eq!(click(&[], 0), Click::Launch);
        assert_eq!(click(&one, 99), Click::Activate(1));
        assert_eq!(click(&one, 1), Click::Minimize(1));
        let two = [window(1, "a.exe", None), window(2, "a.exe", None)];
        assert_eq!(click(&two, 1), Click::Activate(2));
        let mut minimized = window(1, "a.exe", None);
        minimized.minimized = true;
        assert_eq!(click(&[minimized], 1), Click::Activate(1));
    }

    #[test]
    fn hide_puts_away_what_is_in_view_of_one_app_or_of_all_the_others() {
        let mut gone = window(3, "a.exe", None);
        gone.minimized = true;
        let app = |windows: Vec<WindowInfo>| Item {
            key: Key::App(String::new()),
            kind: Kind::App,
            pin: None,
            windows,
        };
        let items = [
            app(vec![window(1, "a.exe", None), gone]),
            app(vec![window(2, "b.exe", None)]),
            app(Vec::new()),
            Item {
                kind: Kind::Trash,
                ..app(Vec::new())
            },
        ];
        assert_eq!(to_hide(&items, 0), [1]);
        assert_eq!(to_hide(&items, 2), Vec::<isize>::new());
        assert_eq!(to_hide(&items, 9), Vec::<isize>::new());
        assert_eq!(to_hide_others(&items, 0), [2]);
        assert_eq!(to_hide_others(&items, 1), [1]);
    }

    #[test]
    fn moving_pins() {
        let names = |pins: &[Pin]| {
            pins.iter()
                .map(|p| match p {
                    Pin::App(a) => a.name.clone(),
                    _ => "|".into(),
                })
                .collect::<Vec<_>>()
        };
        let mut list = pins();
        move_pin(&mut list, 0, 2);
        assert_eq!(names(&list), ["whatsapp", "capcut", "brave"]);
        move_pin(&mut list, 2, 0);
        assert_eq!(names(&list), ["brave", "whatsapp", "capcut"]);
        move_pin(&mut list, 9, 0);
        assert_eq!(list.len(), 3);
    }
}
