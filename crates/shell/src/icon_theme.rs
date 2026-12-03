//! Icon themes: a folder of PNG pictures named after the programs they stand for
//! (`explorer.png` for `explorer.exe`), with `_dark` variants for the dark appearance. The
//! pictures stay where the user has them; nothing is copied.
//!
//! A theme is a folder `themes\<Name>` (its pictures may be in an `icons` folder inside it)
//! beside the program, or in `%APPDATA%\lumidock\themes`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The folders that hold themes, the program's own first.
fn theme_roots() -> Vec<PathBuf> {
    let beside_program = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("themes")));
    beside_program
        .into_iter()
        .chain([common::config_dir().join("themes")])
        .collect()
}

/// A theme name is a folder name, never a way into some other folder.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['\\', '/', ':']) && name != ".."
}

/// Where the pictures of a theme are: its `icons` folder if it has one.
fn pictures_folder(theme: &Path) -> PathBuf {
    let icons = theme.join("icons");
    if icons.is_dir() {
        icons
    } else {
        theme.to_path_buf()
    }
}

/// The pictures folder of the theme called `name`, in the first of `roots` that has it.
fn find_theme(name: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    if !is_plain_name(name) {
        return None;
    }
    roots
        .iter()
        .map(|root| root.join(name))
        .find(|dir| dir.is_dir())
        .map(|dir| pictures_folder(&dir))
}

/// The names of the themes in `roots`, sorted, each once.
fn list_themes(roots: &[PathBuf]) -> Vec<String> {
    let mut names: Vec<String> = roots
        .iter()
        .filter_map(|root| std::fs::read_dir(root).ok())
        .flat_map(|entries| entries.flatten())
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by_key(|name| name.to_lowercase());
    names
}

/// The themes the user has put in the `themes` folders.
pub fn available() -> Vec<String> {
    list_themes(&theme_roots())
}

pub struct IconTheme {
    /// Lowercase file name without extension, to the picture.
    pictures: HashMap<String, PathBuf>,
}

impl IconTheme {
    /// The theme named by the `icon_theme` setting: empty for none, the name of a theme in
    /// a `themes` folder, or the path of a folder of pictures.
    pub fn open(setting: &str) -> Option<Self> {
        let setting = setting.trim();
        if setting.is_empty() {
            return None;
        }
        let folder = if Path::new(setting).is_absolute() {
            pictures_folder(Path::new(setting))
        } else {
            find_theme(setting, &theme_roots()).or_else(|| {
                log::warn!("icon theme {setting}: no such folder in the themes folders");
                None
            })?
        };
        let theme = Self::from_folder(&folder);
        match &theme {
            Some(theme) => log::info!(
                "icon theme: {} pictures from {}",
                theme.pictures.len(),
                folder.display()
            ),
            None => log::warn!("icon theme {setting}: no pictures in {}", folder.display()),
        }
        theme
    }

    pub fn from_folder(folder: &Path) -> Option<Self> {
        let mut pictures = HashMap::new();
        for entry in std::fs::read_dir(folder).ok()?.flatten() {
            let path = entry.path();
            let is_png = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png"));
            let stem = path.file_stem().and_then(|s| s.to_str());
            // `*_mask` pictures are shapes some themes cut with, not icons.
            if let (true, Some(stem)) = (is_png, stem)
                && !stem.to_ascii_lowercase().ends_with("_mask")
            {
                pictures.insert(stem.to_lowercase(), path);
            }
        }
        (!pictures.is_empty()).then_some(Self { pictures })
    }

    /// The picture for `name`, in its dark variant when that is wanted and there is one.
    fn picture(&self, name: &str, dark: bool) -> Option<&Path> {
        let name = name.to_lowercase();
        dark.then(|| self.pictures.get(&format!("{name}_dark")))
            .flatten()
            .or_else(|| self.pictures.get(&name))
            .map(PathBuf::as_path)
    }

    /// The icon of a program, given its executable's name without `.exe`.
    pub fn program(&self, exe: &str, dark: bool) -> Option<&Path> {
        self.picture(exe, dark)
    }

    pub fn launchpad(&self, dark: bool) -> Option<&Path> {
        self.picture("pad", dark)
    }

    pub fn trash(&self, full: bool, dark: bool) -> Option<&Path> {
        self.picture(if full { "trash_full" } else { "trash_empty" }, dark)
    }

    pub fn folder(&self, dark: bool) -> Option<&Path> {
        self.picture("folder", dark)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder_with(files: &[&str]) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "lumidock-theme-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for file in files {
            std::fs::write(dir.join(file), b"x").unwrap();
        }
        dir
    }

    #[test]
    fn theme_names_cannot_leave_the_themes_folder() {
        assert!(is_plain_name("Golden Gate"));
        assert!(!is_plain_name(".."));
        assert!(!is_plain_name(r"..\secret"));
        assert!(!is_plain_name("a/b"));
        assert!(!is_plain_name(""));
        assert!(find_theme("..", &[std::env::temp_dir()]).is_none());
    }

    #[test]
    fn themes_are_found_by_name_in_the_first_folder_that_has_them() {
        let first = folder_with(&[]);
        let second = folder_with(&[]);
        std::fs::create_dir_all(first.join("Plain")).unwrap();
        std::fs::create_dir_all(second.join("plain")).unwrap();
        std::fs::create_dir_all(second.join("Boxed").join("icons")).unwrap();
        let roots = [first.clone(), second.clone()];
        assert_eq!(find_theme("Plain", &roots), Some(first.join("Plain")));
        // A theme keeps its pictures in `icons`, when it has that folder.
        assert_eq!(
            find_theme("Boxed", &roots),
            Some(second.join("Boxed").join("icons"))
        );
        assert_eq!(find_theme("Missing", &roots), None);
        // Listed once each, whatever the case.
        assert_eq!(list_themes(&roots), ["Boxed", "Plain"]);
        std::fs::remove_dir_all(first).ok();
        std::fs::remove_dir_all(second).ok();
    }

    #[test]
    fn finds_pictures_by_program_name_and_appearance() {
        let dir = folder_with(&[
            "explorer.png",
            "Explorer_dark.PNG",
            "Telegram.png",
            "pad.png",
            "Trash_Empty.png",
            "Trash_Full_dark.png",
            "Trash_Full.png",
            "folder.png",
            "settings_mask.png",
            "config.ini",
        ]);
        let theme = IconTheme::from_folder(&dir).unwrap();
        let name = |p: Option<&Path>| {
            p.and_then(Path::file_name)
                .map(|n| n.to_string_lossy().into_owned())
        };
        assert_eq!(
            name(theme.program("explorer", false)).as_deref(),
            Some("explorer.png")
        );
        assert_eq!(
            name(theme.program("EXPLORER", true)).as_deref(),
            Some("Explorer_dark.PNG")
        );
        // No dark variant: the plain picture serves.
        assert_eq!(
            name(theme.program("telegram", true)).as_deref(),
            Some("Telegram.png")
        );
        assert_eq!(name(theme.program("word", false)), None);
        assert_eq!(name(theme.launchpad(false)).as_deref(), Some("pad.png"));
        assert_eq!(
            name(theme.trash(false, true)).as_deref(),
            Some("Trash_Empty.png")
        );
        assert_eq!(
            name(theme.trash(true, true)).as_deref(),
            Some("Trash_Full_dark.png")
        );
        assert_eq!(name(theme.folder(false)).as_deref(), Some("folder.png"));
        // Cutting shapes and settings are not icons.
        assert_eq!(name(theme.program("settings_mask", false)), None);
        assert_eq!(name(theme.program("config", false)), None);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_folder_without_pictures_is_no_theme() {
        let dir = folder_with(&["notes.txt"]);
        assert!(IconTheme::from_folder(&dir).is_none());
        assert!(IconTheme::from_folder(&dir.join("missing")).is_none());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_empty_setting_means_no_theme() {
        assert!(IconTheme::open("").is_none());
        assert!(IconTheme::open("   ").is_none());
    }
}
