//! The Wi-Fi and Bluetooth radios, and paired Bluetooth devices. Blocking calls: use
//! from a thread in the multithreaded apartment.

use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
pub use windows::Devices::Radios::RadioKind;
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioState};
use windows::core::{Error, HSTRING, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub connected: bool,
}

fn find(kind: RadioKind) -> Result<Option<Radio>> {
    for radio in Radio::GetRadiosAsync()?.join()? {
        if radio.Kind()? == kind {
            return Ok(Some(radio));
        }
    }
    Ok(None)
}

/// `None` if the machine has no such radio.
pub fn is_on(kind: RadioKind) -> Result<Option<bool>> {
    match find(kind)? {
        Some(radio) => Ok(Some(radio.State()? == RadioState::On)),
        None => Ok(None),
    }
}

pub fn set(kind: RadioKind, on: bool) -> Result<()> {
    if Radio::RequestAccessAsync()?.join()? != RadioAccessStatus::Allowed {
        return Err(Error::new(
            windows::Win32::Foundation::E_ACCESSDENIED,
            "radio access denied",
        ));
    }
    let Some(radio) = find(kind)? else {
        return Ok(());
    };
    let state = if on { RadioState::On } else { RadioState::Off };
    let status = radio.SetStateAsync(state)?.join()?;
    if status != RadioAccessStatus::Allowed {
        return Err(Error::new(
            windows::Win32::Foundation::E_ACCESSDENIED,
            "Windows refused to switch the radio",
        ));
    }
    Ok(())
}

fn paired(
    selector: HSTRING,
    connected: impl Fn(&HSTRING) -> Result<bool>,
    out: &mut Vec<Device>,
) -> Result<()> {
    for found in DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()? {
        let name = found.Name()?.to_string();
        // A device that cannot be opened is still worth listing.
        let connected = connected(&found.Id()?).unwrap_or(false);
        match out.iter_mut().find(|d| d.name == name) {
            Some(known) => known.connected |= connected,
            None if !name.is_empty() => out.push(Device { name, connected }),
            None => {}
        }
    }
    Ok(())
}

/// Paired devices, classic and low energy, connected ones first.
pub fn bluetooth_devices() -> Result<Vec<Device>> {
    let mut devices = Vec::new();
    paired(
        BluetoothDevice::GetDeviceSelectorFromPairingState(true)?,
        |id| {
            let device = BluetoothDevice::FromIdAsync(id)?.join()?;
            Ok(device.ConnectionStatus()? == BluetoothConnectionStatus::Connected)
        },
        &mut devices,
    )?;
    paired(
        BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?,
        |id| {
            let device = BluetoothLEDevice::FromIdAsync(id)?.join()?;
            Ok(device.ConnectionStatus()? == BluetoothConnectionStatus::Connected)
        },
        &mut devices,
    )?;
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(devices)
}
