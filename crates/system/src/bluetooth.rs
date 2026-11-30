//! Whether the Bluetooth radio is on.

use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::Result;

use crate::Notify;

/// Posted values.
pub const OFF: usize = 0;
pub const ON: usize = 1;
pub const ABSENT: usize = 2;

fn read() -> Result<usize> {
    for radio in Radio::GetRadiosAsync()?.join()? {
        if radio.Kind()? == RadioKind::Bluetooth {
            return Ok(if radio.State()? == RadioState::On {
                ON
            } else {
                OFF
            });
        }
    }
    Ok(ABSENT)
}

/// Asks in the background and posts the answer: waiting on the radio list must not be
/// done on the UI thread.
pub fn query(notify: Notify) {
    let spawned = std::thread::Builder::new()
        .name("bluetooth-query".into())
        .spawn(move || {
            // SAFETY: balanced below, on this same thread.
            let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
            let state = read().unwrap_or_else(|e| {
                log::info!("bluetooth state unknown: {e}");
                ABSENT
            });
            notify.post(state);
            if initialized {
                unsafe { RoUninitialize() };
            }
        });
    if let Err(e) = spawned {
        log::warn!("could not ask for the bluetooth state: {e}");
    }
}
