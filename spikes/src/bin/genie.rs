//! Spike: cost of the CPU genie (capture, then warp frames into a layered window).
//! Only our own windows are involved, and only the area we cover is captured.
//! The window-slice approach without injection is in `genie_slices.rs`.

use std::time::{Duration, Instant};

use spikes::*;
use ui::sprite::Sprite;
use ui::warp::{Effect, Frame};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const AREA: RECT = RECT {
    left: 150,
    top: 80,
    right: 1450,
    bottom: 1060,
};
const DURATION: Duration = Duration::from_millis(450);

extern "system" fn paint_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let back = CreateSolidBrush(COLORREF(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32));
        FillRect(dc, &rc, back);
        let _ = DeleteObject(back.into());
        if GetWindowLongPtrW(hwnd, GWLP_USERDATA) > 0x00800000 {
            // A grid, so the distortion is easy to judge.
            let line = CreateSolidBrush(COLORREF(0x00A06020));
            for x in (0..rc.right).step_by(80) {
                FillRect(
                    dc,
                    &RECT {
                        left: x,
                        top: 0,
                        right: x + 4,
                        bottom: rc.bottom,
                    },
                    line,
                );
            }
            for y in (0..rc.bottom).step_by(60) {
                FillRect(
                    dc,
                    &RECT {
                        left: 0,
                        top: y,
                        right: rc.right,
                        bottom: y + 4,
                    },
                    line,
                );
            }
            let _ = DeleteObject(line.into());
        }
        let _ = EndPaint(hwnd, &ps);
        LRESULT(0)
    }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    let backdrop = create_window(
        w!("LumidockSpikeGenieBackdrop"),
        Some(paint_proc),
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        WS_POPUP,
        AREA,
    )?;
    unsafe {
        SetWindowLongPtrW(backdrop, GWLP_USERDATA, 0x00503020);
        let _ = ShowWindow(backdrop, SW_SHOWNOACTIVATE);
    }
    let icon = Frame {
        left: 1215.0,
        top: 960.0,
        right: 1285.0,
        bottom: 1030.0,
    };
    let sizes = [
        (
            "normal",
            RECT {
                left: 200,
                top: 120,
                right: 1000,
                bottom: 620,
            },
        ),
        (
            "large",
            RECT {
                left: 0,
                top: 30,
                right: 1920,
                bottom: 1030,
            },
        ),
    ];
    for (name, rect) in sizes {
        let target = create_window(
            w!("LumidockSpikeGenieTarget"),
            Some(paint_proc),
            WS_EX_TOPMOST,
            WS_OVERLAPPEDWINDOW,
            rect,
        )?;
        unsafe {
            SetWindowLongPtrW(target, GWLP_USERDATA, 0x00F0F0F0);
            let _ = ShowWindow(target, SW_SHOWNOACTIVATE);
        }
        pump_for(Duration::from_millis(600));

        let mut shot = None;
        for _ in 0..3 {
            let started = Instant::now();
            let (picture, frame) = ui::capture::window(target)?;
            let (w, h) = picture.size();
            println!(
                "{name}: captured {w}x{h} in {:.1} ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
            shot = Some((picture, frame));
        }
        let (picture, frame) = shot.ok_or("no capture")?;
        unsafe { DestroyWindow(target)? };

        for effect in [Effect::Genie, Effect::Scale] {
            let started = Instant::now();
            let mut sprite = Sprite::new(frame.union(&icon))?;
            sprite.frame(&picture, effect, frame, icon, 0.0)?;
            println!(
                "{name} {effect:?}: first frame ready after {:.1} ms",
                started.elapsed().as_secs_f64() * 1000.0
            );
            let begin = Instant::now();
            let mut previous = begin;
            let mut draws = Vec::new();
            let mut frames = Vec::new();
            while begin.elapsed() < DURATION {
                let t = begin.elapsed().as_secs_f32() / DURATION.as_secs_f32();
                let draw = Instant::now();
                sprite.frame(&picture, effect, frame, icon, t)?;
                draws.push(draw.elapsed().as_secs_f64() * 1000.0);
                unsafe { DwmFlush()? };
                pump_for(Duration::ZERO);
                frames.push(previous.elapsed().as_secs_f64() * 1000.0);
                previous = Instant::now();
            }
            draws.sort_by(f64::total_cmp);
            frames.sort_by(f64::total_cmp);
            println!(
                "  {} frames: draw median {:.1} ms max {:.1} ms; frame median {:.1} ms max {:.1} ms",
                frames.len(),
                draws[draws.len() / 2],
                draws[draws.len() - 1],
                frames[frames.len() / 2],
                frames[frames.len() - 1]
            );
            if name == "normal" && effect == Effect::Genie {
                for (moment, t) in [("early", 0.3), ("late", 0.6)] {
                    sprite.frame(&picture, effect, frame, icon, t)?;
                    pump_for(Duration::from_millis(250));
                    capture_screen(AREA, &format!("spikes/out/genie-{moment}.png"))?;
                }
            }
        }
    }
    unsafe { DestroyWindow(backdrop)? };
    Ok(())
}
