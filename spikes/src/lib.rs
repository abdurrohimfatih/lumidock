//! Shared helpers for the stage 0 risk prototypes. Throwaway code.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::*;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessHandleCount};
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Initializes WinRT, DPI awareness and the dispatcher queue Composition needs.
pub fn init() -> Result<windows::System::DispatcherQueueController> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        RoInitialize(RO_INIT_SINGLETHREADED)?;
        CreateDispatcherQueueController(DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        })
    }
}

pub fn create_window(
    class: PCWSTR,
    wndproc: WNDPROC,
    ex_style: WINDOW_EX_STYLE,
    style: WINDOW_STYLE,
    rect: RECT,
) -> Result<HWND> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let wc = WNDCLASSW {
            lpfnWndProc: wndproc,
            hInstance: instance,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            ex_style,
            class,
            class,
            style,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

/// Pumps messages for `duration`, sleeping while idle.
pub fn pump_for(duration: Duration) {
    let end = Instant::now() + duration;
    let mut msg = MSG::default();
    loop {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let now = Instant::now();
            if now >= end {
                break;
            }
            let wait = (end - now).as_millis().min(u32::MAX as u128) as u32;
            MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT);
        }
    }
}

pub fn d3d_device() -> Result<ID3D11Device> {
    let mut device = None;
    let driver = if std::env::var_os("SPIKE_WARP").is_some() {
        D3D_DRIVER_TYPE_WARP
    } else {
        D3D_DRIVER_TYPE_HARDWARE
    };
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    Ok(device.expect("D3D11CreateDevice succeeded without a device"))
}

pub fn d2d_device(d3d: &ID3D11Device) -> Result<ID2D1Device> {
    unsafe {
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)
    }
}

pub struct ProcessStats {
    pub private_mb: f64,
    pub working_set_mb: f64,
    pub handles: u32,
}

pub fn process_stats() -> Result<ProcessStats> {
    unsafe {
        let mut mem = PROCESS_MEMORY_COUNTERS_EX::default();
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&raw mut mem).cast(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        )?;
        let mut handles = 0;
        GetProcessHandleCount(GetCurrentProcess(), &mut handles)?;
        Ok(ProcessStats {
            private_mb: mem.PrivateUsage as f64 / 1_048_576.0,
            working_set_mb: mem.WorkingSetSize as f64 / 1_048_576.0,
            handles,
        })
    }
}

pub fn print_stats(label: &str) {
    match process_stats() {
        Ok(s) => println!(
            "[{label}] private={:.1} MB  working_set={:.1} MB  handles={}",
            s.private_mb, s.working_set_mb, s.handles
        ),
        Err(e) => println!("[{label}] stats failed: {e}"),
    }
}

/// Saves a screen rectangle as PNG. Only used on rectangles covered by our own windows.
pub fn capture_screen(
    rect: RECT,
    path: &str,
) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let blit = BitBlt(
            mem,
            0,
            0,
            w,
            h,
            Some(screen),
            rect.left,
            rect.top,
            SRCCOPY | CAPTUREBLT,
        );
        SelectObject(mem, old);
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
        let lines = GetDIBits(
            mem,
            bmp,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        blit?;
        if lines == 0 {
            return Err("GetDIBits returned no lines".into());
        }
    }
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        px[3] = 255;
    }
    if let Some(dir) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(dir)?;
    }
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, w as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(())
}
