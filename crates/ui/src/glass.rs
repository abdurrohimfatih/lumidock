//! A borderless, always-on-top, rounded Liquid Glass window.

use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;
use windows_numerics::Vector2;

use crate::effect::vivid_backdrop;
use crate::gfx::Gfx;
use crate::theme::Theme;

const SATURATION: f32 = 1.8;
const EDGE_WIDTH: f32 = 1.25;

pub struct GlassPanel {
    hwnd: HWND,
    root: ContainerVisual,
    clip: CompositionRoundedRectangleGeometry,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    tint_color: CompositionColorBrush,
    edge: ShapeVisual,
    edge_geometry: CompositionRoundedRectangleGeometry,
    content: ContainerVisual,
    _target: DesktopWindowTarget,
}

impl GlassPanel {
    /// The panel starts hidden and unsized; call [`Self::set_bounds`], then [`Self::show`].
    pub fn new(gfx: &Gfx, class: PCWSTR, wndproc: WNDPROC) -> Result<Self> {
        let hwnd = unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            // Fails if the class already exists, which is fine for a second panel.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: wndproc,
                hInstance: instance,
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                class,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )?
        };
        unsafe {
            let enable = BOOL(1);
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&raw const enable).cast(),
                size_of::<BOOL>() as u32,
            )?;
        }

        let c = &gfx.compositor;
        let target = unsafe {
            c.cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(hwnd, true)?
        };
        let root = c.CreateContainerVisual()?;
        let clip = c.CreateRoundedRectangleGeometry()?;
        root.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;
        target.SetRoot(&root)?;

        let backdrop = c.CreateSpriteVisual()?;
        match vivid_backdrop(c, SATURATION) {
            Ok(brush) => backdrop.SetBrush(&brush)?,
            Err(e) => {
                log::warn!("saturation effect unavailable ({e}); using the plain backdrop");
                backdrop.SetBrush(&c.CreateHostBackdropBrush()?)?;
            }
        }
        let tint = c.CreateSpriteVisual()?;
        let tint_color = c.CreateColorBrush()?;
        tint.SetBrush(&tint_color)?;

        // Specular edge: bright at the top-left and bottom-right, faint in between.
        let gradient = c.CreateLinearGradientBrush()?;
        gradient.SetStartPoint(Vector2 { X: 0.0, Y: 0.0 })?;
        gradient.SetEndPoint(Vector2 { X: 0.35, Y: 1.0 })?;
        for (position, alpha) in [(0.0, 210u8), (0.45, 40), (1.0, 130)] {
            let color = Color {
                A: alpha,
                R: 255,
                G: 255,
                B: 255,
            };
            gradient
                .ColorStops()?
                .Append(&c.CreateColorGradientStopWithOffsetAndColor(position, color)?)?;
        }
        let edge_geometry = c.CreateRoundedRectangleGeometry()?;
        let stroke = c.CreateSpriteShapeWithGeometry(&edge_geometry)?;
        stroke.SetStrokeBrush(&gradient)?;
        stroke.SetStrokeThickness(EDGE_WIDTH)?;
        let edge = c.CreateShapeVisual()?;
        edge.Shapes()?.Append(&stroke)?;

        let content = c.CreateContainerVisual()?;
        let layers = root.Children()?;
        layers.InsertAtTop(&backdrop)?;
        layers.InsertAtTop(&tint)?;
        layers.InsertAtTop(&edge)?;
        layers.InsertAtTop(&content)?;

        Ok(Self {
            hwnd,
            root,
            clip,
            backdrop,
            tint,
            tint_color,
            edge,
            edge_geometry,
            content,
            _target: target,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Where the panel's own visuals go.
    pub fn content(&self) -> &ContainerVisual {
        &self.content
    }

    /// Moves and resizes, in physical screen pixels.
    pub fn set_bounds(&self, rect: RECT, radius: f32) -> Result<()> {
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                rect.left,
                rect.top,
                width,
                height,
                SWP_NOACTIVATE,
            )?;
        }
        let size = Vector2 {
            X: width as f32,
            Y: height as f32,
        };
        self.root.SetSize(size)?;
        self.backdrop.SetSize(size)?;
        self.tint.SetSize(size)?;
        self.edge.SetSize(size)?;
        self.content.SetSize(size)?;
        let corner = Vector2 {
            X: radius,
            Y: radius,
        };
        self.clip.SetSize(size)?;
        self.clip.SetCornerRadius(corner)?;
        let half = EDGE_WIDTH / 2.0;
        self.edge_geometry.SetOffset(Vector2 { X: half, Y: half })?;
        self.edge_geometry.SetSize(Vector2 {
            X: size.X - EDGE_WIDTH,
            Y: size.Y - EDGE_WIDTH,
        })?;
        self.edge_geometry.SetCornerRadius(Vector2 {
            X: radius - half,
            Y: radius - half,
        })
    }

    pub fn set_theme(&self, theme: &Theme) -> Result<()> {
        self.tint_color.SetColor(theme.tint)
    }

    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

impl Drop for GlassPanel {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
