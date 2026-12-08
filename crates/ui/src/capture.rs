//! A still picture of another window, for the minimize animation.
//!
//! The window is not asked to paint itself, and nothing appears on screen:
//!
//! 1. DWM draws a thumbnail of the window in a window of ours that lies far off screen;
//! 2. Windows.Graphics.Capture reads that hidden window.
//!
//! The hidden window and the capture of it are kept between pictures.
//!
//! Neither step alone does it. `PrintWindow` hands over a black picture for browsers and
//! the splash screen for Store apps at the moment a window is about to be minimized;
//! Graphics.Capture gets no frame at all from a window in that state; and copying a
//! thumbnail from the screen means showing it, which flickers.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
    DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED, DwmFlush, DwmGetWindowAttribute,
    DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLACK_BRUSH, BitBlt, CAPTUREBLT, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, GetMonitorInfoW,
    GetStockObject, HBITMAP, HBRUSH, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsZoomed, RegisterClassW, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos, ShowWindow, WINDOWPOS,
    WM_WINDOWPOSCHANGING, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{BOOL, Error, Interface, PCWSTR, Result, factory, w};

use crate::warp::{Frame, Picture};

/// Corner radius of a Windows 11 window, in DIPs.
const CORNER: f32 = 8.0;

/// A top-down 32-bit bitmap selected into its own memory DC.
pub(crate) struct Dib {
    pub dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u32,
    len: usize,
}

impl Dib {
    pub fn new(width: usize, height: usize) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(Error::from_thread());
            }
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(bitmap) => bitmap,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let previous = SelectObject(dc, bitmap.into());
            Ok(Self {
                dc,
                bitmap,
                previous,
                bits: bits.cast(),
                len: width * height,
            })
        }
    }

    pub fn pixels(&mut self) -> &mut [u32] {
        // SAFETY: the section holds `len` pixels for as long as `self` lives, and
        // `&mut self` keeps this the only borrow.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.len)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// The visible frame of `hwnd` on screen, without the invisible resize borders.
pub fn frame_of(hwnd: HWND) -> Result<RECT> {
    let mut frame = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut frame).cast(),
            size_of::<RECT>() as u32,
        )?;
    }
    Ok(frame)
}

/// How long to wait for the frame.
const PATIENCE: Duration = Duration::from_millis(300);

const FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// Now, as capture frames are stamped: the performance counter in units of 100 ns.
fn now() -> Result<i64> {
    let (mut count, mut per_second) = (0i64, 0i64);
    unsafe {
        QueryPerformanceCounter(&mut count)?;
        QueryPerformanceFrequency(&mut per_second)?;
    }
    Ok((i128::from(count) * 10_000_000 / i128::from(per_second.max(1))) as i64)
}

/// Whether a frame shows what was asked for: drawn since then, and of the right size. An
/// older one, of the window with nothing in it, may still be waiting.
fn fresh(drawn: i64, asked: i64, size: SizeInt32, wanted: SizeInt32) -> bool {
    drawn >= asked && size == wanted
}

/// Where the hidden window lies: beyond any monitor, but not where Windows parks
/// minimized windows.
const OUT_OF_SIGHT: i32 = -20000;

extern "system" fn mirror_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_WINDOWPOSCHANGING {
        // The window stays for as long as lumidock runs, and must never come into view,
        // for instance when Windows gathers windows after a monitor is unplugged.
        // SAFETY: for this message the system passes a WINDOWPOS it lets us change.
        let place = unsafe { &mut *(lp.0 as *mut WINDOWPOS) };
        place.x = OUT_OF_SIGHT;
        place.y = OUT_OF_SIGHT;
        place.flags &= !SWP_NOMOVE;
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// A hidden window of ours, in which DWM draws its copy of another window.
struct Mirror {
    hwnd: HWND,
    thumbnail: isize,
}

impl Mirror {
    fn new(size: SizeInt32) -> Result<Self> {
        const CLASS: PCWSTR = w!("LumidockMirror");
        unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(mirror_proc),
                hInstance: instance,
                lpszClassName: CLASS,
                // See-through edges of the window blend with this.
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            // Fails harmlessly once the class exists.
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                PCWSTR::null(),
                WS_POPUP,
                OUT_OF_SIGHT,
                OUT_OF_SIGHT,
                size.Width,
                size.Height,
                None,
                None,
                Some(instance),
                None,
            )?;
            let mirror = Self { hwnd, thumbnail: 0 };
            let yes = BOOL(1);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                (&raw const yes).cast(),
                size_of::<BOOL>() as u32,
            );
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            // Capture needs a window that has been on screen, so to speak.
            DwmFlush()?;
            Ok(mirror)
        }
    }

    /// Draws `source` over the whole of the window.
    fn show(&mut self, source: HWND, size: SizeInt32) -> Result<()> {
        unsafe {
            self.thumbnail = DwmRegisterThumbnail(self.hwnd, source)?;
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
                rcDestination: RECT {
                    left: 0,
                    top: 0,
                    right: size.Width,
                    bottom: size.Height,
                },
                fVisible: true.into(),
                ..Default::default()
            };
            DwmUpdateThumbnailProperties(self.thumbnail, &properties)
        }
    }

    fn clear(&mut self) {
        if self.thumbnail != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.thumbnail);
            }
            self.thumbnail = 0;
        }
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        self.clear();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// The hidden window and the capture of it. Setting these up takes most of the time a first
/// picture takes, so they are kept for the next one.
struct Stage {
    mirror: Mirror,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
}

impl Stage {
    fn new(device: &IDirect3DDevice, size: SizeInt32) -> Result<Self> {
        let mirror = Mirror::new(size)?;
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(mirror.hwnd)? };
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(device, FORMAT, 1, size)?;
        let session = pool.CreateCaptureSession(&item)?;
        // Without this Windows draws a yellow frame around the captured window.
        session.SetIsBorderRequired(false)?;
        session.SetIsCursorCaptureEnabled(false)?;
        session.StartCapture()?;
        Ok(Self {
            mirror,
            pool,
            session,
            size,
        })
    }

    fn resize(&mut self, device: &IDirect3DDevice, size: SizeInt32) -> Result<()> {
        if size != self.size {
            unsafe {
                SetWindowPos(
                    self.mirror.hwnd,
                    None,
                    0,
                    0,
                    size.Width,
                    size.Height,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                )?;
            }
            self.pool.Recreate(device, FORMAT, 1, size)?;
            self.size = size;
        }
        Ok(())
    }

    /// The first frame drawn since `asked`.
    fn frame_since(&self, asked: i64) -> Result<Direct3D11CaptureFrame> {
        let begun = Instant::now();
        loop {
            let late = begun.elapsed() > PATIENCE;
            match self.pool.TryGetNextFrame() {
                Ok(frame)
                    if fresh(
                        frame.SystemRelativeTime()?.Duration,
                        asked,
                        frame.ContentSize()?,
                        self.size,
                    ) =>
                {
                    return Ok(frame);
                }
                Ok(_) if late => return Err(Error::empty()),
                Ok(_) => {}
                Err(e) if late => return Err(e),
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// A software Direct3D device, so no GPU memory is taken. Kept per thread once made.
struct Grabber {
    d3d: ID3D11Device,
    context: ID3D11DeviceContext,
    device: IDirect3DDevice,
    stage: Option<Stage>,
}

thread_local! {
    static GRABBER: RefCell<Option<Grabber>> = const { RefCell::new(None) };
}

impl Grabber {
    fn new() -> Result<Self> {
        let mut d3d = None;
        let mut context = None;
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                Some(&mut context),
            )?;
        }
        let (Some(d3d), Some(context)) = (d3d, context) else {
            return Err(Error::empty());
        };
        let device =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&d3d.cast::<IDXGIDevice>()?)? }.cast()?;
        Ok(Self {
            d3d,
            context,
            device,
            stage: None,
        })
    }

    /// Width, height and opaque pixels of what `source` shows, at `size`.
    fn grab(&mut self, source: HWND, size: SizeInt32) -> Result<(usize, usize, Vec<u32>)> {
        // Taken out while in use: after a failure it is not put back.
        let mut stage = match self.stage.take() {
            Some(stage) => stage,
            None => Stage::new(&self.device, size)?,
        };
        stage.resize(&self.device, size)?;
        while stage.pool.TryGetNextFrame().is_ok() {}
        stage.mirror.show(source, size)?;
        let frame = stage.frame_since(now()?)?;
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let pixels = self.read(&unsafe { access.GetInterface::<ID3D11Texture2D>()? })?;
        stage.mirror.clear();
        self.stage = Some(stage);
        Ok(pixels)
    }

    fn read(&self, texture: &ID3D11Texture2D) -> Result<(usize, usize, Vec<u32>)> {
        let mut description = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut description) };
        description.Usage = D3D11_USAGE_STAGING;
        description.BindFlags = 0;
        description.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        description.MiscFlags = 0;
        let (width, height) = (description.Width as usize, description.Height as usize);
        let mut pixels = Vec::with_capacity(width * height);
        unsafe {
            let mut staging = None;
            self.d3d
                .CreateTexture2D(&description, None, Some(&mut staging))?;
            let staging = staging.ok_or_else(Error::empty)?;
            self.context.CopyResource(&staging, texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            for y in 0..height {
                // SAFETY: a mapped row holds at least `width` BGRA pixels, 4-byte aligned.
                let row = std::slice::from_raw_parts(
                    mapped
                        .pData
                        .cast::<u8>()
                        .add(y * mapped.RowPitch as usize)
                        .cast::<u32>(),
                    width,
                );
                pixels.extend(row.iter().map(|p| p | 0xFF00_0000));
            }
            self.context.Unmap(&staging, 0);
        }
        Ok((width, height, pixels))
    }
}

fn attempt(
    grabber: &mut Option<Grabber>,
    source: HWND,
    size: SizeInt32,
) -> Result<(usize, usize, Vec<u32>)> {
    let ready = match grabber {
        Some(ready) => ready,
        None => grabber.insert(Grabber::new()?),
    };
    let result = ready.grab(source, size);
    if result.is_err() {
        // The device may have been lost; start afresh next time.
        *grabber = None;
    }
    result
}

fn grab(source: HWND, size: SizeInt32) -> Result<(usize, usize, Vec<u32>)> {
    GRABBER.with_borrow_mut(|grabber| {
        let kept = grabber.is_some();
        let result = attempt(grabber, source, size);
        // What was kept may no longer work (after sleep, say): once more from scratch.
        if result.is_err() && kept {
            return attempt(grabber, source, size);
        }
        result
    })
}

/// Lets go of what this thread keeps for taking pictures; call it before the thread ends.
pub fn release() {
    GRABBER.with_borrow_mut(|grabber| *grabber = None);
}

/// A maximized window may report a frame reaching beyond the work area (File Explorer
/// and Store apps do, by 9 pixels above), although nothing of it is shown there. Drawn
/// at that frame, the picture covers the menu bar and jumps when the window takes over.
fn shown_part(hwnd: HWND, frame: RECT) -> RECT {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let known = unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
    };
    if known.as_bool() {
        clip_maximized(frame, monitor.rcWork)
    } else {
        frame
    }
}

/// `frame` cut to `work` if it spans all of it, as only a maximized window does.
fn clip_maximized(frame: RECT, work: RECT) -> RECT {
    let spans = frame.left <= work.left
        && frame.top <= work.top
        && frame.right >= work.right
        && frame.bottom >= work.bottom;
    if spans { work } else { frame }
}

/// Pictures `hwnd` as it looks now. It must not have been moved off screen yet.
pub fn window(hwnd: HWND) -> Result<(Picture, Frame)> {
    let frame = shown_part(hwnd, frame_of(hwnd)?);
    let size = (frame.right - frame.left, frame.bottom - frame.top);
    if size.0 <= 0 || size.1 <= 0 || size.0 > 8192 || size.1 > 8192 {
        return Err(Error::empty());
    }
    let wanted = SizeInt32 {
        Width: size.0,
        Height: size.1,
    };
    let (width, height, mut pixels) = grab(hwnd, wanted)?;
    if !unsafe { IsZoomed(hwnd) }.as_bool() {
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        round_corners(&mut pixels, width, height, CORNER * dpi as f32 / 96.0);
    }
    let picture = Picture::new(width, height, pixels).ok_or_else(Error::empty)?;
    let place = Frame {
        left: frame.left as f32,
        top: frame.top as f32,
        right: frame.right as f32,
        bottom: frame.bottom as f32,
    };
    Ok((picture, place))
}

fn round_corners(pixels: &mut [u32], width: usize, height: usize, radius: f32) {
    let reach = (radius.ceil() as usize).min(width / 2).min(height / 2);
    for y in 0..reach {
        for x in 0..reach {
            let distance = (radius - x as f32 - 0.5).hypot(radius - y as f32 - 0.5);
            let cover = (radius - distance + 0.5).clamp(0.0, 1.0);
            if cover >= 1.0 {
                continue;
            }
            for (column, row) in [
                (x, y),
                (width - 1 - x, y),
                (x, height - 1 - y),
                (width - 1 - x, height - 1 - y),
            ] {
                let pixel = &mut pixels[row * width + column];
                // Premultiplied: every channel scales together.
                *pixel = u32::from_ne_bytes(
                    pixel
                        .to_ne_bytes()
                        .map(|c| (c as f32 * cover).round() as u8),
                );
            }
        }
    }
}

/// The colour most of `pixels` (0x00RRGGBB, as GDI hands them out) share: the median of each
/// channel. Unlike the mean it is not pulled towards the few pixels of text, icons and
/// buttons, so a plain bar gives exactly its own colour.
fn median_color(pixels: &[u32]) -> Option<[u8; 3]> {
    if pixels.is_empty() {
        return None;
    }
    let mut counts = [[0u32; 256]; 3];
    for pixel in pixels {
        counts[0][((pixel >> 16) & 0xFF) as usize] += 1;
        counts[1][((pixel >> 8) & 0xFF) as usize] += 1;
        counts[2][(pixel & 0xFF) as usize] += 1;
    }
    let middle = pixels.len() as u32 / 2;
    Some(counts.map(|histogram| {
        let mut seen = 0;
        for (value, count) in histogram.iter().enumerate() {
            seen += count;
            if seen > middle {
                return value as u8;
            }
        }
        255
    }))
}

/// The usual colour of what is on screen inside `area`, as red, green and blue: what is
/// seen there, which may be other windows. Reads the composed desktop with one copy of
/// the region, so it costs about as much as a thumbnail of it.
pub fn screen_color(area: RECT) -> Result<[u8; 3]> {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    if width <= 0 || height <= 0 || width > 8192 || height > 512 {
        return Err(Error::empty());
    }
    let mut dib = Dib::new(width as usize, height as usize)?;
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err(Error::from_thread());
        }
        let copied = BitBlt(
            dib.dc,
            0,
            0,
            width,
            height,
            Some(screen),
            area.left,
            area.top,
            SRCCOPY | CAPTUREBLT,
        );
        ReleaseDC(None, screen);
        copied?;
    }
    median_color(dib.pixels()).ok_or_else(Error::empty)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_frame_drawn_since_the_request_and_of_its_size_will_do() {
        let size = |width| SizeInt32 {
            Width: width,
            Height: 600,
        };
        assert!(fresh(100, 100, size(800), size(800)));
        assert!(!fresh(99, 100, size(800), size(800)));
        assert!(!fresh(101, 100, size(640), size(800)));
    }

    #[test]
    fn the_usual_colour_of_a_region_ignores_a_few_odd_pixels() {
        let bar = 0x00B044C4;
        let mut pixels = vec![bar; 100];
        // Text, an icon and a button.
        pixels[3] = 0x00FFFFFF;
        pixels[40..50].fill(0x00000000);
        assert_eq!(median_color(&pixels), Some([0xB0, 0x44, 0xC4]));
        assert_eq!(median_color(&[0x00102030; 5]), Some([0x10, 0x20, 0x30]));
        assert_eq!(median_color(&[]), None);
    }

    #[test]
    fn only_maximized_windows_are_cut_to_the_work_area() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let work = rect(0, 35, 1920, 1080);
        // Maximized: reaching above, under the menu bar.
        assert_eq!(clip_maximized(rect(0, 26, 1920, 1080), work), work);
        assert_eq!(clip_maximized(work, work), work);
        // A window merely dragged under the menu bar keeps its frame.
        let dragged = rect(300, 20, 900, 500);
        assert_eq!(clip_maximized(dragged, work), dragged);
    }
}
