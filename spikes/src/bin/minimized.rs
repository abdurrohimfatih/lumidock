//! Spike: what does a DWM thumbnail of a minimized window show?
//! The window is our own, in a child process.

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
use windows::core::{PCWSTR, w};

const CLASS: PCWSTR = w!("LumidockSpikeMinimized");

extern "system" fn source_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let quarter = rc.right / 4;
        for (i, color) in [0x3030E0u32, 0x40C040, 0x20B0F0, 0xE0A020]
            .iter()
            .enumerate()
        {
            let brush = CreateSolidBrush(COLORREF(*color));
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
    if std::env::args().nth(1).as_deref() == Some("target") {
        let _queue = init()?;
        let window = create_window(
            CLASS,
            Some(source_proc),
            WINDOW_EX_STYLE(0),
            WS_OVERLAPPEDWINDOW,
            RECT {
                left: 200,
                top: 150,
                right: 1000,
                bottom: 650,
            },
        )?;
        unsafe {
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        pump_for(Duration::from_secs(20));
        return Ok(());
    }

    let gfx = Gfx::new()?;
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .arg("target")
        .spawn()?;
    pump_for(Duration::from_millis(1500));
    let source = unsafe { FindWindowW(CLASS, None)? };

    let glass = GlassWindow::new(&gfx, w!("LumidockSpikeMinimizedGlass"), Some(glass_proc))?;
    glass.set_window(RECT {
        left: 1100,
        top: 250,
        right: 1460,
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

    let show = |label: &str| -> std::result::Result<(), Box<dyn std::error::Error>> {
        unsafe {
            let thumbnail = DwmRegisterThumbnail(glass.hwnd(), source)?;
            let size = DwmQueryThumbnailSourceSize(thumbnail)?;
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            GetWindowPlacement(source, &mut placement)?;
            let normal = placement.rcNormalPosition;
            println!(
                "{label}: minimized={} thumbnail source={}x{} restored size={}x{}",
                IsIconic(source).as_bool(),
                size.cx,
                size.cy,
                normal.right - normal.left,
                normal.bottom - normal.top
            );
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
                rcDestination: RECT {
                    left: 20,
                    top: 30,
                    right: 340,
                    bottom: 230,
                },
                fVisible: true.into(),
                ..Default::default()
            };
            DwmUpdateThumbnailProperties(thumbnail, &properties)?;
            pump_for(Duration::from_millis(1200));
            capture_screen(
                RECT {
                    left: 1100,
                    top: 250,
                    right: 1460,
                    bottom: 510,
                },
                &format!("spikes/out/minimized-{label}.png"),
            )?;
            DwmUnregisterThumbnail(thumbnail)?;
        }
        Ok(())
    };

    show("before")?;
    unsafe {
        let _ = ShowWindow(source, SW_MINIMIZE);
    }
    pump_for(Duration::from_millis(1500));
    show("after")?;

    child.kill()?;
    child.wait()?;
    Ok(())
}
