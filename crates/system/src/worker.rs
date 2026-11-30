//! One background thread for everything that may block. Requests go in; answers come
//! out of [`Worker::replies`] after a notice is posted.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

use crate::display;
use crate::media::{self, Media, MediaCommand};
use crate::radios::{self, Device, RadioKind};
use crate::wifi::{self, Network, WifiError};
use crate::{Notify, brightness};

/// Radios and players need a moment before they report their new state.
const SETTLE: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Brightness,
    SetBrightness(u8),
    Wifi,
    SetWifiRadio(bool),
    WifiConnect(String),
    WifiDisconnect,
    Bluetooth,
    SetBluetoothRadio(bool),
    Media,
    MediaCommand(MediaCommand),
    SetDarkMode(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Wifi {
    /// `None` without a Wi-Fi adapter.
    pub on: Option<bool>,
    pub networks: Result<Vec<Network>, WifiError>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bluetooth {
    pub on: Option<bool>,
    pub devices: Vec<Device>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Brightness(Option<u8>),
    Wifi(Wifi),
    Bluetooth(Bluetooth),
    Media(Option<Media>),
}

fn warn<T>(what: &str, result: windows::core::Result<T>) -> Option<T> {
    result.inspect_err(|e| log::warn!("{what}: {e}")).ok()
}

struct State {
    panel: Option<brightness::Panel>,
}

impl State {
    fn panel(&mut self) -> Option<&brightness::Panel> {
        if self.panel.is_none() {
            self.panel = warn("brightness unavailable", brightness::Panel::connect());
        }
        self.panel.as_ref()
    }

    fn wifi() -> Reply {
        let on = warn("wi-fi radio", radios::is_on(RadioKind::WiFi)).flatten();
        let networks = if on == Some(false) {
            Ok(Vec::new())
        } else {
            wifi::networks()
        };
        Reply::Wifi(Wifi { on, networks })
    }

    fn bluetooth() -> Reply {
        let on = warn("bluetooth radio", radios::is_on(RadioKind::Bluetooth)).flatten();
        let devices = if on == Some(true) {
            warn("bluetooth devices", radios::bluetooth_devices()).unwrap_or_default()
        } else {
            Vec::new()
        };
        Reply::Bluetooth(Bluetooth { on, devices })
    }

    fn media() -> Reply {
        Reply::Media(warn("media session", media::current()).flatten())
    }

    fn serve(&mut self, request: Request) -> Option<Reply> {
        match request {
            Request::Brightness => {
                let value = self
                    .panel()
                    .and_then(|p| warn("reading brightness", p.get()))
                    .flatten();
                Some(Reply::Brightness(value))
            }
            Request::SetBrightness(percent) => {
                if let Some(panel) = self.panel() {
                    warn("setting brightness", panel.set(percent));
                }
                None
            }
            Request::Wifi => Some(Self::wifi()),
            Request::SetWifiRadio(on) => {
                warn("switching wi-fi", radios::set(RadioKind::WiFi, on));
                std::thread::sleep(SETTLE);
                Some(Self::wifi())
            }
            Request::WifiConnect(profile) => {
                if let Err(e) = wifi::connect(&profile) {
                    log::warn!("could not connect to wi-fi: {e:?}");
                }
                std::thread::sleep(SETTLE * 3);
                Some(Self::wifi())
            }
            Request::WifiDisconnect => {
                if let Err(e) = wifi::disconnect() {
                    log::warn!("could not disconnect wi-fi: {e:?}");
                }
                std::thread::sleep(SETTLE);
                Some(Self::wifi())
            }
            Request::Bluetooth => Some(Self::bluetooth()),
            Request::SetBluetoothRadio(on) => {
                warn("switching bluetooth", radios::set(RadioKind::Bluetooth, on));
                std::thread::sleep(SETTLE);
                Some(Self::bluetooth())
            }
            Request::Media => Some(Self::media()),
            Request::MediaCommand(command) => {
                warn("media control", media::send(command));
                std::thread::sleep(SETTLE);
                Some(Self::media())
            }
            Request::SetDarkMode(dark) => {
                warn("changing the Windows theme", display::set_dark_mode(dark));
                None
            }
        }
    }
}

/// A dragged slider queues many values; only the newest brightness is worth setting.
pub fn coalesce(requests: Vec<Request>) -> Vec<Request> {
    let last = requests
        .iter()
        .rposition(|r| matches!(r, Request::SetBrightness(_)));
    requests
        .into_iter()
        .enumerate()
        .filter(|(i, r)| !matches!(r, Request::SetBrightness(_)) || Some(*i) == last)
        .map(|(_, r)| r)
        .collect()
}

pub struct Worker {
    requests: Sender<Request>,
    replies: Receiver<Reply>,
}

impl Worker {
    /// The thread ends when the `Worker` is dropped.
    pub fn start(notify: Notify) -> std::io::Result<Self> {
        let (requests, inbox) = channel::<Request>();
        let (outbox, replies) = channel();
        std::thread::Builder::new()
            .name("system-worker".into())
            .spawn(move || {
                // SAFETY: first thing on a new thread; lasts for the thread's life.
                if let Err(e) = unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
                    log::error!("system worker: {e}");
                    return;
                }
                let mut state = State { panel: None };
                while let Ok(first) = inbox.recv() {
                    let mut batch = vec![first];
                    batch.extend(inbox.try_iter());
                    for request in coalesce(batch) {
                        if let Some(reply) = state.serve(request) {
                            if outbox.send(reply).is_err() {
                                return;
                            }
                            notify.post(0);
                        }
                    }
                }
            })?;
        Ok(Self { requests, replies })
    }

    pub fn send(&self, request: Request) {
        if self.requests.send(request).is_err() {
            log::error!("the system worker is gone");
        }
    }

    pub fn replies(&self) -> Vec<Reply> {
        self.replies.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_latest_brightness_survives() {
        use Request::{Media, SetBrightness, Wifi};
        let batch = vec![
            SetBrightness(10),
            Wifi,
            SetBrightness(40),
            Media,
            SetBrightness(70),
        ];
        assert_eq!(coalesce(batch), [Wifi, Media, SetBrightness(70)]);
        assert_eq!(coalesce(vec![Wifi]), [Wifi]);
    }
}
