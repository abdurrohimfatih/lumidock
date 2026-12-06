//! `dock.toml`: the pinned items, in order.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppPin {
    pub name: String,
    /// What gets launched: an `.exe`/`.lnk` path or `shell:AppsFolder\<id>`.
    pub target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    /// Executable whose windows belong to this pin.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub exe: String,
    /// Application User Model IDs whose windows belong to this pin.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    /// Custom icon image; empty means the application's own icon.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
}

/// How the items of a folder's stack are ordered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StackSort {
    /// Last changed first.
    #[default]
    Date,
    Name,
    /// By file type, then by name; folders first.
    Kind,
}

/// How a folder's stack lays its items out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StackView {
    #[default]
    Grid,
    List,
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Pin {
    App(AppPin),
    Folder {
        name: String,
        path: String,
        /// Left out of the file while it is the default.
        #[serde(default, skip_serializing_if = "is_default")]
        sort: StackSort,
        #[serde(default, skip_serializing_if = "is_default")]
        view: StackView,
    },
    Separator,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DockFile {
    #[serde(default, rename = "item")]
    pub items: Vec<Pin>,
}

pub fn parse(text: &str) -> Result<DockFile, String> {
    toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
}

pub fn load(path: &Path) -> Result<DockFile, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text)
}

/// Writes through a temporary file, so a crash cannot leave half a dock.
pub fn save(path: &Path, dock: &DockFile) -> Result<(), String> {
    let body = toml::to_string(dock).map_err(|e| e.to_string())?;
    let text = format!("# Isi Dock, urut dari kiri. Bisa diedit manual.\n\n{body}");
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

    fn sample() -> DockFile {
        DockFile {
            items: vec![
                Pin::App(AppPin {
                    name: "Brave".into(),
                    target: r"C:\Program Files\Brave\brave.exe".into(),
                    exe: r"c:\program files\brave\brave.exe".into(),
                    ids: vec!["brave".into()],
                    ..Default::default()
                }),
                Pin::Separator,
                Pin::Folder {
                    name: "Unduhan".into(),
                    path: r"C:\Users\a\Downloads".into(),
                    sort: StackSort::Name,
                    view: StackView::List,
                },
                Pin::Folder {
                    name: "Plain".into(),
                    path: r"C:\Users\a\Plain".into(),
                    sort: StackSort::Date,
                    view: StackView::Grid,
                },
            ],
        }
    }

    #[test]
    fn survives_a_round_trip() {
        let path = std::env::temp_dir().join(format!("lumidock-test-{}.toml", std::process::id()));
        save(&path, &sample()).unwrap();
        let loaded = load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded, Ok(sample()));
    }

    fn folder_of(text: &str) -> (StackSort, StackView) {
        match &parse(text).unwrap().items[0] {
            Pin::Folder { sort, view, .. } => (*sort, *view),
            other => panic!("not a folder: {other:?}"),
        }
    }

    #[test]
    fn a_folder_is_ordered_by_date_and_laid_out_as_a_grid_unless_told_otherwise() {
        let plain = "[[item]]\nkind = \"folder\"\nname = \"A\"\npath = 'C:\\A'";
        assert_eq!(folder_of(plain), (StackSort::Date, StackView::Grid));
        // The defaults are not written, so an old file stays as it was.
        let written = toml::to_string(&parse(plain).unwrap()).unwrap();
        assert!(
            !written.contains("sort") && !written.contains("view"),
            "{written}"
        );
        let set = format!("{plain}\nsort = \"kind\"\nview = \"list\"");
        assert_eq!(folder_of(&set), (StackSort::Kind, StackView::List));
        assert!(parse(&set.replace("\"kind\"", "\"size\"")).is_err());
    }

    #[test]
    fn empty_file_is_an_empty_dock_and_junk_is_an_error() {
        assert_eq!(parse(""), Ok(DockFile::default()));
        assert!(parse("[[item]]\nkind = \"rocket\"").is_err());
    }
}
