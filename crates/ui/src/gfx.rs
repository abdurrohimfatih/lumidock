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
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Composition::*;
use windows::Win32::System::WinRT::*;
use windows::Win32::UI::HiDpi::*;
use windows::core::*;
use windows_numerics::Matrix3x2;

use crate::mask::{self, Bounds, Shape};
use crate::theme::Theme;

/// Part of the icon cell the tile occupies; macOS leaves a margin around its icons.
const TILE: f32 = 0.9;
const CORNER: f32 = 0.235;
/// Part of the tile a glyph occupies.
const GLYPH: f32 = 0.72;

#[derive(Debug, Clone, Copy)]
pub enum Face {
    Text,
    /// Windows' own icon font: glyphs are private-use code points.
    Icons,
    /// A font whose letters are all as wide, for text as it was written (code, logs).
    Mono,
}

#[derive(Debug, Clone, Copy)]
pub struct Font {
    pub face: Face,
    /// Physical pixels.
    pub px: f32,
    pub bold: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Gfx {
    pub compositor: Compositor,
    factory: ID2D1Factory1,
    graphics: CompositionGraphicsDevice,
    dwrite: IDWriteFactory,
    // Composition needs this queue alive on the thread; declared last so it drops last.
    _queue: DispatcherQueueController,
}

/// Premultiplied BGRA pixels, top row first.
#[derive(Clone, Copy)]
pub struct Pixels<'a> {
    pub width: u32,
    pub height: u32,
    pub bgra: &'a [u8],
}

fn color_f(color: Color) -> D2D1_COLOR_F {
    let channel = |c: u8| f32::from(c) / 255.0;
    D2D1_COLOR_F {
        r: channel(color.R),
        g: channel(color.G),
        b: channel(color.B),
        a: channel(color.A),
    }
}

fn rect(left: f32, top: f32, side: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right: left + side,
        bottom: top + side,
    }
}

impl Gfx {
    /// Call once, on the UI thread, before creating any window.
    pub fn new() -> Result<Self> {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
            // Single-threaded apartment: also what the shell APIs expect.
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
                factory,
                graphics,
                dwrite,
                _queue: queue,
            })
        }
    }

    /// Creates a surface and lets `paint` draw on it; coordinates start at (0, 0).
    fn surface(
        &self,
        width: f32,
        height: f32,
        paint: impl FnOnce(&ID2D1DeviceContext) -> Result<()>,
    ) -> Result<CompositionSurfaceBrush> {
        let surface = self.graphics.CreateDrawingSurface(
            Size {
                Width: width,
                Height: height,
            },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let draw: ICompositionDrawingSurfaceInterop = surface.cast()?;
        unsafe {
            let mut offset = POINT::default();
            let dc: ID2D1DeviceContext = draw.BeginDraw(None, &mut offset)?;
            // The surface may be a region of a shared atlas.
            dc.SetTransform(&Matrix3x2::translation(offset.x as f32, offset.y as f32));
            dc.Clear(Some(&D2D1_COLOR_F::default()));
            // EndDraw must run even if drawing fails, or the device stays locked.
            let painted = paint(&dc);
            dc.SetTransform(&Matrix3x2::identity());
            draw.EndDraw()?;
            painted?;
        }
        self.compositor.CreateSurfaceBrushWithSurface(&surface)
    }

    fn layout(&self, text: &str, font: Font) -> Result<IDWriteTextLayout> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let family = match font.face {
            Face::Text => w!("Segoe UI Variable Text"),
            Face::Icons => w!("Segoe Fluent Icons"),
            Face::Mono => w!("Consolas"),
        };
        let weight = if font.bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else {
            DWRITE_FONT_WEIGHT_MEDIUM
        };
        unsafe {
            let format = self.dwrite.CreateTextFormat(
                family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font.px,
                w!("en-us"),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            self.dwrite.CreateTextLayout(&wide, &format, 4096.0, 512.0)
        }
    }

    /// Ends text that does not fit with "…" instead of cutting a letter in half.
    unsafe fn ellipsize(&self, layout: &IDWriteTextLayout) -> Result<()> {
        unsafe {
            let sign = self.dwrite.CreateEllipsisTrimmingSign(layout)?;
            let options = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            layout.SetTrimming(&options, &sign)
        }
    }

    /// Width of a single line of text, in pixels.
    pub fn text_width(&self, text: &str, font: Font) -> Result<f32> {
        let layout = self.layout(text, font)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut metrics)? };
        Ok(metrics.widthIncludingTrailingWhitespace)
    }

    /// A single line of text, vertically centred in a `width` x `height` surface.
    pub fn text(
        &self,
        text: &str,
        font: Font,
        color: Color,
        width: f32,
        height: f32,
        align: Align,
    ) -> Result<CompositionSurfaceBrush> {
        self.draw_text(text, font, color, width, height, align, false)
    }

    /// Like [`Self::text`], but breaks lines at spaces so that a sentence fits `width`; the
    /// lines as a block are centred vertically. Whatever still overflows `height` ends in "…".
    pub fn paragraph(
        &self,
        text: &str,
        font: Font,
        color: Color,
        width: f32,
        height: f32,
        align: Align,
    ) -> Result<CompositionSurfaceBrush> {
        self.draw_text(text, font, color, width, height, align, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &self,
        text: &str,
        font: Font,
        color: Color,
        width: f32,
        height: f32,
        align: Align,
        wrap: bool,
    ) -> Result<CompositionSurfaceBrush> {
        let layout = self.layout(text, font)?;
        unsafe {
            if wrap {
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            }
            layout.SetMaxWidth(width)?;
            layout.SetMaxHeight(height)?;
            layout.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            self.ellipsize(&layout)?;
        }
        self.surface(width, height, |dc| unsafe {
            // ClearType needs an opaque background; ours is transparent.
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let ink = dc.CreateSolidColorBrush(&color_f(color), None)?;
            dc.DrawTextLayout(
                windows_numerics::Vector2::default(),
                &layout,
                &ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            Ok(())
        })
    }

    /// Several lines of text from the top left, wrapped at `width`; what does not fit `height`
    /// is cut off with an ellipsis. For a preview of what a file says.
    pub fn text_block(
        &self,
        text: &str,
        font: Font,
        color: Color,
        width: f32,
        height: f32,
    ) -> Result<CompositionSurfaceBrush> {
        let layout = self.layout(text, font)?;
        unsafe {
            layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            layout.SetMaxWidth(width)?;
            layout.SetMaxHeight(height)?;
            layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING)?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
            self.ellipsize(&layout)?;
        }
        self.surface(width, height, |dc| unsafe {
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let ink = dc.CreateSolidColorBrush(&color_f(color), None)?;
            dc.DrawTextLayout(
                windows_numerics::Vector2::default(),
                &layout,
                &ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            Ok(())
        })
    }

    /// Text followed by an icon-font glyph, as the battery shows its percentage.
    #[allow(clippy::too_many_arguments)]
    pub fn labelled_icon(
        &self,
        text: &str,
        font: Font,
        glyph: &str,
        icon_font: Font,
        color: Color,
        width: f32,
        height: f32,
    ) -> Result<CompositionSurfaceBrush> {
        let words = self.layout(text, font)?;
        let icon = self.layout(glyph, icon_font)?;
        unsafe {
            for layout in [&words, &icon] {
                layout.SetMaxWidth(width)?;
                layout.SetMaxHeight(height)?;
                layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            }
            icon.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
        }
        self.surface(width, height, |dc| unsafe {
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let ink = dc.CreateSolidColorBrush(&color_f(color), None)?;
            for layout in [&words, &icon] {
                dc.DrawTextLayout(
                    windows_numerics::Vector2::default(),
                    layout,
                    &ink,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
            Ok(())
        })
    }

    /// A filled rounded rectangle, for highlights and separator lines.
    pub fn round_rect(
        &self,
        width: f32,
        height: f32,
        radius: f32,
        color: Color,
    ) -> Result<CompositionSurfaceBrush> {
        self.surface(width, height, |dc| unsafe {
            let brush = dc.CreateSolidColorBrush(&color_f(color), None)?;
            let shape = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: width,
                    bottom: height,
                },
                radiusX: radius,
                radiusY: radius,
            };
            dc.FillRoundedRectangle(&shape, &brush);
            Ok(())
        })
    }

    /// A name tag: `text` centred on a rounded, nearly opaque pill filling the surface.
    pub fn pill(
        &self,
        text: &str,
        font: Font,
        theme: &Theme,
        width: f32,
        height: f32,
    ) -> Result<CompositionSurfaceBrush> {
        let layout = self.layout(text, font)?;
        unsafe {
            layout.SetMaxWidth(width)?;
            layout.SetMaxHeight(height)?;
            layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        }
        let (fill, text_color) = (
            Color {
                A: 235,
                ..theme.tint
            },
            theme.text,
        );
        self.surface(width, height, |dc| unsafe {
            let shape = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: width - 0.5,
                    bottom: height - 0.5,
                },
                radiusX: height * 0.32,
                radiusY: height * 0.32,
            };
            let background = dc.CreateSolidColorBrush(&color_f(fill), None)?;
            dc.FillRoundedRectangle(&shape, &background);
            let edge = Color {
                A: 70,
                R: 255,
                G: 255,
                B: 255,
            };
            let edge = dc.CreateSolidColorBrush(&color_f(edge), None)?;
            dc.DrawRoundedRectangle(&shape, &edge, 1.0, None);
            // ClearType needs an opaque background; ours is not quite.
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let ink = dc.CreateSolidColorBrush(&color_f(text_color), None)?;
            dc.DrawTextLayout(
                windows_numerics::Vector2::default(),
                &layout,
                &ink,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            Ok(())
        })
    }

    /// An anti-aliased dot filling a `side` x `side` surface.
    pub fn dot(&self, side: f32, color: Color) -> Result<CompositionSurfaceBrush> {
        self.surface(side, side, |dc| unsafe {
            let brush = dc.CreateSolidColorBrush(&color_f(color), None)?;
            let radius = side / 2.0;
            dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: windows_numerics::Vector2 {
                        X: radius,
                        Y: radius,
                    },
                    radiusX: radius,
                    radiusY: radius,
                },
                &brush,
            );
            Ok(())
        })
    }

    /// A red dot with a thin white rim, filling a `side` x `side` surface: the badge on an icon.
    pub fn badge(&self, side: f32) -> Result<CompositionSurfaceBrush> {
        self.surface(side, side, |dc| unsafe {
            let rim = dc.CreateSolidColorBrush(
                &color_f(Color {
                    A: 255,
                    R: 255,
                    G: 255,
                    B: 255,
                }),
                None,
            )?;
            let red = dc.CreateSolidColorBrush(
                &color_f(Color {
                    A: 255,
                    R: 255,
                    G: 59,
                    B: 48,
                }),
                None,
            )?;
            let centre = windows_numerics::Vector2 {
                X: side / 2.0,
                Y: side / 2.0,
            };
            let ellipse = |radius: f32| D2D1_ELLIPSE {
                point: centre,
                radiusX: radius,
                radiusY: radius,
            };
            dc.FillEllipse(&ellipse(side / 2.0), &rim);
            dc.FillEllipse(&ellipse(side / 2.0 - side * 0.09), &red);
            Ok(())
        })
    }

    /// A whole picture scaled to fill a square, keeping its own margins (tray icons).
    pub fn image(&self, image: Pixels, side: f32) -> Result<CompositionSurfaceBrush> {
        if image.bgra.len() != (image.width * image.height * 4) as usize {
            return Err(Error::empty());
        }
        self.surface(side, side, |dc| unsafe {
            let bitmap = self.bitmap(dc, image)?;
            dc.DrawBitmap(
                &bitmap,
                Some(&rect(0.0, 0.0, side)),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
            Ok(())
        })
    }

    /// A whole picture scaled to `width` x `height`; the caller keeps its proportions.
    pub fn picture(
        &self,
        image: Pixels,
        width: f32,
        height: f32,
    ) -> Result<CompositionSurfaceBrush> {
        if image.bgra.len() != (image.width * image.height * 4) as usize {
            return Err(Error::empty());
        }
        self.surface(width, height, |dc| unsafe {
            let bitmap = self.bitmap(dc, image)?;
            dc.DrawBitmap(
                &bitmap,
                Some(&D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: width,
                    bottom: height,
                }),
                1.0,
                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                None,
                None,
            );
            Ok(())
        })
    }

    /// lumidock's own mark for the system menu: four rounded squares.
    pub fn logo(&self, side: f32, color: Color) -> Result<CompositionSurfaceBrush> {
        self.surface(side, side, |dc| unsafe {
            let brush = dc.CreateSolidColorBrush(&color_f(color), None)?;
            let gap = side * 0.12;
            let cell = (side - gap) / 2.0;
            for (column, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let shape = D2D1_ROUNDED_RECT {
                    rect: rect(column * (cell + gap), row * (cell + gap), cell),
                    radiusX: cell * 0.3,
                    radiusY: cell * 0.3,
                };
                dc.FillRoundedRectangle(&shape, &brush);
            }
            Ok(())
        })
    }

    fn bitmap(&self, dc: &ID2D1DeviceContext, image: Pixels) -> Result<ID2D1Bitmap1> {
        unsafe {
            dc.CreateBitmap(
                D2D_SIZE_U {
                    width: image.width,
                    height: image.height,
                },
                Some(image.bgra.as_ptr().cast()),
                image.width * 4,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
        }
    }

    /// lumidock's own Launchpad icon: a light tile with nine coloured dots.
    pub fn launchpad_icon(&self, side: f32) -> Result<CompositionSurfaceBrush> {
        self.surface(side, side, |dc| unsafe {
            let solid = |r: u8, g: u8, b: u8| {
                dc.CreateSolidColorBrush(
                    &color_f(Color {
                        A: 255,
                        R: r,
                        G: g,
                        B: b,
                    }),
                    None,
                )
            };
            let tile_side = side * TILE;
            let edge = (side - tile_side) / 2.0;
            let tile = D2D1_ROUNDED_RECT {
                rect: rect(edge, edge, tile_side),
                radiusX: tile_side * CORNER,
                radiusY: tile_side * CORNER,
            };
            dc.FillRoundedRectangle(&tile, &solid(232, 233, 238)?);
            let colors = [
                (255, 95, 87),
                (255, 159, 10),
                (255, 204, 0),
                (52, 199, 89),
                (0, 199, 190),
                (0, 122, 255),
                (88, 86, 214),
                (175, 82, 222),
                (142, 142, 147),
            ];
            let pitch = tile_side * 0.27;
            let dot = tile_side * 0.19;
            let start = side / 2.0 - pitch - dot / 2.0;
            for (index, (r, g, b)) in colors.into_iter().enumerate() {
                let shape = D2D1_ROUNDED_RECT {
                    rect: rect(
                        start + (index % 3) as f32 * pitch,
                        start + (index / 3) as f32 * pitch,
                        dot,
                    ),
                    radiusX: dot * 0.3,
                    radiusY: dot * 0.3,
                };
                dc.FillRoundedRectangle(&shape, &solid(r, g, b)?);
            }
            Ok(())
        })
    }

    /// lumidock's own icon for its Settings window: a graphite tile with the gear glyph.
    pub fn settings_icon(&self, side: f32) -> Result<CompositionSurfaceBrush> {
        let tile_side = side * TILE;
        let edge = (side - tile_side) / 2.0;
        let font = Font {
            face: Face::Icons,
            px: tile_side * 0.6,
            bold: false,
        };
        let layout = self.layout("\u{E713}", font)?;
        unsafe {
            layout.SetMaxWidth(tile_side)?;
            layout.SetMaxHeight(tile_side)?;
            layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        }
        self.surface(side, side, |dc| unsafe {
            let solid = |r: u8, g: u8, b: u8| {
                dc.CreateSolidColorBrush(
                    &color_f(Color {
                        A: 255,
                        R: r,
                        G: g,
                        B: b,
                    }),
                    None,
                )
            };
            let tile = D2D1_ROUNDED_RECT {
                rect: rect(edge, edge, tile_side),
                radiusX: tile_side * CORNER,
                radiusY: tile_side * CORNER,
            };
            dc.FillRoundedRectangle(&tile, &solid(92, 95, 104)?);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            dc.DrawTextLayout(
                windows_numerics::Vector2 { X: edge, Y: edge },
                &layout,
                &solid(246, 246, 250)?,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
            Ok(())
        })
    }

    /// An icon rendered into a `side` x `side` surface. With `uniform`, it gets the
    /// rounded-square shape: full-bleed art is rounded, glyphs are put on a light tile.
    pub fn icon(&self, image: Pixels, side: f32, uniform: bool) -> Result<CompositionSurfaceBrush> {
        if image.bgra.len() != (image.width * image.height * 4) as usize {
            return Err(Error::empty());
        }
        let whole = Bounds {
            left: 0,
            top: 0,
            right: image.width,
            bottom: image.height,
        };
        let area = mask::bounds(image.bgra, image.width, image.height).unwrap_or(whole);
        let shape = uniform.then(|| mask::classify(image.bgra, image.width, area));
        self.surface(side, side, |dc| unsafe {
            let bitmap = self.bitmap(dc, image)?;
            let source = D2D_RECT_F {
                left: area.left as f32,
                top: area.top as f32,
                right: area.right as f32,
                bottom: area.bottom as f32,
            };
            // Fits `source` into a square of side `into`, keeping its proportions.
            let fitted = |into: f32| {
                let (w, h) = (source.right - source.left, source.bottom - source.top);
                let scale = into / w.max(h);
                let (w, h) = (w * scale, h * scale);
                let (left, top) = ((side - w) / 2.0, (side - h) / 2.0);
                D2D_RECT_F {
                    left,
                    top,
                    right: left + w,
                    bottom: top + h,
                }
            };
            let draw = |target: D2D_RECT_F| {
                dc.DrawBitmap(
                    &bitmap,
                    Some(&target),
                    1.0,
                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                    Some(&source),
                    None,
                );
            };
            let tile_side = side * TILE;
            let tile = D2D1_ROUNDED_RECT {
                rect: rect(
                    (side - tile_side) / 2.0,
                    (side - tile_side) / 2.0,
                    tile_side,
                ),
                radiusX: tile_side * CORNER,
                radiusY: tile_side * CORNER,
            };
            match shape {
                None => draw(fitted(side * 0.94)),
                Some(Shape::Glyph) => {
                    let white = dc.CreateSolidColorBrush(
                        &D2D1_COLOR_F {
                            r: 0.97,
                            g: 0.97,
                            b: 0.98,
                            a: 1.0,
                        },
                        None,
                    )?;
                    dc.FillRoundedRectangle(&tile, &white);
                    draw(fitted(tile_side * GLYPH));
                }
                Some(Shape::FullBleed) => {
                    let geometry = self.factory.CreateRoundedRectangleGeometry(&tile)?;
                    let layer = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: rect(0.0, 0.0, side),
                        geometricMask: std::mem::ManuallyDrop::new(Some(geometry.cast()?)),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        ..Default::default()
                    };
                    dc.PushLayer(&layer, None);
                    draw(fitted(tile_side));
                    dc.PopLayer();
                    // PushLayer only borrows the geometry.
                    drop(std::mem::ManuallyDrop::into_inner(layer.geometricMask));
                }
            }
            Ok(())
        })
    }
}
