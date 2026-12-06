//! `config.toml`. Every field has a default, so a partial file is valid.

use std::path::Path;

use serde::Deserialize;

/// Written on first run. Comments are for the user, so it is text rather than serialized.
pub const TEMPLATE: &str = r##"# lumidock. Perubahan langsung berlaku setelah file disimpan.

[general]
# Sembunyikan taskbar Windows selama lumidock berjalan.
hide_taskbar = true

[appearance]
# "auto" (ikuti Windows), "light", atau "dark"
theme = "auto"
# 0.0 = paling pekat, 1.0 = paling bening
transparency = 0.5
# Blur tambahan di atas blur bawaan Windows: 0.0 = tanpa tambahan, 1.0 = paling kabur
blur = 0.0
# Matikan untuk kaca polos tanpa tembus pandang / tanpa blur sama sekali
transparency_enabled = true
blur_enabled = true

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
# Klik folder di Dock: "stack" (daftar isi terbaru di atas ikon) atau "explorer"
folder_click = "stack"
# Ikon folder menampilkan tumpukan file terbarunya (tidak dipakai kalau ikon folder dari tema)
stack_icon = true
# Thumbnail jendela saat kursor diam di ikon
previews = true
preview_delay_ms = 450
# Sorot thumbnail untuk melihat jendelanya di layar
peek = true
peek_delay_ms = 400
# Tema ikon: kosong (mati), nama folder di dalam folder themes (di samping lumidock.exe atau di
# %APPDATA%\lumidock\themes), atau path folder berisi PNG bernama sesuai program (explorer.png)
icon_theme = ""
# Warna kaca Dock, mis. "#1E64E6"; kosong = warna tema. Pekat/beningnya tetap
# mengikuti transparency
color = ""
# Garis tepi Dock: nyala/mati, warnanya ("#RRGGBB"; kosong = kilau putih bawaan), dan
# tebalnya dalam piksel (0.5-4)
border = true
border_color = ""
border_width = 1.25

[menubar]
enabled = true
height = 28
# Warna kaca menu bar, mis. "#7A3CCB"; kosong = warna tema; "window" = ikut warna strip
# atas jendela yang sedang aktif
color = ""
# Format tanggal dan jam Windows; kosongkan untuk menyembunyikan
date_format = "ddd d MMM"
time_format = "HH:mm"
battery_percent = true
show_search = true
# Ikon tray disimpan di balik tombol panah, seperti taskbar Windows
tray_overflow = true
# Klik ujung kanan atas layar untuk menutup jendela aktif yang sedang maximize
close_corner = true
# Lagu yang sedang diputar tampil di menu bar (klik untuk kontrolnya di Control Center)
now_playing = true
# Nama .exe yang ikon tray-nya tetap tampil di menu bar, mis. ["nusa.exe"]
pinned_tray = []
# Nama .exe yang ikon tray-nya tidak ditampilkan sama sekali, mis. ["nusa.exe"]
hidden_tray = []

[launchpad]
show_in_dock = true
# Shortcut global; kosongkan untuk mematikan
hotkey = "ctrl+alt+space"
# Nama aplikasi yang tidak ditampilkan
hidden = []

[spotlight]
# Kotak pencarian di tengah layar: aplikasi, hitungan, konversi satuan, dan perintah sistem
enabled = true
# Shortcut global; kosongkan untuk mematikan
hotkey = "alt+space"
# Cari juga nama file dan folder (Desktop, Documents, Downloads, Pictures, Videos, Music)
files = true
# Folder tambahan yang dicari, mis. ['D:\Kerja']
folders = []

[clipboard]
# Riwayat teks yang disalin, dibuka dengan shortcut atau perintah "Clipboard History" di
# Spotlight; Enter menempelkannya. Hanya disimpan di memori (tidak ke disk), hilang saat
# lumidock ditutup, dan salinan dari pengelola kata sandi dilewati
enabled = true
# Shortcut global; kosongkan untuk mematikan
hotkey = "ctrl+alt+v"
# Jumlah salinan yang diingat (5 sampai 200)
max_items = 30

[hotcorners]
# Aksi saat kursor menetap di sudut layar: "none", "task_view", "desktop", "launchpad",
# atau "spotlight". Tidak aktif selama tidak ada yang diatur
top_left = "none"
top_right = "none"
bottom_left = "none"
bottom_right = "none"
# Berapa lama kursor harus menetap di sudut sebelum aksinya jalan (milidetik)
delay_ms = 300

[windows]
# Animasi minimize/restore: "genie", "scale", atau "system" (bawaan Windows, tanpa DLL)
minimize_effect = "genie"
minimize_ms = 420
# Genie juga untuk Win+D dan Win+M (jendela paling depan). Untuk itu lumidock memantau
# keyboard: semua ketikan dilewatkan pemantaunya, yang hanya memeriksa Win+D dan Win+M
# dan tidak menyimpan apa pun. false = tanpa pemantau, Win+D memakai animasi Windows
animate_show_desktop = true
# Jendela yang baru dibuka otomatis diletakkan di tengah layar (sekali saja, setelah itu
# bebas dipindah). Program di `exclude` tidak ikut
center_new = true
# Program (nama .exe) yang tidak disentuh sama sekali; game Steam/Epic/Riot sudah dikecualikan
exclude = []
"##;

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub general: General,
    pub appearance: Appearance,
    pub dock: Dock,
    pub menubar: MenuBar,
    pub launchpad: Launchpad,
    pub spotlight: Spotlight,
    pub clipboard: Clipboard,
    pub hotcorners: HotCorners,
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
    /// A window is put in the middle of the screen when it first appears.
    pub center_new: bool,
    /// Executable names never hooked.
    pub exclude: Vec<String>,
}

impl Default for Windows {
    fn default() -> Self {
        Self {
            minimize_effect: MinimizeEffect::Genie,
            minimize_ms: 420,
            animate_show_desktop: true,
            center_new: true,
            exclude: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct General {
    pub hide_taskbar: bool,
    /// Which monitors get a Dock (and, later, a menu bar).
    pub displays: Displays,
}

impl Default for General {
    fn default() -> Self {
        Self {
            hide_taskbar: true,
            displays: Displays::Primary,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Displays {
    /// Only the primary monitor.
    #[default]
    Primary,
    /// Every connected monitor.
    All,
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
    /// Blur on top of the system's own, from 0 (none) to 1.
    pub blur: f32,
    /// Off: the glass is solid. Its see-through amount is then not used.
    pub transparency_enabled: bool,
    /// Off: no blurred backdrop; what is behind shows through sharp.
    pub blur_enabled: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Auto,
            transparency: 0.5,
            blur: 0.0,
            transparency_enabled: true,
            blur_enabled: true,
        }
    }
}

/// What clicking a folder pinned in the Dock does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderClick {
    /// The newest files of the folder, in a grid above the icon.
    #[default]
    Stack,
    /// The folder in File Explorer.
    Explorer,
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
    /// What clicking a folder in the Dock does.
    pub folder_click: FolderClick,
    /// The icon of a folder shows its newest files, piled up.
    pub stack_icon: bool,
    /// Thumbnails of an app's windows when the pointer rests on its icon.
    pub previews: bool,
    pub preview_delay_ms: u32,
    /// Resting on a thumbnail shows that window itself on screen.
    pub peek: bool,
    pub peek_delay_ms: u32,
    /// Icon theme: empty for none, the name of a folder in `themes`, or a path to a folder.
    pub icon_theme: String,
    /// Tint of the glass as `#RRGGBB`; empty for the theme's own.
    pub color: String,
    /// The outline of the glass.
    pub border: bool,
    /// `#RRGGBB`; empty for the bright highlight that is the default.
    pub border_color: String,
    /// In pixels.
    pub border_width: f32,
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
            folder_click: FolderClick::Stack,
            stack_icon: true,
            previews: true,
            preview_delay_ms: 450,
            peek: true,
            peek_delay_ms: 400,
            icon_theme: String::new(),
            color: String::new(),
            border: true,
            border_color: String::new(),
            border_width: 1.25,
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
    /// Tint of the glass as `#RRGGBB`; empty for the theme's own.
    pub color: String,
    /// Tray icons wait behind an arrow button instead of crowding the bar.
    pub tray_overflow: bool,
    /// Clicking the top right corner of the screen closes the maximized active window.
    pub close_corner: bool,
    /// The song that is playing, in the bar.
    pub now_playing: bool,
    /// Executable names whose tray icons stay on the bar even then.
    pub pinned_tray: Vec<String>,
    /// Executable names whose tray icons are not shown at all.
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
            color: String::new(),
            tray_overflow: true,
            close_corner: true,
            now_playing: true,
            pinned_tray: Vec::new(),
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

/// What a corner of the screen does when the pointer rests in it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerAction {
    #[default]
    None,
    /// Windows' Task View, as Win+Tab.
    TaskView,
    /// Show or hide the desktop, as Win+D.
    Desktop,
    Launchpad,
    Spotlight,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HotCorners {
    pub top_left: CornerAction,
    pub top_right: CornerAction,
    pub bottom_left: CornerAction,
    pub bottom_right: CornerAction,
    /// How long the pointer must rest in the corner.
    pub delay_ms: u32,
}

impl Default for HotCorners {
    fn default() -> Self {
        Self {
            top_left: CornerAction::None,
            top_right: CornerAction::None,
            bottom_left: CornerAction::None,
            bottom_right: CornerAction::None,
            delay_ms: 300,
        }
    }
}

impl HotCorners {
    /// Whether any corner does something, so that the pointer has to be watched at all.
    pub fn any(&self) -> bool {
        [
            self.top_left,
            self.top_right,
            self.bottom_left,
            self.bottom_right,
        ]
        .iter()
        .any(|&a| a != CornerAction::None)
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Spotlight {
    pub enabled: bool,
    /// Global shortcut such as `alt+space`; empty for none.
    pub hotkey: String,
    /// Also find files and folders by name.
    pub files: bool,
    /// Folders searched besides Desktop, Documents, Downloads, Pictures, Videos and Music.
    pub folders: Vec<String>,
}

impl Default for Spotlight {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: "alt+space".into(),
            files: true,
            folders: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Clipboard {
    /// Remember what is copied, to paste it again.
    pub enabled: bool,
    /// Global shortcut that opens the history; empty for none.
    pub hotkey: String,
    /// How many copies are remembered.
    pub max_items: usize,
}

impl Default for Clipboard {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: "ctrl+alt+v".into(),
            max_items: 30,
        }
    }
}

/// The menu bar takes the colour of the window under it when its `color` is `window`.
pub fn follows_window(color: &str) -> bool {
    color.trim().eq_ignore_ascii_case("window")
}

/// `#RRGGBB` (the `#` is optional) as red, green and blue.
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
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
    let blur = &mut config.appearance.blur;
    *blur = if blur.is_finite() {
        blur.clamp(0.0, 1.0)
    } else {
        Appearance::default().blur
    };
    dock.icon_size = fix(dock.icon_size, 32.0, 96.0, Dock::default().icon_size);
    dock.magnified_size = fix(dock.magnified_size, dock.icon_size, 128.0, dock.icon_size);
    config.menubar.height = fix(config.menubar.height, 22.0, 44.0, MenuBar::default().height);
    config.dock.preview_delay_ms = config.dock.preview_delay_ms.clamp(100, 3000);
    config.dock.peek_delay_ms = config.dock.peek_delay_ms.clamp(0, 3000);
    config.dock.border_width = fix(
        config.dock.border_width,
        0.5,
        4.0,
        Dock::default().border_width,
    );
    for (key, color) in [
        ("dock.color", &config.dock.color),
        ("dock.border_color", &config.dock.border_color),
        ("menubar.color", &config.menubar.color),
    ] {
        if !color.trim().is_empty()
            && !(key == "menubar.color" && follows_window(color))
            && parse_color(color).is_none()
        {
            return Err(format!("{key} must look like \"#1E64E6\", not {color:?}"));
        }
    }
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
    fn colors_are_hex_or_empty() {
        assert_eq!(parse_color("#1E64E6"), Some([0x1E, 0x64, 0xE6]));
        assert_eq!(parse_color("  ff0000 "), Some([255, 0, 0]));
        for bad in ["", "#12345", "#1234567", "red", "#+12345", "#12345g"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
        let dock = parse("[dock]\ncolor = \"#7A3CCB\"").unwrap().dock;
        assert_eq!(dock.color, "#7A3CCB");
        assert!(parse("[menubar]\ncolor = \"blue\"").is_err());
        assert!(parse("[dock]\ncolor = \"\"").is_ok());
        // Only the menu bar can follow the window under it.
        assert!(parse("[menubar]\ncolor = \"Window\"").is_ok());
        assert!(parse("[dock]\ncolor = \"window\"").is_err());
        assert!(parse("[dock]\nborder_color = \"nope\"").is_err());
        let width = |text: &str| parse(text).unwrap().dock.border_width;
        assert_eq!(width("[dock]\nborder_width = 0.0"), 0.5);
        assert_eq!(width("[dock]\nborder_width = 99.0"), 4.0);
    }

    #[test]
    fn the_bar_shows_what_is_playing_unless_told_otherwise() {
        assert!(parse("").unwrap().menubar.now_playing);
        assert!(
            !parse(
                "[menubar]
now_playing = false"
            )
            .unwrap()
            .menubar
            .now_playing
        );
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

    #[test]
    fn displays_default_to_the_primary_monitor_only() {
        assert_eq!(parse("").unwrap().general.displays, Displays::Primary);
        assert_eq!(
            parse("[general]\ndisplays = \"all\"")
                .unwrap()
                .general
                .displays,
            Displays::All
        );
        assert!(parse("[general]\ndisplays = \"some\"").is_err());
    }

    #[test]
    fn a_folder_shows_a_pile_of_its_newest_files_unless_told_otherwise() {
        assert!(parse("").unwrap().dock.stack_icon);
        assert!(
            !parse(
                "[dock]
stack_icon = false"
            )
            .unwrap()
            .dock
            .stack_icon
        );
        assert!(
            parse(
                "[dock]
stack_icon = 1"
            )
            .is_err()
        );
    }

    #[test]
    fn a_folder_opens_as_a_stack_unless_told_otherwise() {
        assert_eq!(parse("").unwrap().dock.folder_click, FolderClick::Stack);
        let explorer = parse(
            "[dock]
folder_click = \"explorer\"",
        )
        .unwrap();
        assert_eq!(explorer.dock.folder_click, FolderClick::Explorer);
        assert!(
            parse(
                "[dock]
folder_click = \"fan\""
            )
            .is_err()
        );
    }

    #[test]
    fn hot_corners_do_nothing_until_set() {
        let corners = parse("").unwrap().hotcorners;
        assert!(!corners.any());
        assert_eq!(corners.delay_ms, 300);
        assert_eq!(corners.top_left, CornerAction::None);
    }

    #[test]
    fn a_corner_takes_any_of_the_actions() {
        let corners = parse(
            "[hotcorners]\ntop_left = \"launchpad\"\ntop_right = \"task_view\"\n\
             bottom_left = \"desktop\"\nbottom_right = \"spotlight\"\ndelay_ms = 150",
        )
        .unwrap()
        .hotcorners;
        assert_eq!(corners.top_left, CornerAction::Launchpad);
        assert_eq!(corners.top_right, CornerAction::TaskView);
        assert_eq!(corners.bottom_left, CornerAction::Desktop);
        assert_eq!(corners.bottom_right, CornerAction::Spotlight);
        assert_eq!(corners.delay_ms, 150);
        assert!(corners.any());
        // One is enough to need watching.
        assert!(
            parse("[hotcorners]\nbottom_right = \"desktop\"")
                .unwrap()
                .hotcorners
                .any()
        );
    }

    #[test]
    fn an_unknown_corner_action_is_an_error() {
        assert!(parse("[hotcorners]\ntop_left = \"sleep\"").is_err());
        assert!(parse("[hotcorners]\ncenter = \"desktop\"").is_err());
    }

    #[test]
    fn spotlight_finds_files_in_the_usual_folders_unless_told_otherwise() {
        let spotlight = parse("").unwrap().spotlight;
        assert!(spotlight.files);
        assert!(spotlight.folders.is_empty());
        let custom = parse("[spotlight]\nfiles = false\nfolders = ['D:\\Work']").unwrap();
        assert!(!custom.spotlight.files);
        assert_eq!(custom.spotlight.folders, ["D:\\Work"]);
    }

    #[test]
    fn the_clipboard_history_is_on_with_thirty_items_unless_told_otherwise() {
        let clipboard = parse("").unwrap().clipboard;
        assert!(clipboard.enabled);
        assert_eq!(clipboard.hotkey, "ctrl+alt+v");
        assert_eq!(clipboard.max_items, 30);
        let off = parse(
            "[clipboard]
enabled = false
hotkey = \"\"
max_items = 10",
        )
        .unwrap();
        assert!(!off.clipboard.enabled);
        assert_eq!(off.clipboard.max_items, 10);
        assert!(
            parse(
                "[clipboard]
nope = 1"
            )
            .is_err()
        );
    }

    #[test]
    fn spotlight_is_on_and_answers_to_alt_space() {
        let spotlight = parse("").unwrap().spotlight;
        assert!(spotlight.enabled);
        assert_eq!(spotlight.hotkey, "alt+space");
        let off = parse("[spotlight]\nenabled = false\nhotkey = \"\"")
            .unwrap()
            .spotlight;
        assert!(!off.enabled && off.hotkey.is_empty());
        assert!(parse("[spotlight]\nnope = 1").is_err());
    }
}
