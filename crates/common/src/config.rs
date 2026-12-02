//! `config.toml`. Every field has a default, so a partial file is valid.

use std::path::Path;

use serde::Deserialize;

/// Written on first run. Comments are for the user, so it is text rather than serialized.
pub const TEMPLATE: &str = r#"# im-dock. Perubahan langsung berlaku setelah file disimpan.

[general]
# Sembunyikan taskbar Windows selama im-dock berjalan.
hide_taskbar = true

[appearance]
# "auto" (ikuti Windows), "light", atau "dark"
theme = "auto"
# 0.0 = paling pekat, 1.0 = paling bening
transparency = 0.5

[dock]
# Ukuran ikon dalam piksel logis (32-96)
icon_size = 52
magnification = true
magnified_size = 80
# "never" (selalu tampil), "smart" (sembunyi kalau tertutup jendela), "always"
auto_hide = "smart"
# Seragamkan bentuk ikon seperti macOS
icon_mask = true
show_trash = true
# Thumbnail jendela saat kursor diam di ikon
previews = true
preview_delay_ms = 450
# Sorot thumbnail untuk melihat jendelanya di layar
peek = true
peek_delay_ms = 400
# Tema ikon dari MyDockFinder: kosong (mati), "auto" (tema yang dipakai MyDockFinder),
# nama tema, atau path folder berisi PNG bernama sesuai program (explorer.png)
icon_theme = ""

[menubar]
enabled = true
height = 28
# Format tanggal dan jam Windows; kosongkan untuk menyembunyikan
date_format = "ddd d MMM"
time_format = "HH:mm"
battery_percent = true
show_search = true
# Nama .exe yang ikon tray-nya tidak ditampilkan, mis. ["nusa.exe"]
hidden_tray = []

[launchpad]
show_in_dock = true
# Shortcut global; kosongkan untuk mematikan
hotkey = "ctrl+alt+space"
# Nama aplikasi yang tidak ditampilkan
hidden = []

[windows]
# Animasi minimize/restore: "genie", "scale", atau "system" (bawaan Windows, tanpa DLL)
minimize_effect = "genie"
minimize_ms = 420
# Genie juga untuk Win+D dan Win+M (jendela paling depan). Untuk itu im-dock memantau
# keyboard: semua ketikan dilewatkan pemantaunya, yang hanya memeriksa Win+D dan Win+M
# dan tidak menyimpan apa pun. false = tanpa pemantau, Win+D memakai animasi Windows
animate_show_desktop = true
# Program (nama .exe) yang tidak disentuh sama sekali; game Steam/Epic/Riot sudah dikecualikan
exclude = []
"#;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub appearance: Appearance,
    pub dock: Dock,
    pub menubar: MenuBar,
    pub launchpad: Launchpad,
    pub windows: Windows,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MinimizeEffect {
    #[default]
    Genie,
    Scale,
    /// Windows' own animation; no DLL is loaded into applications.
    System,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Windows {
    pub minimize_effect: MinimizeEffect,
    pub minimize_ms: u32,
    /// Animate Win+D and Win+M too, which takes a keyboard watch (a low-level hook).
    pub animate_show_desktop: bool,
    /// Executable names never hooked.
    pub exclude: Vec<String>,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            minimize_effect: MinimizeEffect::Genie,
            minimize_ms: 420,
            animate_show_desktop: true,
            exclude: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    pub hide_taskbar: bool,
}

impl Default for General {
    fn default() -> Self {
        Self { hide_taskbar: true }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub theme: ThemeMode,
    pub transparency: f32,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Auto,
            transparency: 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AutoHide {
    /// Always visible; maximized windows stop above the dock.
    Never,
    /// Hides only while the active window would overlap it.
    #[default]
    Smart,
    /// Hidden until the pointer touches the screen edge.
    Always,
}

/// Sizes are in logical pixels (scaled by the display DPI).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dock {
    pub icon_size: f32,
    pub magnification: bool,
    pub magnified_size: f32,
    pub auto_hide: AutoHide,
    pub icon_mask: bool,
    pub show_trash: bool,
    /// Thumbnails of an app's windows when the pointer rests on its icon.
    pub previews: bool,
    pub preview_delay_ms: u32,
    /// Resting on a thumbnail shows that window itself on screen.
    pub peek: bool,
    pub peek_delay_ms: u32,
    /// Icons from a MyDockFinder theme: empty for none, `auto`, a theme name, or a folder.
    pub icon_theme: String,
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            icon_size: 52.0,
            magnification: true,
            magnified_size: 80.0,
            auto_hide: AutoHide::Smart,
            icon_mask: true,
            show_trash: true,
            previews: true,
            preview_delay_ms: 450,
            peek: true,
            peek_delay_ms: 400,
            icon_theme: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MenuBar {
    pub enabled: bool,
    /// Logical pixels.
    pub height: f32,
    /// Windows date and time pictures; empty hides that part.
    pub date_format: String,
    pub time_format: String,
    pub battery_percent: bool,
    pub show_search: bool,
    /// Executable names whose tray icons are not shown.
    pub hidden_tray: Vec<String>,
}

impl Default for MenuBar {
    fn default() -> Self {
        Self {
            enabled: true,
            height: 28.0,
            date_format: "ddd d MMM".into(),
            time_format: "HH:mm".into(),
            battery_percent: true,
            show_search: true,
            hidden_tray: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Launchpad {
    pub show_in_dock: bool,
    /// Global shortcut such as `ctrl+alt+space`; empty for none.
    pub hotkey: String,
    /// Names of applications not to list.
    pub hidden: Vec<String>,
}

impl Default for Launchpad {
    fn default() -> Self {
        Self {
            show_in_dock: true,
            hotkey: "ctrl+alt+space".into(),
            hidden: Vec::new(),
        }
    }
}

/// Parses and normalizes. A typo is an error, not silently ignored.
pub fn parse(text: &str) -> Result<Config, String> {
    // Notepad may prepend a byte order mark.
    let mut config: Config =
        toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let transparency = &mut config.appearance.transparency;
    *transparency = if transparency.is_finite() {
        transparency.clamp(0.0, 1.0)
    } else {
        Appearance::default().transparency
    };
    let dock = &mut config.dock;
    let fix = |value: f32, low: f32, high: f32, fallback: f32| {
        if value.is_finite() {
            value.clamp(low, high)
        } else {
            fallback
        }
    };
    dock.icon_size = fix(dock.icon_size, 32.0, 96.0, Dock::default().icon_size);
    dock.magnified_size = fix(dock.magnified_size, dock.icon_size, 128.0, dock.icon_size);
    config.menubar.height = fix(config.menubar.height, 22.0, 44.0, MenuBar::default().height);
    config.dock.preview_delay_ms = config.dock.preview_delay_ms.clamp(100, 3000);
    config.dock.peek_delay_ms = config.dock.peek_delay_ms.clamp(0, 3000);
    config.windows.minimize_ms = config.windows.minimize_ms.clamp(150, 1500);
    Ok(config)
}

pub fn load(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text)
}

/// Creates the file from [`TEMPLATE`] unless it already exists.
pub fn ensure_exists(path: &Path) -> std::io::Result<()> {
    if path.exists() {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, TEMPLATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_matches_the_defaults() {
        assert_eq!(parse(TEMPLATE), Ok(Config::default()));
    }

    #[test]
    fn partial_file_keeps_other_defaults() {
        let config = parse("\u{feff}[appearance]\ntheme = \"light\"\n").unwrap();
        assert_eq!(config.appearance.theme, ThemeMode::Light);
        assert_eq!(config.appearance.transparency, 0.5);
        assert!(config.general.hide_taskbar);
    }

    #[test]
    fn transparency_is_clamped() {
        assert_eq!(
            parse("[appearance]\ntransparency = 7.5")
                .unwrap()
                .appearance
                .transparency,
            1.0
        );
        assert_eq!(
            parse("[appearance]\ntransparency = -1.0")
                .unwrap()
                .appearance
                .transparency,
            0.0
        );
        assert_eq!(
            parse("[appearance]\ntransparency = nan")
                .unwrap()
                .appearance
                .transparency,
            0.5
        );
    }

    #[test]
    fn typos_and_wrong_types_are_errors() {
        assert!(parse("[general]\nhide_taskbr = false").is_err());
        assert!(parse("[appearance]\ntheme = \"blue\"").is_err());
        assert!(parse("[general").is_err());
    }

    #[test]
    fn dock_sizes_stay_in_range_and_ordered() {
        let dock = parse("[dock]\nicon_size = 500\nmagnified_size = 10")
            .unwrap()
            .dock;
        assert_eq!((dock.icon_size, dock.magnified_size), (96.0, 96.0));
        assert_eq!(
            parse("[dock]\nauto_hide = \"never\"")
                .unwrap()
                .dock
                .auto_hide,
            AutoHide::Never
        );
    }
}
