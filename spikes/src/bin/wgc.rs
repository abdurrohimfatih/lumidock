//! Spike: picture another window with Windows.Graphics.Capture, which shows nothing on
//! screen. Usage: `wgc <hwnd> <output.png> [warp|hardware]`.

use std::time::{Duration, Instant};

use spikes::*;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

extern "system" fn plain(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn hidden_mirror(
    source: HWND,
    offscreen: bool,
) -> std::result::Result<HWND, Box<dyn std::error::Error>> {
    let mut frame = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            source,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut frame).cast(),
            size_of::<RECT>() as u32,
        )?;
    }
    let mut placement = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    unsafe { GetWindowPlacement(source, &mut placement)? };
    let normal = placement.rcNormalPosition;
    let (mut width, mut height) = (frame.right - frame.left, frame.bottom - frame.top);
    if unsafe { IsIconic(source) }.as_bool() {
        (width, height) = (normal.right - normal.left, normal.bottom - normal.top);
    }
    let (left, top) = if offscreen {
        (-20000, -20000)
    } else {
        (normal.left, normal.top)
    };
    let mirror = create_window(
        w!("LumidockSpikeHiddenMirror"),
        Some(plain),
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        WS_POPUP,
        RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        },
    )?;
    unsafe {
        let thumbnail = DwmRegisterThumbnail(mirror, source)?;
        let properties = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
            rcDestination: RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: height,
            },
            fVisible: true.into(),
            ..Default::default()
        };
        DwmUpdateThumbnailProperties(thumbnail, &properties)?;
        SetWindowPos(
            mirror,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )?;
        DwmFlush()?;
    }
    Ok(mirror)
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    let mut args = std::env::args().skip(1);
    let window = HWND(args.next().ok_or("hwnd")?.parse::<isize>()? as *mut _);
    let output = args.next().ok_or("output")?;
    // "offscreen" or "bottom": capture a hidden window of ours showing `window`'s
    // thumbnail instead of `window` itself.
    let mode = args.next().unwrap_or_default();
    let driver = D3D_DRIVER_TYPE_WARP;
    let window = if mode.is_empty() {
        window
    } else {
        hidden_mirror(window, mode == "offscreen")?
    };

    let started = Instant::now();
    let mut d3d = None;
    let mut context = None;
    unsafe {
        D3D11CreateDevice(
            None,
            driver,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut d3d),
            None,
            Some(&mut context),
        )?;
    }
    let (d3d, context) = (d3d.ok_or("device")?, context.ok_or("context")?);
    let device: IDirect3DDevice =
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&d3d.cast::<IDXGIDevice>()?)? }.cast()?;
    let device_ms = started.elapsed().as_secs_f64() * 1000.0;

    for attempt in 0..3 {
        let started = Instant::now();
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(window)? };
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            1,
            size,
        )?;
        let session = pool.CreateCaptureSession(&item)?;
        let border = session.SetIsBorderRequired(false);
        let _ = session.SetIsCursorCaptureEnabled(false);
        session.StartCapture()?;
        let frame = loop {
            if let Ok(frame) = pool.TryGetNextFrame() {
                break frame;
            }
            if started.elapsed() > Duration::from_millis(800) {
                return Err("no frame within 800 ms".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let mut description = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut description) };
        description.Usage = D3D11_USAGE_STAGING;
        description.BindFlags = 0;
        description.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        description.MiscFlags = 0;
        let mut staging = None;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let (width, height) = (size.Width as usize, size.Height as usize);
        let mut rgba = vec![0u8; width * height * 4];
        unsafe {
            d3d.CreateTexture2D(&description, None, Some(&mut staging))?;
            let staging = staging.ok_or("staging")?;
            context.CopyResource(&staging, &texture);
            context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            for y in 0..height {
                let row = std::slice::from_raw_parts(
                    (mapped.pData as *const u8).add(y * mapped.RowPitch as usize),
                    width * 4,
                );
                for x in 0..width {
                    let p = &row[x * 4..x * 4 + 4];
                    rgba[(y * width + x) * 4..][..4].copy_from_slice(&[p[2], p[1], p[0], 255]);
                }
            }
            context.Unmap(&staging, 0);
        }
        let took = started.elapsed().as_secs_f64() * 1000.0;
        session.Close()?;
        pool.Close()?;
        println!(
            "attempt {attempt}: {width}x{height} in {took:.0} ms (device {device_ms:.0} ms), border off: {}",
            border.is_ok() && !session.IsBorderRequired().unwrap_or(true)
        );
        if attempt == 2 {
            let file = std::io::BufWriter::new(std::fs::File::create(&output)?);
            let mut encoder = png::Encoder::new(file, width as u32, height as u32);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&rgba)?;
        }
    }
    print_stats("with capture device");
    let _ = d3d;
    Ok(())
}
