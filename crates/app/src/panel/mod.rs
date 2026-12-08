//! The control center and the pop-ups behind the menu bar's status icons: one glass
//! window showing one [`Page`] at a time.
//!
//! Like the drop-down menu it takes the focus, so a click elsewhere closes it.

pub mod pages;
mod widgets;

use std::collections::HashMap;

use shell::apps;
use shell::session;
use system::audio::Speaker;
use system::worker::{Reply, Request, Worker};
use system::{Notify, display, power};
use ui::gfx::{Align, Face, Font, Gfx};
use ui::glass::{Area, GlassWindow};
use ui::theme::{self, Theme};
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionBrush, CompositionRoundedRectangleGeometry, CompositionSurfaceBrush,
    ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};
use crate::scroll::Fine;
use pages::{Action, Page, Snapshot, glyph};
use ui::symbol::Symbol;
use widgets::{Layout, Rect, SliderId, Widget, Zone, size, slider_value};

const WM_MOUSELEAVE: u32 = 0x02A3;
/// One notch of the wheel moves a slider by this much.
const WHEEL_STEP: f32 = 0.04;
const MAX_PICTURES: usize = 300;

#[derive(Debug, Clone, PartialEq)]
pub enum PanelEvent {
    Move(f32, f32),
    Leave,
    Down(f32, f32),
    Up(f32, f32),
    CaptureLost,
    Wheel(f32, f32, i32),
    Key(u16),
    Deactivated,
}

extern "system" fn panel_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = f32::from((lp.0 & 0xFFFF) as u16 as i16);
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Panel(event));
    match msg {
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut track);
            }
            send(PanelEvent::Move(x, y));
        }
        WM_MOUSELEAVE => send(PanelEvent::Leave),
        WM_LBUTTONDOWN => {
            unsafe {
                SetCapture(hwnd);
            }
            send(PanelEvent::Down(x, y));
        }
        WM_LBUTTONUP => {
            // Queued before releasing, which reports "capture lost" synchronously.
            send(PanelEvent::Up(x, y));
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        WM_CAPTURECHANGED => send(PanelEvent::CaptureLost),
        // Sideways on a touchpad moves a slider too.
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            // Unlike the other messages, the position is in screen coordinates.
            let mut at = POINT {
                x: x as i32,
                y: y as i32,
            };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut at);
            }
            let delta = i32::from((wp.0 >> 16) as u16 as i16);
            send(PanelEvent::Wheel(at.x as f32, at.y as f32, delta));
        }
        WM_KEYDOWN => send(PanelEvent::Key(wp.0 as u16)),
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => send(PanelEvent::Deactivated),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Picture {
    Text {
        text: String,
        /// Tenths of a logical pixel.
        size: u32,
        bold: bool,
        color: [u8; 4],
        width: u32,
        height: u32,
        align: u8,
    },
    Symbol {
        symbol: Symbol,
        /// Tenths of a logical pixel.
        side: u32,
        color: [u8; 4],
    },
    Shape {
        width: u32,
        height: u32,
        radius: u32,
        color: [u8; 4],
    },
}

/// The visuals of a slider that follow its value.
struct Bar {
    fill: CompositionRoundedRectangleGeometry,
    knob: SpriteVisual,
    /// The track, in panel pixels.
    track: Rect,
}

impl Bar {
    fn show(&self, value: f32) -> Result<()> {
        let side = self.track.height;
        // From a circle at zero to the whole track at one.
        let filled = side + value.clamp(0.0, 1.0) * (self.track.width - side);
        self.fill.SetSize(Vector2 { X: filled, Y: side })?;
        self.knob.SetOffset(Vector3 {
            X: self.track.x + filled - side,
            Y: self.track.y,
            Z: 0.0,
        })
    }
}

pub struct Panel {
    window: GlassWindow,
    background: SpriteVisual,
    canvas: ContainerVisual,
    highlight: SpriteVisual,
    foreground: ContainerVisual,
    pictures: HashMap<Picture, CompositionSurfaceBrush>,
    theme: Theme,
    accent: Color,
    scale: f32,
    screen: RECT,
    /// Where the panel's top right corner goes.
    corner: (i32, i32),
    page: Page,
    state: Snapshot,
    widgets: Vec<Widget<Action>>,
    layout: Layout<Action>,
    bars: HashMap<SliderId, Bar>,
    pressed: Option<Rect>,
    dragging: Option<(SliderId, f32, f32)>,
    wheel: Fine,
    open: bool,
    /// Gets the focus back when the panel is done.
    previous: isize,
    /// Started on first use.
    worker: Option<Worker>,
    notify: Notify,
    owner: HWND,
}

impl Panel {
    pub fn new(gfx: &Gfx, owner: HWND, theme: Theme, notify: Notify) -> Result<Self> {
        let window = GlassWindow::new_focusable(gfx, w!("Lumidock.Panel"), Some(panel_proc))?;
        let c = &gfx.compositor;
        let background = c.CreateSpriteVisual()?;
        let canvas = c.CreateContainerVisual()?;
        let highlight = c.CreateSpriteVisual()?;
        let foreground = c.CreateContainerVisual()?;
        highlight.SetIsVisible(false)?;
        let layers = window.content().Children()?;
        layers.InsertAtTop(&background)?;
        layers.InsertAtTop(&canvas)?;
        layers.InsertAtTop(&highlight)?;
        layers.InsertAtTop(&foreground)?;
        Ok(Self {
            window,
            background,
            canvas,
            highlight,
            foreground,
            pictures: HashMap::new(),
            theme,
            accent: theme::system_accent(),
            scale: 1.0,
            screen: RECT::default(),
            corner: (0, 0),
            page: Page::Overview,
            state: Snapshot::default(),
            widgets: Vec::new(),
            layout: widgets::layout(&[], 1.0),
            bars: HashMap::new(),
            pressed: None,
            dragging: None,
            wheel: Fine::default(),
            open: false,
            previous: 0,
            worker: None,
            notify,
            owner,
        })
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn has_focus(&self) -> bool {
        let active = unsafe { GetForegroundWindow() };
        active == self.window.hwnd()
    }

    // ----- opening and state -----

    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        gfx: &Gfx,
        theme: Theme,
        scale: f32,
        screen: RECT,
        page: Page,
        corner: (i32, i32),
        speaker: Option<&Speaker>,
    ) -> Result<()> {
        if theme != self.theme || scale != self.scale {
            self.pictures.clear();
        }
        self.theme = theme;
        self.accent = theme::system_accent();
        self.scale = scale;
        self.screen = screen;
        self.corner = corner;
        self.page = page;
        self.state.redact = std::env::var_os("LUMIDOCK_REDACT").is_some();
        self.read_local(speaker);
        self.pressed = None;
        self.dragging = None;
        log::info!("panel open: {page:?}");
        self.request(page);
        self.render(gfx)?;
        if !self.open {
            self.previous = unsafe { GetForegroundWindow().0 as isize };
        }
        self.open = true;
        self.window.set_visible(true);
        unsafe {
            if !SetForegroundWindow(self.window.hwnd()).as_bool() {
                log::warn!("the panel did not get the focus");
            }
        }
        Ok(())
    }

    /// State that is quick to read on this thread.
    fn read_local(&mut self, speaker: Option<&Speaker>) {
        self.state.volume = speaker.and_then(Speaker::volume);
        self.state.outputs = speaker
            .and_then(|s| {
                s.outputs()
                    .inspect_err(|e| log::warn!("listing audio outputs: {e}"))
                    .ok()
            })
            .unwrap_or_default();
        self.state.battery = power::battery();
        self.state.remaining = power::remaining_seconds();
        self.state.dark = theme::system_prefers_dark();
    }

    fn send(&mut self, request: Request) {
        if self.worker.is_none() {
            self.worker = Worker::start(self.notify)
                .inspect_err(|e| log::error!("no system worker: {e}"))
                .ok();
        }
        if let Some(worker) = &self.worker {
            worker.send(request);
        }
    }

    /// Asks for what the page needs, quickest first.
    fn request(&mut self, page: Page) {
        let wanted: &[Request] = match page {
            Page::Overview => &[
                Request::Brightness,
                Request::Media,
                Request::Wifi,
                Request::Bluetooth,
            ],
            Page::Wifi => &[Request::Wifi],
            Page::Bluetooth => &[Request::Bluetooth],
            Page::Display => &[Request::Brightness],
            Page::Media => &[Request::Media],
            Page::Sound | Page::Battery => &[],
        };
        for request in wanted {
            self.send(request.clone());
        }
    }

    /// Answers from the worker arrived.
    pub fn collect(&mut self, gfx: &Gfx) -> Result<()> {
        let Some(worker) = &self.worker else {
            return Ok(());
        };
        let mut changed = false;
        for reply in worker.replies() {
            changed = true;
            match reply {
                // A drag in progress knows better than the answer to an old question.
                Reply::Brightness(value) if self.dragging.is_none() => {
                    self.state.brightness = value
                }
                Reply::Brightness(_) => {}
                Reply::Wifi(wifi) => self.state.wifi = Some(wifi),
                Reply::Bluetooth(bluetooth) => self.state.bluetooth = Some(bluetooth),
                Reply::Media(media) => self.state.media = media,
            }
        }
        if changed && self.open && self.dragging.is_none() {
            self.render(gfx)?;
        }
        Ok(())
    }

    /// Volume, device or power changed outside the panel.
    pub fn system_changed(&mut self, gfx: &Gfx, speaker: Option<&Speaker>) -> Result<()> {
        if !self.open || self.dragging.is_some() {
            return Ok(());
        }
        self.read_local(speaker);
        self.render(gfx)
    }

    pub fn close(&mut self) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        self.dragging = None;
        let ours = unsafe { GetForegroundWindow() } == self.window.hwnd();
        self.window.set_visible(false);
        if ours && self.previous != 0 {
            unsafe {
                let _ = SetForegroundWindow(HWND(self.previous as *mut _));
            }
        }
    }

    // ----- drawing -----

    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    fn sprite(
        &self,
        gfx: &Gfx,
        parent: &ContainerVisual,
        brush: &CompositionBrush,
        rect: Rect,
    ) -> Result<SpriteVisual> {
        let sprite = gfx.compositor.CreateSpriteVisual()?;
        sprite.SetBrush(brush)?;
        sprite.SetOffset(Vector3 {
            X: rect.x.round(),
            Y: rect.y.round(),
            Z: 0.0,
        })?;
        sprite.SetSize(Vector2 {
            X: rect.width,
            Y: rect.height,
        })?;
        parent.Children()?.InsertAtTop(&sprite)?;
        Ok(sprite)
    }

    fn shape(
        &mut self,
        gfx: &Gfx,
        rect: Rect,
        radius: f32,
        color: Color,
    ) -> Result<CompositionSurfaceBrush> {
        let key = Picture::Shape {
            width: rect.width as u32,
            height: rect.height as u32,
            radius: radius as u32,
            color: [color.A, color.R, color.G, color.B],
        };
        if let Some(found) = self.pictures.get(&key) {
            return Ok(found.clone());
        }
        let brush = gfx.round_rect(rect.width, rect.height, radius, color)?;
        self.pictures.insert(key, brush.clone());
        Ok(brush)
    }

    /// Draws a filled rounded rectangle onto the canvas.
    fn fill(&mut self, gfx: &Gfx, rect: Rect, radius: f32, color: Color) -> Result<()> {
        let brush = self.shape(gfx, rect, radius, color)?;
        self.sprite(gfx, &self.canvas, &brush.cast()?, rect)?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn write(
        &mut self,
        gfx: &Gfx,
        text: &str,
        (face, logical, bold): (Face, f32, bool),
        color: Color,
        rect: Rect,
        align: Align,
    ) -> Result<()> {
        if text.is_empty() || rect.width < 1.0 {
            return Ok(());
        }
        let key = Picture::Text {
            text: text.to_string(),
            size: (logical * 10.0) as u32,
            bold,
            color: [color.A, color.R, color.G, color.B],
            width: rect.width as u32,
            height: rect.height as u32,
            align: match align {
                Align::Left => 0,
                Align::Center => 1,
                Align::Right => 2,
            },
        };
        let brush = match self.pictures.get(&key) {
            Some(found) => found.clone(),
            None => {
                let font = Font {
                    face,
                    px: logical * self.scale,
                    bold,
                };
                let brush = gfx.text(text, font, color, rect.width, rect.height, align)?;
                self.pictures.insert(key, brush.clone());
                brush
            }
        };
        self.sprite(gfx, &self.foreground, &brush.cast()?, rect)?;
        Ok(())
    }

    /// A symbol of `logical` pixels centred in `rect` (or at its right end).
    fn write_symbol(
        &mut self,
        gfx: &Gfx,
        symbol: Symbol,
        logical: f32,
        color: Color,
        rect: Rect,
        align: Align,
    ) -> Result<()> {
        let key = Picture::Symbol {
            symbol,
            side: (logical * 10.0) as u32,
            color: [color.A, color.R, color.G, color.B],
        };
        let side = (logical * self.scale).round();
        let width = symbol.width(side);
        let brush = match self.pictures.get(&key) {
            Some(found) => found.clone(),
            None => {
                let brush = gfx.symbol(symbol, side, color, width, side)?;
                self.pictures.insert(key, brush.clone());
                brush
            }
        };
        let x = match align {
            Align::Left => rect.x,
            Align::Center => rect.x + (rect.width - width) / 2.0,
            Align::Right => rect.x + rect.width - width,
        };
        let at = Rect {
            x,
            y: rect.y + (rect.height - side) / 2.0,
            width,
            height: side,
        };
        self.sprite(gfx, &self.foreground, &brush.cast()?, at)?;
        Ok(())
    }

    /// A symbol on a round button: filled with the accent colour when on.
    fn button(&mut self, gfx: &Gfx, rect: Rect, symbol: Symbol, on: bool) -> Result<()> {
        let (circle, ink) = if on {
            (
                self.accent,
                Color {
                    A: 255,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            )
        } else {
            (with_alpha(self.theme.text, 36), self.theme.text)
        };
        self.fill(gfx, rect, rect.width / 2.0, circle)?;
        self.write_symbol(gfx, symbol, 15.0, ink, rect, Align::Center)
    }

    fn render(&mut self, gfx: &Gfx) -> Result<()> {
        self.widgets = pages::build(self.page, &self.state);
        self.layout = widgets::layout(&self.widgets, self.scale);
        if self.pictures.len() > MAX_PICTURES {
            self.pictures.clear();
        }
        self.canvas.Children()?.RemoveAll()?;
        self.foreground.Children()?.RemoveAll()?;
        self.highlight.SetIsVisible(false)?;
        self.bars.clear();

        let (width, height) = (self.layout.width, self.layout.height);
        let right = self.corner.0.min(self.screen.right - self.px(8.0) as i32);
        let left = (right - width as i32).max(self.screen.left);
        self.window.set_theme(&self.theme)?;
        self.window.set_window(RECT {
            left,
            top: self.corner.1,
            right: left + width as i32,
            bottom: (self.corner.1 + height as i32).min(self.screen.bottom),
        })?;
        let radius = self.px(16.0);
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width,
                height,
            },
            radius,
        )?;
        let whole = Rect {
            x: 0.0,
            y: 0.0,
            width,
            height,
        };
        // Text needs more contrast than the glass alone gives.
        let behind = self.shape(gfx, whole, radius, with_alpha(self.theme.tint, 160))?;
        self.background.SetBrush(&behind)?;
        self.background.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;

        let card_color = with_alpha(self.theme.text, 20);
        for card in self.layout.cards.clone() {
            self.fill(gfx, card, self.px(11.0), card_color)?;
        }
        let widgets = std::mem::take(&mut self.widgets);
        let drawn = self
            .layout
            .items
            .clone()
            .into_iter()
            .try_for_each(|item| self.draw(gfx, &widgets[item.widget], item.part, item.rect));
        self.widgets = widgets;
        drawn
    }

    fn draw(&mut self, gfx: &Gfx, widget: &Widget<Action>, part: usize, area: Rect) -> Result<()> {
        let ink = self.theme.text;
        let faint = with_alpha(ink, 150);
        let pad = self.px(size::PADDING);
        let rect = |x: f32, y: f32, width: f32, height: f32| Rect {
            x,
            y,
            width,
            height,
        };
        let text = |logical, bold| (Face::Text, logical, bold);
        match widget {
            Widget::Title {
                text: words,
                switch,
            } => {
                self.write(
                    gfx,
                    words,
                    text(15.0, true),
                    ink,
                    rect(area.x + pad, area.y, area.width * 0.7, area.height),
                    Align::Left,
                )?;
                if let Some((on, _)) = switch {
                    let (w, h) = (self.px(size::SWITCH_WIDTH), self.px(size::SWITCH_HEIGHT));
                    let track = rect(
                        area.x + area.width - w,
                        area.y + (area.height - h) / 2.0,
                        w,
                        h,
                    );
                    let color = if *on {
                        self.accent
                    } else {
                        with_alpha(ink, 60)
                    };
                    self.fill(gfx, track, h / 2.0, color)?;
                    let inset = self.px(2.0);
                    let knob = h - 2.0 * inset;
                    let x = if *on {
                        track.x + w - inset - knob
                    } else {
                        track.x + inset
                    };
                    let white = Color {
                        A: 255,
                        R: 255,
                        G: 255,
                        B: 255,
                    };
                    self.fill(gfx, rect(x, track.y + inset, knob, knob), knob / 2.0, white)?;
                }
            }
            Widget::Section(caption) => {
                self.write(gfx, caption, text(11.0, true), faint, area, Align::Left)?;
            }
            Widget::Tiles(tiles) => {
                let tile = &tiles[part];
                let side = self.px(size::CIRCLE);
                let circle = rect(
                    area.x + pad,
                    area.y + (area.height - side) / 2.0,
                    side,
                    side,
                );
                self.button(gfx, circle, tile.glyph, tile.on)?;
                // Clear of the icon's hover area, which reaches `pad` past the circle.
                let x = circle.x + side + pad + self.px(4.0);
                let wide = area.x + area.width - x - self.px(4.0);
                let line = self.px(17.0);
                let top = area.y + (area.height - 2.0 * line) / 2.0;
                self.write(
                    gfx,
                    &tile.title,
                    text(12.0, true),
                    ink,
                    rect(x, top, wide, line),
                    Align::Left,
                )?;
                self.write(
                    gfx,
                    &tile.subtitle,
                    text(11.0, false),
                    faint,
                    rect(x, top + line, wide, line),
                    Align::Left,
                )?;
            }
            Widget::Rounds(rounds) => {
                let round = &rounds[part];
                let side = self.px(size::CIRCLE);
                let circle = rect(
                    area.x + (area.width - side) / 2.0,
                    area.y + self.px(8.0),
                    side,
                    side,
                );
                self.button(gfx, circle, round.glyph, round.on)?;
                self.write(
                    gfx,
                    round.caption,
                    text(10.0, false),
                    faint,
                    rect(
                        area.x,
                        circle.y + side + self.px(2.0),
                        area.width,
                        self.px(16.0),
                    ),
                    Align::Center,
                )?;
            }
            Widget::Slider {
                id,
                title,
                glyph: symbol,
                value,
                open,
            } => {
                let heading = rect(
                    area.x + pad,
                    area.y + self.px(6.0),
                    area.width / 2.0,
                    self.px(18.0),
                );
                self.write(gfx, title, text(12.0, true), ink, heading, Align::Left)?;
                if open.is_some() {
                    let arrow = rect(
                        area.x + area.width - pad - self.px(14.0),
                        heading.y,
                        self.px(14.0),
                        heading.height,
                    );
                    self.write_symbol(gfx, Symbol::ChevronRight, 10.0, faint, arrow, Align::Right)?;
                }
                let high = self.px(size::TRACK);
                let track = rect(
                    area.x + pad,
                    area.y + area.height - pad - high,
                    area.width - 2.0 * pad,
                    high,
                );
                self.fill(gfx, track, high / 2.0, with_alpha(ink, 40))?;

                let c = &gfx.compositor;
                let white = c.CreateColorBrushWithColor(Color {
                    A: 235,
                    R: 255,
                    G: 255,
                    B: 255,
                })?;
                let filled = self.sprite(gfx, &self.canvas, &white.cast()?, track)?;
                let geometry = c.CreateRoundedRectangleGeometry()?;
                geometry.SetCornerRadius(Vector2 {
                    X: high / 2.0,
                    Y: high / 2.0,
                })?;
                filled.SetClip(&c.CreateGeometricClipWithGeometry(&geometry)?)?;
                let ring = with_alpha(
                    Color {
                        A: 255,
                        R: 0,
                        G: 0,
                        B: 0,
                    },
                    40,
                );
                let knob_brush = self.shape(gfx, rect(0.0, 0.0, high, high), high / 2.0, ring)?;
                let knob = self.sprite(
                    gfx,
                    &self.canvas,
                    &knob_brush.cast()?,
                    rect(track.x, track.y, high, high),
                )?;
                let bar = Bar {
                    fill: geometry,
                    knob,
                    track,
                };
                bar.show(*value)?;
                self.bars.insert(*id, bar);
                let dark = Color {
                    A: 200,
                    R: 40,
                    G: 40,
                    B: 46,
                };
                self.write_symbol(
                    gfx,
                    *symbol,
                    12.0,
                    dark,
                    rect(track.x, track.y, high, high),
                    Align::Center,
                )?;
            }
            Widget::Row {
                label,
                detail,
                checked,
                marks,
                badge,
                action,
            } => {
                let gutter = if badge.is_some() {
                    self.px(30.0)
                } else {
                    self.px(18.0)
                };
                if let Some(symbol) = badge {
                    let side = self.px(22.0).round();
                    let disc = rect(
                        area.x + pad,
                        area.y + (area.height - side) / 2.0,
                        side,
                        side,
                    );
                    let (fill, ink) = if *checked {
                        (
                            self.accent,
                            Color {
                                A: 255,
                                R: 255,
                                G: 255,
                                B: 255,
                            },
                        )
                    } else {
                        (with_alpha(self.theme.text, 36), self.theme.text)
                    };
                    self.fill(gfx, disc, side / 2.0, fill)?;
                    self.write_symbol(gfx, *symbol, 12.0, ink, disc, Align::Center)?;
                } else if *checked {
                    self.write_symbol(
                        gfx,
                        Symbol::Check,
                        11.0,
                        self.accent,
                        rect(area.x + pad, area.y, gutter, area.height),
                        Align::Left,
                    )?;
                }
                // The marks take the right end; the detail sits before them.
                let mark_side = 13.0;
                let mut mark_width = 0.0;
                for symbol in marks.iter().rev() {
                    let side = self.px(mark_side).round();
                    let wide = symbol.width(side);
                    let at = Rect {
                        x: area.x + area.width - pad - mark_width - wide,
                        y: area.y,
                        width: wide,
                        height: area.height,
                    };
                    self.write_symbol(gfx, *symbol, mark_side, faint, at, Align::Left)?;
                    mark_width += wide + self.px(6.0);
                }
                let detail_width = if detail.is_empty() {
                    0.0
                } else {
                    self.px(96.0)
                };
                let right_edge = area.x + area.width - mark_width;
                let x = area.x + pad + gutter;
                let color = if action.is_some() { ink } else { faint };
                self.write(
                    gfx,
                    label,
                    text(12.5, false),
                    color,
                    rect(x, area.y, right_edge - pad - x - detail_width, area.height),
                    Align::Left,
                )?;
                self.write(
                    gfx,
                    detail,
                    text(11.0, false),
                    faint,
                    rect(
                        right_edge - pad - detail_width,
                        area.y,
                        detail_width,
                        area.height,
                    ),
                    Align::Right,
                )?;
            }
            Widget::Media {
                title,
                artist,
                playing,
                ..
            } => {
                let button = self.px(size::BUTTON);
                // A tile with a note where the cover would be.
                let cover = self.px(40.0).round();
                let tile = rect(
                    area.x + pad,
                    area.y + (area.height - cover) / 2.0,
                    cover,
                    cover,
                );
                self.fill(gfx, tile, self.px(8.0), with_alpha(self.theme.text, 30))?;
                self.write_symbol(gfx, Symbol::Note, 18.0, faint, tile, Align::Center)?;
                let left = area.x + pad + cover + self.px(10.0);
                let wide = area.x + area.width - pad - 3.0 * button - self.px(6.0) - left;
                let line = self.px(18.0);
                let top = area.y + (area.height - 2.0 * line) / 2.0;
                self.write(
                    gfx,
                    title,
                    text(12.0, true),
                    ink,
                    rect(left, top, wide, line),
                    Align::Left,
                )?;
                self.write(
                    gfx,
                    artist,
                    text(11.0, false),
                    faint,
                    rect(left, top + line, wide, line),
                    Align::Left,
                )?;
                let middle = if *playing { glyph::PAUSE } else { glyph::PLAY };
                let y = area.y + (area.height - button) / 2.0;
                for (from_right, symbol, size) in [
                    (0.0, glyph::NEXT, 15.0),
                    (1.0, middle, 19.0),
                    (2.0, glyph::PREVIOUS, 15.0),
                ] {
                    let x = area.x + area.width - pad - button * (from_right + 1.0);
                    self.write_symbol(
                        gfx,
                        symbol,
                        size,
                        ink,
                        rect(x, y, button, button),
                        Align::Center,
                    )?;
                }
            }
        }
        Ok(())
    }

    // ----- input -----

    fn hover(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<()> {
        let target = match self.layout.hit(x, y) {
            Some((rect, Zone::Act(_))) => Some(*rect),
            _ => None,
        };
        match target {
            Some(rect) => {
                let brush = self.shape(gfx, rect, self.px(9.0), with_alpha(self.theme.text, 22))?;
                self.highlight.SetBrush(&brush)?;
                self.highlight.SetOffset(Vector3 {
                    X: rect.x,
                    Y: rect.y,
                    Z: 0.0,
                })?;
                self.highlight.SetSize(Vector2 {
                    X: rect.width,
                    Y: rect.height,
                })?;
                self.highlight.SetIsVisible(true)
            }
            None => self.highlight.SetIsVisible(false),
        }
    }

    fn slide(&mut self, id: SliderId, value: f32, speaker: Option<&Speaker>) -> Result<()> {
        if let Some(bar) = self.bars.get(&id) {
            bar.show(value)?;
        }
        match id {
            SliderId::Volume => {
                if let Some(speaker) = speaker {
                    speaker.set_level(value);
                    self.state.volume = speaker.volume();
                }
            }
            SliderId::Brightness => {
                let percent = (value * 100.0).round() as u8;
                if self.state.brightness != Some(percent) {
                    self.state.brightness = Some(percent);
                    self.send(Request::SetBrightness(percent));
                }
            }
        }
        Ok(())
    }

    fn current_value(&self, id: SliderId) -> f32 {
        match id {
            SliderId::Volume => self
                .state
                .volume
                .map_or(0.0, |v| if v.muted { 0.0 } else { v.level }),
            SliderId::Brightness => f32::from(self.state.brightness.unwrap_or(0)) / 100.0,
        }
    }

    fn launch(&mut self, target: &str) {
        self.close();
        apps::launch(self.owner, target, "", false);
    }

    fn perform(&mut self, gfx: &Gfx, action: Action, speaker: Option<&Speaker>) -> Result<()> {
        log::info!("panel: {}", describe(&action));
        match action {
            Action::Page(page) => {
                self.page = page;
                self.request(page);
            }
            Action::Settings(target) => {
                self.launch(target);
                return Ok(());
            }
            Action::WifiRadio(on) => {
                if let Some(wifi) = &mut self.state.wifi {
                    wifi.on = Some(on);
                }
                self.send(Request::SetWifiRadio(on));
            }
            Action::BluetoothRadio(on) => {
                if let Some(bluetooth) = &mut self.state.bluetooth {
                    bluetooth.on = Some(on);
                }
                self.send(Request::SetBluetoothRadio(on));
            }
            Action::DarkMode(dark) => {
                self.state.dark = dark;
                self.send(Request::SetDarkMode(dark));
            }
            Action::Mute => {
                if let Some(speaker) = speaker {
                    speaker.toggle_mute();
                    self.state.volume = speaker.volume();
                }
            }
            Action::Output(id) => {
                if let Some(speaker) = speaker
                    && let Err(e) = speaker.choose_output(&id)
                {
                    log::warn!("could not switch the audio output: {e}");
                }
                self.read_local(speaker);
            }
            Action::Connect(profile) => self.send(Request::WifiConnect(profile)),
            Action::Disconnect => self.send(Request::WifiDisconnect),
            Action::Media(command) => self.send(Request::MediaCommand(command)),
            Action::Project(mode) => {
                self.close();
                display::project(mode);
                return Ok(());
            }
            Action::Lock => {
                self.close();
                session::perform(session::Action::Lock);
                return Ok(());
            }
        }
        self.render(gfx)
    }

    /// Returns true if this event closed the panel.
    pub fn handle(
        &mut self,
        gfx: &Gfx,
        event: PanelEvent,
        speaker: Option<&Speaker>,
    ) -> Result<bool> {
        if !self.open {
            return Ok(false);
        }
        match event {
            PanelEvent::Move(x, y) => match self.dragging {
                Some((id, from, to)) => self.slide(id, slider_value(x, from, to), speaker)?,
                None => self.hover(gfx, x, y)?,
            },
            PanelEvent::Leave => self.highlight.SetIsVisible(false)?,
            PanelEvent::Down(x, y) => match self.layout.hit(x, y).cloned() {
                Some((_, Zone::Slide { id, from, to })) => {
                    self.dragging = Some((id, from, to));
                    self.slide(id, slider_value(x, from, to), speaker)?;
                }
                Some((rect, Zone::Act(_))) => self.pressed = Some(rect),
                None => self.pressed = None,
            },
            PanelEvent::Up(x, y) => {
                if self.dragging.take().is_some() {
                    self.pressed = None;
                    // Bring the glyph and anything held back up to date.
                    self.render(gfx)?;
                } else if let Some(pressed) = self.pressed.take()
                    && let Some((rect, Zone::Act(action))) = self.layout.hit(x, y).cloned()
                    && rect == pressed
                {
                    self.perform(gfx, action, speaker)?;
                }
            }
            PanelEvent::CaptureLost => self.dragging = None,
            PanelEvent::Wheel(x, y, delta) => {
                if let Some((_, Zone::Slide { id, .. })) = self.layout.hit(x, y).cloned()
                    && let Some(notches) = self.wheel.take(delta)
                {
                    let value = (self.current_value(id) + notches * WHEEL_STEP).clamp(0.0, 1.0);
                    self.slide(id, value, speaker)?;
                }
            }
            PanelEvent::Key(key) => {
                if VIRTUAL_KEY(key) == VK_ESCAPE {
                    if self.page == Page::Overview {
                        self.close();
                    } else {
                        // Back to the overview first.
                        self.page = Page::Overview;
                        self.request(Page::Overview);
                        self.render(gfx)?;
                    }
                }
            }
            // A notice from before the panel was reopened must not close it again.
            PanelEvent::Deactivated => {
                if !self.has_focus() {
                    self.close();
                }
            }
        }
        Ok(!self.open)
    }
}

/// For the log: what was done, without names of networks or devices.
fn describe(action: &Action) -> String {
    match action {
        Action::Output(_) => "Output".into(),
        Action::Connect(_) => "Connect".into(),
        other => format!("{other:?}"),
    }
}
