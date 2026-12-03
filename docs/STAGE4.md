# Stage 4: Control Center (status 30 November 2026)

## Done

| Opened from | Contents |
|---|---|
| settings icon | Wi-Fi, Bluetooth, dark mode, brightness, volume, media, display, lock |
| Wi-Fi icon | turn on/off, list of networks, connect to a saved network, disconnect |
| Bluetooth icon | turn on/off, paired devices (only shown while Bluetooth is on) |
| volume icon | slider, mute, choose the output device |
| battery icon | percentage, power source, estimated time remaining |
| Display button | brightness, projection (PC screen only, duplicate, extend, second screen) |

Esc goes back to the main page, then closes. Clicking outside closes.

## What is passed on to Windows

- Night light, Focus, Airplane mode: no official API, opens the Settings page.
- A new network (not yet saved): opens the Windows Wi-Fi flyout for the password.
- Connecting a Bluetooth device: the Settings page.
- Power mode: the Settings page (this PC only has one power plan).
- Notifications (clicking the clock): the Windows panel.
- Brightness only works for the built-in display; external monitors are not supported yet.

## Verification

| Control | Status |
|---|---|
| Brightness | **through the UI**: `scripts\e2e-panel.ps1` reads the value back from Windows |
| Choose the sound output | called on the currently active device (only one existed during the test) |
| Reading Wi-Fi, Bluetooth, media | `cargo test -p system --test hardware -- --ignored --nocapture` |
| Changing the volume | **not yet**: the sound was muted during the test |
| Turning radios on/off, connecting Wi-Fi | **not yet** (would drop the connection) |
| Dark mode, media controls, projection, lock | **not yet** |

Idle after using the panel: 31.8 MB private, CPU 0.007%, 776 handles (two processes).

Note: `IPolicyConfig` (choosing the output) is not documented by Microsoft; it may break after a
Windows update. Set `LUMIDOCK_REDACT=1` to mask network/device names when taking screenshots.

## Bug fixed in this stage

Moving from one menu or panel to another made the new one close immediately (present since
stage 3). Guarded by `e2e-bar.ps1` and `e2e-panel.ps1`.
