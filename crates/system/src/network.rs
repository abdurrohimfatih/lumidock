//! Whether the machine is online, and how.

use windows::Networking::Connectivity::*;
use windows::core::Result;

use crate::Notify;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    Offline,
    /// Signal strength in bars, 0 to 5.
    Wifi(u8),
    Wired,
}

/// IANA interface type of IEEE 802.11.
const IANA_WIFI: u32 = 71;

pub fn status() -> Network {
    let read = || -> Result<Network> {
        let profile = NetworkInformation::GetInternetConnectionProfile()?;
        if profile.NetworkAdapter()?.IanaInterfaceType()? == IANA_WIFI {
            let bars = profile.GetSignalBars().and_then(|b| b.Value()).unwrap_or(0);
            return Ok(Network::Wifi(bars));
        }
        Ok(Network::Wired)
    };
    // No profile means no connection.
    read().unwrap_or(Network::Offline)
}

/// Announces connections coming and going. Registration lasts until dropped.
pub struct Watch(i64);

impl Watch {
    pub fn new(notify: Notify) -> Result<Self> {
        let handler = NetworkStatusChangedEventHandler::new(move |_| {
            notify.post(0);
            Ok(())
        });
        NetworkInformation::NetworkStatusChanged(&handler).map(Self)
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        if let Err(e) = NetworkInformation::RemoveNetworkStatusChanged(self.0) {
            log::warn!("could not stop watching the network: {e}");
        }
    }
}
