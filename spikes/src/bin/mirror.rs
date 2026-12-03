//! Spike: picture another window by letting DWM draw its thumbnail in a window of ours
//! and copying that from the screen. The application is not asked to do anything.
//!
//! Usage: `mirror <hwnd> <output.png>`. Only the area covered by our window is copied.

use std::time::{Duration, Instant};

use spikes::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

extern "system" fn plain(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    let mut args = std::env::args().skip(1);
    let source = HWND(args.next().ok_or("hwnd")?.parse::<isize>()? as *mut _);
    let output = args.next().ok_or("output")?;

    // Where the window is, or was before being minimized.
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(source, &mut placement)? };
    let place = placement.rcNormalPosition;
    let minimized = unsafe { IsIconic(source) }.as_bool();

    let mirror = create_window(
        w!("LumidockSpikeMirror"),
        Some(plain),
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        WS_POPUP,
        place,
    )?;
    let started = Instant::now();
    let thumbnail = unsafe { DwmRegisterThumbnail(mirror, source)? };
    let size = unsafe { DwmQueryThumbnailSourceSize(thumbnail)? };
    let area = RECT {
        left: 0,
        top: 0,
        right: place.right - place.left,
        bottom: place.bottom - place.top,
    };
    let properties = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
        rcDestination: area,
        fVisible: true.into(),
        ..Default::default()
    };
    unsafe {
        DwmUpdateThumbnailProperties(thumbnail, &properties)?;
        let _ = ShowWindow(mirror, SW_SHOWNOACTIVATE);
        DwmFlush()?;
        DwmFlush()?;
    }
    capture_screen(place, &output)?;
    println!(
        "minimized={minimized} thumbnail source {}x{}, window {}x{}, {:.0} ms",
        size.cx,
        size.cy,
        area.right,
        area.bottom,
        started.elapsed().as_secs_f64() * 1000.0
    );
    pump_for(Duration::from_millis(100));
    unsafe {
        let _ = DwmUnregisterThumbnail(thumbnail);
        DestroyWindow(mirror)?;
    }
    Ok(())
}
