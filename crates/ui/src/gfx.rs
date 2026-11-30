//! The per-thread graphics stack: one compositor and one set of drawing devices.

use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::System::DispatcherQueueController;
use windows::UI::Color;
use windows::UI::Composition::*;
use windows::Win32::Foundation::{HMODULE, POINT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Composition::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::core::*;

pub struct Gfx {
    pub compositor: Compositor,
    graphics: CompositionGraphicsDevice,
    dwrite: IDWriteFactory,
    // Composition needs this queue alive on the thread; declared last so it drops last.
    _queue: DispatcherQueueController,
}

impl Gfx {
    /// Call once, on the UI thread, before creating any window.
    pub fn new() -> Result<Self> {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
            RoInitialize(RO_INIT_SINGLETHREADED)?;
            let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            })?;
            let compositor = Compositor::new()?;

            let mut d3d = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                None,
            )?;
            let d3d: ID3D11Device = d3d.ok_or_else(Error::empty)?;
            let factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let graphics = compositor
                .cast::<ICompositorInterop>()?
                .CreateGraphicsDevice(&d2d)?;
            let dwrite = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            Ok(Self {
                compositor,
                graphics,
                dwrite,
                _queue: queue,
            })
        }
    }

    /// A single line of text centred in a `width` x `height` surface (physical pixels).
    pub fn text(
        &self,
        text: &str,
        font_px: f32,
        color: Color,
        width: f32,
        height: f32,
    ) -> Result<CompositionSurfaceBrush> {
        let surface = self.graphics.CreateDrawingSurface(
            Size {
                Width: width,
                Height: height,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let format = unsafe {
            let format = self.dwrite.CreateTextFormat(
                w!("Segoe UI Variable Text"),
                None,
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font_px,
                w!("en-us"),
            )?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            format
        };
        let draw: ICompositionDrawingSurfaceInterop = surface.cast()?;
        unsafe {
            let mut offset = POINT::default();
            let dc: ID2D1DeviceContext = draw.BeginDraw(None, &mut offset)?;
            // EndDraw must run even if drawing fails, or the device stays locked.
            let painted = (|| -> Result<()> {
                dc.Clear(Some(&D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.0,
                }));
                // ClearType needs an opaque background; ours is transparent.
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let channel = |c: u8| f32::from(c) / 255.0;
                let brush = dc.CreateSolidColorBrush(
                    &D2D1_COLOR_F {
                        r: channel(color.R),
                        g: channel(color.G),
                        b: channel(color.B),
                        a: channel(color.A),
                    },
                    None,
                )?;
                let (left, top) = (offset.x as f32, offset.y as f32);
                dc.DrawText(
                    &wide,
                    &format,
                    &D2D_RECT_F {
                        left,
                        top,
                        right: left + width,
                        bottom: top + height,
                    },
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                Ok(())
            })();
            draw.EndDraw()?;
            painted?;
        }
        self.compositor.CreateSurfaceBrushWithSurface(&surface)
    }
}
