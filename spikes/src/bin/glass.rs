//! Spike: can a plain Win32 window render a Liquid Glass style panel, and what does it cost?
//! Shows a test pattern plus a glass pill for a few seconds, screenshots it, prints memory.

use std::time::Duration;

use spikes::*;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::Effects::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;
use windows_numerics::{Vector2, Vector3};

const W: i32 = 640;
const H: i32 = 110;
const RADIUS: f32 = 32.0;

/// D2D saturation effect described to Composition, so the backdrop colours stay vivid.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Saturation {
    source: IGraphicsEffectSource,
    amount: f32,
}

impl IGraphicsEffectSource_Impl for Saturation_Impl {}

impl IGraphicsEffect_Impl for Saturation_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::from("saturation"))
    }
    fn SetName(&self, _name: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for Saturation_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1Saturation)
    }
    fn GetNamedPropertyMapping(
        &self,
        _name: &PCWSTR,
        _index: *mut u32,
        _mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(1)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        match index {
            0 => PropertyValue::CreateSingle(self.amount)?.cast(),
            _ => Err(E_BOUNDS.into()),
        }
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        match index {
            0 => Ok(self.source.clone()),
            _ => Err(E_BOUNDS.into()),
        }
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

/// Colourful stripes behind the glass so blur is visible and screenshots hold no user content.
extern "system" fn pattern_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let colors = [
            0x3030E0u32,
            0x20B0F0,
            0x40C040,
            0xE0A020,
            0xC040C0,
            0xF0F0F0,
        ];
        let mut x = 0;
        let mut i = 0;
        while x < rc.right {
            let brush = CreateSolidBrush(COLORREF(colors[i % colors.len()]));
            FillRect(
                dc,
                &RECT {
                    left: x,
                    top: 0,
                    right: x + 36,
                    bottom: rc.bottom,
                },
                brush,
            );
            let _ = DeleteObject(brush.into());
            x += 36;
            i += 1;
        }
        for row in 0..rc.bottom / 22 {
            let text: Vec<u16> = "lumidock glass test  0123456789  "
                .repeat(5)
                .encode_utf16()
                .collect();
            SetBkMode(dc, TRANSPARENT);
            let _ = TextOutW(dc, 8, row * 22, &text);
        }
        let _ = EndPaint(hwnd, &ps);
        LRESULT(0)
    }
}

extern "system" fn glass_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn rounded_clip(c: &Compositor, inset: f32) -> Result<CompositionClip> {
    let geo = c.CreateRoundedRectangleGeometry()?;
    geo.SetOffset(Vector2 { X: inset, Y: inset })?;
    geo.SetSize(Vector2 {
        X: W as f32 - 2.0 * inset,
        Y: H as f32 - 2.0 * inset,
    })?;
    geo.SetCornerRadius(Vector2 {
        X: RADIUS,
        Y: RADIUS,
    })?;
    c.CreateGeometricClipWithGeometry(&geo)?.cast()
}

fn label_surface(c: &Compositor) -> Result<CompositionDrawingSurface> {
    print_stats("before d3d");
    let d3d = d3d_device()?;
    print_stats("d3d device");
    let d2d = d2d_device(&d3d)?;
    let interop: ICompositorInterop = c.cast()?;
    let graphics = unsafe { interop.CreateGraphicsDevice(&d2d)? };
    let surface = graphics.CreateDrawingSurface(
        windows::Foundation::Size {
            Width: W as f32,
            Height: H as f32,
        },
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        DirectXAlphaMode::Premultiplied,
    )?;
    let draw: ICompositionDrawingSurfaceInterop = surface.cast()?;
    unsafe {
        let mut offset = POINT::default();
        let dc: ID2D1DeviceContext = draw.BeginDraw(None, &mut offset)?;
        dc.Clear(Some(&D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }));
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let format = dwrite.CreateTextFormat(
            w!("Segoe UI Variable Display"),
            None,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            26.0,
            w!("en-us"),
        )?;
        format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        let white = dc.CreateSolidColorBrush(
            &D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.95,
            },
            None,
        )?;
        let text: Vec<u16> = "Liquid Glass".encode_utf16().collect();
        let (ox, oy) = (offset.x as f32, offset.y as f32);
        dc.DrawText(
            &text,
            &format,
            &D2D_RECT_F {
                left: ox,
                top: oy,
                right: ox + W as f32,
                bottom: oy + H as f32,
            },
            &white,
            D2D1_DRAW_TEXT_OPTIONS_NONE,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        draw.EndDraw()?;
    }
    Ok(surface)
}

fn build_scene(c: &Compositor, hwnd: HWND) -> Result<DesktopWindowTarget> {
    let desktop: ICompositorDesktopInterop = c.cast()?;
    let target = unsafe { desktop.CreateDesktopWindowTarget(hwnd, true)? };
    let size = Vector2 {
        X: W as f32,
        Y: H as f32,
    };

    let root = c.CreateContainerVisual()?;
    root.SetSize(size)?;
    root.SetClip(&rounded_clip(c, 0.0)?)?;
    target.SetRoot(&root)?;
    let layers = root.Children()?;

    // 1. Blurred desktop behind the window, saturation boosted.
    let source: IGraphicsEffectSource =
        CompositionEffectSourceParameter::Create(&HSTRING::from("backdrop"))?.cast()?;
    let effect: IGraphicsEffect = Saturation {
        source,
        amount: 1.8,
    }
    .into();
    let host = c.CreateHostBackdropBrush()?;
    let brush: CompositionBrush = match c.CreateEffectFactory(&effect).and_then(|f| f.CreateBrush())
    {
        Ok(b) => {
            b.SetSourceParameter(&HSTRING::from("backdrop"), &host)?;
            println!("saturation effect: OK");
            b.cast()?
        }
        Err(e) => {
            println!("saturation effect: FAILED ({e}), using plain backdrop");
            host.cast()?
        }
    };
    let backdrop = c.CreateSpriteVisual()?;
    backdrop.SetSize(size)?;
    backdrop.SetBrush(&brush)?;
    layers.InsertAtTop(&backdrop)?;

    // 2. Tint (its alpha is what the transparency slider will drive).
    let tint = c.CreateSpriteVisual()?;
    tint.SetSize(size)?;
    tint.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color {
        A: 70,
        R: 28,
        G: 28,
        B: 34,
    })?)?;
    layers.InsertAtTop(&tint)?;

    // 3. Specular edge: bright at the top-left and bottom-right, faint in between.
    let gradient = c.CreateLinearGradientBrush()?;
    gradient.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
    gradient.SetEndPoint(Vector2 { X: 0.35, Y: 1.0 })?;
    for (pos, alpha) in [(0.0, 210u8), (0.45, 40), (1.0, 130)] {
        let color = windows::UI::Color {
            A: alpha,
            R: 255,
            G: 255,
            B: 255,
        };
        gradient
            .ColorStops()?
            .Append(&c.CreateColorGradientStopWithOffsetAndColor(pos, color)?)?;
    }
    let edge_geo = c.CreateRoundedRectangleGeometry()?;
    edge_geo.SetOffset(Vector2 { X: 0.75, Y: 0.75 })?;
    edge_geo.SetSize(Vector2 {
        X: size.X - 1.5,
        Y: size.Y - 1.5,
    })?;
    edge_geo.SetCornerRadius(Vector2 {
        X: RADIUS - 0.75,
        Y: RADIUS - 0.75,
    })?;
    let edge = c.CreateSpriteShapeWithGeometry(&edge_geo)?;
    edge.SetStrokeBrush(&gradient)?;
    edge.SetStrokeThickness(1.5)?;
    let shapes = c.CreateShapeVisual()?;
    shapes.SetSize(size)?;
    shapes.Shapes()?.Append(&edge)?;
    layers.InsertAtTop(&shapes)?;

    // 4. Text drawn with Direct2D, so the memory figure includes the real render stack.
    let label = c.CreateSpriteVisual()?;
    label.SetSize(size)?;
    label.SetOffset(Vector3 {
        X: 0.0,
        Y: 0.0,
        Z: 0.0,
    })?;
    label.SetBrush(&c.CreateSurfaceBrushWithSurface(&label_surface(c)?)?)?;
    layers.InsertAtTop(&label)?;

    Ok(target)
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    print_stats("baseline");

    let back = RECT {
        left: 560,
        top: 340,
        right: 560 + W + 120,
        bottom: 340 + H + 120,
    };
    let pattern = create_window(
        w!("LumidockSpikePattern"),
        Some(pattern_proc),
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        WS_POPUP,
        back,
    )?;
    unsafe {
        let _ = ShowWindow(pattern, SW_SHOWNOACTIVATE);
    }

    let glass = create_window(
        w!("LumidockSpikeGlass"),
        Some(glass_proc),
        WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        WS_POPUP,
        RECT {
            left: back.left + 60,
            top: back.top + 60,
            right: back.left + 60 + W,
            bottom: back.top + 60 + H,
        },
    )?;
    unsafe {
        let enable = BOOL(1);
        DwmSetWindowAttribute(
            glass,
            DWMWA_USE_HOSTBACKDROPBRUSH,
            (&raw const enable).cast(),
            size_of::<BOOL>() as u32,
        )?;
    }
    print_stats("windows created");
    let compositor = Compositor::new()?;
    print_stats("compositor");
    let _target = build_scene(&compositor, glass)?;
    unsafe {
        let _ = ShowWindow(glass, SW_SHOWNOACTIVATE);
    }

    pump_for(Duration::from_secs(2));
    capture_screen(back, "spikes/out/glass.png")?;
    print_stats("after render");

    // Idle cost: CPU time used by this process over a quiet period.
    let before = cpu_ms()?;
    pump_for(Duration::from_secs(5));
    println!("idle CPU time over 5 s: {} ms", cpu_ms()? - before);
    print_stats("idle");
    Ok(())
}

fn cpu_ms() -> Result<u64> {
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )?;
    }
    let ticks = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    Ok((ticks(kernel) + ticks(user)) / 10_000)
}
