# Stage 0: risk prototype results

Measured 30 November 2026 on Windows 11 build 26300 (Ryzen 5 7520U, Radeon 610M).

| Prototype | Command | Status |
|---|---|---|
| Liquid Glass | `cargo run --release --bin glass` | **Feasible** |
| Window capture time | `cargo run --release --bin capture` | **Feasible** (PrintWindow) |
| Hide/restore taskbar | `cargo run --release --bin taskbar -- probe` | **Feasible** (with a delay) |
| Receive tray icons | `cargo run --release --bin tray` | **Feasible** |

The last two may only be run after any other dock or taskbar replacement is closed.

## Taskbar

- `ABM_SETSTATE` auto-hide makes the work area full; the old value can be restored exactly.
- `SW_HIDE` called **right** after auto-hide does not stick: explorer shows the taskbar again.
  If it is called after explorer has finished (with a delay), it stays hidden.
- The app uses the delay, then watches `EVENT_OBJECT_SHOW` to hide it again.

## Tray

A window named `Shell_TrayWnd` received 7 messages for 4 icons in 8 seconds, with no failures
forwarding them to the real taskbar. It is not yet confirmed whether every app re-registers its
icon.
If the taskbar does not come back: `cargo run --release --bin taskbar -- restore`.
Set `SPIKE_WARP=1` to use the software renderer.

## Glass

The backdrop brush host, a self-made D2D saturation effect, rounded corner clipping, and the
edge highlight work on ordinary Win32 windows. Idle CPU time was 0 ms over 5 seconds.

| Direct2D renderer | Private memory | Handles |
|---|---|---|
| GPU (D3D hardware) | 29-37 MB | 1062 |
| Software (WARP) | 7 MB | 214 |

Both look the same. **Decision: the UI uses WARP.** Direct2D only draws icons and the odd bit of
text; the final composition is still done by DWM.

## Window capture (a 1300x850 window in another process)

| Method | Time | Extra memory |
|---|---|---|
| PrintWindow (`PW_RENDERFULLCONTENT`) | 24-36 ms | none |
| Windows.Graphics.Capture, first frame | 80-140 ms | about 25 MB (GPU) while the device is alive |

**Decision: genie uses PrintWindow.** The GPU device for the warp mesh is created when the
animation starts and released afterwards (private memory dropped from 26.6 to 6.6 MB).

Not yet verified, for stage 6:
- PrintWindow on GPU-accelerated apps (browsers, Electron).
- Calling it while the target thread is held in a hook. It is probably safer to call it from
  inside the DLL and send the result through shared memory.
- The time to create the GPU device at the start of the animation.

## Toolchain note

Do not add a `rust-toolchain.toml`. That file makes rustup update the MSVC toolchain; the
update failed halfway and broke the `rust-src` component (reinstalled since, version 1.100.0).
This project uses `rustup override set stable-x86_64-pc-windows-msvc`.
