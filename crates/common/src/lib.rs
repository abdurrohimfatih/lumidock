//! Paths, configuration and logging shared by every im-dock crate.

pub mod config;
pub mod dock_file;
pub mod logging;

use std::path::PathBuf;

fn from_env(variable: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("im-dock")
}

/// `%APPDATA%\im-dock`: what the user edits.
pub fn config_dir() -> PathBuf {
    from_env("APPDATA")
}

/// `%LOCALAPPDATA%\im-dock`: logs, crash dumps and runtime state.
pub fn data_dir() -> PathBuf {
    from_env("LOCALAPPDATA")
}

pub fn config_file() -> PathBuf {
    config_dir().join("config.toml")
}

/// Present only while the Windows taskbar is modified by us.
pub fn taskbar_state_file() -> PathBuf {
    data_dir().join("taskbar-state")
}

/// The pinned items, edited by the dock (and by hand).
pub fn dock_file() -> PathBuf {
    config_dir().join("dock.toml")
}

/// Custom icons copied here so they do not depend on other programs' folders.
pub fn icon_dir() -> PathBuf {
    config_dir().join("icons")
}

/// The user's own application menus; see the built-in `menus.toml` for the format.
pub fn menus_file() -> PathBuf {
    config_dir().join("menus.toml")
}
