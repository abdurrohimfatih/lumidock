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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Pin {
    App(AppPin),
    Folder { name: String, path: String },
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

    #[test]
    fn empty_file_is_an_empty_dock_and_junk_is_an_error() {
        assert_eq!(parse(""), Ok(DockFile::default()));
        assert!(parse("[[item]]\nkind = \"rocket\"").is_err());
    }
}
