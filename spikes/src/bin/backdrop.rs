//! Spike: does `ui::glass::GlassWindow` really show the blurred desktop behind it?
//! Draws one over our own colour pattern and screenshots it.
//! Arguments (any of): `region`, `low` (bottom of the screen), `wide`.

use std::time::Duration;

use common::config::Appearance;
use spikes::*;
use ui::gfx::Gfx;
use ui::glass::{Area, GlassWindow};
use ui::theme::Theme;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

extern "system" fn pattern_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let colors = [
            0x3030E0u32,
            0x20B0F0,
            0x40C040,
            0xE0A020,
            0xC040C0,
            0xF0F0F0,
        ];
        for (i, x) in (0..rc.right).step_by(60).enumerate() {
            let brush = CreateSolidBrush(COLORREF(colors[i % colors.len()]));
            FillRect(
                dc,
                &RECT {
                    left: x,
                    top: 0,
                    right: x + 60,
                    bottom: rc.bottom,
                },
                brush,
            );
            let _ = DeleteObject(brush.into());
        }
        let _ = EndPaint(hwnd, &ps);
        LRESULT(0)
    }
}

extern "system" fn glass_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    let gfx = Gfx::new()?;

    let top = if has("low") { 840 } else { 300 };
    let back = RECT {
        left: 0,
        top,
        right: 1920,
        bottom: top + 240,
    };
    let pattern = create_window(
        w!("LumidockSpikeBackdrop"),
        Some(pattern_proc),
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        WS_POPUP,
        back,
    )?;
    unsafe {
        let _ = ShowWindow(pattern, SW_SHOWNOACTIVATE);
    }

    let glass = GlassWindow::new(&gfx, w!("LumidockSpikeGlassWindow"), Some(glass_proc))?;
    let (left, width) = if has("wide") { (0, 1920) } else { (600, 720) };
    glass.set_window(RECT {
        left,
        top: top + 60,
        right: left + width,
        bottom: top + 180,
    })?;
    glass.set_glass(
        Area {
            x: 40.0,
            y: 20.0,
            width: 640.0,
            height: 80.0,
        },
        26.0,
    )?;
    glass.set_theme(&Theme::resolve(&Appearance::default(), true))?;
    if has("region") {
        glass.set_clickable(RECT {
            left: 40,
            top: 20,
            right: 680,
            bottom: 100,
        });
    }
    glass.set_visible(true);

    pump_for(Duration::from_secs(2));
    let shot = RECT {
        left: left + 20,
        top: top + 70,
        right: left + 700,
        bottom: top + 170,
    };
    capture_screen(shot, &format!("spikes/out/backdrop-{}.png", args.join("-")))?;
    Ok(())
}
