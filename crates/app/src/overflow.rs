//! The tray icons kept behind the menu bar's arrow: a small glass window with a grid of
//! them, like the one the Windows taskbar opens.
//!
//! It does not block: opening returns at once, and the choice arrives later as an
//! [`Outcome`] from [`Overflow::handle`]. It takes the focus, so clicking anywhere else
//! closes it.

use shell::tray::{Button, IconKey, TrayIcon};
use ui::gfx::{Align, Face, Font, Gfx, Pixels};
use ui::glass::{Area, GlassWindow};
use ui::theme::Theme;
use windows::UI::Color;
use windows::UI::Composition::{ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};

const WM_MOUSELEAVE: u32 = 0x02A3;
/// Icons per row, at most.
const MAX_COLUMNS: usize = 5;
/// The grid is never narrower than this many tiles, so the caption has room.
const MIN_COLUMNS: usize = 4;
const CAPTION_CHARS: usize = 60;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OverflowEvent {
    Move(f32, f32),
    Leave,
    Click(f32, f32, Button),
    Key(u16),
    Deactivated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Chosen(IconKey, Button),
    Dismissed,
}

extern "system" fn overflow_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = f32::from((lp.0 & 0xFFFF) as u16 as i16);
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Overflow(event));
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
            send(OverflowEvent::Move(x, y));
        }
        WM_MOUSELEAVE => send(OverflowEvent::Leave),
        WM_LBUTTONUP => send(OverflowEvent::Click(x, y, Button::Left)),
        WM_RBUTTONUP => send(OverflowEvent::Click(x, y, Button::Right)),
        WM_MBUTTONUP => send(OverflowEvent::Click(x, y, Button::Middle)),
        WM_KEYDOWN => send(OverflowEvent::Key(wp.0 as u16)),
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => send(OverflowEvent::Deactivated),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

/// Columns and rows needed for `count` tiles.
pub fn grid(count: usize) -> (usize, usize) {
    let columns = count.clamp(1, MAX_COLUMNS);
    (columns, count.div_ceil(columns))
}

/// The tile at (`x`, `y`), counted from the grid's top left corner, in a grid of
/// `count` tiles that are `side` wide and high.
fn tile_at(x: f32, y: f32, side: f32, columns: usize, count: usize) -> Option<usize> {
    if x < 0.0 || y < 0.0 {
        return None;
    }
    let (column, row) = ((x / side) as usize, (y / side) as usize);
    let index = row * columns + column;
    (column < columns && index < count).then_some(index)
}

/// Where the arrow keys lead from tile `from`.
fn move_selection(
    from: Option<usize>,
    key: VIRTUAL_KEY,
    columns: usize,
    count: usize,
) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(from) = from else {
        return Some(0);
    };
    match key {
        VK_LEFT => Some(if from == 0 { last } else { from - 1 }),
        VK_RIGHT => Some(if from == last { 0 } else { from + 1 }),
        VK_UP => Some(from.checked_sub(columns).unwrap_or(from)),
        VK_DOWN => Some(if from + columns <= last {
            from + columns
        } else {
            from
        }),
        _ => Some(from),
    }
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

/// Where things are, in window pixels.
#[derive(Debug, Clone, Copy, Default)]
struct Geometry {
    left: f32,
    top: f32,
    side: f32,
    columns: usize,
    caption_top: f32,
    caption_height: f32,
    caption_left: f32,
    caption_width: f32,
}

pub struct Overflow {
    window: GlassWindow,
    background: SpriteVisual,
    highlight: SpriteVisual,
    tiles: ContainerVisual,
    caption: SpriteVisual,
    icons: Vec<TrayIcon>,
    geometry: Geometry,
    theme: Theme,
    scale: f32,
    selected: Option<usize>,
    open: bool,
    /// Gets the focus back when the window is done.
    previous: isize,
}

impl Overflow {
    pub fn new(gfx: &Gfx, theme: Theme) -> Result<Self> {
        let window = GlassWindow::new_focusable(gfx, w!("Lumidock.Overflow"), Some(overflow_proc))?;
        let c = &gfx.compositor;
        let background = c.CreateSpriteVisual()?;
        let highlight = c.CreateSpriteVisual()?;
        let tiles = c.CreateContainerVisual()?;
        let caption = c.CreateSpriteVisual()?;
        highlight.SetIsVisible(false)?;
        caption.SetIsVisible(false)?;
        let layers = window.content().Children()?;
        layers.InsertAtTop(&background)?;
        layers.InsertAtTop(&highlight)?;
        layers.InsertAtTop(&tiles)?;
        layers.InsertAtTop(&caption)?;
        Ok(Self {
            window,
            background,
            highlight,
            tiles,
            caption,
            icons: Vec::new(),
            geometry: Geometry::default(),
            theme,
            scale: 1.0,
            selected: None,
            open: false,
            previous: 0,
        })
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn has_focus(&self) -> bool {
        unsafe { GetForegroundWindow() == self.window.hwnd() }
    }

    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    /// Shows `icons`, with the window's top right corner at `corner`.
    pub fn open(
        &mut self,
        gfx: &Gfx,
        theme: &Theme,
        scale: f32,
        screen: RECT,
        icons: Vec<TrayIcon>,
        corner: (i32, i32),
    ) -> Result<()> {
        self.theme = *theme;
        self.scale = scale;
        let (pad, side, picture) = (self.px(8.0), self.px(38.0), self.px(20.0));
        let caption_height = self.px(24.0);
        let (columns, rows) = grid(icons.len());
        let width = (2.0 * pad + columns.max(MIN_COLUMNS) as f32 * side).ceil();
        let height = (2.0 * pad + rows as f32 * side + caption_height).ceil();
        let grid_left = ((width - columns as f32 * side) / 2.0).floor();
        self.geometry = Geometry {
            left: grid_left,
            top: pad,
            side,
            columns,
            caption_top: pad + rows as f32 * side,
            caption_height,
            caption_left: pad + self.px(4.0),
            caption_width: width - 2.0 * pad - self.px(8.0),
        };

        let children = self.tiles.Children()?;
        children.RemoveAll()?;
        for (i, icon) in icons.iter().enumerate() {
            let Some(image) = &icon.image else { continue };
            let brush = gfx.image(
                Pixels {
                    width: image.width,
                    height: image.height,
                    bgra: &image.pixels,
                },
                picture,
            )?;
            let sprite = gfx.compositor.CreateSpriteVisual()?;
            sprite.SetBrush(&brush)?;
            sprite.SetSize(Vector2 {
                X: picture,
                Y: picture,
            })?;
            let (x, y) = self.tile_origin(i);
            sprite.SetOffset(Vector3 {
                X: x + ((side - picture) / 2.0).round(),
                Y: y + ((side - picture) / 2.0).round(),
                Z: 0.0,
            })?;
            children.InsertAtTop(&sprite)?;
        }

        let left = (corner.0 - width as i32)
            .min(screen.right - width as i32 - self.px(6.0) as i32)
            .max(screen.left + self.px(6.0) as i32);
        let top = corner.1.max(screen.top);
        self.window.set_theme(theme)?;
        self.window.set_window(RECT {
            left,
            top,
            right: left + width as i32,
            bottom: top + height as i32,
        })?;
        let radius = self.px(11.0);
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width,
                height,
            },
            radius,
        )?;
        // The icons need more contrast than the glass alone gives.
        self.background.SetSize(Vector2 {
            X: width,
            Y: height,
        })?;
        self.background.SetBrush(&gfx.round_rect(
            width,
            height,
            radius,
            with_alpha(theme.tint, 170),
        )?)?;
        self.highlight.SetSize(Vector2 { X: side, Y: side })?;
        self.highlight.SetBrush(&gfx.round_rect(
            side,
            side,
            self.px(8.0),
            with_alpha(theme.text, 38),
        )?)?;
        self.highlight.SetIsVisible(false)?;
        self.caption.SetIsVisible(false)?;

        self.icons = icons;
        self.selected = None;
        if !self.open {
            self.previous = unsafe { GetForegroundWindow().0 as isize };
        }
        self.open = true;
        self.window.set_visible(true);
        unsafe {
            if !SetForegroundWindow(self.window.hwnd()).as_bool() {
                log::warn!("the tray icons did not get the focus");
            }
        }
        Ok(())
    }

    /// Hides the window and gives the focus back, unless it already went elsewhere.
    pub fn close(&mut self) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        let ours = self.has_focus();
        self.window.set_visible(false);
        if ours && self.previous != 0 {
            unsafe {
                let _ = SetForegroundWindow(HWND(self.previous as *mut _));
            }
        }
    }

    /// Top left corner of tile `index`.
    fn tile_origin(&self, index: usize) -> (f32, f32) {
        let g = self.geometry;
        (
            g.left + (index % g.columns) as f32 * g.side,
            g.top + (index / g.columns) as f32 * g.side,
        )
    }

    fn at(&self, x: f32, y: f32) -> Option<usize> {
        let g = self.geometry;
        tile_at(x - g.left, y - g.top, g.side, g.columns, self.icons.len())
    }

    fn select(&mut self, gfx: &Gfx, index: Option<usize>) -> Result<()> {
        if index == self.selected {
            return Ok(());
        }
        self.selected = index;
        let Some(index) = index else {
            self.highlight.SetIsVisible(false)?;
            return self.caption.SetIsVisible(false);
        };
        let (x, y) = self.tile_origin(index);
        self.highlight.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
        self.highlight.SetIsVisible(true)?;

        // The program's own tooltip tells the icons apart.
        let name: String = self.icons[index]
            .tip
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .chars()
            .take(CAPTION_CHARS)
            .collect();
        if name.is_empty() {
            return self.caption.SetIsVisible(false);
        }
        let g = self.geometry;
        let font = Font {
            face: Face::Text,
            px: 12.0 * self.scale,
            bold: false,
        };
        let brush = gfx.text(
            &name,
            font,
            self.theme.text,
            g.caption_width,
            g.caption_height,
            Align::Left,
        )?;
        self.caption.SetBrush(&brush)?;
        self.caption.SetSize(Vector2 {
            X: g.caption_width,
            Y: g.caption_height,
        })?;
        self.caption.SetOffset(Vector3 {
            X: g.caption_left,
            Y: g.caption_top,
            Z: 0.0,
        })?;
        self.caption.SetIsVisible(true)
    }

    pub fn handle(&mut self, gfx: &Gfx, event: OverflowEvent) -> Result<Option<Outcome>> {
        if !self.open {
            return Ok(None);
        }
        let outcome = match event {
            OverflowEvent::Move(x, y) => {
                let hit = self.at(x, y);
                self.select(gfx, hit)?;
                None
            }
            OverflowEvent::Leave => {
                self.select(gfx, None)?;
                None
            }
            OverflowEvent::Click(x, y, button) => self
                .at(x, y)
                .map(|i| Outcome::Chosen(self.icons[i].key, button)),
            // A notice from before the window was reopened must not close it again.
            OverflowEvent::Deactivated => (!self.has_focus()).then_some(Outcome::Dismissed),
            OverflowEvent::Key(key) => match VIRTUAL_KEY(key) {
                VK_ESCAPE => Some(Outcome::Dismissed),
                VK_RETURN | VK_SPACE => self
                    .selected
                    .map(|i| Outcome::Chosen(self.icons[i].key, Button::Left)),
                arrow @ (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) => {
                    let next = move_selection(
                        self.selected,
                        arrow,
                        self.geometry.columns,
                        self.icons.len(),
                    );
                    self.select(gfx, next)?;
                    None
                }
                _ => None,
            },
        };
        if outcome.is_some() {
            self.close();
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_wraps_after_five_columns() {
        assert_eq!(grid(0), (1, 0));
        assert_eq!(grid(1), (1, 1));
        assert_eq!(grid(5), (5, 1));
        assert_eq!(grid(6), (5, 2));
        assert_eq!(grid(11), (5, 3));
    }

    #[test]
    fn a_click_finds_its_tile_and_nothing_outside() {
        // Seven tiles of 10 pixels in rows of five.
        assert_eq!(tile_at(0.0, 0.0, 10.0, 5, 7), Some(0));
        assert_eq!(tile_at(49.0, 9.0, 10.0, 5, 7), Some(4));
        assert_eq!(tile_at(5.0, 15.0, 10.0, 5, 7), Some(5));
        assert_eq!(tile_at(25.0, 15.0, 10.0, 5, 7), None, "past the last tile");
        assert_eq!(tile_at(55.0, 5.0, 10.0, 5, 7), None, "past the last column");
        assert_eq!(tile_at(-1.0, 5.0, 10.0, 5, 7), None);
    }

    #[test]
    fn arrows_stay_inside_the_grid() {
        assert_eq!(move_selection(None, VK_DOWN, 5, 7), Some(0));
        assert_eq!(move_selection(Some(0), VK_LEFT, 5, 7), Some(6));
        assert_eq!(move_selection(Some(6), VK_RIGHT, 5, 7), Some(0));
        assert_eq!(move_selection(Some(1), VK_DOWN, 5, 7), Some(6));
        assert_eq!(move_selection(Some(3), VK_DOWN, 5, 7), Some(3));
        assert_eq!(move_selection(Some(6), VK_UP, 5, 7), Some(1));
        assert_eq!(move_selection(Some(2), VK_UP, 5, 7), Some(2));
        assert_eq!(move_selection(None, VK_UP, 5, 0), None);
    }
}
