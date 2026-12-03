//! Spike: does a DWM thumbnail show on top of our Composition glass window?
//! The thumbnail source is our own pattern window.

use std::time::Duration;

use common::config::Appearance;
use spikes::*;
use ui::gfx::Gfx;
use ui::glass::{Area, GlassWindow};
use ui::theme::Theme;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

extern "system" fn source_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        for (i, color) in [0x3030E0u32, 0x40C040, 0x20B0F0, 0xE0A020]
            .iter()
            .enumerate()
        {
            let brush = CreateSolidBrush(COLORREF(*color));
            let quarter = rc.right / 4;
            let part = RECT {
                left: i as i32 * quarter,
                top: 0,
                right: (i as i32 + 1) * quarter,
                bottom: rc.bottom,
            };
            FillRect(dc, &part, brush);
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
    let gfx = Gfx::new()?;
    let source = create_window(
        w!("LumidockSpikeThumbSource"),
        Some(source_proc),
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        WS_POPUP,
        RECT {
            left: 100,
            top: 200,
            right: 740,
            bottom: 600,
        },
    )?;
    unsafe {
        let _ = ShowWindow(source, SW_SHOWNOACTIVATE);
    }

    let glass = GlassWindow::new(&gfx, w!("LumidockSpikeThumbGlass"), Some(glass_proc))?;
    glass.set_window(RECT {
        left: 900,
        top: 250,
        right: 1260,
        bottom: 510,
    })?;
    glass.set_glass(
        Area {
            x: 0.0,
            y: 0.0,
            width: 360.0,
            height: 260.0,
        },
        20.0,
    )?;
    glass.set_theme(&Theme::resolve(&Appearance::default(), true))?;
    glass.set_visible(true);

    unsafe {
        let thumbnail = DwmRegisterThumbnail(glass.hwnd(), source)?;
        let size = DwmQueryThumbnailSourceSize(thumbnail)?;
        println!("source size {}x{}", size.cx, size.cy);
        let properties = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT {
                left: 20,
                top: 40,
                right: 340,
                bottom: 240,
            },
            fVisible: true.into(),
            fSourceClientAreaOnly: false.into(),
            ..Default::default()
        };
        DwmUpdateThumbnailProperties(thumbnail, &properties)?;
        println!("registered");
        pump_for(Duration::from_secs(2));
        capture_screen(
            RECT {
                left: 900,
                top: 250,
                right: 1260,
                bottom: 510,
            },
            "spikes/out/thumbnail.png",
        )?;
        DwmUnregisterThumbnail(thumbnail)?;
    }
    Ok(())
}
