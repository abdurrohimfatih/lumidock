//! Paths, configuration and logging shared by every lumidock crate.

pub mod config;
pub mod custom_icons;
pub mod dock_file;
pub mod logging;

use std::path::PathBuf;

fn from_env(variable: &str) -> PathBuf {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("lumidock")
}

/// `%APPDATA%\lumidock`: what the user edits.
pub fn config_dir() -> PathBuf {
    from_env("APPDATA")
}

/// `%LOCALAPPDATA%\lumidock`: logs, crash dumps and runtime state.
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

/// The pictures chosen for single applications.
pub fn icons_file() -> PathBuf {
    config_dir().join("icons.toml")
}

/// The user's own application menus; see the built-in `menus.toml` for the format.
pub fn menus_file() -> PathBuf {
    config_dir().join("menus.toml")
}

/// The folder name before the program was called lumidock.
const LEGACY_NAME: &str = "im-dock";

fn copy_missing(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)?.flatten() {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_missing(&entry.path(), &target)?;
        } else if !target.exists() {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Takes the settings, pins, icons and themes made under the old name along, once: copied
/// rather than moved, because the old program may still be running with them open. The old
/// folder stays as it was. Run before anything is written to the new one.
pub fn migrate_legacy_folders() {
    let legacy = |variable: &str| {
        std::env::var_os(variable)
            .map(PathBuf::from)
            .map(|dir| dir.join(LEGACY_NAME))
    };
    if let Some(old) = legacy("APPDATA").filter(|old| old.is_dir())
        && !config_dir().exists()
    {
        let _ = copy_missing(&old, &config_dir());
    }
    // A taskbar the old program hid can only be given back if its state file comes along.
    if let Some(old) = legacy("LOCALAPPDATA").map(|old| old.join("taskbar-state"))
        && old.is_file()
        && !taskbar_state_file().exists()
    {
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::copy(old, taskbar_state_file());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copying_keeps_what_is_already_there() {
        let base = std::env::temp_dir().join(format!("lumidock-copy-{}", std::process::id()));
        let (from, to) = (base.join("from"), base.join("to"));
        std::fs::create_dir_all(from.join("themes")).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(from.join("config.toml"), "old").unwrap();
        std::fs::write(from.join("dock.toml"), "pins").unwrap();
        std::fs::write(from.join("themes").join("a.png"), "x").unwrap();
        std::fs::write(to.join("config.toml"), "new").unwrap();
        copy_missing(&from, &to).unwrap();
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
        assert_eq!(read(to.join("config.toml")), "new");
        assert_eq!(read(to.join("dock.toml")), "pins");
        assert_eq!(read(to.join("themes").join("a.png")), "x");
        std::fs::remove_dir_all(base).ok();
    }
}
