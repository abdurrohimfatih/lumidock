//! Nearby networks, and joining the ones Windows already has a profile for. Calls can
//! block: use from a worker thread.

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS, HANDLE};
use windows::Win32::NetworkManagement::WiFi::*;
use windows::core::{GUID, PCWSTR};

const CONNECTED: u32 = 1;
const HAS_PROFILE: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    /// Saved profile to connect with; `None` if Windows has none yet.
    pub profile: Option<String>,
    /// 0 to 100.
    pub signal: u8,
    pub secured: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiError {
    /// Windows only lists networks to apps allowed to know the location.
    NeedsLocation,
    NoAdapter,
    Failed(u32),
}

/// One entry per name (Windows lists an access point once per profile), the connected
/// network first, then saved ones, then by signal.
pub fn tidy(found: Vec<Network>) -> Vec<Network> {
    let mut networks: Vec<Network> = Vec::new();
    for network in found.into_iter().filter(|n| !n.name.is_empty()) {
        match networks.iter_mut().find(|n| n.name == network.name) {
            Some(known) => {
                known.signal = known.signal.max(network.signal);
                known.connected |= network.connected;
                known.profile = known.profile.take().or(network.profile);
            }
            None => networks.push(network),
        }
    }
    networks.sort_by(|a, b| {
        (b.connected, b.profile.is_some(), b.signal)
            .cmp(&(a.connected, a.profile.is_some(), a.signal))
            .then_with(|| a.name.cmp(&b.name))
    });
    networks
}

struct Client(HANDLE);

impl Drop for Client {
    fn drop(&mut self) {
        unsafe {
            WlanCloseHandle(self.0, None);
        }
    }
}

fn check(status: u32) -> Result<(), WifiError> {
    match status {
        s if s == ERROR_SUCCESS.0 => Ok(()),
        s if s == ERROR_ACCESS_DENIED.0 => Err(WifiError::NeedsLocation),
        other => Err(WifiError::Failed(other)),
    }
}

fn open() -> Result<(Client, GUID), WifiError> {
    let mut version = 0;
    let mut handle = HANDLE::default();
    check(unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) })?;
    let client = Client(handle);
    let mut list = std::ptr::null_mut();
    check(unsafe { WlanEnumInterfaces(client.0, None, &mut list) })?;
    // SAFETY: Windows filled `list`; it is freed below.
    let interface = unsafe {
        let first = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0].InterfaceGuid);
        WlanFreeMemory(list.cast());
        first
    };
    Ok((client, interface.ok_or(WifiError::NoAdapter)?))
}

fn wide_text(wide: &[u16]) -> String {
    let length = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..length])
}

pub fn networks() -> Result<Vec<Network>, WifiError> {
    let (client, interface) = open()?;
    let mut list = std::ptr::null_mut();
    check(unsafe { WlanGetAvailableNetworkList(client.0, &interface, 0, None, &mut list) })?;
    // SAFETY: `list` holds `dwNumberOfItems` entries starting at `Network`.
    let found = unsafe {
        let count = (*list).dwNumberOfItems as usize;
        let first = (&raw const (*list).Network).cast::<WLAN_AVAILABLE_NETWORK>();
        let entries = std::slice::from_raw_parts(first, count);
        let found = entries
            .iter()
            .map(|n| {
                let length = (n.dot11Ssid.uSSIDLength as usize).min(n.dot11Ssid.ucSSID.len());
                let profile = wide_text(&n.strProfileName);
                Network {
                    name: String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..length]).into_owned(),
                    profile: (n.dwFlags & HAS_PROFILE != 0 && !profile.is_empty())
                        .then_some(profile),
                    signal: n.wlanSignalQuality.min(100) as u8,
                    secured: n.bSecurityEnabled.as_bool(),
                    connected: n.dwFlags & CONNECTED != 0,
                }
            })
            .collect();
        WlanFreeMemory(list.cast());
        found
    };
    // Ask for a fresh scan so the next listing is current.
    unsafe {
        WlanScan(client.0, &interface, None, None, None);
    }
    Ok(tidy(found))
}

pub fn connect(profile: &str) -> Result<(), WifiError> {
    let (client, interface) = open()?;
    let name: Vec<u16> = profile.encode_utf16().chain([0]).collect();
    let parameters = WLAN_CONNECTION_PARAMETERS {
        wlanConnectionMode: wlan_connection_mode_profile,
        strProfile: PCWSTR(name.as_ptr()),
        dot11BssType: dot11_BSS_type_any,
        ..Default::default()
    };
    check(unsafe { WlanConnect(client.0, &interface, &parameters, None) })
}

pub fn disconnect() -> Result<(), WifiError> {
    let (client, interface) = open()?;
    check(unsafe { WlanDisconnect(client.0, &interface, None) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(name: &str, saved: bool, signal: u8, connected: bool) -> Network {
        Network {
            name: name.into(),
            profile: saved.then(|| name.into()),
            signal,
            secured: true,
            connected,
        }
    }

    #[test]
    fn one_entry_per_name_in_useful_order() {
        let list = tidy(vec![
            network("far", false, 20, false),
            network("strong", false, 90, false),
            network("saved", true, 30, false),
            network("", false, 99, false),
            network("here", false, 40, false),
            network("here", true, 70, true),
        ]);
        let names: Vec<&str> = list.iter().map(|n| n.name.as_str()).collect();
        assert_eq!(names, ["here", "saved", "strong", "far"]);
        assert_eq!((list[0].signal, list[0].profile.is_some()), (70, true));
    }
}
