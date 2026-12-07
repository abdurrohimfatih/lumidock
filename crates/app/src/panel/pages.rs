//! What each page of the control center shows, given the state of the machine. Pure.

use system::audio::{Output, Volume};
use system::display::Projection;
use system::media::{Media, MediaCommand};
use system::power::Battery;
use system::wifi::WifiError;
use system::worker::{Bluetooth, Wifi};

use ui::symbol::Symbol;

use super::widgets::{Round, SliderId, Tile, Widget};

pub mod glyph {
    use ui::symbol::Symbol;

    pub const WIFI: Symbol = Symbol::Wifi(3);
    pub const BLUETOOTH: Symbol = Symbol::Bluetooth;
    pub const AIRPLANE: Symbol = Symbol::Airplane;
    pub const NIGHT: Symbol = Symbol::NightLight;
    pub const FOCUS: Symbol = Symbol::Moon;
    pub const DARK: Symbol = Symbol::DarkMode;
    pub const SUN: Symbol = Symbol::Sun;
    pub const VOLUME: Symbol = Symbol::Volume(3);
    pub const MUTE: Symbol = Symbol::Muted;
    pub const DISPLAY: Symbol = Symbol::Display;
    pub const SETTINGS: Symbol = Symbol::Gear;
    pub const LOCK: Symbol = Symbol::Lock;
    pub const PREVIOUS: Symbol = Symbol::Previous;
    pub const PLAY: Symbol = Symbol::Play;
    pub const PAUSE: Symbol = Symbol::Pause;
    pub const NEXT: Symbol = Symbol::Next;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Overview,
    Wifi,
    Bluetooth,
    Sound,
    Battery,
    Display,
    /// The song that is playing, with its buttons; what the bar opens on a click.
    Media,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Page(Page),
    /// Open a Windows settings page (or other shell target).
    Settings(&'static str),
    WifiRadio(bool),
    BluetoothRadio(bool),
    DarkMode(bool),
    Mute,
    Output(String),
    Connect(String),
    Disconnect,
    Media(MediaCommand),
    Project(Projection),
    Lock,
}

/// Everything the pages show. `None` means not (yet) known or not available.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub volume: Option<Volume>,
    pub outputs: Vec<Output>,
    pub brightness: Option<u8>,
    pub wifi: Option<Wifi>,
    pub bluetooth: Option<Bluetooth>,
    pub media: Option<Media>,
    pub battery: Option<Battery>,
    /// Seconds of battery left, when Windows can estimate it.
    pub remaining: Option<u32>,
    pub dark: bool,
    /// Replace names of networks and devices, for screenshots.
    pub redact: bool,
}

const WIFI_SETTINGS: &str = "ms-settings:network-wifi";
/// Windows' own flyout, which can ask for a password.
const WIFI_FLYOUT: &str = "ms-availablenetworks:";
const LOCATION_SETTINGS: &str = "ms-settings:privacy-location";
const BLUETOOTH_SETTINGS: &str = "ms-settings:bluetooth";

impl Snapshot {
    fn name(&self, kind: &str, index: usize, real: &str) -> String {
        if self.redact {
            format!("{kind} {}", index + 1)
        } else {
            real.to_string()
        }
    }

    fn connected_network(&self) -> Option<String> {
        let networks = self.wifi.as_ref()?.networks.as_ref().ok()?;
        let found = networks.iter().find(|n| n.connected)?;
        Some(self.name("Network", 0, &found.name))
    }
}

fn row(label: impl Into<String>, detail: impl Into<String>, action: Action) -> Widget<Action> {
    Widget::Row {
        label: label.into(),
        detail: detail.into(),
        checked: false,
        marks: Vec::new(),
        badge: None,
        action: Some(action),
    }
}

/// `widget`, a row, with a round picture before its label.
fn badged(mut widget: Widget<Action>, symbol: Symbol) -> Widget<Action> {
    if let Widget::Row { badge, .. } = &mut widget {
        *badge = Some(symbol);
    }
    widget
}

fn info(label: impl Into<String>, detail: impl Into<String>) -> Widget<Action> {
    Widget::Row {
        label: label.into(),
        detail: detail.into(),
        checked: false,
        marks: Vec::new(),
        badge: None,
        action: None,
    }
}

fn title(text: &str, switch: Option<(bool, Action)>) -> Widget<Action> {
    Widget::Title {
        text: text.into(),
        switch,
    }
}

/// The song and its buttons, if something is playing.
fn media_widget(state: &Snapshot) -> Option<Widget<Action>> {
    let media = state.media.as_ref()?;
    let title = if media.title.is_empty() {
        "Media".to_string()
    } else {
        state.name("Song", 0, &media.title)
    };
    Some(Widget::Media {
        title,
        artist: state.name("Artist", 0, &media.artist),
        playing: media.playing,
        previous: Action::Media(MediaCommand::Previous),
        toggle: Action::Media(MediaCommand::PlayPause),
        next: Action::Media(MediaCommand::Next),
    })
}

fn volume_slider(volume: Volume, open: Option<Action>) -> Widget<Action> {
    Widget::Slider {
        id: SliderId::Volume,
        title: "Sound",
        glyph: if volume.muted {
            glyph::MUTE
        } else {
            glyph::VOLUME
        },
        value: if volume.muted { 0.0 } else { volume.level },
        open,
    }
}

fn brightness_slider(percent: u8) -> Widget<Action> {
    Widget::Slider {
        id: SliderId::Brightness,
        title: "Display",
        glyph: glyph::SUN,
        value: f32::from(percent) / 100.0,
        open: Some(Action::Page(Page::Display)),
    }
}

fn overview(state: &Snapshot) -> Vec<Widget<Action>> {
    let wifi_on = state.wifi.as_ref().and_then(|w| w.on);
    let wifi_text = match (wifi_on, state.connected_network()) {
        (Some(false), _) => "Off".to_string(),
        (_, Some(name)) => name,
        (None, None) if state.wifi.is_none() => "…".to_string(),
        _ => "Not connected".to_string(),
    };
    let bluetooth_on = state.bluetooth.as_ref().and_then(|b| b.on);
    let bluetooth_text = match &state.bluetooth {
        None => "…".to_string(),
        Some(b) if b.on.is_none() => "Unavailable".to_string(),
        Some(b) if b.on == Some(false) => "Off".to_string(),
        Some(b) => match b.devices.iter().filter(|d| d.connected).count() {
            0 => "On".to_string(),
            1 => {
                let device = b.devices.iter().find(|d| d.connected);
                device.map_or_else(String::new, |d| state.name("Device", 0, &d.name))
            }
            n => format!("{n} devices"),
        },
    };
    let tile = |glyph, title: &str, subtitle, on: Option<bool>, radio: fn(bool) -> Action, page| {
        Tile {
            glyph,
            title: title.into(),
            subtitle,
            on: on == Some(true),
            // Until the radio's state is known, the icon only opens the page.
            toggle: on.map_or(Action::Page(page), |on| radio(!on)),
            open: Action::Page(page),
        }
    };
    let mut widgets = vec![
        Widget::Tiles(vec![
            tile(
                glyph::WIFI,
                "Wi-Fi",
                wifi_text,
                wifi_on,
                Action::WifiRadio,
                Page::Wifi,
            ),
            tile(
                glyph::BLUETOOTH,
                "Bluetooth",
                bluetooth_text,
                bluetooth_on,
                Action::BluetoothRadio,
                Page::Bluetooth,
            ),
        ]),
        Widget::Rounds(vec![
            Round {
                glyph: glyph::DARK,
                caption: "Dark",
                on: state.dark,
                action: Action::DarkMode(!state.dark),
            },
            // No programming interface exists for these three.
            Round {
                glyph: glyph::NIGHT,
                caption: "Night light",
                on: false,
                action: Action::Settings("ms-settings:nightlight"),
            },
            Round {
                glyph: glyph::FOCUS,
                caption: "Focus",
                on: false,
                action: Action::Settings("ms-settings:notifications"),
            },
            Round {
                glyph: glyph::AIRPLANE,
                caption: "Airplane",
                on: false,
                action: Action::Settings("ms-settings:network-airplanemode"),
            },
        ]),
    ];
    if let Some(percent) = state.brightness {
        widgets.push(brightness_slider(percent));
    }
    if let Some(volume) = state.volume {
        widgets.push(volume_slider(volume, Some(Action::Page(Page::Sound))));
    }
    widgets.extend(media_widget(state));
    widgets.push(Widget::Rounds(vec![
        Round {
            glyph: glyph::DISPLAY,
            caption: "Display",
            on: false,
            action: Action::Page(Page::Display),
        },
        Round {
            glyph: glyph::LOCK,
            caption: "Lock",
            on: false,
            action: Action::Lock,
        },
        Round {
            glyph: glyph::SETTINGS,
            caption: "Settings",
            on: false,
            action: Action::Settings("ms-settings:"),
        },
    ]));
    widgets
}

fn wifi(state: &Snapshot) -> Vec<Widget<Action>> {
    let Some(wifi) = &state.wifi else {
        return vec![title("Wi-Fi", None), info("Searching for networks…", "")];
    };
    let switch = wifi.on.map(|on| (on, Action::WifiRadio(!on)));
    let mut widgets = vec![title("Wi-Fi", switch)];
    match &wifi.networks {
        _ if wifi.on == Some(false) => widgets.push(info("Wi-Fi is off", "")),
        Err(WifiError::NeedsLocation) => widgets.extend([
            info("Networks need Location access", ""),
            row(
                "Open Location Settings…",
                "",
                Action::Settings(LOCATION_SETTINGS),
            ),
        ]),
        Err(WifiError::NoAdapter) => widgets.push(info("No Wi-Fi adapter", "")),
        Err(WifiError::Failed(code)) => {
            widgets.push(info("Could not read networks", format!("code {code}")))
        }
        Ok(networks) if networks.is_empty() => widgets.push(info("No networks", "")),
        Ok(networks) => {
            for (index, network) in networks.iter().take(10).enumerate() {
                let action = match (&network.profile, network.connected) {
                    (_, true) => Action::Disconnect,
                    (Some(profile), false) => Action::Connect(profile.clone()),
                    (None, false) => Action::Settings(WIFI_FLYOUT),
                };
                let mut marks = Vec::new();
                if network.secured {
                    marks.push(Symbol::Lock);
                }
                marks.push(Symbol::Wifi(match network.signal {
                    75.. => 3,
                    50..=74 => 2,
                    25..=49 => 1,
                    _ => 0,
                }));
                widgets.push(Widget::Row {
                    label: state.name("Network", index, &network.name),
                    detail: String::new(),
                    checked: network.connected,
                    marks,
                    badge: None,
                    action: Some(action),
                });
            }
        }
    }
    widgets.push(Widget::Section(String::new()));
    widgets.push(row("Wi-Fi Settings…", "", Action::Settings(WIFI_SETTINGS)));
    widgets
}

fn bluetooth(state: &Snapshot) -> Vec<Widget<Action>> {
    let Some(bluetooth) = &state.bluetooth else {
        return vec![title("Bluetooth", None), info("Checking…", "")];
    };
    let switch = bluetooth.on.map(|on| (on, Action::BluetoothRadio(!on)));
    let mut widgets = vec![title("Bluetooth", switch)];
    match bluetooth.on {
        None => widgets.push(info("No Bluetooth", "")),
        Some(false) => widgets.push(info("Bluetooth is off", "")),
        Some(true) if bluetooth.devices.is_empty() => widgets.push(info("No paired devices", "")),
        Some(true) => {
            for (index, device) in bluetooth.devices.iter().take(10).enumerate() {
                // Windows offers no way to connect them; its settings page does.
                widgets.push(Widget::Row {
                    label: state.name("Device", index, &device.name),
                    detail: if device.connected { "Connected" } else { "" }.into(),
                    checked: device.connected,
                    marks: Vec::new(),
                    badge: Some(Symbol::Bluetooth),
                    action: Some(Action::Settings(BLUETOOTH_SETTINGS)),
                });
            }
        }
    }
    widgets.push(Widget::Section(String::new()));
    widgets.push(row(
        "Bluetooth Settings…",
        "",
        Action::Settings(BLUETOOTH_SETTINGS),
    ));
    widgets
}

fn sound(state: &Snapshot) -> Vec<Widget<Action>> {
    let mut widgets = vec![title("Sound", None)];
    match state.volume {
        Some(volume) => {
            widgets.push(volume_slider(volume, None));
            widgets.push(Widget::Row {
                label: if volume.muted { "Unmute" } else { "Mute" }.into(),
                detail: String::new(),
                checked: false,
                marks: Vec::new(),
                badge: Some(if volume.muted {
                    Symbol::Volume(3)
                } else {
                    Symbol::Muted
                }),
                action: Some(Action::Mute),
            });
        }
        None => widgets.push(info("No output device", "")),
    }
    if !state.outputs.is_empty() {
        widgets.push(Widget::Section("Output".into()));
        widgets.extend(
            state
                .outputs
                .iter()
                .enumerate()
                .map(|(index, output)| Widget::Row {
                    label: state.name("Output", index, &output.name),
                    detail: String::new(),
                    checked: output.current,
                    marks: Vec::new(),
                    badge: Some(Symbol::Volume(3)),
                    action: Some(Action::Output(output.id.clone())),
                }),
        );
    }
    widgets.push(Widget::Section(String::new()));
    widgets.push(row(
        "Sound Settings…",
        "",
        Action::Settings("ms-settings:sound"),
    ));
    widgets
}

/// "1 hr 25 min"
pub fn duration_text(seconds: u32) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} hr {m} min"),
    }
}

fn battery(state: &Snapshot) -> Vec<Widget<Action>> {
    let mut widgets = vec![title("Battery", None)];
    match state.battery {
        Some(battery) => {
            let source = match (battery.plugged_in, battery.charging) {
                (true, true) => "Charging",
                (true, false) => "Power adapter",
                (false, _) => "Battery",
            };
            widgets.push(badged(
                info("Charge", format!("{}%", battery.percent)),
                Symbol::Battery(battery.percent, battery.charging),
            ));
            widgets.push(badged(info("Power source", source), Symbol::Bolt));
            if let Some(seconds) = state.remaining.filter(|_| !battery.plugged_in) {
                widgets.push(badged(
                    info("Time remaining", duration_text(seconds)),
                    Symbol::Clock,
                ));
            }
        }
        None => widgets.push(info("This PC has no battery", "")),
    }
    widgets.push(Widget::Section(String::new()));
    widgets.push(row(
        "Power & Battery Settings…",
        "",
        Action::Settings("ms-settings:powersleep"),
    ));
    widgets
}

fn display(state: &Snapshot) -> Vec<Widget<Action>> {
    let mut widgets = vec![title("Display", None)];
    if let Some(percent) = state.brightness {
        let mut slider = brightness_slider(percent);
        if let Widget::Slider { open, .. } = &mut slider {
            *open = None;
        }
        widgets.push(slider);
    }
    widgets.push(Widget::Section("Project".into()));
    let projection = |label: &str, symbol, mode| {
        let mut widget = row(label, "", Action::Project(mode));
        if let Widget::Row { badge, .. } = &mut widget {
            *badge = Some(symbol);
        }
        widget
    };
    widgets.extend([
        projection("PC screen only", Symbol::Display, Projection::ThisScreen),
        projection("Duplicate", Symbol::DisplayDuplicate, Projection::Duplicate),
        projection("Extend", Symbol::DisplayExtend, Projection::Extend),
        projection(
            "Second screen only",
            Symbol::DisplayOn,
            Projection::OtherScreen,
        ),
    ]);
    widgets.push(Widget::Section(String::new()));
    widgets.push(row(
        "Display Settings…",
        "",
        Action::Settings("ms-settings:display"),
    ));
    widgets
}

fn media_page(state: &Snapshot) -> Vec<Widget<Action>> {
    let mut widgets = vec![title("Now Playing", None)];
    match media_widget(state) {
        Some(media) => widgets.push(media),
        None => widgets.push(badged(info("Nothing is playing", ""), Symbol::Note)),
    }
    widgets
}

pub fn build(page: Page, state: &Snapshot) -> Vec<Widget<Action>> {
    match page {
        Page::Overview => overview(state),
        Page::Wifi => wifi(state),
        Page::Bluetooth => bluetooth(state),
        Page::Sound => sound(state),
        Page::Battery => battery(state),
        Page::Display => display(state),
        Page::Media => media_page(state),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use system::wifi::Network as Found;

    fn actions(widgets: &[Widget<Action>]) -> Vec<Action> {
        widgets
            .iter()
            .filter_map(|w| match w {
                Widget::Row { action, .. } => action.clone(),
                _ => None,
            })
            .collect()
    }

    fn network(name: &str, saved: bool, connected: bool) -> Found {
        Found {
            name: name.into(),
            profile: saved.then(|| format!("profile {name}")),
            signal: 50,
            secured: true,
            connected,
        }
    }

    fn with_wifi(networks: Result<Vec<Found>, WifiError>) -> Snapshot {
        Snapshot {
            wifi: Some(Wifi {
                on: Some(true),
                networks,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn network_rows_disconnect_connect_or_ask_windows() {
        let state = with_wifi(Ok(vec![
            network("a", true, true),
            network("b", true, false),
            network("c", false, false),
        ]));
        assert_eq!(
            actions(&build(Page::Wifi, &state))[..3],
            [
                Action::Disconnect,
                Action::Connect("profile b".into()),
                Action::Settings(WIFI_FLYOUT)
            ]
        );
    }

    #[test]
    fn location_refusal_offers_the_permission_page() {
        let state = with_wifi(Err(WifiError::NeedsLocation));
        assert!(actions(&build(Page::Wifi, &state)).contains(&Action::Settings(LOCATION_SETTINGS)));
    }

    #[test]
    fn overview_leaves_out_what_the_machine_lacks() {
        let bare = build(Page::Overview, &Snapshot::default());
        assert!(
            !bare
                .iter()
                .any(|w| matches!(w, Widget::Slider { .. } | Widget::Media { .. }))
        );
        let full = build(
            Page::Overview,
            &Snapshot {
                brightness: Some(40),
                volume: Some(Volume {
                    level: 0.5,
                    muted: true,
                }),
                ..Default::default()
            },
        );
        let sliders: Vec<(SliderId, f32)> = full
            .iter()
            .filter_map(|w| match w {
                Widget::Slider { id, value, .. } => Some((*id, *value)),
                _ => None,
            })
            .collect();
        // Muted shows as silent.
        assert_eq!(
            sliders,
            [(SliderId::Brightness, 0.4), (SliderId::Volume, 0.0)]
        );
    }

    #[test]
    fn tile_icons_switch_the_radio_to_the_other_state() {
        let state = with_wifi(Ok(vec![]));
        let widgets = build(Page::Overview, &state);
        let Widget::Tiles(tiles) = &widgets[0] else {
            panic!("tiles first");
        };
        assert_eq!(tiles[0].toggle, Action::WifiRadio(false));
        // Bluetooth is still unknown: do not guess.
        assert_eq!(tiles[1].toggle, Action::Page(Page::Bluetooth));
    }

    #[test]
    fn redaction_hides_names() {
        let mut state = with_wifi(Ok(vec![network("secret-home", true, true)]));
        state.redact = true;
        for page in [Page::Overview, Page::Wifi] {
            assert!(!format!("{:?}", build(page, &state)).contains("\"secret-home\""));
        }
    }

    #[test]
    fn the_media_page_is_the_song_and_its_buttons_or_says_nothing_plays() {
        let mut state = Snapshot::default();
        let page = build(Page::Media, &state);
        assert!(matches!(page[0], Widget::Title { .. }));
        assert!(
            page.iter()
                .any(|w| matches!(w, Widget::Row { label, .. } if label == "Nothing is playing"))
        );
        assert!(!page.iter().any(|w| matches!(w, Widget::Media { .. })));

        state.media = Some(Media {
            title: "Blue".into(),
            artist: "Joni".into(),
            playing: true,
        });
        let page = build(Page::Media, &state);
        assert_eq!(page.len(), 2);
        assert!(matches!(page[1], Widget::Media { playing: true, .. }));
        // The overview still carries the same widget.
        assert!(
            build(Page::Overview, &state)
                .iter()
                .any(|w| matches!(w, Widget::Media { .. }))
        );
    }

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration_text(59), "0 min");
        assert_eq!(duration_text(25 * 60), "25 min");
        assert_eq!(duration_text(3600 + 25 * 60), "1 hr 25 min");
    }
}
