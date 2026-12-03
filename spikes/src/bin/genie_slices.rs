//! Spike: a genie effect without injecting into other processes, by moving many thin
//! DWM thumbnail slices of the (already minimized) window along the genie curve.
//! Only our own windows are involved.

use std::cell::Cell;
use std::time::{Duration, Instant};

use spikes::*;
use ui::gfx::Gfx;
use ui::glass::GlassWindow;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

const CLASS: PCWSTR = w!("LumidockSpikeGenieTarget");
const WINDOW: RECT = RECT {
    left: 200,
    top: 120,
    right: 1000,
    bottom: 620,
};
const AREA: RECT = RECT {
    left: 150,
    top: 80,
    right: 1450,
    bottom: 1060,
};
/// Where the dock icon would be.
const ICON: (f32, f32, f32) = (1250.0, 990.0, 70.0); // centre x, top, width
const DURATION: Duration = Duration::from_millis(450);

thread_local! {
    static EVENT: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
}

extern "system" fn paint_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let white = CreateSolidBrush(COLORREF(0x00F0F0F0));
        FillRect(dc, &rc, white);
        let _ = DeleteObject(white.into());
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
        let _ = EndPaint(hwnd, &ps);
        LRESULT(0)
    }
}

extern "system" fn plain_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let brush = CreateSolidBrush(COLORREF(0x00503020));
        FillRect(dc, &rc, brush);
        let _ = DeleteObject(brush.into());
        let _ = EndPaint(hwnd, &ps);
        LRESULT(0)
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Destination rectangle of the source band `from..to` (0 = top, 1 = bottom) at time `t`.
fn slice(window: RECT, from: f32, to: f32, t: f32) -> RECT {
    let (x0, x1) = (window.left as f32, window.right as f32);
    let (y0, height) = (window.top as f32, (window.bottom - window.top) as f32);
    let (icon_x, icon_y, icon_w) = ICON;
    // First the lower edge reaches for the icon, then everything slides into it.
    let bend = smooth(t / 0.45);
    let slide = smooth((t - 0.25) / 0.75);
    let y_of = |v: f32| (y0 + v * height + slide * (icon_y - y0)).min(icon_y);
    let (top, bottom) = (y_of(from), y_of(to));
    let down = smooth(((top + bottom) / 2.0 - y0) / (icon_y - y0));
    let pull = bend * down;
    let left = x0 + (icon_x - icon_w / 2.0 - x0) * pull;
    let right = x1 + (icon_x + icon_w / 2.0 - x1) * pull;
    RECT {
        left: left.round() as i32,
        top: top.round() as i32,
        right: right.round() as i32,
        bottom: bottom.round() as i32,
    }
}

struct Slices(Vec<isize>, SIZE);

impl Slices {
    fn new(overlay: HWND, source: HWND, count: usize) -> windows::core::Result<Self> {
        let mut thumbnails = Vec::new();
        let mut size = SIZE::default();
        for _ in 0..count {
            let thumbnail = unsafe { DwmRegisterThumbnail(overlay, source)? };
            size = unsafe { DwmQueryThumbnailSourceSize(thumbnail)? };
            thumbnails.push(thumbnail);
        }
        Ok(Self(thumbnails, size))
    }

    fn set(&self, t: f32) -> windows::core::Result<()> {
        let count = self.0.len();
        for (i, &thumbnail) in self.0.iter().enumerate() {
            let (from, to) = (i as f32 / count as f32, (i + 1) as f32 / count as f32);
            let destination = slice(WINDOW, from, to, t);
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE,
                rcDestination: destination,
                rcSource: RECT {
                    left: 0,
                    top: (from * self.1.cy as f32).round() as i32,
                    right: self.1.cx,
                    bottom: (to * self.1.cy as f32).round() as i32,
                },
                fVisible: (destination.bottom > destination.top).into(),
                ..Default::default()
            };
            unsafe { DwmUpdateThumbnailProperties(thumbnail, &properties)? };
        }
        Ok(())
    }
}

impl Drop for Slices {
    fn drop(&mut self) {
        for &thumbnail in &self.0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(thumbnail);
            }
        }
    }
}

unsafe extern "system" fn on_minimize(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    EVENT.set(Some((Instant::now(), unsafe { IsIconic(hwnd).as_bool() })));
}

/// Turns the system's minimize animation off, and back on when dropped. Not persisted.
struct NoAnimation(ANIMATIONINFO);

impl NoAnimation {
    fn new() -> windows::core::Result<Self> {
        let mut original = ANIMATIONINFO {
            cbSize: size_of::<ANIMATIONINFO>() as u32,
            iMinAnimate: 0,
        };
        unsafe {
            SystemParametersInfoW(
                SPI_GETANIMATION,
                original.cbSize,
                Some((&raw mut original).cast()),
                Default::default(),
            )?;
        }
        println!(
            "system minimize animation is currently {}",
            original.iMinAnimate
        );
        Self::set(0)?;
        Ok(Self(original))
    }

    fn set(value: i32) -> windows::core::Result<()> {
        let mut info = ANIMATIONINFO {
            cbSize: size_of::<ANIMATIONINFO>() as u32,
            iMinAnimate: value,
        };
        unsafe {
            SystemParametersInfoW(
                SPI_SETANIMATION,
                info.cbSize,
                Some((&raw mut info).cast()),
                Default::default(),
            )
        }
    }
}

impl Drop for NoAnimation {
    fn drop(&mut self) {
        let _ = Self::set(self.0.iMinAnimate);
        println!(
            "system minimize animation restored to {}",
            self.0.iMinAnimate
        );
    }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    if std::env::args().nth(1).as_deref() == Some("target") {
        let _queue = init()?;
        let window = create_window(
            CLASS,
            Some(paint_proc),
            WINDOW_EX_STYLE(0),
            WS_OVERLAPPEDWINDOW,
            WINDOW,
        )?;
        unsafe {
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        pump_for(Duration::from_secs(30));
        return Ok(());
    }

    let gfx = Gfx::new()?;
    let backdrop = create_window(
        w!("LumidockSpikeGenieBackdrop"),
        Some(plain_proc),
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        WS_POPUP,
        AREA,
    )?;
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .arg("target")
        .spawn()?;
    pump_for(Duration::from_millis(1500));
    let source = unsafe { FindWindowW(CLASS, None)? };
    let pid = child.id();

    let _animation = NoAnimation::new()?;
    let hook = unsafe {
        SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZESTART,
            None,
            Some(on_minimize),
            pid,
            0,
            WINEVENT_OUTOFCONTEXT,
        )
    };
    for round in 0..3 {
        EVENT.set(None);
        let asked = Instant::now();
        unsafe {
            PostMessageW(
                Some(source),
                WM_SYSCOMMAND,
                WPARAM(SC_MINIMIZE as usize),
                LPARAM(0),
            )?;
        }
        while EVENT.get().is_none() && asked.elapsed() < Duration::from_secs(2) {
            pump_for(Duration::from_millis(1));
        }
        match EVENT.get() {
            Some((at, iconic)) => println!(
                "round {round}: notice {:.1} ms after the request, already minimized={iconic}",
                (at - asked).as_secs_f64() * 1000.0
            ),
            None => println!("round {round}: no notice"),
        }
        pump_for(Duration::from_millis(300));
        unsafe {
            let _ = ShowWindow(source, SW_SHOWNOACTIVATE);
        }
        pump_for(Duration::from_millis(400));
    }
    unsafe {
        let _ = UnhookWinEvent(hook);
        PostMessageW(
            Some(source),
            WM_SYSCOMMAND,
            WPARAM(SC_MINIMIZE as usize),
            LPARAM(0),
        )?;
    }
    pump_for(Duration::from_millis(600));

    unsafe {
        let _ = ShowWindow(backdrop, SW_SHOWNOACTIVATE);
    }
    let overlay = GlassWindow::new(&gfx, w!("LumidockSpikeGenieOverlay"), Some(plain_proc))?;
    overlay.set_window(RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    })?;
    overlay.set_visible(true);
    pump_for(Duration::from_millis(300));

    for count in [60usize, 120] {
        let started = Instant::now();
        let slices = Slices::new(overlay.hwnd(), source, count)?;
        slices.set(0.0)?;
        println!(
            "{count} slices: set up in {:.1} ms, source {}x{}",
            started.elapsed().as_secs_f64() * 1000.0,
            slices.1.cx,
            slices.1.cy
        );
        // Timing run, paced by the compositor.
        let mut updates = Vec::new();
        let mut frames = Vec::new();
        let begin = Instant::now();
        let mut previous = begin;
        while begin.elapsed() < DURATION {
            let t = begin.elapsed().as_secs_f32() / DURATION.as_secs_f32();
            let update = Instant::now();
            slices.set(t)?;
            updates.push(update.elapsed().as_secs_f64() * 1000.0);
            unsafe { DwmFlush()? };
            frames.push(previous.elapsed().as_secs_f64() * 1000.0);
            previous = Instant::now();
        }
        updates.sort_by(f64::total_cmp);
        frames.sort_by(f64::total_cmp);
        println!(
            "  {} frames in {} ms: update median {:.2} ms max {:.2} ms; frame median {:.1} ms max {:.1} ms",
            frames.len(),
            DURATION.as_millis(),
            updates[updates.len() / 2],
            updates[updates.len() - 1],
            frames[frames.len() / 2],
            frames[frames.len() - 1]
        );
        // Still pictures of two moments.
        for (name, t) in [("early", 0.3), ("late", 0.6)] {
            slices.set(t)?;
            pump_for(Duration::from_millis(250));
            capture_screen(AREA, &format!("spikes/out/genie-{count}-{name}.png"))?;
        }
    }
    child.kill()?;
    child.wait()?;
    Ok(())
}
