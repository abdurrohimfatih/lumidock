//! Icon themes in the format MyDockFinder uses: a folder of PNG pictures named after the
//! programs they stand for (`explorer.png` for `explorer.exe`), with `_dark` variants for
//! the dark appearance. The pictures stay where the user has them; nothing is copied.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::import::decode;

/// MyDockFinder's own folder, where its themes and settings live.
pub fn mydockfinder_dir() -> Option<PathBuf> {
    let program_files = std::env::var_os("ProgramFiles(x86)")?;
    let dir = PathBuf::from(program_files).join(r"Steam\steamapps\common\MyDockFinder");
    dir.is_dir().then_some(dir)
}

/// The theme MyDockFinder uses for the dock icons: `dockicons` in its `[themes]` section.
fn active_theme(config: &str) -> Option<String> {
    let mut in_themes = false;
    for line in config.lines().map(str::trim) {
        if let Some(section) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            in_themes = section.eq_ignore_ascii_case("themes");
        } else if in_themes
            && let Some((key, value)) = line.split_once('=')
            && key.trim().eq_ignore_ascii_case("dockicons")
        {
            let name = value.trim();
            return (!name.is_empty()).then(|| name.to_string());
        }
    }
    None
}

/// A theme name is a folder name, never a way into some other folder.
fn is_plain_name(name: &str) -> bool {
    !name.is_empty() && !name.contains(['\\', '/', ':']) && name != ".."
}

pub struct IconTheme {
    /// Lowercase file name without extension, to the picture.
    pictures: HashMap<String, PathBuf>,
}

impl IconTheme {
    /// The theme named by the `icon_theme` setting: empty for none, `auto` for the one
    /// MyDockFinder has chosen, a theme name in its `themes` folder, or the path of a
    /// folder of pictures.
    pub fn open(setting: &str) -> Option<Self> {
        let setting = setting.trim();
        if setting.is_empty() {
            return None;
        }
        let folder = if Path::new(setting).is_absolute() {
            let path = PathBuf::from(setting);
            // A theme folder keeps its pictures in `icons`.
            let icons = path.join("icons");
            if icons.is_dir() { icons } else { path }
        } else {
            let root = mydockfinder_dir().or_else(|| {
                log::warn!("icon theme {setting}: MyDockFinder's folder was not found");
                None
            })?;
            let name = if setting.eq_ignore_ascii_case("auto") {
                let text = std::fs::read(root.join("config.ini")).map(|b| decode(&b));
                active_theme(&text.unwrap_or_default())?
            } else if is_plain_name(setting) {
                setting.to_string()
            } else {
                log::warn!("icon theme {setting}: not a theme name or a full path");
                return None;
            };
            root.join("themes").join(name).join("icons")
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
            // `*_mask` pictures are shapes MyDockFinder cuts with, not icons.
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
            "im-dock-theme-test-{}-{}",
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
    fn reads_the_active_icon_theme_from_the_config() {
        let text =
            "[config]\ndockicons=wrong\n[themes]\ntimeskin=Clock\ndockicons=MacOS 27 Golden Gate\n";
        assert_eq!(active_theme(text).as_deref(), Some("MacOS 27 Golden Gate"));
        assert_eq!(active_theme("[themes]\ndockicons=\n"), None);
        assert_eq!(active_theme("[config]\ndockicons=other\n"), None);
    }

    #[test]
    fn theme_names_cannot_leave_the_themes_folder() {
        assert!(is_plain_name("MacOS 27 Golden Gate"));
        assert!(!is_plain_name(".."));
        assert!(!is_plain_name(r"..\secret"));
        assert!(!is_plain_name("a/b"));
        assert!(!is_plain_name(""));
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
