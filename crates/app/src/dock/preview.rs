//! Live thumbnails of an application's windows, above its dock icon. DWM draws the
//! thumbnails itself, so they cost this process nothing while shown.

use shell::tasks::{self, WindowInfo};
use ui::gfx::{Align, Face, Font, Gfx};
use ui::glass::{Area, GlassWindow};
use ui::symbol::Symbol;
use ui::theme::Theme;
use windows::UI::Color;
use windows::UI::Composition::{CompositionBrush, ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};

const WM_MOUSELEAVE: u32 = 0x02A3;
const MAX_WINDOWS: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub enum PreviewEvent {
    Move(f32, f32),
    Leave,
    Click(f32, f32),
    /// Middle click: close that window.
    Dismiss(f32, f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Activate(isize),
    Close(isize),
}

/// Where the pointer is on the dock, as far as previews care.
#[derive(Debug, Clone, PartialEq)]
pub enum Under<K> {
    /// On the icon of an application with windows.
    App(K),
    /// On the icon of something that has nothing to preview.
    Other,
    /// Above the icons or between them: possibly on the way to the preview.
    Elsewhere,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Aim<K> {
    /// Leave things as they are and forget anything pending.
    Stay,
    /// Show after the opening delay.
    Open(K),
    /// Replace the shown preview after a short pause.
    Switch(K),
    /// Close after a short pause.
    Dismiss,
}

/// `shown` is the item whose preview is on screen. The way up from an icon into its
/// preview must never close or replace it.
pub fn aim<K: PartialEq + Clone>(shown: Option<&K>, under: &Under<K>) -> Aim<K> {
    match (shown, under) {
        (_, Under::Elsewhere) | (None, Under::Other) => Aim::Stay,
        (None, Under::App(key)) => Aim::Open(key.clone()),
        (Some(shown), Under::App(key)) if shown == key => Aim::Stay,
        (Some(_), Under::App(key)) => Aim::Switch(key.clone()),
        (Some(_), Under::Other) => Aim::Dismiss,
    }
}

/// Positions in window pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Card {
    pub area: RECT,
    pub title: RECT,
    pub close: RECT,
    /// Where the thumbnail may go.
    pub picture: RECT,
}

/// Cards side by side, narrowed if they would not fit in `room`. Returns the cards and
/// the size of the whole panel.
pub fn arrange(count: usize, scale: f32, room: i32) -> (Vec<Card>, i32, i32) {
    let px = |v: f32| (v * scale).round() as i32;
    let (margin, inner, title, close) = (px(8.0), px(8.0), px(24.0), px(20.0));
    let count = count.max(1);
    let fitting = (room - 2 * margin) / count as i32;
    let width = px(220.0).min(fitting).max(px(90.0));
    let picture = (width - 2 * inner) * 5 / 8;
    let height = inner + title + picture + inner;
    let cards = (0..count as i32)
        .map(|i| {
            let left = margin + i * width;
            let top = margin;
            let row = RECT {
                left: left + inner,
                top: top + inner / 2,
                right: left + width - inner,
                bottom: top + inner / 2 + title,
            };
            Card {
                area: RECT {
                    left,
                    top,
                    right: left + width,
                    bottom: top + height,
                },
                title: RECT {
                    right: row.right - close,
                    ..row
                },
                close: RECT {
                    left: row.right - close,
                    ..row
                },
                picture: RECT {
                    left: left + inner,
                    top: row.bottom + inner / 2,
                    right: left + width - inner,
                    bottom: row.bottom + inner / 2 + picture,
                },
            }
        })
        .collect();
    (
        cards,
        2 * margin + count as i32 * width,
        2 * margin + height,
    )
}

/// Where the round close button sits inside the card's `area` for it, and how wide it is.
fn close_room(area: RECT, scale: f32) -> (RECT, f32) {
    let side = (16.0 * scale).round();
    let top = area.top + (area.bottom - area.top - side as i32) / 2;
    let room = RECT {
        left: area.right - side as i32,
        top,
        right: area.right,
        bottom: top + side as i32,
    };
    (room, side)
}

/// The largest rectangle with the source's proportions, centred in `into`.
pub fn fit(width: i32, height: i32, into: RECT) -> RECT {
    let (room_w, room_h) = (into.right - into.left, into.bottom - into.top);
    if width <= 0 || height <= 0 {
        return into;
    }
    let (w, h) = if width * room_h > height * room_w {
        (room_w, (room_w * height / width).max(1))
    } else {
        ((room_h * width / height).max(1), room_h)
    };
    let left = into.left + (room_w - w) / 2;
    let top = into.top + (room_h - h) / 2;
    RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

fn contains(rect: RECT, x: f32, y: f32) -> bool {
    x >= rect.left as f32 && x < rect.right as f32 && y >= rect.top as f32 && y < rect.bottom as f32
}

extern "system" fn preview_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = f32::from((lp.0 & 0xFFFF) as u16 as i16);
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Preview(hwnd.0 as isize, event));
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
            send(PreviewEvent::Move(x, y));
        }
        WM_MOUSELEAVE => send(PreviewEvent::Leave),
        WM_LBUTTONUP => send(PreviewEvent::Click(x, y)),
        WM_MBUTTONUP => send(PreviewEvent::Dismiss(x, y)),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

pub struct Preview {
    window: GlassWindow,
    background: SpriteVisual,
    highlight: SpriteVisual,
    labels: ContainerVisual,
    /// The close button lit under the pointer, above everything else.
    hot: ContainerVisual,
    scale: f32,
    /// Registered thumbnails; each must be unregistered.
    thumbnails: Vec<isize>,
    cards: Vec<(Card, isize)>,
    open: bool,
}

impl Preview {
    pub fn new(gfx: &Gfx) -> Result<Self> {
        let window = GlassWindow::new(gfx, w!("Lumidock.Preview"), Some(preview_proc))?;
        let c = &gfx.compositor;
        let background = c.CreateSpriteVisual()?;
        let highlight = c.CreateSpriteVisual()?;
        let labels = c.CreateContainerVisual()?;
        let hot = c.CreateContainerVisual()?;
        highlight.SetIsVisible(false)?;
        let layers = window.content().Children()?;
        layers.InsertAtTop(&background)?;
        layers.InsertAtTop(&highlight)?;
        layers.InsertAtTop(&labels)?;
        layers.InsertAtTop(&hot)?;
        Ok(Self {
            window,
            background,
            highlight,
            labels,
            hot,
            scale: 1.0,
            thumbnails: Vec::new(),
            cards: Vec::new(),
            open: false,
        })
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn hwnd(&self) -> HWND {
        self.window.hwnd()
    }

    /// The windows currently shown.
    pub fn windows(&self) -> Vec<isize> {
        self.cards.iter().map(|&(_, hwnd)| hwnd).collect()
    }

    /// A small round grey button with a cross, as on a window in Mission Control.
    fn close_button(&self, gfx: &Gfx, area: RECT, scale: f32, ink: Color) -> Result<()> {
        let (room, side) = close_room(area, scale);
        let disc: CompositionBrush = gfx.dot(side, Color { A: 55, ..ink })?.cast()?;
        let sprite = gfx.compositor.CreateSpriteVisual()?;
        sprite.SetBrush(&disc)?;
        sprite.SetOffset(Vector3 {
            X: room.left as f32,
            Y: room.top as f32,
            Z: 0.0,
        })?;
        sprite.SetSize(Vector2 { X: side, Y: side })?;
        self.labels.Children()?.InsertAtTop(&sprite)?;
        let cross: CompositionBrush = gfx
            .symbol(Symbol::Close, (7.0 * scale).round(), ink, side, side)?
            .cast()?;
        let mark = gfx.compositor.CreateSpriteVisual()?;
        mark.SetBrush(&cross)?;
        mark.SetOffset(Vector3 {
            X: room.left as f32,
            Y: room.top as f32,
            Z: 0.0,
        })?;
        mark.SetSize(Vector2 { X: side, Y: side })?;
        self.labels.Children()?.InsertAtTop(&mark)
    }

    fn label(
        &self,
        gfx: &Gfx,
        text: &str,
        font: Font,
        color: Color,
        rect: RECT,
        align: Align,
    ) -> Result<()> {
        let (width, height) = (
            (rect.right - rect.left) as f32,
            (rect.bottom - rect.top) as f32,
        );
        if text.is_empty() || width < 1.0 {
            return Ok(());
        }
        let brush: CompositionBrush = gfx.text(text, font, color, width, height, align)?.cast()?;
        let sprite = gfx.compositor.CreateSpriteVisual()?;
        sprite.SetBrush(&brush)?;
        sprite.SetOffset(Vector3 {
            X: rect.left as f32,
            Y: rect.top as f32,
            Z: 0.0,
        })?;
        sprite.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;
        self.labels.Children()?.InsertAtTop(&sprite)
    }

    /// Shows `windows` in a panel centred on screen x `center`, bottom edge at `bottom`.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        gfx: &Gfx,
        theme: &Theme,
        scale: f32,
        screen: RECT,
        windows: &[WindowInfo],
        center: i32,
        bottom: i32,
    ) -> Result<()> {
        self.release();
        self.labels.Children()?.RemoveAll()?;
        self.hot.Children()?.RemoveAll()?;
        self.scale = scale;
        self.highlight.SetIsVisible(false)?;
        let shown = &windows[..windows.len().min(MAX_WINDOWS)];
        if shown.is_empty() {
            self.close();
            return Ok(());
        }
        let (cards, width, height) = arrange(shown.len(), scale, screen.right - screen.left);
        let left = (center - width / 2).clamp(screen.left, (screen.right - width).max(screen.left));
        let top = (bottom - height).max(screen.top);
        self.window.set_theme(theme)?;
        self.window.set_window(RECT {
            left,
            top,
            right: left + width,
            bottom: top + height,
        })?;
        let radius = (14.0 * scale).round();
        let (wide, high) = (width as f32, height as f32);
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width: wide,
                height: high,
            },
            radius,
        )?;
        self.background.SetSize(Vector2 { X: wide, Y: high })?;
        self.background.SetBrush(&gfx.round_rect(
            wide,
            high,
            radius,
            Color {
                A: 170,
                ..theme.tint
            },
        )?)?;

        let font = |face, logical: f32| Font {
            face,
            px: logical * scale,
            bold: false,
        };
        self.window.set_visible(true);
        for (card, window) in cards.into_iter().zip(shown) {
            self.label(
                gfx,
                &window.title,
                font(Face::Text, 11.5),
                theme.text,
                card.title,
                Align::Left,
            )?;
            self.close_button(gfx, card.close, scale, theme.text)?;
            // DWM keeps the last picture of a minimized window, so those show too.
            if !self.register(window.hwnd, card.picture) {
                self.label(
                    gfx,
                    "No preview",
                    font(Face::Text, 11.0),
                    Color {
                        A: 140,
                        ..theme.text
                    },
                    card.picture,
                    Align::Center,
                )?;
            }
            self.cards.push((card, window.hwnd));
        }
        self.open = true;
        Ok(())
    }

    fn register(&mut self, source: isize, into: RECT) -> bool {
        let result = unsafe {
            DwmRegisterThumbnail(self.window.hwnd(), tasks::handle(source)).and_then(|thumbnail| {
                self.thumbnails.push(thumbnail);
                let size = DwmQueryThumbnailSourceSize(thumbnail)?;
                let properties = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
                    rcDestination: fit(size.cx, size.cy, into),
                    fVisible: true.into(),
                    ..Default::default()
                };
                DwmUpdateThumbnailProperties(thumbnail, &properties)
            })
        };
        result
            .inspect_err(|e| log::info!("no thumbnail: {e}"))
            .is_ok()
    }

    fn release(&mut self) {
        for thumbnail in self.thumbnails.drain(..) {
            if let Err(e) = unsafe { DwmUnregisterThumbnail(thumbnail) } {
                log::info!("releasing a thumbnail: {e}");
            }
        }
        self.cards.clear();
    }

    pub fn close(&mut self) {
        self.release();
        if std::mem::take(&mut self.open) {
            self.window.set_visible(false);
        }
    }

    pub fn hover(&mut self, gfx: &Gfx, theme: &Theme, x: f32, y: f32) -> Result<()> {
        let Some(&(card, _)) = self.cards.iter().find(|(c, _)| contains(c.area, x, y)) else {
            self.hot.Children()?.RemoveAll()?;
            return self.highlight.SetIsVisible(false);
        };
        self.light_close(gfx, card.close, contains(card.close, x, y))?;
        let (width, height) = (
            (card.area.right - card.area.left) as f32,
            (card.area.bottom - card.area.top) as f32,
        );
        self.highlight.SetBrush(&gfx.round_rect(
            width,
            height,
            height / 14.0,
            Color {
                A: 30,
                ..theme.text
            },
        )?)?;
        self.highlight.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;
        self.highlight.SetOffset(Vector3 {
            X: card.area.left as f32,
            Y: card.area.top as f32,
            Z: 0.0,
        })?;
        self.highlight.SetIsVisible(true)
    }

    /// Shows the close button red, with a dark cross, while the pointer is on it.
    fn light_close(&self, gfx: &Gfx, area: RECT, on: bool) -> Result<()> {
        let children = self.hot.Children()?;
        children.RemoveAll()?;
        if !on {
            return Ok(());
        }
        let (room, side) = close_room(area, self.scale);
        let red = Color {
            A: 255,
            R: 255,
            G: 95,
            B: 87,
        };
        let cross = Color {
            A: 255,
            R: 80,
            G: 10,
            B: 5,
        };
        let disc: CompositionBrush = gfx.dot(side, red)?.cast()?;
        let mark: CompositionBrush = gfx
            .symbol(Symbol::Close, (7.0 * self.scale).round(), cross, side, side)?
            .cast()?;
        for brush in [disc, mark] {
            let sprite = gfx.compositor.CreateSpriteVisual()?;
            sprite.SetBrush(&brush)?;
            sprite.SetOffset(Vector3 {
                X: room.left as f32,
                Y: room.top as f32,
                Z: 0.0,
            })?;
            sprite.SetSize(Vector2 { X: side, Y: side })?;
            children.InsertAtTop(&sprite)?;
        }
        Ok(())
    }

    /// The window whose card is under (`x`, `y`).
    pub fn window_at(&self, x: f32, y: f32) -> Option<isize> {
        self.cards
            .iter()
            .find(|(card, _)| contains(card.area, x, y))
            .map(|&(_, window)| window)
    }

    pub fn choice(&self, x: f32, y: f32, dismiss: bool) -> Option<Choice> {
        let &(card, window) = self.cards.iter().find(|(c, _)| contains(c.area, x, y))?;
        Some(if dismiss || contains(card.close, x, y) {
            Choice::Close(window)
        } else {
            Choice::Activate(window)
        })
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.release();
    }
}

/// After a click on an icon (`quiet`), its preview stays away while the pointer rests
/// there; being on another icon ends that, as does leaving the dock.
pub fn silenced<K: PartialEq>(quiet: &mut Option<K>, over: Option<&K>) -> bool {
    match (quiet.as_ref(), over) {
        (Some(clicked), Some(over)) if clicked == over => true,
        (Some(_), Some(_)) => {
            *quiet = None;
            false
        }
        // Between icons: still the same visit.
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clicked_icon_stays_quiet_until_the_pointer_has_been_elsewhere() {
        let mut quiet = Some(1);
        assert!(silenced(&mut quiet, Some(&1)));
        assert!(!silenced(&mut quiet, None));
        assert!(silenced(&mut quiet, Some(&1)));
        assert!(!silenced(&mut quiet, Some(&2)));
        assert!(!silenced(&mut quiet, Some(&1)));
    }

    #[test]
    fn cards_sit_side_by_side_and_shrink_to_fit() {
        let (cards, width, height) = arrange(3, 1.0, 1920);
        assert_eq!(cards.len(), 3);
        assert_eq!(cards[1].area.left, cards[0].area.right);
        assert_eq!(width, 16 + 3 * 220);
        assert!(cards[0].picture.bottom < height);
        assert!(cards[0].close.left >= cards[0].title.right);

        let (narrow, width, _) = arrange(8, 1.25, 1000);
        assert!(width <= 1000);
        assert!(narrow[7].area.right <= width);
    }

    #[test]
    fn pictures_keep_their_proportions() {
        let room = RECT {
            left: 10,
            top: 20,
            right: 210,
            bottom: 140,
        };
        let wide = fit(1600, 400, room);
        assert_eq!((wide.right - wide.left, wide.bottom - wide.top), (200, 50));
        assert_eq!(wide.top, 55);
        let tall = fit(300, 600, room);
        assert_eq!((tall.right - tall.left, tall.bottom - tall.top), (60, 120));
        assert_eq!(tall.left, 80);
        assert_eq!(fit(0, 0, room), room);
    }

    #[test]
    fn the_way_up_to_the_preview_never_closes_it() {
        let shown = Some(&1);
        assert_eq!(aim(shown, &Under::Elsewhere), Aim::Stay);
        assert_eq!(aim(shown, &Under::App(1)), Aim::Stay);
    }

    #[test]
    fn other_icons_switch_or_dismiss_only_after_a_pause() {
        assert_eq!(aim(Some(&1), &Under::App(2)), Aim::Switch(2));
        assert_eq!(aim(Some(&1), &Under::<i32>::Other), Aim::Dismiss);
        assert_eq!(aim(None, &Under::App(2)), Aim::Open(2));
        assert_eq!(aim(None, &Under::<i32>::Other), Aim::Stay);
        assert_eq!(aim::<i32>(None, &Under::Elsewhere), Aim::Stay);
    }
}
