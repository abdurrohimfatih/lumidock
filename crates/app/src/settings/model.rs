//! What the settings window offers, and how a choice is written into `config.toml`
//! without disturbing the user's comments. Pure.

use common::config::{
    self, AutoHide, Config, CornerAction, Displays, FolderClick, MinimizeEffect, ThemeMode,
};
use toml_edit::{DocumentMut, Item, Table, value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Dock,
    MenuBar,
    Windows,
    Glass,
    Corners,
}

pub const PAGES: [(Page, &str); 6] = [
    (Page::General, "General"),
    (Page::Dock, "Dock"),
    (Page::MenuBar, "Menu Bar"),
    (Page::Windows, "Windows"),
    (Page::Glass, "Glass"),
    (Page::Corners, "Hot Corners"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// Not in `config.toml`: a scheduled task.
    Autostart,
    HideTaskbar,
    Displays,
    Spotlight,
    SpotlightFiles,
    Theme,
    TransparencyEnabled,
    Transparency,
    BlurEnabled,
    Blur,
    DockColor,
    MenuBarColor,
    DockBorder,
    BorderColor,
    BorderWidth,
    IconSize,
    Magnification,
    MagnifiedSize,
    AutoHide,
    IconMask,
    ShowTrash,
    FolderClick,
    StackIcon,
    Badges,
    NowPlaying,
    Spaces,
    Previews,
    Peek,
    IconTheme,
    LaunchpadInDock,
    MenuBarEnabled,
    BatteryPercent,
    ShowSearch,
    TrayOverflow,
    CloseCorner,
    MinimizeEffect,
    MinimizeMs,
    ShowDesktopGenie,
    CenterNew,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    CornerDelay,
}

impl Setting {
    /// Table and key in `config.toml`.
    fn place(self) -> Option<(&'static str, &'static str)> {
        Some(match self {
            Setting::Autostart => return None,
            Setting::HideTaskbar => ("general", "hide_taskbar"),
            Setting::Displays => ("general", "displays"),
            Setting::Spotlight => ("spotlight", "enabled"),
            Setting::SpotlightFiles => ("spotlight", "files"),
            Setting::Theme => ("appearance", "theme"),
            Setting::TransparencyEnabled => ("appearance", "transparency_enabled"),
            Setting::Transparency => ("appearance", "transparency"),
            Setting::BlurEnabled => ("appearance", "blur_enabled"),
            Setting::Blur => ("appearance", "blur"),
            Setting::DockColor => ("dock", "color"),
            Setting::MenuBarColor => ("menubar", "color"),
            Setting::DockBorder => ("dock", "border"),
            Setting::BorderColor => ("dock", "border_color"),
            Setting::BorderWidth => ("dock", "border_width"),
            Setting::IconSize => ("dock", "icon_size"),
            Setting::Magnification => ("dock", "magnification"),
            Setting::MagnifiedSize => ("dock", "magnified_size"),
            Setting::AutoHide => ("dock", "auto_hide"),
            Setting::IconMask => ("dock", "icon_mask"),
            Setting::ShowTrash => ("dock", "show_trash"),
            Setting::FolderClick => ("dock", "folder_click"),
            Setting::StackIcon => ("dock", "stack_icon"),
            Setting::Badges => ("dock", "badges"),
            Setting::Previews => ("dock", "previews"),
            Setting::Peek => ("dock", "peek"),
            Setting::IconTheme => ("dock", "icon_theme"),
            Setting::LaunchpadInDock => ("launchpad", "show_in_dock"),
            Setting::MenuBarEnabled => ("menubar", "enabled"),
            Setting::BatteryPercent => ("menubar", "battery_percent"),
            Setting::ShowSearch => ("menubar", "show_search"),
            Setting::TrayOverflow => ("menubar", "tray_overflow"),
            Setting::CloseCorner => ("menubar", "close_corner"),
            Setting::NowPlaying => ("menubar", "now_playing"),
            Setting::Spaces => ("menubar", "spaces"),
            Setting::MinimizeEffect => ("windows", "minimize_effect"),
            Setting::MinimizeMs => ("windows", "minimize_ms"),
            Setting::ShowDesktopGenie => ("windows", "animate_show_desktop"),
            Setting::CenterNew => ("windows", "center_new"),
            Setting::TopLeft => ("hotcorners", "top_left"),
            Setting::TopRight => ("hotcorners", "top_right"),
            Setting::BottomLeft => ("hotcorners", "bottom_left"),
            Setting::BottomRight => ("hotcorners", "bottom_right"),
            Setting::CornerDelay => ("hotcorners", "delay_ms"),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    Bool(bool),
    Text(&'static str),
    Number(f32),
}

/// Label and the text written to the file.
pub type Options = &'static [(&'static str, &'static str)];

const THEMES: Options = &[("Auto", "auto"), ("Light", "light"), ("Dark", "dark")];
const FOLDER_CLICKS: Options = &[("Stack", "stack"), ("Explorer", "explorer")];
const HIDE: Options = &[("Never", "never"), ("Smart", "smart"), ("Always", "always")];
const DISPLAYS: Options = &[("Primary only", "primary"), ("All displays", "all")];
/// Themes that fit in the segments; any other can be written in `config.toml`.
const SHOWN_THEMES: usize = 3;
/// Letters of a theme's name that fit in a segment.
const THEME_LABEL: usize = 7;

/// "Off", then the first themes. The text is leaked, but only when the set of themes
/// changes, which is rare; the rows are asked for far more often than that.
fn icon_theme_options(themes: &[String]) -> Options {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(Vec<String>, Options)>> = Mutex::new(None);
    let shown: Vec<String> = themes.iter().take(SHOWN_THEMES).cloned().collect();
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((names, options)) = cache.as_ref()
        && *names == shown
    {
        return options;
    }
    let mut options: Vec<(&'static str, &'static str)> = vec![("Off", "")];
    for name in &shown {
        let label = if name.chars().count() > THEME_LABEL {
            let cut: String = name.chars().take(THEME_LABEL).collect();
            format!("{}…", cut.trim_end())
        } else {
            name.clone()
        };
        options.push((
            Box::leak(label.into_boxed_str()),
            Box::leak(name.clone().into_boxed_str()),
        ));
    }
    let options: Options = Box::leak(options.into_boxed_slice());
    *cache = Some((shown, options));
    options
}
/// Glass tints. Any other `#RRGGBB` can be written in `config.toml`.
const COLORS: Options = &[
    ("Default", ""),
    ("Blue", "#1E64E6"),
    ("Purple", "#7A3CCB"),
    ("Pink", "#D9467A"),
    ("Green", "#2E9E5B"),
];
/// The menu bar can also take the colour of the window under it.
const MENU_BAR_COLORS: Options = &[
    ("Default", ""),
    ("Blue", "#1E64E6"),
    ("Purple", "#7A3CCB"),
    ("Green", "#2E9E5B"),
    ("Window", "window"),
];
const BORDER_COLORS: Options = &[
    ("Default", ""),
    ("White", "#FFFFFF"),
    ("Black", "#000000"),
    ("Blue", "#1E64E6"),
    ("Pink", "#D9467A"),
];
/// What a corner of the screen can do.
const CORNER_ACTIONS: Options = &[
    ("None", "none"),
    ("Task View", "task_view"),
    ("Desktop", "desktop"),
    ("Launchpad", "launchpad"),
    ("Spotlight", "spotlight"),
];

const EFFECTS: Options = &[
    ("Genie", "genie"),
    ("Scale", "scale"),
    ("Windows", "system"),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

impl Range {
    /// The value at `at` (0 to 1) along the track, on a step.
    pub fn value(self, at: f32) -> f32 {
        let raw = self.min + at.clamp(0.0, 1.0) * (self.max - self.min);
        let stepped = self.min + ((raw - self.min) / self.step).round() * self.step;
        // Steps such as 0.05 are not exact in binary.
        ((stepped * 1000.0).round() / 1000.0).clamp(self.min, self.max)
    }

    pub fn fraction(self, value: f32) -> f32 {
        ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Control {
    Toggle(bool),
    Segments {
        options: Options,
        chosen: usize,
    },
    Slider {
        value: f32,
        range: Range,
        unit: &'static str,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Row {
    pub setting: Setting,
    pub label: &'static str,
    pub note: &'static str,
    pub control: Control,
}

fn row(setting: Setting, label: &'static str, note: &'static str, control: Control) -> Row {
    Row {
        setting,
        label,
        note,
        control,
    }
}

fn slider(value: f32, min: f32, max: f32, step: f32, unit: &'static str) -> Control {
    Control::Slider {
        value,
        range: Range { min, max, step },
        unit,
    }
}

fn corner_action(action: CornerAction) -> &'static str {
    match action {
        CornerAction::None => "none",
        CornerAction::TaskView => "task_view",
        CornerAction::Desktop => "desktop",
        CornerAction::Launchpad => "launchpad",
        CornerAction::Spotlight => "spotlight",
    }
}

fn segments(options: Options, current: &str) -> Control {
    Control::Segments {
        options,
        chosen: options
            .iter()
            .position(|o| o.1.eq_ignore_ascii_case(current))
            .unwrap_or(0),
    }
}

/// `themes` are the names of the icon themes the user has.
pub fn rows(page: Page, config: &Config, autostart: bool, themes: &[String]) -> Vec<Row> {
    use Control::Toggle;
    match page {
        Page::General => vec![
            row(
                Setting::Autostart,
                "Start with Windows",
                "Through Task Scheduler",
                Toggle(autostart),
            ),
            row(
                Setting::HideTaskbar,
                "Hide the Windows taskbar",
                "While lumidock is running",
                Toggle(config.general.hide_taskbar),
            ),
            row(
                Setting::Displays,
                "Dock on",
                "Which monitors get a Dock",
                segments(
                    DISPLAYS,
                    match config.general.displays {
                        Displays::Primary => "primary",
                        Displays::All => "all",
                    },
                ),
            ),
            row(
                Setting::Spotlight,
                "Spotlight",
                "Apps, sums, units, commands",
                Toggle(config.spotlight.enabled),
            ),
            row(
                Setting::Theme,
                "Theme",
                "",
                segments(
                    THEMES,
                    match config.appearance.theme {
                        ThemeMode::Auto => "auto",
                        ThemeMode::Light => "light",
                        ThemeMode::Dark => "dark",
                    },
                ),
            ),
            row(
                Setting::SpotlightFiles,
                "Spotlight files",
                "Also find files and folders",
                Toggle(config.spotlight.files),
            ),
        ],
        Page::Dock => vec![
            row(
                Setting::IconSize,
                "Icon size",
                "",
                slider(config.dock.icon_size, 32.0, 96.0, 4.0, " px"),
            ),
            row(
                Setting::Magnification,
                "Magnification",
                "Icons grow under the pointer",
                Toggle(config.dock.magnification),
            ),
            row(
                Setting::MagnifiedSize,
                "Magnified size",
                "",
                slider(config.dock.magnified_size, 32.0, 128.0, 4.0, " px"),
            ),
            row(
                Setting::AutoHide,
                "Auto-hide",
                "Smart: when a window covers it",
                segments(
                    HIDE,
                    match config.dock.auto_hide {
                        AutoHide::Never => "never",
                        AutoHide::Smart => "smart",
                        AutoHide::Always => "always",
                    },
                ),
            ),
            row(
                Setting::IconMask,
                "Uniform icon shape",
                "",
                Toggle(config.dock.icon_mask),
            ),
            row(
                Setting::ShowTrash,
                "Show Recycle Bin",
                "",
                Toggle(config.dock.show_trash),
            ),
            row(
                Setting::FolderClick,
                "Folder click",
                "A folder in the Dock opens as",
                segments(
                    FOLDER_CLICKS,
                    match config.dock.folder_click {
                        FolderClick::Stack => "stack",
                        FolderClick::Explorer => "explorer",
                    },
                ),
            ),
            row(
                Setting::LaunchpadInDock,
                "Show Launchpad",
                "",
                Toggle(config.launchpad.show_in_dock),
            ),
            row(
                Setting::Previews,
                "Window previews",
                "When the pointer rests on an icon",
                Toggle(config.dock.previews),
            ),
            row(
                Setting::Peek,
                "Peek",
                "Hover a preview to see it",
                Toggle(config.dock.peek),
            ),
            row(
                Setting::IconTheme,
                "Icon theme",
                "Folders in the themes folder",
                segments(icon_theme_options(themes), config.dock.icon_theme.trim()),
            ),
            row(
                Setting::StackIcon,
                "Stack icon",
                "A folder shows its newest files",
                Toggle(config.dock.stack_icon),
            ),
        ],
        Page::MenuBar => vec![
            row(
                Setting::MenuBarEnabled,
                "Show menu bar",
                "",
                Toggle(config.menubar.enabled),
            ),
            row(
                Setting::BatteryPercent,
                "Battery percentage",
                "",
                Toggle(config.menubar.battery_percent),
            ),
            row(
                Setting::ShowSearch,
                "Search button",
                "",
                Toggle(config.menubar.show_search),
            ),
            row(
                Setting::TrayOverflow,
                "Group tray icons",
                "Keep them behind the arrow button",
                Toggle(config.menubar.tray_overflow),
            ),
            row(
                Setting::CloseCorner,
                "Close from corner",
                "Click the top right corner to close the maximized window",
                Toggle(config.menubar.close_corner),
            ),
            row(
                Setting::NowPlaying,
                "Now playing",
                "Show the song that is playing",
                Toggle(config.menubar.now_playing),
            ),
            row(
                Setting::Spaces,
                "Desktops",
                "Show the virtual desktop that is showing",
                Toggle(config.menubar.spaces),
            ),
        ],
        Page::Glass => vec![
            row(
                Setting::TransparencyEnabled,
                "Transparent glass",
                "Off: solid glass",
                Toggle(config.appearance.transparency_enabled),
            ),
            row(
                Setting::Transparency,
                "Color transparency",
                "Of the glass background",
                slider(config.appearance.transparency, 0.0, 1.0, 0.05, ""),
            ),
            row(
                Setting::BlurEnabled,
                "Blur",
                "Off: the desktop shows sharp",
                Toggle(config.appearance.blur_enabled),
            ),
            row(
                Setting::Blur,
                "Blur amount",
                "On top of the Windows blur",
                slider(config.appearance.blur, 0.0, 1.0, 0.05, ""),
            ),
            row(
                Setting::DockColor,
                "Dock color",
                "Other colors: color in config.toml",
                segments(COLORS, config.dock.color.trim()),
            ),
            row(
                Setting::MenuBarColor,
                "Menu bar color",
                "Window: the color of the active window",
                segments(MENU_BAR_COLORS, config.menubar.color.trim()),
            ),
            row(
                Setting::DockBorder,
                "Dock outline",
                "",
                Toggle(config.dock.border),
            ),
            row(
                Setting::BorderColor,
                "Outline color",
                "Other colors: border_color in config.toml",
                segments(BORDER_COLORS, config.dock.border_color.trim()),
            ),
            row(
                Setting::BorderWidth,
                "Outline thickness",
                "",
                slider(config.dock.border_width, 0.5, 4.0, 0.25, " px"),
            ),
        ],
        Page::Corners => {
            let corners = &config.hotcorners;
            let corner = |setting, label, action| {
                row(
                    setting,
                    label,
                    "",
                    segments(CORNER_ACTIONS, corner_action(action)),
                )
            };
            vec![
                corner(Setting::TopLeft, "Top left", corners.top_left),
                corner(Setting::TopRight, "Top right", corners.top_right),
                corner(Setting::BottomLeft, "Bottom left", corners.bottom_left),
                corner(Setting::BottomRight, "Bottom right", corners.bottom_right),
                row(
                    Setting::CornerDelay,
                    "Delay",
                    "How long the pointer rests there",
                    slider(corners.delay_ms as f32, 100.0, 1000.0, 50.0, " ms"),
                ),
            ]
        }
        Page::Windows => vec![
            row(
                Setting::MinimizeEffect,
                "Minimize animation",
                "Windows: no DLL",
                segments(
                    EFFECTS,
                    match config.windows.minimize_effect {
                        MinimizeEffect::Genie => "genie",
                        MinimizeEffect::Scale => "scale",
                        MinimizeEffect::System => "system",
                    },
                ),
            ),
            row(
                Setting::MinimizeMs,
                "Animation length",
                "",
                slider(
                    config.windows.minimize_ms as f32,
                    150.0,
                    1000.0,
                    10.0,
                    " ms",
                ),
            ),
            row(
                Setting::ShowDesktopGenie,
                "Animate Win+D",
                "Installs a keyboard watch",
                Toggle(config.windows.animate_show_desktop),
            ),
            row(
                Setting::CenterNew,
                "Center new windows",
                "Opened apps appear in the middle of the screen",
                Toggle(config.windows.center_new),
            ),
            row(
                Setting::Badges,
                "Badges in the Dock",
                "A red dot on an app whose window asks for attention",
                Toggle(config.dock.badges),
            ),
        ],
    }
}

/// `text` with `setting` set to `new`, comments and layout kept. The result is checked,
/// so that a file this program cannot read is never written.
pub fn write(text: &str, setting: Setting, new: Value) -> Result<String, String> {
    let (section, key) = setting.place().ok_or("not a file setting")?;
    // Notepad may prepend a byte order mark.
    let mut document: DocumentMut = text
        .trim_start_matches('\u{feff}')
        .parse()
        .map_err(|e: toml_edit::TomlError| e.to_string())?;
    let table = document
        .entry(section)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| format!("[{section}] is not a section"))?;
    let mut item = match new {
        Value::Bool(b) => value(b),
        Value::Text(t) => value(t),
        // Whole numbers stay whole: some keys accept nothing else.
        Value::Number(n)
            if n.fract() == 0.0
                && !matches!(
                    setting,
                    Setting::Transparency | Setting::Blur | Setting::BorderWidth
                ) =>
        {
            value(n as i64)
        }
        Value::Number(n) => value((f64::from(n) * 1000.0).round() / 1000.0),
    };
    // A comment after the old value stays after the new one.
    if let (Some(old), Some(new)) = (table.get(key).and_then(Item::as_value), item.as_value_mut()) {
        *new.decor_mut() = old.decor().clone();
    }
    table[key] = item;
    let result = document.to_string();
    config::parse(&result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writing_keeps_comments_and_creates_missing_sections() {
        let text = "# catatan saya\n[general]\nhide_taskbar = true # penting\n";
        let out = write(text, Setting::HideTaskbar, Value::Bool(false)).unwrap();
        assert!(out.contains("# catatan saya"));
        assert!(out.contains("hide_taskbar = false # penting"));
        let out = write(&out, Setting::IconSize, Value::Number(64.0)).unwrap();
        assert!(out.contains("[dock]") && out.contains("icon_size = 64"));
        let out = write(&out, Setting::Transparency, Value::Number(1.0)).unwrap();
        assert!(out.contains("transparency = 1.0"));
        let out = write(&out, Setting::AutoHide, Value::Text("always")).unwrap();
        assert_eq!(
            config::parse(&out).unwrap().dock.auto_hide,
            AutoHide::Always
        );
    }

    #[test]
    fn every_row_can_be_written_into_the_template() {
        let config = config::parse(config::TEMPLATE).unwrap();
        for (page, _) in PAGES {
            for row in rows(page, &config, false, &["Sample".to_string()]) {
                if row.setting == Setting::Autostart {
                    continue;
                }
                let new = match row.control {
                    Control::Toggle(on) => Value::Bool(!on),
                    Control::Segments { options, chosen } => {
                        Value::Text(options[(chosen + 1) % options.len()].1)
                    }
                    Control::Slider { range, .. } => Value::Number(range.value(1.0)),
                };
                let out = write(config::TEMPLATE, row.setting, new)
                    .unwrap_or_else(|e| panic!("{:?}: {e}", row.setting));
                assert_ne!(config::parse(&out).unwrap(), config, "{:?}", row.setting);
            }
        }
    }

    #[test]
    fn icon_themes_are_offered_after_off_with_short_labels() {
        let themes: Vec<String> = ["Golden Gate", "Flat", "B", "Fourth"]
            .map(String::from)
            .to_vec();
        let options = icon_theme_options(&themes);
        assert_eq!(options[0], ("Off", ""));
        assert_eq!(options[1], ("Golden…", "Golden Gate"));
        assert_eq!(options[2], ("Flat", "Flat"));
        // Only the first few fit.
        assert_eq!(options.len(), 1 + SHOWN_THEMES);
        assert_eq!(icon_theme_options(&[]), &[("Off", "")]);
    }

    #[test]
    fn a_broken_file_is_left_alone() {
        assert!(write("not toml [", Setting::Peek, Value::Bool(true)).is_err());
        // A typo elsewhere in the file would be refused by the program too.
        assert!(write("[dock]\nicon = 1\n", Setting::Peek, Value::Bool(true)).is_err());
    }

    #[test]
    fn sliders_step_between_their_ends() {
        let range = Range {
            min: 32.0,
            max: 96.0,
            step: 4.0,
        };
        assert_eq!((range.value(-1.0), range.value(2.0)), (32.0, 96.0));
        assert_eq!(range.value(0.5), 64.0);
        assert_eq!(range.fraction(64.0), 0.5);
        let fine = Range {
            min: 0.0,
            max: 1.0,
            step: 0.05,
        };
        assert_eq!(fine.value(0.52), 0.5);
    }
}
