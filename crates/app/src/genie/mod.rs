//! Minimize and restore animations (genie, scale).
//!
//! Parts: the hook DLL (`crates\hook`) announces from inside an application that a window
//! is about to change, [`keys`] notices Win+D before Windows does, [`server`] pictures the
//! window and animates the picture on its own thread, and [`hooks`] decides which
//! threads get the DLL.

mod hooks;
mod keys;
// Shared with the DLL, which uses the rest of it.
#[allow(dead_code)]
#[path = "../../../hook/src/protocol.rs"]
mod protocol;
mod server;
mod store;
mod timing;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::config::{self, MinimizeEffect};
use ui::warp::{Effect, Frame};

use hooks::Hooks;
pub use hooks::excluded;
pub use server::Notify;
use server::Shared;

/// A window the dock lists, and where its icon is.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub window: isize,
    pub exe: String,
    pub icon: Frame,
}

pub struct Genie {
    hooks: Hooks,
    shared: Arc<Mutex<Shared>>,
    thread: u32,
    exclude: Vec<String>,
    /// The keyboard watch for Win+D, if wanted.
    keys: Option<u32>,
    /// Whether Win+D is to be animated, and the animation window the watch tells.
    watch_wanted: bool,
    server: isize,
    /// The windows the hooks were last matched to.
    windows: Vec<isize>,
}

fn effect_of(effect: MinimizeEffect) -> Option<Effect> {
    match effect {
        MinimizeEffect::Genie => Some(Effect::Genie),
        MinimizeEffect::Scale => Some(Effect::Scale),
        MinimizeEffect::System => None,
    }
}

impl Genie {
    /// `None` when the settings ask for Windows' own animation, or it cannot start; in
    /// both cases no DLL is loaded anywhere.
    pub fn start(settings: &config::Windows, notify: Notify) -> Option<Self> {
        let effect = effect_of(settings.minimize_effect)?;
        let hooks = Hooks::new()
            .inspect_err(|e| log::warn!("no minimize animation: {e}"))
            .ok()?;
        let shared = Arc::new(Mutex::new(Shared {
            icons: HashMap::new(),
            docks: Vec::new(),
            hooked: HashSet::new(),
            effect,
            duration: Duration::from_millis(settings.minimize_ms.into()),
        }));
        let (thread, window) = server::start(shared.clone(), notify)?;
        let keys = settings
            .animate_show_desktop
            .then(|| keys::start(window))
            .flatten();
        log::info!("minimize animation: {effect:?}");
        Some(Self {
            hooks,
            shared,
            thread,
            exclude: settings.exclude.clone(),
            keys,
            watch_wanted: settings.animate_show_desktop,
            server: window,
            windows: Vec::new(),
        })
    }

    /// A full screen program (a game, a video) is not to be disturbed: no keyboard watch
    /// while one is in front.
    pub fn set_fullscreen(&mut self, fullscreen: bool) {
        if fullscreen {
            if let Some(keys) = self.keys.take() {
                keys::stop(keys);
                log::info!("full screen: keyboard watch off");
            }
        } else if self.watch_wanted && self.keys.is_none() {
            self.keys = keys::start(self.server);
            log::info!("full screen over: keyboard watch on");
        }
    }

    /// Resolution or scale changed: where windows were is no longer where they return to.
    pub fn display_changed(&mut self) {
        server::forget_pictures(self.server);
    }

    /// Takes in what the dock shows now.
    pub fn update(&mut self, targets: &[Target], docks: &[isize]) {
        {
            let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            shared.icons = targets.iter().map(|t| (t.window, t.icon)).collect();
            if shared.docks != docks {
                shared.docks = docks.to_vec();
            }
        }
        let mut windows: Vec<isize> = targets.iter().map(|t| t.window).collect();
        windows.sort_unstable();
        if windows != self.windows {
            let list: Vec<(isize, &str)> =
                targets.iter().map(|t| (t.window, t.exe.as_str())).collect();
            self.hooks.sync(&list, &self.exclude);
            let hooked = windows
                .iter()
                .copied()
                .filter(|&w| self.hooks.hooked(w))
                .collect();
            self.shared.lock().unwrap_or_else(|e| e.into_inner()).hooked = hooked;
            self.windows = windows;
        }
    }
}

impl Drop for Genie {
    fn drop(&mut self) {
        if let Some(keys) = self.keys {
            keys::stop(keys);
        }
        server::stop(self.thread);
        shell::transitions::restore_all();
    }
}

#[cfg(test)]
mod tests {
    use super::protocol::{minimize_command, restores};
    use windows::Win32::UI::WindowsAndMessaging::*;

    #[test]
    fn minimizing_and_restoring_are_recognised() {
        assert!(restores(SW_RESTORE.0) && restores(SW_SHOWNOACTIVATE.0));
        assert!(!restores(SW_MINIMIZE.0));
        assert!(minimize_command(SW_MINIMIZE.0) && !minimize_command(SW_RESTORE.0));
    }
}
