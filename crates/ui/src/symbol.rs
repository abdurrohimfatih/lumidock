//! The menu bar's icons, drawn as lines the way macOS draws its symbols (a Wi-Fi fan, a
//! speaker with waves, a battery with a level) instead of taken from the Windows icon font.
//!
//! Every symbol is laid out in a box of one unit high; its width is [`Symbol::aspect`] units.

use windows::UI::Color;
use windows::UI::Composition::CompositionSurfaceBrush;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{Interface, Result};
use windows_numerics::Vector2;

use crate::gfx::{Font, Gfx, color_f};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Symbol {
    Search,
    ChevronDown,
    /// Control Center: two switches.
    Controls,
    Bluetooth,
    /// A fan of three arcs, of which this many (0 to 3) are lit.
    Wifi(u8),
    /// No network: a dim fan, struck through.
    Offline,
    Wired,
    /// A speaker with this many waves (0 to 3) lit.
    Volume(u8),
    Muted,
    /// A battery filled to this percent, with a bolt when it charges.
    Battery(u8, bool),
    Note,
    Pause,
    ChevronRight,
    ChevronLeft,
    Check,
    Close,
    Airplane,
    /// A crescent: sleep and Focus.
    Moon,
    /// A sun on the horizon.
    NightLight,
    /// A circle, half of it filled.
    DarkMode,
    Sun,
    Display,
    /// Two screens showing the same.
    DisplayDuplicate,
    /// Two screens side by side.
    DisplayExtend,
    /// A screen with its picture on.
    DisplayOn,
    Gear,
    Lock,
    Previous,
    Next,
    Play,
    Power,
    Restart,
    SignOut,
    /// Nine dots: the apps.
    Grid,
    Document,
    Copy,
    Trash,
    Bolt,
    Clock,
    Folder,
    /// The web.
    Globe,
}

impl Symbol {
    /// Width in units of the height.
    pub fn aspect(self) -> f32 {
        match self {
            Self::Search => 1.0,
            Self::ChevronDown => 0.8,
            Self::Controls => 1.1,
            Self::Bluetooth => 0.62,
            Self::Wifi(_) | Self::Offline => 1.15,
            Self::Wired => 1.0,
            Self::Volume(_) | Self::Muted => 1.05,
            Self::Battery(..) => 1.62,
            Self::Note => 0.95,
            Self::Pause => 0.8,
            Self::ChevronRight | Self::ChevronLeft => 0.6,
            Self::Check
            | Self::Close
            | Self::Airplane
            | Self::Moon
            | Self::NightLight
            | Self::DarkMode
            | Self::Sun
            | Self::Display
            | Self::DisplayDuplicate
            | Self::DisplayExtend
            | Self::DisplayOn
            | Self::Gear
            | Self::Lock
            | Self::Previous
            | Self::Next
            | Self::Play
            | Self::Power
            | Self::Restart
            | Self::SignOut
            | Self::Grid
            | Self::Document
            | Self::Copy
            | Self::Trash
            | Self::Bolt
            | Self::Clock
            | Self::Folder
            | Self::Globe => 1.0,
        }
    }

    /// Width in pixels at this height.
    pub fn width(self, height: f32) -> f32 {
        (self.aspect() * height).ceil()
    }
}

/// One part of an outline.
enum Part {
    Line(f32, f32),
    /// An arc of the given radius to the point, clockwise.
    Arc(f32, f32, f32),
    /// The same, when it is the longer way round.
    Long(f32, f32, f32),
}

struct Figure {
    start: (f32, f32),
    parts: Vec<Part>,
    closed: bool,
}

fn polyline(points: &[(f32, f32)], closed: bool) -> Figure {
    Figure {
        start: points[0],
        parts: points[1..].iter().map(|&(x, y)| Part::Line(x, y)).collect(),
        closed,
    }
}

/// An arc around (`cx`, `cy`), from angle `from` to `to` in degrees clockwise from straight up.
fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Figure {
    let at = |degrees: f32| {
        let a = degrees.to_radians();
        (cx + r * a.sin(), cy - r * a.cos())
    };
    let end = at(to);
    let part = if (to - from).abs() > 180.0 {
        Part::Long(r, end.0, end.1)
    } else {
        Part::Arc(r, end.0, end.1)
    };
    Figure {
        start: at(from),
        parts: vec![part],
        closed: false,
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Figure {
    let r = r.min(w / 2.0).min(h / 2.0);
    Figure {
        start: (x + r, y),
        parts: vec![
            Part::Line(x + w - r, y),
            Part::Arc(r, x + w, y + r),
            Part::Line(x + w, y + h - r),
            Part::Arc(r, x + w - r, y + h),
            Part::Line(x + r, y + h),
            Part::Arc(r, x, y + h - r),
            Part::Line(x, y + r),
            Part::Arc(r, x + r, y),
        ],
        closed: true,
    }
}

fn circle(cx: f32, cy: f32, r: f32) -> Figure {
    Figure {
        start: (cx, cy - r),
        parts: vec![Part::Arc(r, cx, cy + r), Part::Arc(r, cx, cy - r)],
        closed: true,
    }
}

/// Where a symbol is drawn and in which colours.
struct Pen<'a> {
    dc: &'a ID2D1DeviceContext,
    ink: ID2D1SolidColorBrush,
    dim: ID2D1SolidColorBrush,
    style: ID2D1StrokeStyle,
    x: f32,
    y: f32,
    h: f32,
}

impl Gfx {
    /// `symbol` centred in a surface `width` x `height`, `side` pixels high.
    pub fn symbol(
        &self,
        symbol: Symbol,
        side: f32,
        color: Color,
        width: f32,
        height: f32,
    ) -> Result<CompositionSurfaceBrush> {
        self.surface(width, height, |dc| {
            let (x, y) = ((width - symbol.width(side)) / 2.0, (height - side) / 2.0);
            self.paint(dc, symbol, x.max(0.0), y, side, color)
        })
    }

    /// Text, then a symbol at the right end, as the battery shows its percentage.
    #[allow(clippy::too_many_arguments)]
    pub fn labelled_symbol(
        &self,
        text: &str,
        font: Font,
        symbol: Symbol,
        side: f32,
        color: Color,
        width: f32,
        height: f32,
    ) -> Result<CompositionSurfaceBrush> {
        let words = self.layout(text, font)?;
        unsafe {
            words.SetMaxWidth(width)?;
            words.SetMaxHeight(height)?;
            words.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        }
        self.surface(width, height, |dc| {
            unsafe {
                dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                let ink = dc.CreateSolidColorBrush(&color_f(color), None)?;
                dc.DrawTextLayout(
                    Vector2::default(),
                    &words,
                    &ink,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                );
            }
            let x = width - symbol.width(side);
            self.paint(dc, symbol, x, (height - side) / 2.0, side, color)
        })
    }

    pub(crate) fn paint(
        &self,
        dc: &ID2D1DeviceContext,
        symbol: Symbol,
        x: f32,
        y: f32,
        h: f32,
        color: Color,
    ) -> Result<()> {
        unsafe {
            let ink = dc.CreateSolidColorBrush(&color_f(color), None)?;
            let faded = Color {
                A: (u16::from(color.A) * 38 / 100) as u8,
                ..color
            };
            let dim = dc.CreateSolidColorBrush(&color_f(faded), None)?;
            let style = self.factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                    transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
                },
                None,
            )?;
            let style: ID2D1StrokeStyle = style.cast()?;
            let pen = Pen {
                dc,
                ink,
                dim,
                style,
                x,
                y,
                h,
            };
            self.draw(&pen, symbol)
        }
    }

    fn geometry(&self, pen: &Pen, figures: &[Figure], filled: bool) -> Result<ID2D1PathGeometry1> {
        let at = |(u, v): (f32, f32)| Vector2 {
            X: pen.x + u * pen.h,
            Y: pen.y + v * pen.h,
        };
        unsafe {
            let geometry = self.factory.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            for figure in figures {
                let begin = if filled {
                    D2D1_FIGURE_BEGIN_FILLED
                } else {
                    D2D1_FIGURE_BEGIN_HOLLOW
                };
                sink.BeginFigure(at(figure.start), begin);
                for part in &figure.parts {
                    match *part {
                        Part::Line(u, v) => sink.AddLine(at((u, v))),
                        Part::Arc(r, u, v) | Part::Long(r, u, v) => {
                            sink.AddArc(&D2D1_ARC_SEGMENT {
                                point: at((u, v)),
                                size: D2D_SIZE_F {
                                    width: r * pen.h,
                                    height: r * pen.h,
                                },
                                rotationAngle: 0.0,
                                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                                arcSize: if matches!(part, Part::Long(..)) {
                                    D2D1_ARC_SIZE_LARGE
                                } else {
                                    D2D1_ARC_SIZE_SMALL
                                },
                            })
                        }
                    }
                }
                let end = if figure.closed || filled {
                    D2D1_FIGURE_END_CLOSED
                } else {
                    D2D1_FIGURE_END_OPEN
                };
                sink.EndFigure(end);
            }
            sink.Close()?;
            Ok(geometry)
        }
    }

    fn stroke(&self, pen: &Pen, figures: &[Figure], width: f32, dim: bool) -> Result<()> {
        let geometry = self.geometry(pen, figures, false)?;
        let brush = if dim { &pen.dim } else { &pen.ink };
        unsafe {
            pen.dc
                .DrawGeometry(&geometry, brush, width * pen.h, &pen.style);
        }
        Ok(())
    }

    fn fill(&self, pen: &Pen, figures: &[Figure], brush: &ID2D1SolidColorBrush) -> Result<()> {
        let geometry = self.geometry(pen, figures, true)?;
        unsafe { pen.dc.FillGeometry(&geometry, brush, None) };
        Ok(())
    }

    fn spot(&self, pen: &Pen, u: f32, v: f32, r: f32) {
        unsafe {
            pen.dc.FillEllipse(
                &D2D1_ELLIPSE {
                    point: Vector2 {
                        X: pen.x + u * pen.h,
                        Y: pen.y + v * pen.h,
                    },
                    radiusX: r * pen.h,
                    radiusY: r * pen.h,
                },
                &pen.ink,
            );
        }
    }

    /// Clears a margin of `width` around the figures, so what is drawn next stands apart.
    fn clear_around(&self, pen: &Pen, figures: &[Figure], width: f32) -> Result<()> {
        let geometry = self.geometry(pen, figures, false)?;
        unsafe {
            let clear = pen
                .dc
                .CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            pen.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            pen.dc
                .DrawGeometry(&geometry, &clear, width * pen.h, &pen.style);
            pen.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
        Ok(())
    }

    /// Clears what is inside the figures.
    fn erase(&self, pen: &Pen, figures: &[Figure]) -> Result<()> {
        let geometry = self.geometry(pen, figures, true)?;
        unsafe {
            let clear = pen
                .dc
                .CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            pen.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            pen.dc.FillGeometry(&geometry, &clear, None);
            pen.dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
        Ok(())
    }

    fn fan(&self, pen: &Pen, lit: u8) -> Result<()> {
        let (cx, cy) = (0.575, 0.88);
        for (n, r) in [0.28, 0.5, 0.72].into_iter().enumerate() {
            self.stroke(pen, &[arc(cx, cy, r, -50.0, 50.0)], 0.1, n as u8 >= lit)?;
        }
        self.spot(pen, cx, cy, 0.075);
        Ok(())
    }

    fn draw(&self, pen: &Pen, symbol: Symbol) -> Result<()> {
        const STROKE: f32 = 0.1;
        let slash = [polyline(&[(0.08, 0.1), (1.0, 0.95)], false)];
        match symbol {
            Symbol::Search => self.stroke(
                pen,
                &[
                    circle(0.42, 0.42, 0.3),
                    polyline(&[(0.64, 0.64), (0.9, 0.9)], false),
                ],
                STROKE,
                false,
            ),
            Symbol::ChevronDown => self.stroke(
                pen,
                &[polyline(&[(0.1, 0.3), (0.4, 0.6), (0.7, 0.3)], false)],
                STROKE,
                false,
            ),
            Symbol::Controls => {
                self.stroke(
                    pen,
                    &[
                        rounded(0.05, 0.08, 1.0, 0.36, 0.18),
                        rounded(0.05, 0.56, 1.0, 0.36, 0.18),
                    ],
                    0.08,
                    false,
                )?;
                self.spot(pen, 0.87, 0.26, 0.1);
                self.spot(pen, 0.23, 0.74, 0.1);
                Ok(())
            }
            Symbol::Bluetooth => self.stroke(
                pen,
                &[polyline(
                    &[
                        (0.08, 0.3),
                        (0.54, 0.7),
                        (0.31, 0.92),
                        (0.31, 0.08),
                        (0.54, 0.3),
                        (0.08, 0.7),
                    ],
                    false,
                )],
                0.09,
                false,
            ),
            Symbol::Wifi(lit) => self.fan(pen, lit.min(3)),
            Symbol::Offline => {
                self.fan(pen, 0)?;
                self.clear_around(pen, &slash, 0.22)?;
                self.stroke(pen, &slash, STROKE, false)
            }
            Symbol::Wired => {
                self.stroke(pen, &[rounded(0.1, 0.22, 0.8, 0.56, 0.1)], 0.09, false)?;
                for u in [0.33, 0.5, 0.67] {
                    self.stroke(pen, &[polyline(&[(u, 0.4), (u, 0.78)], false)], 0.07, false)?;
                }
                Ok(())
            }
            Symbol::Volume(_) | Symbol::Muted => {
                let lit = match symbol {
                    Symbol::Volume(n) => n.min(3),
                    _ => 0,
                };
                let speaker = [polyline(
                    &[
                        (0.04, 0.37),
                        (0.2, 0.37),
                        (0.47, 0.14),
                        (0.47, 0.86),
                        (0.2, 0.63),
                        (0.04, 0.63),
                    ],
                    true,
                )];
                self.fill(pen, &speaker, &pen.ink)?;
                self.stroke(pen, &speaker, 0.04, false)?;
                if symbol == Symbol::Muted {
                    self.clear_around(pen, &slash, 0.22)?;
                    return self.stroke(pen, &slash, STROKE, false);
                }
                for (n, r) in [0.2, 0.36, 0.52].into_iter().enumerate() {
                    self.stroke(
                        pen,
                        &[arc(0.45, 0.5, r, 40.0, 140.0)],
                        STROKE,
                        n as u8 >= lit,
                    )?;
                }
                Ok(())
            }
            Symbol::Battery(percent, charging) => {
                let level = f32::from(percent.min(100)) / 100.0;
                self.stroke(pen, &[rounded(0.04, 0.19, 1.46, 0.62, 0.17)], 0.07, false)?;
                // The tip.
                self.stroke(
                    pen,
                    &[polyline(&[(1.56, 0.42), (1.56, 0.58)], false)],
                    0.08,
                    false,
                )?;
                if level > 0.0 {
                    let width = (1.46 - 0.2) * level;
                    // Low and not charging: red, as macOS shows it.
                    let low = percent <= 20 && !charging;
                    let red;
                    let brush = if low {
                        red = unsafe {
                            pen.dc.CreateSolidColorBrush(
                                &color_f(Color {
                                    A: 255,
                                    R: 255,
                                    G: 69,
                                    B: 58,
                                }),
                                None,
                            )?
                        };
                        &red
                    } else {
                        &pen.ink
                    };
                    self.fill(
                        pen,
                        &[rounded(0.14, 0.29, width.max(0.1), 0.42, 0.09)],
                        brush,
                    )?;
                }
                if charging {
                    let bolt = [polyline(
                        &[
                            (0.84, 0.2),
                            (0.58, 0.54),
                            (0.76, 0.54),
                            (0.68, 0.8),
                            (0.98, 0.44),
                            (0.8, 0.44),
                        ],
                        true,
                    )];
                    self.clear_around(pen, &bolt, 0.1)?;
                    self.fill(pen, &bolt, &pen.ink)?;
                }
                Ok(())
            }
            Symbol::Note => {
                for (u, v) in [(0.2, 0.78), (0.66, 0.7)] {
                    self.spot(pen, u, v, 0.13);
                }
                self.stroke(
                    pen,
                    &[polyline(
                        &[(0.32, 0.78), (0.32, 0.2), (0.78, 0.12), (0.78, 0.7)],
                        false,
                    )],
                    0.08,
                    false,
                )?;
                self.stroke(
                    pen,
                    &[polyline(&[(0.32, 0.24), (0.78, 0.16)], false)],
                    0.14,
                    false,
                )
            }
            Symbol::Pause => {
                let bars = [
                    rounded(0.12, 0.15, 0.2, 0.7, 0.06),
                    rounded(0.48, 0.15, 0.2, 0.7, 0.06),
                ];
                self.fill(pen, &bars, &pen.ink)
            }
            Symbol::ChevronRight => self.stroke(
                pen,
                &[polyline(&[(0.12, 0.1), (0.48, 0.5), (0.12, 0.9)], false)],
                STROKE,
                false,
            ),
            Symbol::ChevronLeft => self.stroke(
                pen,
                &[polyline(&[(0.48, 0.1), (0.12, 0.5), (0.48, 0.9)], false)],
                STROKE,
                false,
            ),
            Symbol::Check => self.stroke(
                pen,
                &[polyline(&[(0.1, 0.54), (0.38, 0.82), (0.9, 0.2)], false)],
                0.11,
                false,
            ),
            Symbol::Close => self.stroke(
                pen,
                &[
                    polyline(&[(0.15, 0.15), (0.85, 0.85)], false),
                    polyline(&[(0.85, 0.15), (0.15, 0.85)], false),
                ],
                0.13,
                false,
            ),
            Symbol::Airplane => {
                let plane = [polyline(
                    &[
                        (0.5, 0.04),
                        (0.58, 0.2),
                        (0.58, 0.38),
                        (0.96, 0.62),
                        (0.96, 0.74),
                        (0.58, 0.62),
                        (0.58, 0.8),
                        (0.7, 0.88),
                        (0.7, 0.96),
                        (0.5, 0.9),
                        (0.3, 0.96),
                        (0.3, 0.88),
                        (0.42, 0.8),
                        (0.42, 0.62),
                        (0.04, 0.74),
                        (0.04, 0.62),
                        (0.42, 0.38),
                        (0.42, 0.2),
                    ],
                    true,
                )];
                self.fill(pen, &plane, &pen.ink)?;
                self.stroke(pen, &plane, 0.04, false)
            }
            Symbol::Moon => {
                self.fill(pen, &[circle(0.45, 0.52, 0.4)], &pen.ink)?;
                self.erase(pen, &[circle(0.68, 0.38, 0.34)])
            }
            Symbol::NightLight => {
                self.stroke(
                    pen,
                    &[polyline(&[(0.06, 0.72), (0.94, 0.72)], false)],
                    STROKE,
                    false,
                )?;
                self.stroke(pen, &[arc(0.5, 0.72, 0.26, -90.0, 90.0)], STROKE, false)?;
                let rays: Vec<Figure> = [-60.0f32, 0.0, 60.0]
                    .into_iter()
                    .map(|degrees| {
                        let a = degrees.to_radians();
                        let at = |r: f32| (0.5 + r * a.sin(), 0.72 - r * a.cos());
                        polyline(&[at(0.38), at(0.52)], false)
                    })
                    .collect();
                self.stroke(pen, &rays, STROKE, false)
            }
            Symbol::DarkMode => {
                self.stroke(pen, &[circle(0.5, 0.5, 0.4)], 0.08, false)?;
                let left = Figure {
                    start: (0.5, 0.9),
                    parts: vec![Part::Arc(0.4, 0.5, 0.1)],
                    closed: true,
                };
                self.fill(pen, &[left], &pen.ink)
            }
            Symbol::Sun => {
                self.stroke(pen, &[circle(0.5, 0.5, 0.2)], 0.09, false)?;
                let rays: Vec<Figure> = (0..8)
                    .map(|n| {
                        let a = (n as f32 * 45.0).to_radians();
                        let at = |r: f32| (0.5 + r * a.sin(), 0.5 - r * a.cos());
                        polyline(&[at(0.34), at(0.46)], false)
                    })
                    .collect();
                self.stroke(pen, &rays, 0.09, false)
            }
            Symbol::Display => self.stroke(
                pen,
                &[
                    rounded(0.06, 0.14, 0.88, 0.56, 0.08),
                    polyline(&[(0.5, 0.7), (0.5, 0.86)], false),
                    polyline(&[(0.3, 0.88), (0.7, 0.88)], false),
                ],
                0.08,
                false,
            ),
            Symbol::DisplayDuplicate => {
                let front = rounded(0.34, 0.38, 0.62, 0.46, 0.07);
                self.stroke(pen, &[rounded(0.04, 0.14, 0.62, 0.46, 0.07)], 0.08, false)?;
                self.erase(pen, &[rounded(0.34, 0.38, 0.62, 0.46, 0.07)])?;
                self.stroke(pen, &[front], 0.08, false)
            }
            Symbol::DisplayExtend => self.stroke(
                pen,
                &[
                    rounded(0.03, 0.26, 0.43, 0.48, 0.07),
                    rounded(0.54, 0.26, 0.43, 0.48, 0.07),
                ],
                0.08,
                false,
            ),
            Symbol::DisplayOn => {
                self.fill(pen, &[rounded(0.06, 0.14, 0.88, 0.56, 0.08)], &pen.ink)?;
                self.stroke(
                    pen,
                    &[
                        polyline(&[(0.5, 0.7), (0.5, 0.86)], false),
                        polyline(&[(0.3, 0.88), (0.7, 0.88)], false),
                    ],
                    0.08,
                    false,
                )
            }
            Symbol::Bolt => {
                let bolt = [polyline(
                    &[
                        (0.58, 0.06),
                        (0.22, 0.56),
                        (0.46, 0.56),
                        (0.4, 0.94),
                        (0.78, 0.4),
                        (0.54, 0.4),
                    ],
                    true,
                )];
                self.fill(pen, &bolt, &pen.ink)?;
                self.stroke(pen, &bolt, 0.04, false)
            }
            Symbol::Clock => self.stroke(
                pen,
                &[
                    circle(0.5, 0.5, 0.4),
                    polyline(&[(0.5, 0.26), (0.5, 0.5), (0.68, 0.6)], false),
                ],
                0.08,
                false,
            ),
            Symbol::Globe => {
                // A meridian: two shallow arcs from pole to pole.
                let meridian = Figure {
                    start: (0.5, 0.1),
                    parts: vec![Part::Arc(0.534, 0.5, 0.9), Part::Arc(0.534, 0.5, 0.1)],
                    closed: true,
                };
                self.stroke(
                    pen,
                    &[
                        circle(0.5, 0.5, 0.4),
                        meridian,
                        polyline(&[(0.1, 0.5), (0.9, 0.5)], false),
                    ],
                    0.07,
                    false,
                )
            }
            Symbol::Folder => self.stroke(
                pen,
                &[
                    polyline(
                        &[
                            (0.1, 0.18),
                            (0.38, 0.18),
                            (0.48, 0.3),
                            (0.9, 0.3),
                            (0.9, 0.82),
                            (0.1, 0.82),
                        ],
                        true,
                    ),
                    polyline(&[(0.1, 0.44), (0.9, 0.44)], false),
                ],
                0.08,
                false,
            ),
            Symbol::Gear => {
                self.stroke(pen, &[circle(0.5, 0.5, 0.28)], 0.1, false)?;
                let teeth: Vec<Figure> = (0..8)
                    .map(|n| {
                        let a = (n as f32 * 45.0).to_radians();
                        let at = |r: f32| (0.5 + r * a.sin(), 0.5 - r * a.cos());
                        polyline(&[at(0.34), at(0.44)], false)
                    })
                    .collect();
                self.stroke(pen, &teeth, 0.15, false)
            }
            Symbol::Lock => {
                self.fill(pen, &[rounded(0.18, 0.42, 0.64, 0.48, 0.1)], &pen.ink)?;
                let shackle = Figure {
                    start: (0.3, 0.44),
                    parts: vec![
                        Part::Line(0.3, 0.3),
                        Part::Arc(0.2, 0.7, 0.3),
                        Part::Line(0.7, 0.44),
                    ],
                    closed: false,
                };
                self.stroke(pen, &[shackle], 0.09, false)
            }
            Symbol::Previous | Symbol::Next => {
                let flip = |x: f32| if symbol == Symbol::Next { 1.0 - x } else { x };
                let triangles = [
                    polyline(
                        &[(flip(0.5), 0.2), (flip(0.5), 0.8), (flip(0.08), 0.5)],
                        true,
                    ),
                    polyline(
                        &[(flip(0.92), 0.2), (flip(0.92), 0.8), (flip(0.5), 0.5)],
                        true,
                    ),
                ];
                self.fill(pen, &triangles, &pen.ink)?;
                self.stroke(pen, &triangles, 0.05, false)
            }
            Symbol::Play => {
                let triangle = [polyline(&[(0.25, 0.12), (0.25, 0.88), (0.86, 0.5)], true)];
                self.fill(pen, &triangle, &pen.ink)?;
                self.stroke(pen, &triangle, 0.05, false)
            }
            Symbol::Power => {
                self.stroke(pen, &[arc(0.5, 0.54, 0.34, 35.0, 325.0)], 0.1, false)?;
                self.stroke(
                    pen,
                    &[polyline(&[(0.5, 0.08), (0.5, 0.5)], false)],
                    0.1,
                    false,
                )
            }
            Symbol::Restart => {
                self.stroke(pen, &[arc(0.5, 0.5, 0.34, 20.0, 320.0)], 0.1, false)?;
                // The head: at the end of the arc, pointing the way it runs.
                let a = 320.0f32.to_radians();
                let tip = (0.5 + 0.34 * a.sin(), 0.5 - 0.34 * a.cos());
                let (dx, dy) = (a.cos(), a.sin());
                let at = |along: f32, across: f32| {
                    (
                        tip.0 + dx * along - dy * across,
                        tip.1 + dy * along + dx * across,
                    )
                };
                let head = [polyline(
                    &[at(0.14, 0.0), at(-0.06, 0.15), at(-0.06, -0.15)],
                    true,
                )];
                self.fill(pen, &head, &pen.ink)
            }
            Symbol::SignOut => self.stroke(
                pen,
                &[
                    polyline(
                        &[(0.5, 0.12), (0.15, 0.12), (0.15, 0.88), (0.5, 0.88)],
                        false,
                    ),
                    polyline(&[(0.4, 0.5), (0.9, 0.5)], false),
                    polyline(&[(0.7, 0.3), (0.9, 0.5), (0.7, 0.7)], false),
                ],
                0.09,
                false,
            ),
            Symbol::Grid => {
                for row in [0.2, 0.5, 0.8] {
                    for column in [0.2, 0.5, 0.8] {
                        self.spot(pen, column, row, 0.085);
                    }
                }
                Ok(())
            }
            Symbol::Document => self.stroke(
                pen,
                &[
                    polyline(
                        &[
                            (0.2, 0.08),
                            (0.58, 0.08),
                            (0.82, 0.32),
                            (0.82, 0.92),
                            (0.2, 0.92),
                        ],
                        true,
                    ),
                    polyline(&[(0.58, 0.08), (0.58, 0.32), (0.82, 0.32)], false),
                ],
                0.08,
                false,
            ),
            Symbol::Copy => self.stroke(
                pen,
                &[
                    rounded(0.14, 0.12, 0.5, 0.62, 0.08),
                    rounded(0.36, 0.3, 0.5, 0.62, 0.08),
                ],
                0.08,
                false,
            ),
            Symbol::Trash => self.stroke(
                pen,
                &[
                    polyline(&[(0.12, 0.25), (0.88, 0.25)], false),
                    polyline(
                        &[(0.38, 0.25), (0.38, 0.1), (0.62, 0.1), (0.62, 0.25)],
                        false,
                    ),
                    polyline(&[(0.2, 0.25), (0.26, 0.9), (0.74, 0.9), (0.8, 0.25)], false),
                    polyline(&[(0.42, 0.42), (0.42, 0.75)], false),
                    polyline(&[(0.58, 0.42), (0.58, 0.75)], false),
                ],
                0.08,
                false,
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_symbol_keeps_its_width_whatever_it_shows() {
        assert_eq!(Symbol::Wifi(0).width(15.0), Symbol::Wifi(3).width(15.0));
        assert_eq!(Symbol::Volume(0).width(15.0), Symbol::Muted.width(15.0));
        assert_eq!(
            Symbol::Battery(5, false).width(15.0),
            Symbol::Battery(100, true).width(15.0)
        );
        assert!(Symbol::Search.width(15.0) >= 15.0);
    }
}
