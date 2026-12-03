//! Spike: how fast can we grab a window right before it minimizes (genie effect)?
//! The target is our own window in a child process, so nothing of the user's is captured.

use std::time::{Duration, Instant};

use spikes::*;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::*;
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS: PCWSTR = w!("LumidockSpikeCaptureTarget");

extern "system" fn target_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let brush = CreateSolidBrush(COLORREF(0x00C08040));
        FillRect(dc, &rc, brush);
        let _ = DeleteObject(brush.into());
        let _ = EndPaint(hwnd, &ps);
        LRESULT(0)
    }
}

fn run_target() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let hwnd = create_window(
        CLASS,
        Some(target_proc),
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        WS_OVERLAPPEDWINDOW,
        RECT {
            left: 200,
            top: 100,
            right: 1500,
            bottom: 950,
        },
    )?;
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    pump_for(Duration::from_secs(15));
    Ok(())
}

fn print_window(hwnd: HWND) -> Result<(bool, Duration)> {
    unsafe {
        let mut rc = RECT::default();
        GetWindowRect(hwnd, &mut rc)?;
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, rc.right - rc.left, rc.bottom - rc.top);
        let old = SelectObject(mem, bmp.into());
        let start = Instant::now();
        // 2 = PW_RENDERFULLCONTENT, needed for DirectComposition content.
        let ok = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(2)).as_bool();
        let elapsed = start.elapsed();
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        Ok((ok, elapsed))
    }
}

/// Time from nothing to the first captured frame of `hwnd`.
fn graphics_capture(hwnd: HWND, device: &IDirect3DDevice) -> Result<Option<Duration>> {
    let start = Instant::now();
    let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
    let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd)? };
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        device,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        item.Size()?,
    )?;
    let session = pool.CreateCaptureSession(&item)?;
    let _ = session.SetIsBorderRequired(false);
    session.StartCapture()?;
    let mut result = None;
    while start.elapsed() < Duration::from_millis(1000) {
        if pool.TryGetNextFrame().is_ok() {
            result = Some(start.elapsed());
            break;
        }
        pump_for(Duration::from_millis(1));
    }
    session.Close()?;
    pool.Close()?;
    Ok(result)
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    if std::env::args().nth(1).as_deref() == Some("target") {
        return run_target();
    }
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .arg("target")
        .spawn()?;
    pump_for(Duration::from_secs(1));
    let hwnd = unsafe { FindWindowW(CLASS, None)? };

    print_stats("before capture");
    for _ in 0..3 {
        let (ok, t) = print_window(hwnd)?;
        println!("PrintWindow: ok={ok} {:.1} ms", t.as_secs_f64() * 1000.0);
    }
    print_stats("after PrintWindow");

    {
        let d3d = d3d_device()?;
        let device: IDirect3DDevice =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&d3d.cast::<IDXGIDevice>()?)? }.cast()?;
        print_stats("capture device ready");
        for _ in 0..3 {
            match graphics_capture(hwnd, &device) {
                Ok(Some(t)) => println!(
                    "GraphicsCapture first frame: {:.1} ms",
                    t.as_secs_f64() * 1000.0
                ),
                Ok(None) => println!("GraphicsCapture: no frame within 1 s"),
                Err(e) => println!("GraphicsCapture failed: {e}"),
            }
        }
        print_stats("after GraphicsCapture");
    }
    pump_for(Duration::from_secs(3));
    print_stats("device released");

    child.kill()?;
    child.wait()?;
    Ok(())
}
