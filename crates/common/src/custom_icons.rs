//! `icons.toml`: the pictures the user chose for single applications, which the dock and
//! Launchpad show in place of the application's own icon (and of an icon theme's).
//!
//! An application is known by several names at once: the Application User Model ID its
//! windows carry or its entry in the apps folder has, and the program's path. The picture is
//! stored under each, so the dock (which sees windows) and Launchpad (which sees the apps
//! folder) find the same one.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CustomIcons {
    /// Lowercase name of an application to the path of its picture.
    #[serde(default)]
    icons: BTreeMap<String, String>,
}

/// Programs that start other programs' windows (web apps run through the browser's proxy).
/// Their path says nothing about which application it is.
fn is_shared_host(exe: &str) -> bool {
    Path::new(exe)
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|stem| stem.to_ascii_lowercase().ends_with("_proxy"))
}

/// The names an application is known by, best first: its ids, then its program. Web apps are
/// told apart by their id alone, since they share their browser's program.
pub fn keys<I: AsRef<str>>(ids: &[I], exe: Option<&str>) -> Vec<String> {
    let mut keys: Vec<String> = ids
        .iter()
        .map(|id| id.as_ref().trim().to_lowercase())
        .filter(|id| !id.is_empty())
        .collect();
    let web_app = keys.iter().any(|id| id.contains("_crx_"));
    if let Some(exe) = exe.map(str::trim).filter(|e| !e.is_empty())
        && !web_app
        && !is_shared_host(exe)
    {
        keys.push(exe.to_lowercase());
    }
    keys.dedup();
    keys
}

impl CustomIcons {
    pub fn is_empty(&self) -> bool {
        self.icons.is_empty()
    }

    /// The picture chosen for the application known by `keys`, if it still exists.
    pub fn find(&self, keys: &[String]) -> Option<&str> {
        keys.iter()
            .filter_map(|key| self.icons.get(key))
            .map(String::as_str)
            .find(|path| Path::new(path).is_file())
    }

    /// True if a picture is stored for the application, even one that is gone from the disk.
    pub fn has(&self, keys: &[String]) -> bool {
        keys.iter().any(|key| self.icons.contains_key(key))
    }

    /// Chooses `picture` for the application known by `keys`.
    pub fn set(&mut self, keys: &[String], picture: &str) {
        for key in keys {
            self.icons.insert(key.clone(), picture.to_string());
        }
    }

    /// Goes back to the application's own icon.
    pub fn remove(&mut self, keys: &[String]) {
        for key in keys {
            self.icons.remove(key);
        }
    }
}

pub fn parse(text: &str) -> Result<CustomIcons, String> {
    toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

/// A missing file is no choices; a broken one is an error.
pub fn load(path: &Path) -> Result<CustomIcons, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(CustomIcons::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes through a temporary file, so a crash cannot leave half a file.
pub fn save(path: &Path, icons: &CustomIcons) -> Result<(), String> {
    let body = toml::to_string(icons).map_err(|e| e.to_string())?;
    let text = format!(
        "# Ikon pilihan per aplikasi (nama aplikasi = gambar). Bisa diedit manual.\n\n{body}"
    );
    let temporary = path.with_extension("toml.tmp");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&temporary, text)
        .and_then(|()| std::fs::rename(&temporary, path))
        .map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn an_app_is_known_by_its_ids_then_its_program() {
        assert_eq!(
            keys(&["Brave.Profile2"], Some(r"C:\Brave\Brave.exe")),
            names(&["brave.profile2", r"c:\brave\brave.exe"])
        );
        assert_eq!(keys::<&str>(&[], Some(r"C:\a.exe")), names(&[r"c:\a.exe"]));
        assert!(keys::<&str>(&[" "], Some("")).is_empty());
    }

    #[test]
    fn web_apps_are_not_known_by_their_browser() {
        // Web apps run through the browser's proxy, or the browser itself.
        assert_eq!(
            keys(&["Brave._crx_WA"], Some(r"C:\Brave\brave.exe")),
            names(&["brave._crx_wa"])
        );
        assert_eq!(
            keys(&["x"], Some(r"C:\Brave\chrome_proxy.exe")),
            names(&["x"])
        );
    }

    #[test]
    fn a_choice_is_found_under_any_of_its_names() {
        let picture =
            std::env::temp_dir().join(format!("lumidock-icon-{}.png", std::process::id()));
        std::fs::write(&picture, b"x").unwrap();
        let picture_name = picture.to_string_lossy().into_owned();
        let mut icons = CustomIcons::default();
        icons.set(&keys(&["Foo.App"], Some(r"C:\foo.exe")), &picture_name);
        // The dock sees the window's program, Launchpad the entry's id.
        assert_eq!(
            icons.find(&keys::<&str>(&[], Some(r"C:\FOO.exe"))),
            Some(picture_name.as_str())
        );
        assert_eq!(
            icons.find(&keys(&["foo.app"], None)),
            Some(picture_name.as_str())
        );
        assert_eq!(icons.find(&keys(&["bar"], Some(r"C:\bar.exe"))), None);
        icons.remove(&keys(&["Foo.App"], None));
        assert!(!icons.has(&keys(&["foo.app"], None)));
        // The other name still holds it, and a picture that is gone is not offered.
        assert!(icons.has(&keys::<&str>(&[], Some(r"C:\foo.exe"))));
        std::fs::remove_file(&picture).unwrap();
        assert_eq!(icons.find(&keys::<&str>(&[], Some(r"C:\foo.exe"))), None);
    }

    #[test]
    fn survives_a_round_trip() {
        let path = std::env::temp_dir().join(format!("lumidock-icons-{}.toml", std::process::id()));
        let mut icons = CustomIcons::default();
        icons.set(&names(&[r"c:\a b\a.exe", "a.id"]), r"C:\pics\a.png");
        save(&path, &icons).unwrap();
        let loaded = load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded, Ok(icons));
        assert_eq!(load(&path), Ok(CustomIcons::default()));
        assert!(parse("icons = 3").is_err());
    }
}
