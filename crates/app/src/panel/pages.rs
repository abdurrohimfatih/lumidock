//! What each page of the control center shows, given the state of the machine. Pure.

use system::audio::{Output, Volume};
use system::display::Projection;
use system::media::{Media, MediaCommand};
use system::power::Battery;
use system::wifi::WifiError;
use system::worker::{Bluetooth, Wifi};

use super::widgets::{Round, SliderId, Tile, Widget};

pub mod glyph {
    pub const WIFI: &str = "\u{E701}";
    pub const BLUETOOTH: &str = "\u{E702}";
    pub const AIRPLANE: &str = "\u{E709}";
    pub const NIGHT: &str = "\u{F08C}";
    pub const FOCUS: &str = "\u{E708}";
    pub const DARK: &str = "\u{E793}";
    pub const SUN: &str = "\u{E706}";
    pub const VOLUME: &str = "\u{E995}";
    pub const MUTE: &str = "\u{E74F}";
    pub const DISPLAY: &str = "\u{E7F4}";
    pub const SETTINGS: &str = "\u{E713}";
    pub const LOCK: &str = "\u{E72E}";
    pub const PREVIOUS: &str = "\u{E892}";
    pub const PLAY: &str = "\u{E768}";
    pub const PAUSE: &str = "\u{E769}";
    pub const NEXT: &str = "\u{E893}";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Overview,
    Wifi,
    Bluetooth,
    Sound,
    Battery,
    Display,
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
        Some(self.name("Jaringan", 0, &found.name))
    }
}

fn row(label: impl Into<String>, detail: impl Into<String>, action: Action) -> Widget<Action> {
    Widget::Row {
        label: label.into(),
        detail: detail.into(),
        checked: false,
        action: Some(action),
    }
}

fn info(label: impl Into<String>, detail: impl Into<String>) -> Widget<Action> {
    Widget::Row {
        label: label.into(),
        detail: detail.into(),
        checked: false,
        action: None,
    }
}

fn title(text: &str, switch: Option<(bool, Action)>) -> Widget<Action> {
    Widget::Title {
        text: text.into(),
        switch,
    }
}

fn volume_slider(volume: Volume, open: Option<Action>) -> Widget<Action> {
    Widget::Slider {
        id: SliderId::Volume,
        title: "Suara",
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
        title: "Tampilan",
        glyph: glyph::SUN,
        value: f32::from(percent) / 100.0,
        open: Some(Action::Page(Page::Display)),
    }
}

fn overview(state: &Snapshot) -> Vec<Widget<Action>> {
    let wifi_on = state.wifi.as_ref().and_then(|w| w.on);
    let wifi_text = match (wifi_on, state.connected_network()) {
        (Some(false), _) => "Mati".to_string(),
        (_, Some(name)) => name,
        (None, None) if state.wifi.is_none() => "…".to_string(),
        _ => "Tidak tersambung".to_string(),
    };
    let bluetooth_on = state.bluetooth.as_ref().and_then(|b| b.on);
    let bluetooth_text = match &state.bluetooth {
        None => "…".to_string(),
        Some(b) if b.on.is_none() => "Tidak ada".to_string(),
        Some(b) if b.on == Some(false) => "Mati".to_string(),
        Some(b) => match b.devices.iter().filter(|d| d.connected).count() {
            0 => "Aktif".to_string(),
            1 => {
                let device = b.devices.iter().find(|d| d.connected);
                device.map_or_else(String::new, |d| state.name("Perangkat", 0, &d.name))
            }
            n => format!("{n} perangkat"),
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
                caption: "Gelap",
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
                caption: "Fokus",
                on: false,
                action: Action::Settings("ms-settings:notifications"),
            },
            Round {
                glyph: glyph::AIRPLANE,
                caption: "Pesawat",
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
    if let Some(media) = &state.media {
        let title = if media.title.is_empty() {
            "Media".to_string()
        } else {
            state.name("Lagu", 0, &media.title)
        };
        widgets.push(Widget::Media {
            title,
            artist: state.name("Artis", 0, &media.artist),
            playing: media.playing,
            previous: Action::Media(MediaCommand::Previous),
            toggle: Action::Media(MediaCommand::PlayPause),
            next: Action::Media(MediaCommand::Next),
        });
    }
    widgets.push(Widget::Rounds(vec![
        Round {
            glyph: glyph::DISPLAY,
            caption: "Layar",
            on: false,
            action: Action::Page(Page::Display),
        },
        Round {
            glyph: glyph::LOCK,
            caption: "Kunci",
            on: false,
            action: Action::Lock,
        },
        Round {
            glyph: glyph::SETTINGS,
            caption: "Pengaturan",
            on: false,
            action: Action::Settings("ms-settings:"),
        },
    ]));
    widgets
}

fn wifi(state: &Snapshot) -> Vec<Widget<Action>> {
    let Some(wifi) = &state.wifi else {
        return vec![title("Wi-Fi", None), info("Mencari jaringan…", "")];
    };
    let switch = wifi.on.map(|on| (on, Action::WifiRadio(!on)));
    let mut widgets = vec![title("Wi-Fi", switch)];
    match &wifi.networks {
        _ if wifi.on == Some(false) => widgets.push(info("Wi-Fi mati", "")),
        Err(WifiError::NeedsLocation) => widgets.extend([
            info("Daftar jaringan butuh izin Location", ""),
            row(
                "Buka izin Location…",
                "",
                Action::Settings(LOCATION_SETTINGS),
            ),
        ]),
        Err(WifiError::NoAdapter) => widgets.push(info("Tidak ada adapter Wi-Fi", "")),
        Err(WifiError::Failed(code)) => {
            widgets.push(info("Gagal membaca jaringan", format!("kode {code}")))
        }
        Ok(networks) if networks.is_empty() => widgets.push(info("Tidak ada jaringan", "")),
        Ok(networks) => {
            for (index, network) in networks.iter().take(10).enumerate() {
                let action = match (&network.profile, network.connected) {
                    (_, true) => Action::Disconnect,
                    (Some(profile), false) => Action::Connect(profile.clone()),
                    (None, false) => Action::Settings(WIFI_FLYOUT),
                };
                let lock = if network.secured { "🔒 " } else { "" };
                widgets.push(Widget::Row {
                    label: state.name("Jaringan", index, &network.name),
                    detail: format!("{lock}{}%", network.signal),
                    checked: network.connected,
                    action: Some(action),
                });
            }
        }
    }
    widgets.push(Widget::Section(String::new()));
    widgets.push(row(
        "Pengaturan Wi-Fi…",
        "",
        Action::Settings(WIFI_SETTINGS),
    ));
    widgets
}

fn bluetooth(state: &Snapshot) -> Vec<Widget<Action>> {
    let Some(bluetooth) = &state.bluetooth else {
        return vec![title("Bluetooth", None), info("Memeriksa…", "")];
    };
    let switch = bluetooth.on.map(|on| (on, Action::BluetoothRadio(!on)));
    let mut widgets = vec![title("Bluetooth", switch)];
    match bluetooth.on {
        None => widgets.push(info("Tidak ada Bluetooth", "")),
        Some(false) => widgets.push(info("Bluetooth mati", "")),
        Some(true) if bluetooth.devices.is_empty() => {
            widgets.push(info("Belum ada perangkat terpasang", ""))
        }
        Some(true) => {
            for (index, device) in bluetooth.devices.iter().take(10).enumerate() {
                // Windows offers no way to connect them; its settings page does.
                widgets.push(Widget::Row {
                    label: state.name("Perangkat", index, &device.name),
                    detail: if device.connected { "Tersambung" } else { "" }.into(),
                    checked: device.connected,
                    action: Some(Action::Settings(BLUETOOTH_SETTINGS)),
                });
            }
        }
    }
    widgets.push(Widget::Section(String::new()));
    widgets.push(row(
        "Pengaturan Bluetooth…",
        "",
        Action::Settings(BLUETOOTH_SETTINGS),
    ));
    widgets
}

fn sound(state: &Snapshot) -> Vec<Widget<Action>> {
    let mut widgets = vec![title("Suara", None)];
    match state.volume {
        Some(volume) => {
            widgets.push(volume_slider(volume, None));
            widgets.push(row(
                if volume.muted {
                    "Bunyikan lagi"
                } else {
                    "Bisukan"
                },
                "",
                Action::Mute,
            ));
        }
        None => widgets.push(info("Tidak ada perangkat keluaran", "")),
    }
    if !state.outputs.is_empty() {
        widgets.push(Widget::Section("Keluaran".into()));
        widgets.extend(
            state
                .outputs
                .iter()
                .enumerate()
                .map(|(index, output)| Widget::Row {
                    label: state.name("Keluaran", index, &output.name),
                    detail: String::new(),
                    checked: output.current,
                    action: Some(Action::Output(output.id.clone())),
                }),
        );
    }
    widgets.push(Widget::Section(String::new()));
    widgets.push(row(
        "Pengaturan suara…",
        "",
        Action::Settings("ms-settings:sound"),
    ));
    widgets
}

/// "1 j 25 mnt"
pub fn duration_text(seconds: u32) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} mnt"),
        (h, m) => format!("{h} j {m} mnt"),
    }
}

fn battery(state: &Snapshot) -> Vec<Widget<Action>> {
    let mut widgets = vec![title("Baterai", None)];
    match state.battery {
        Some(battery) => {
            let source = match (battery.plugged_in, battery.charging) {
                (true, true) => "Mengisi daya",
                (true, false) => "Adaptor",
                (false, _) => "Baterai",
            };
            widgets.push(info("Daya tersisa", format!("{}%", battery.percent)));
            widgets.push(info("Sumber daya", source));
            if let Some(seconds) = state.remaining.filter(|_| !battery.plugged_in) {
                widgets.push(info("Perkiraan habis", duration_text(seconds)));
            }
        }
        None => widgets.push(info("PC ini tidak memakai baterai", "")),
    }
    widgets.push(Widget::Section(String::new()));
    widgets.push(row(
        "Mode daya & baterai…",
        "",
        Action::Settings("ms-settings:powersleep"),
    ));
    widgets
}

fn display(state: &Snapshot) -> Vec<Widget<Action>> {
    let mut widgets = vec![title("Layar", None)];
    if let Some(percent) = state.brightness {
        let mut slider = brightness_slider(percent);
        if let Widget::Slider { open, .. } = &mut slider {
            *open = None;
        }
        widgets.push(slider);
    }
    widgets.push(Widget::Section("Proyeksikan".into()));
    widgets.extend([
        row("Layar PC saja", "", Action::Project(Projection::ThisScreen)),
        row("Duplikat", "", Action::Project(Projection::Duplicate)),
        row("Perluas", "", Action::Project(Projection::Extend)),
        row(
            "Layar kedua saja",
            "",
            Action::Project(Projection::OtherScreen),
        ),
    ]);
    widgets.push(Widget::Section(String::new()));
    widgets.push(row(
        "Pengaturan layar…",
        "",
        Action::Settings("ms-settings:display"),
    ));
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
    fn durations_read_naturally() {
        assert_eq!(duration_text(59), "0 mnt");
        assert_eq!(duration_text(25 * 60), "25 mnt");
        assert_eq!(duration_text(3600 + 25 * 60), "1 j 25 mnt");
    }
}
