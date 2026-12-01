//! Spike: does the picture used by the animation match the window on screen, pixel for
//! pixel and at the same place? Usage: `compare <hwnd>`. The screen is only copied when
//! the window really is on top at several points, and nothing but numbers is printed.

use spikes::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn screen(area: RECT) -> Vec<u32> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let mut pixels = vec![0u32; (w * h) as usize];
    unsafe {
        let from = GetDC(None);
        let dc = CreateCompatibleDC(Some(from));
        let bitmap = CreateCompatibleBitmap(from, w, h);
        let old = SelectObject(dc, bitmap.into());
        let _ = BitBlt(dc, 0, 0, w, h, Some(from), area.left, area.top, SRCCOPY);
        SelectObject(dc, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, from);
    }
    pixels
}

fn difference(a: u32, b: u32) -> u32 {
    let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
    (0..3).map(|i| u32::from(a[i].abs_diff(b[i]))).sum()
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    let hwnd = HWND(std::env::args().nth(1).ok_or("hwnd")?.parse::<isize>()? as *mut _);
    let frame = ui::capture::frame_of(hwnd)?;
    let mut outer = RECT::default();
    let mut client_work = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut outer)?;
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut client_work).cast()),
            Default::default(),
        )?;
    }
    let (picture, place) = ui::capture::window(hwnd)?;
    let (width, height) = picture.size();
    println!(
        "zoomed={} work top={} window rect={:?}",
        unsafe { IsZoomed(hwnd) }.as_bool(),
        client_work.top,
        (outer.left, outer.top, outer.right, outer.bottom)
    );
    println!(
        "reported frame={:?} picture {width}x{height} drawn at {:?}",
        (frame.left, frame.top, frame.right, frame.bottom),
        (place.left, place.top, place.right, place.bottom)
    );

    // The top part of the window, clear of the dock.
    // From below the menu bar, which covers what a maximized window sticks out above.
    let top = frame.top.max(client_work.top);
    let skip = (top - place.top as i32).max(0) as usize;
    let rows = 260.min(frame.bottom - top);
    let area = RECT {
        top,
        bottom: top + rows,
        ..frame
    };
    let mine = [(40, 20), (200, 60), (400, 120), (100, 200)]
        .iter()
        .all(|&(x, y)| unsafe {
            GetAncestor(
                WindowFromPoint(POINT {
                    x: frame.left + x,
                    y: top + y,
                }),
                GA_ROOT,
            ) == hwnd
        });
    if !mine {
        println!("something covers the window; not comparing");
        return Ok(());
    }
    let seen = screen(area);
    let across = (area.right - area.left) as usize;
    let used = picture.pixels();
    // Mean difference when the picture is moved by (dx, dy) against the screen.
    let score = |dx: i32, dy: i32| {
        let (mut total, mut count) = (0u64, 0u64);
        for y in (12..rows - 12).step_by(1) {
            for x in (12..across as i32 - 12).step_by(3) {
                let (px, py) = (x + dx, y + dy + skip as i32);
                if px >= 0 && py >= 0 && (px as usize) < width && (py as usize) < height {
                    total += u64::from(difference(
                        seen[y as usize * across + x as usize],
                        used[py as usize * width + px as usize],
                    ));
                    count += 1;
                }
            }
        }
        total as f64 / count.max(1) as f64
    };
    let mut best = (score(0, 0), 0, 0);
    for dy in -12..=12 {
        for dx in -12..=12 {
            let s = score(dx, dy);
            if s < best.0 {
                best = (s, dx, dy);
            }
        }
    }
    println!(
        "difference as drawn: {:.1}; best {:.1} when shifted by dx={} dy={}",
        score(0, 0),
        best.0,
        best.1,
        best.2
    );
    for (from, to) in [(0, 2), (2, 30), (30, 80), (80, 160), (160, 260)] {
        let (mut total, mut count) = (0u64, 0u64);
        let mut middle = (0, 0);
        for y in from..to.min(rows) {
            for x in 12..across.min(width) - 12 {
                let py = y as usize + skip;
                if py < height {
                    total += u64::from(difference(
                        seen[y as usize * across + x],
                        used[py * width + x],
                    ));
                    count += 1;
                    if x == across / 2 {
                        middle = (
                            seen[y as usize * across + x] & 0xFF_FFFF,
                            used[py * width + x] & 0xFF_FFFF,
                        );
                    }
                }
            }
        }
        println!(
            "  rows {from:>3}-{to:<3}: mean difference {:>6.1}   sample screen={:06X} picture={:06X}",
            total as f64 / count.max(1) as f64,
            middle.0,
            middle.1
        );
    }
    Ok(())
}
