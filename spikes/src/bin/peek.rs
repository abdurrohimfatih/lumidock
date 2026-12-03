//! Spike: can we trigger Windows' own "Aero Peek"? It uses an undocumented dwmapi
//! export. All windows involved are ours, and only their area is captured.

use std::time::Duration;

use spikes::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HRESULT, PCSTR, PCWSTR, w};

type Activate = unsafe extern "system" fn(BOOL, HWND, HWND, u32, usize) -> HRESULT;

/// `PEEK_WINDOW`
const WINDOW: u32 = 3;

extern "system" fn paint_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let brush = CreateSolidBrush(COLORREF(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32));
        FillRect(dc, &rc, brush);
        let _ = DeleteObject(brush.into());
        let _ = EndPaint(hwnd, &ps);
        LRESULT(0)
    }
}

fn window(
    class: PCWSTR,
    color: u32,
    ex: WINDOW_EX_STYLE,
    style: WINDOW_STYLE,
    rect: RECT,
) -> windows::core::Result<HWND> {
    let hwnd = create_window(class, Some(paint_proc), ex, style, rect)?;
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, color as isize);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
    Ok(hwnd)
}

fn pixel_of(path: &str) -> std::result::Result<String, Box<dyn std::error::Error>> {
    let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path)?));
    let mut reader = decoder.read_info()?;
    let mut data = vec![0; reader.output_buffer_size().ok_or("size")?];
    let info = reader.next_frame(&mut data)?;
    let middle = (info.height / 2 * info.width + info.width / 2) as usize * 4;
    Ok(match [data[middle], data[middle + 1], data[middle + 2]] {
        [r, g, _] if g > 150 && r < 100 => "GREEN (target)".into(),
        [r, g, _] if r > 150 && g < 100 => "RED (cover)".into(),
        [r, g, b] => format!("other ({r},{g},{b})"),
    })
}

fn load() -> std::result::Result<Activate, Box<dyn std::error::Error>> {
    unsafe {
        let dwmapi = LoadLibraryW(w!("dwmapi.dll"))?;
        let address = GetProcAddress(dwmapi, PCSTR(113 as *const u8)).ok_or("no export 113")?;
        Ok(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            Activate,
        >(address))
    }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    // `peek die <hwnd>`: turn the peek on and exit without turning it off.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [mode, target] = args.as_slice()
        && mode == "die"
    {
        let target = HWND(target.parse::<isize>()? as *mut _);
        let own = window(
            w!("LumidockSpikePeekOwner"),
            0x00808080,
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            WS_POPUP,
            RECT {
                left: 100,
                top: 100,
                right: 160,
                bottom: 160,
            },
        )?;
        let activate = load()?;
        println!("  child activate -> {:?}", unsafe {
            activate(BOOL(1), target, own, WINDOW, 0)
        });
        pump_for(Duration::from_millis(800));
        std::process::exit(0);
    }
    let area = RECT {
        left: 500,
        top: 300,
        right: 1100,
        bottom: 700,
    };
    // Target underneath, a topmost cover over the same area.
    let target = window(
        w!("LumidockSpikePeekTarget"),
        0x0000C800,
        WINDOW_EX_STYLE(0),
        WS_OVERLAPPEDWINDOW,
        area,
    )?;
    let cover = window(
        w!("LumidockSpikePeekCover"),
        0x000000D0,
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        WS_POPUP,
        area,
    )?;
    // Stands for the dock: should stay visible during the peek.
    let keep_area = RECT {
        left: 500,
        top: 740,
        right: 1100,
        bottom: 800,
    };
    let keep = window(
        w!("LumidockSpikePeekKeep"),
        0x00C800C8,
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        WS_POPUP,
        keep_area,
    )?;
    unsafe {
        let yes = BOOL(1);
        DwmSetWindowAttribute(
            keep,
            DWMWA_EXCLUDED_FROM_PEEK,
            (&raw const yes).cast(),
            size_of::<BOOL>() as u32,
        )?;
    }

    let activate = load()?;
    pump_for(Duration::from_millis(800));
    let shot = |name: &str| -> std::result::Result<(), Box<dyn std::error::Error>> {
        let path = format!("spikes/out/peek-{name}.png");
        capture_screen(area, &path)?;
        println!("  {name}: centre of the area is {}", pixel_of(&path)?);
        Ok(())
    };
    shot("before")?;

    for minimized in [false, true] {
        if minimized {
            unsafe {
                let _ = ShowWindow(target, SW_SHOWMINNOACTIVE);
            }
            pump_for(Duration::from_millis(800));
        }
        println!("target minimized: {minimized}");
        let result = unsafe { activate(BOOL(1), target, keep, WINDOW, 0) };
        println!("  activate -> {result:?}");
        pump_for(Duration::from_millis(900));
        shot(if minimized { "peek-minimized" } else { "peek" })?;
        capture_screen(keep_area, "spikes/out/peek-keep.png")?;
        println!(
            "  excluded window shows: {}",
            pixel_of("spikes/out/peek-keep.png")?
        );
        let result = unsafe { activate(BOOL(0), target, keep, WINDOW, 0) };
        println!("  deactivate -> {result:?}");
        pump_for(Duration::from_millis(700));
        shot("after")?;
    }
    println!("process dies while peeking:");
    unsafe {
        let _ = ShowWindow(target, SW_SHOWNOACTIVATE);
    }
    pump_for(Duration::from_millis(800));
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .args(["die", &(target.0 as isize).to_string()])
        .spawn()?;
    pump_for(Duration::from_millis(500));
    shot("child-peeking")?;
    child.wait()?;
    pump_for(Duration::from_millis(900));
    shot("child-dead")?;
    // Whatever the answer, leave the desktop normal.
    // As a watchdog would: from another process, without the dead one's windows.
    println!("  cleanup -> {:?}", unsafe {
        activate(BOOL(0), HWND::default(), HWND::default(), WINDOW, 0)
    });
    pump_for(Duration::from_millis(900));
    shot("child-cleaned")?;
    println!("  cleanup -> {:?}", unsafe {
        activate(BOOL(0), target, keep, WINDOW, 0)
    });
    unsafe {
        let _ = DestroyWindow(target);
        let _ = DestroyWindow(cover);
        let _ = DestroyWindow(keep);
    }
    Ok(())
}
