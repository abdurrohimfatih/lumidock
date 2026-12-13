//! A borderless, always-on-top window with a rounded Liquid Glass surface inside.
//!
//! The glass may be smaller than the window: content (a magnified icon) can reach beyond
//! it. [`GlassWindow::set_clickable`] decides which part of the window takes the mouse.

use std::cell::Cell;
use std::time::Duration;

use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{
    DWMWA_EXCLUDED_FROM_PEEK, DWMWA_USE_HOSTBACKDROPBRUSH, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, RGN_OR, SetWindowRgn,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;
use windows_numerics::{Vector2, Vector3};

use crate::anim::{self, Property};
use crate::effect::vivid_backdrop;
use crate::gfx::Gfx;
use crate::theme::Theme;

const SATURATION: f32 = 1.8;
const EDGE_WIDTH: f32 = 1.25;

/// A rectangle inside the window, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub struct GlassWindow {
    hwnd: HWND,
    compositor: Compositor,
    /// The extra blur the backdrop brush was made with.
    blur: Cell<f32>,
    /// Everything; moving it slides the window's whole appearance.
    stage: ContainerVisual,
    glass: ContainerVisual,
    clip: CompositionRoundedRectangleGeometry,
    backdrop: SpriteVisual,
    tint: SpriteVisual,
    tint_color: CompositionColorBrush,
    /// Makes a change of the tint colour glide.
    fade: ImplicitAnimationCollection,
    edge: ShapeVisual,
    edge_geometry: CompositionRoundedRectangleGeometry,
    stroke: CompositionSpriteShape,
    /// The bright highlight, which is the outline unless a colour is chosen.
    gradient: CompositionLinearGradientBrush,
    edge_width: Cell<f32>,
    /// Width, height and corner radius of the glass as last set.
    shape: Cell<(f32, f32, f32)>,
    content: ContainerVisual,
    /// The separate surfaces of [`Self::set_pieces`].
    pieces: ContainerVisual,
    glides: Option<(ImplicitAnimationCollection, ImplicitAnimationCollection)>,
    _target: DesktopWindowTarget,
}

impl GlassWindow {
    /// Starts hidden and unsized. It never takes the keyboard focus.
    pub fn new(gfx: &Gfx, class: PCWSTR, wndproc: WNDPROC) -> Result<Self> {
        Self::create(gfx, class, wndproc, WS_EX_NOACTIVATE)
    }

    /// Like [`Self::new`], but can be activated: for menus, which close when they lose
    /// the focus.
    pub fn new_focusable(gfx: &Gfx, class: PCWSTR, wndproc: WNDPROC) -> Result<Self> {
        Self::create(gfx, class, wndproc, WINDOW_EX_STYLE(0))
    }

    fn create(gfx: &Gfx, class: PCWSTR, wndproc: WNDPROC, extra: WINDOW_EX_STYLE) -> Result<Self> {
        let hwnd = unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            // Fails if the class already exists, which is fine for a second window.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: wndproc,
                hInstance: instance,
                lpszClassName: class,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | extra,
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
            // Like the taskbar, our windows stay while a window is being peeked at.
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_EXCLUDED_FROM_PEEK,
                (&raw const enable).cast(),
                size_of::<BOOL>() as u32,
            )?;
        }

        let c = &gfx.compositor;
        let target = unsafe {
            c.cast::<ICompositorDesktopInterop>()?
                .CreateDesktopWindowTarget(hwnd, true)?
        };
        let stage = c.CreateContainerVisual()?;
        target.SetRoot(&stage)?;

        let glass = c.CreateContainerVisual()?;
        let clip = c.CreateRoundedRectangleGeometry()?;
        glass.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;

        let backdrop = c.CreateSpriteVisual()?;
        match vivid_backdrop(c, SATURATION, 0.0) {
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

        let layers = glass.Children()?;
        layers.InsertAtTop(&backdrop)?;
        layers.InsertAtTop(&tint)?;
        layers.InsertAtTop(&edge)?;
        let content = c.CreateContainerVisual()?;
        let pieces = c.CreateContainerVisual()?;
        stage.Children()?.InsertAtTop(&glass)?;
        stage.Children()?.InsertAtTop(&pieces)?;
        stage.Children()?.InsertAtTop(&content)?;

        Ok(Self {
            hwnd,
            compositor: c.clone(),
            blur: Cell::new(0.0),
            stage,
            glass,
            clip,
            backdrop,
            tint,
            tint_color,
            fade: anim::collection(c, &[Property::Color], Duration::from_millis(350))?,
            edge,
            edge_geometry,
            stroke,
            gradient,
            edge_width: Cell::new(EDGE_WIDTH),
            shape: Cell::new((0.0, 0.0, 0.0)),
            content,
            pieces,
            glides: None,
            _target: target,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Where the owner's visuals go. Not clipped to the glass.
    pub fn content(&self) -> &ContainerVisual {
        &self.content
    }

    /// Prepares gliding: the slide always glides, the glass shape only while
    /// [`Self::set_gliding`] is on.
    pub fn animate(&mut self, compositor: &Compositor, duration: Duration) -> Result<()> {
        self.glides = Some((
            anim::collection(compositor, &[Property::Offset, Property::Size], duration)?,
            anim::collection(compositor, &[Property::Size], duration)?,
        ));
        let slide = anim::collection(compositor, &[Property::Offset], duration * 2)?;
        anim::apply(&self.stage, Some(&slide))?;
        self.set_gliding(true)
    }

    /// Whether changes of the glass shape glide (true) or happen at once (false).
    pub fn set_gliding(&self, on: bool) -> Result<()> {
        let Some((both, size)) = &self.glides else {
            return Ok(());
        };
        let (both, size) = (on.then_some(both), on.then_some(size));
        anim::apply(&self.glass, both)?;
        anim::apply(&self.backdrop, size)?;
        anim::apply(&self.tint, size)?;
        anim::apply(&self.edge, size)?;
        anim::apply(&self.clip, size)?;
        anim::apply(&self.edge_geometry, size)
    }

    /// Moves and resizes the window, in screen coordinates.
    pub fn set_window(&self, rect: RECT) -> Result<()> {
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
        self.stage.SetSize(size)?;
        self.content.SetSize(size)
    }

    /// Places the glass surface inside the window.
    pub fn set_glass(&self, area: Area, radius: f32) -> Result<()> {
        self.pieces.Children()?.RemoveAll()?;
        self.glass.SetIsVisible(true)?;
        let size = Vector2 {
            X: area.width,
            Y: area.height,
        };
        self.glass.SetOffset(Vector3 {
            X: area.x,
            Y: area.y,
            Z: 0.0,
        })?;
        self.glass.SetSize(size)?;
        self.backdrop.SetSize(size)?;
        self.tint.SetSize(size)?;
        self.edge.SetSize(size)?;
        let corner = Vector2 {
            X: radius,
            Y: radius,
        };
        self.clip.SetSize(size)?;
        self.clip.SetCornerRadius(corner)?;
        self.shape.set((size.X, size.Y, radius));
        self.place_edge()
    }

    /// Separate surfaces in place of the one, each with its corner radius, for controls
    /// that float on their own. They look as the theme last set; [`Self::set_glass`] goes
    /// back to one surface.
    pub fn set_pieces(&self, pieces: &[(Area, f32)]) -> Result<()> {
        self.glass.SetIsVisible(false)?;
        let layers = self.pieces.Children()?;
        layers.RemoveAll()?;
        let c = &self.compositor;
        for &(area, radius) in pieces {
            let size = Vector2 {
                X: area.width,
                Y: area.height,
            };
            let piece = c.CreateContainerVisual()?;
            piece.SetOffset(Vector3 {
                X: area.x,
                Y: area.y,
                Z: 0.0,
            })?;
            piece.SetSize(size)?;
            let clip = c.CreateRoundedRectangleGeometry()?;
            clip.SetSize(size)?;
            clip.SetCornerRadius(Vector2 {
                X: radius,
                Y: radius,
            })?;
            piece.SetClip(&c.CreateGeometricClipWithGeometry(&clip)?)?;

            let backdrop = c.CreateSpriteVisual()?;
            backdrop.SetBrush(&self.backdrop.Brush()?)?;
            backdrop.SetIsVisible(self.backdrop.IsVisible()?)?;
            backdrop.SetSize(size)?;
            let tint = c.CreateSpriteVisual()?;
            tint.SetBrush(&self.tint_color)?;
            tint.SetSize(size)?;

            let half = EDGE_WIDTH / 2.0;
            let outline = c.CreateRoundedRectangleGeometry()?;
            outline.SetOffset(Vector2 { X: half, Y: half })?;
            outline.SetSize(Vector2 {
                X: (area.width - EDGE_WIDTH).max(0.0),
                Y: (area.height - EDGE_WIDTH).max(0.0),
            })?;
            outline.SetCornerRadius(Vector2 {
                X: (radius - half).max(0.0),
                Y: (radius - half).max(0.0),
            })?;
            let stroke = c.CreateSpriteShapeWithGeometry(&outline)?;
            stroke.SetStrokeBrush(&self.gradient)?;
            stroke.SetStrokeThickness(EDGE_WIDTH)?;
            let edge = c.CreateShapeVisual()?;
            edge.Shapes()?.Append(&stroke)?;
            edge.SetSize(size)?;

            let inside = piece.Children()?;
            inside.InsertAtTop(&backdrop)?;
            inside.InsertAtTop(&tint)?;
            inside.InsertAtTop(&edge)?;
            layers.InsertAtTop(&piece)?;
        }
        Ok(())
    }

    /// Puts the outline just inside the edge of the glass, whatever its width.
    fn place_edge(&self) -> Result<()> {
        let (width, height, radius) = self.shape.get();
        let line = self.edge_width.get();
        let half = line / 2.0;
        self.edge_geometry.SetOffset(Vector2 { X: half, Y: half })?;
        self.edge_geometry.SetSize(Vector2 {
            X: (width - line).max(0.0),
            Y: (height - line).max(0.0),
        })?;
        self.edge_geometry.SetCornerRadius(Vector2 {
            X: (radius - half).max(0.0),
            Y: (radius - half).max(0.0),
        })
    }

    /// The outline's thickness in pixels and colour; without a colour, the bright highlight.
    pub fn set_edge_style(&self, width: f32, color: Option<Color>) -> Result<()> {
        self.edge_width.set(width);
        self.stroke.SetStrokeThickness(width)?;
        match color {
            Some(color) => self
                .stroke
                .SetStrokeBrush(&self.compositor.CreateColorBrushWithColor(color)?)?,
            None => self.stroke.SetStrokeBrush(&self.gradient)?,
        }
        self.place_edge()
    }

    /// Shifts everything down by `dy` pixels (used to tuck the dock off screen).
    pub fn slide(&self, dy: f32) -> Result<()> {
        self.stage.SetOffset(Vector3 {
            X: 0.0,
            Y: dy,
            Z: 0.0,
        })
    }

    /// A full-width bar has no use for the bright outline.
    pub fn set_edge_visible(&self, visible: bool) -> Result<()> {
        self.edge.SetIsVisible(visible)
    }

    /// Only this rectangle (window coordinates) is drawn and takes mouse input; the
    /// rest of the window behaves as if it were not there.
    pub fn set_clickable(&self, rect: RECT) {
        self.set_regions(&[rect]);
    }

    /// Like [`Self::set_clickable`] for the union of several rectangles.
    pub fn set_regions(&self, rects: &[RECT]) {
        unsafe {
            let region = CreateRectRgn(0, 0, 0, 0);
            for rect in rects {
                let part = CreateRectRgn(rect.left, rect.top, rect.right, rect.bottom);
                CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
                let _ = DeleteObject(part.into());
            }
            // The system owns the region after this call.
            if SetWindowRgn(self.hwnd, Some(region), false) == 0 {
                log::warn!("could not set the window region");
            }
        }
    }

    /// Like [`Self::set_theme`], and from now on every change of the tint glides.
    pub fn fade_to(&self, theme: &Theme) -> Result<()> {
        anim::apply(&self.tint_color, Some(&self.fade))?;
        self.set_theme(theme)
    }

    pub fn set_theme(&self, theme: &Theme) -> Result<()> {
        self.backdrop.SetIsVisible(theme.backdrop)?;
        if theme.blur != self.blur.get() {
            // The amount of blur is part of the effect, so a new brush is made.
            match vivid_backdrop(&self.compositor, SATURATION, theme.blur) {
                Ok(brush) => {
                    self.backdrop.SetBrush(&brush)?;
                    self.blur.set(theme.blur);
                }
                Err(e) => log::warn!("blur unavailable ({e}); keeping the previous backdrop"),
            }
        }
        self.tint_color.SetColor(theme.tint)
    }

    /// Makes the window count as an application window, with this name, for the dock and
    /// Alt+Tab; windows of ours are otherwise tool windows nobody lists.
    pub fn set_listed(&self, title: &str) {
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style | WS_EX_APPWINDOW.0 as isize);
            let _ = SetWindowTextW(self.hwnd, &HSTRING::from(title));
        }
    }

    pub fn set_visible(&self, visible: bool) {
        unsafe {
            let _ = ShowWindow(self.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}

impl Drop for GlassWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
