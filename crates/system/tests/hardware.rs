//! Checks against the real machine. Not part of a normal test run:
//!
//!     cargo test -p system --test hardware -- --ignored --nocapture --test-threads=1
//!
//! Volume and brightness are changed slightly and put back. Radios, the Windows theme,
//! networks and media are only read. Names of networks and devices are not printed.

use std::time::Duration;

use system::audio::Speaker;
use system::radios::{self, RadioKind};
use system::{Notify, brightness, media, wifi};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

fn init() {
    // Already initialized on this thread is fine.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
}

#[test]
#[ignore = "touches real hardware"]
fn reads_radios_networks_and_media() {
    init();
    println!("wi-fi on: {:?}", radios::is_on(RadioKind::WiFi).unwrap());
    println!(
        "bluetooth on: {:?}",
        radios::is_on(RadioKind::Bluetooth).unwrap()
    );
    match wifi::networks() {
        Ok(list) => println!(
            "networks: {} (saved {}, connected {})",
            list.len(),
            list.iter().filter(|n| n.profile.is_some()).count(),
            list.iter().filter(|n| n.connected).count()
        ),
        Err(e) => println!("networks: {e:?}"),
    }
    let devices = radios::bluetooth_devices().unwrap();
    println!(
        "paired bluetooth devices: {} (connected {})",
        devices.len(),
        devices.iter().filter(|d| d.connected).count()
    );
    println!("media session: {}", media::current().unwrap().is_some());
}

#[test]
#[ignore = "changes the volume briefly"]
fn volume_and_outputs() {
    init();
    let speaker = Speaker::new(Notify::new(HWND::default(), 0)).unwrap();
    let before = speaker.volume().unwrap();
    let outputs = speaker.outputs().unwrap();
    println!("volume {before:?}, outputs: {}", outputs.len());
    assert_eq!(outputs.iter().filter(|o| o.current).count(), 1);

    // Muted stays muted: setting a level above zero would unmute.
    if before.muted {
        println!("muted: level change skipped");
    } else {
        let target = if before.level > 0.5 {
            before.level - 0.02
        } else {
            before.level + 0.02
        };
        speaker.set_level(target);
        let after = speaker.volume().unwrap().level;
        speaker.set_level(before.level);
        assert!(
            (after - target).abs() < 0.015,
            "asked {target}, got {after}"
        );
        assert!((speaker.volume().unwrap().level - before.level).abs() < 0.015);
    }

    // Choosing the device that is already chosen exercises the call without moving sound.
    let current = outputs.iter().find(|o| o.current).unwrap();
    speaker.choose_output(&current.id).unwrap();
    assert!(
        speaker
            .outputs()
            .unwrap()
            .iter()
            .any(|o| o.current && o.id == current.id)
    );
}

#[test]
#[ignore = "changes the screen brightness briefly"]
fn brightness_changes_and_returns() {
    init();
    let panel = brightness::Panel::connect().unwrap();
    let Some(before) = panel.get().unwrap() else {
        println!("no controllable display");
        return;
    };
    let target = if before > 50 { before - 5 } else { before + 5 };
    panel.set(target).unwrap();
    std::thread::sleep(Duration::from_millis(800));
    let after = panel.get().unwrap();
    panel.set(before).unwrap();
    std::thread::sleep(Duration::from_millis(800));
    println!(
        "brightness {before} -> {after:?} -> {:?}",
        panel.get().unwrap()
    );
    assert_eq!(after, Some(target));
    assert_eq!(panel.get().unwrap(), Some(before));
}
