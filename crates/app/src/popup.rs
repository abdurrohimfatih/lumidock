//! The glass drop-down menu, shared by the menu bar and the dock.
//!
//! It does not block: opening returns at once, and the choice arrives later as an
//! [`Outcome`] from [`Popup::handle`]. It takes the focus, so clicking anywhere else
//! closes it.

use ui::gfx::{Align, Face, Font, Gfx};
use ui::glass::{Area, GlassWindow};
use ui::theme::Theme;
use windows::UI::Color;
use windows::UI::Composition::{CompositionBrush, ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};

const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Item {
        label: String,
        /// Shown on the right, e.g. a shortcut.
        hint: String,
        enabled: bool,
    },
    Header(String),
    Separator,
}

/// Entries and what each one means, kept side by side.
#[derive(Debug, Clone)]
pub struct Menu<A> {
    pub entries: Vec<Entry>,
    actions: Vec<Option<A>>,
}

impl<A: Clone> Menu<A> {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            actions: Vec::new(),
        }
    }

    pub fn item(&mut self, label: impl Into<String>, action: A) {
        self.item_with(label, "", true, Some(action));
    }

    pub fn item_with(
        &mut self,
        label: impl Into<String>,
        hint: impl Into<String>,
        enabled: bool,
        action: Option<A>,
    ) {
        self.entries.push(Entry::Item {
            label: label.into(),
            hint: hint.into(),
            enabled,
        });
        self.actions.push(action);
    }

    pub fn header(&mut self, text: impl Into<String>) {
        self.entries.push(Entry::Header(text.into()));
        self.actions.push(None);
    }

    /// Never first, and never two in a row.
    pub fn separator(&mut self) {
        if !matches!(self.entries.last(), None | Some(Entry::Separator)) {
            self.entries.push(Entry::Separator);
            self.actions.push(None);
        }
    }

    pub fn action(&self, index: usize) -> Option<A> {
        self.actions.get(index).cloned().flatten()
    }
}

fn selectable(entry: &Entry) -> bool {
    matches!(entry, Entry::Item { enabled: true, .. })
}

/// The next entry the arrow keys can land on, going `down` or up and wrapping around.
pub fn step(entries: &[Entry], from: Option<usize>, down: bool) -> Option<usize> {
    let count = entries.len();
    let start = match from {
        Some(index) => index,
        None if down => count.checked_sub(1)?,
        None => 0,
    };
    (1..=count)
        .map(|offset| {
            if down {
                (start + offset) % count
            } else {
                (start + count - offset % count) % count
            }
        })
        .find(|&i| selectable(&entries[i]))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PopupEvent {
    Move(f32),
    Leave,
    Click(f32),
    Key(u16),
    Deactivated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Index into the entries.
    Chosen(usize),
    Dismissed,
}

#[derive(Debug, Clone, Copy)]
pub struct Anchor {
    /// Screen coordinates of the menu's left edge.
    pub x: i32,
    /// Its top edge, or its bottom edge when `above`.
    pub y: i32,
    pub above: bool,
}

extern "system" fn popup_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Popup(event));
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
            send(PopupEvent::Move(y));
        }
        WM_MOUSELEAVE => send(PopupEvent::Leave),
        WM_LBUTTONUP | WM_RBUTTONUP => send(PopupEvent::Click(y)),
        WM_KEYDOWN => send(PopupEvent::Key(wp.0 as u16)),
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => send(PopupEvent::Deactivated),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

pub struct Popup {
    window: GlassWindow,
    background: SpriteVisual,
    highlight: SpriteVisual,
    rows: ContainerVisual,
    entries: Vec<Entry>,
    /// Top and height of each entry, in window pixels.
    spans: Vec<(f32, f32)>,
    selected: Option<usize>,
    open: bool,
    /// Gets the focus back when the menu is done.
    previous: isize,
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

impl Popup {
    pub fn new(gfx: &Gfx) -> Result<Self> {
        let window = GlassWindow::new_focusable(gfx, w!("Lumidock.Popup"), Some(popup_proc))?;
        let c = &gfx.compositor;
        let background = c.CreateSpriteVisual()?;
        let highlight = c.CreateSpriteVisual()?;
        let rows = c.CreateContainerVisual()?;
        let layers = window.content().Children()?;
        layers.InsertAtTop(&background)?;
        layers.InsertAtTop(&highlight)?;
        layers.InsertAtTop(&rows)?;
        Ok(Self {
            window,
            background,
            highlight,
            rows,
            entries: Vec::new(),
            spans: Vec::new(),
            selected: None,
            open: false,
            previous: 0,
        })
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    fn has_focus(&self) -> bool {
        let active = unsafe { GetForegroundWindow() };
        active == self.window.hwnd()
    }

    pub fn open(
        &mut self,
        gfx: &Gfx,
        theme: &Theme,
        scale: f32,
        screen: RECT,
        entries: Vec<Entry>,
        anchor: Anchor,
    ) -> Result<()> {
        let px = |logical: f32| (logical * scale).round();
        let font = |bold| Font {
            face: Face::Text,
            px: 13.0 * scale,
            bold,
        };
        let (pad, inset, row, line) = (px(6.0), px(10.0), px(26.0), px(11.0));

        let mut widest: f32 = px(200.0);
        for entry in &entries {
            let width = match entry {
                Entry::Item { label, hint, .. } => {
                    let hint = if hint.is_empty() {
                        0.0
                    } else {
                        gfx.text_width(hint, font(false))? + px(24.0)
                    };
                    gfx.text_width(label, font(false))? + hint
                }
                Entry::Header(text) => gfx.text_width(text, font(true))?,
                Entry::Separator => 0.0,
            };
            widest = widest.max(width + 2.0 * (pad + inset));
        }
        let width = widest.min(px(460.0)).ceil();

        let children = self.rows.Children()?;
        children.RemoveAll()?;
        self.spans.clear();
        let text_width = width - 2.0 * (pad + inset);
        let mut top = pad;
        let place = |brush: &CompositionBrush, x: f32, y: f32, w: f32, h: f32| -> Result<()> {
            let sprite = gfx.compositor.CreateSpriteVisual()?;
            sprite.SetBrush(brush)?;
            sprite.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
            sprite.SetSize(Vector2 { X: w, Y: h })?;
            children.InsertAtTop(&sprite)
        };
        for entry in &entries {
            let height = if *entry == Entry::Separator {
                line
            } else {
                row
            };
            match entry {
                Entry::Separator => {
                    let rule = gfx
                        .compositor
                        .CreateColorBrushWithColor(with_alpha(theme.text, 50))?;
                    let thickness = scale.round().max(1.0);
                    let y = top + ((height - thickness) / 2.0).round();
                    place(&rule.cast()?, pad + inset, y, text_width, thickness)?;
                }
                Entry::Header(text) => {
                    let color = with_alpha(theme.text, 140);
                    let brush =
                        gfx.text(text, font(true), color, text_width, height, Align::Left)?;
                    place(&brush.cast()?, pad + inset, top, text_width, height)?;
                }
                Entry::Item {
                    label,
                    hint,
                    enabled,
                } => {
                    let color = if *enabled {
                        theme.text
                    } else {
                        with_alpha(theme.text, 90)
                    };
                    let hint_width = if hint.is_empty() {
                        0.0
                    } else {
                        gfx.text_width(hint, font(false))?.ceil() + px(2.0)
                    };
                    let label_width = (text_width - hint_width - px(8.0)).max(1.0);
                    let brush =
                        gfx.text(label, font(false), color, label_width, height, Align::Left)?;
                    place(&brush.cast()?, pad + inset, top, label_width, height)?;
                    if hint_width > 0.0 {
                        let faint = with_alpha(color, color.A / 2);
                        let brush =
                            gfx.text(hint, font(false), faint, hint_width, height, Align::Right)?;
                        let x = width - pad - inset - hint_width;
                        place(&brush.cast()?, x, top, hint_width, height)?;
                    }
                }
            }
            self.spans.push((top, height));
            top += height;
        }
        let height = top + pad;

        let left = anchor
            .x
            .min(screen.right - width as i32 - px(6.0) as i32)
            .max(screen.left + px(6.0) as i32);
        let window_top = if anchor.above {
            anchor.y - height as i32
        } else {
            anchor.y
        }
        .max(screen.top);
        self.window.set_theme(theme)?;
        self.window.set_window(RECT {
            left,
            top: window_top,
            right: left + width as i32,
            bottom: window_top + height as i32,
        })?;
        let radius = px(11.0);
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width,
                height,
            },
            radius,
        )?;
        // Text needs more contrast than the glass alone gives.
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
        self.highlight.SetSize(Vector2 {
            X: width - 2.0 * pad,
            Y: row,
        })?;
        self.highlight.SetBrush(&gfx.round_rect(
            width - 2.0 * pad,
            row,
            px(7.0),
            with_alpha(theme.text, 38),
        )?)?;
        self.highlight.SetIsVisible(false)?;

        self.entries = entries;
        self.selected = None;
        if !self.open {
            self.previous = unsafe { GetForegroundWindow().0 as isize };
        }
        self.open = true;
        self.window.set_visible(true);
        unsafe {
            if !SetForegroundWindow(self.window.hwnd()).as_bool() {
                log::warn!("the menu did not get the focus");
            }
        }
        Ok(())
    }

    /// Hides the menu and gives the focus back, unless it already went elsewhere.
    pub fn close(&mut self) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        let ours = unsafe { GetForegroundWindow() } == self.window.hwnd();
        self.window.set_visible(false);
        if ours && self.previous != 0 {
            unsafe {
                let _ = SetForegroundWindow(HWND(self.previous as *mut _));
            }
        }
    }

    fn at(&self, y: f32) -> Option<usize> {
        self.spans
            .iter()
            .position(|&(top, height)| y >= top && y < top + height)
            .filter(|&i| selectable(&self.entries[i]))
    }

    fn select(&mut self, index: Option<usize>) -> Result<()> {
        self.selected = index;
        match index {
            Some(index) => {
                let (top, _) = self.spans[index];
                let side = self.highlight.Size()?.X;
                let width = self.window.content().Size()?.X;
                self.highlight.SetOffset(Vector3 {
                    X: (width - side) / 2.0,
                    Y: top,
                    Z: 0.0,
                })?;
                self.highlight.SetIsVisible(true)
            }
            None => self.highlight.SetIsVisible(false),
        }
    }

    pub fn handle(&mut self, event: PopupEvent) -> Result<Option<Outcome>> {
        if !self.open {
            return Ok(None);
        }
        let outcome = match event {
            PopupEvent::Move(y) => {
                self.select(self.at(y))?;
                None
            }
            PopupEvent::Leave => {
                self.select(None)?;
                None
            }
            PopupEvent::Click(y) => self.at(y).map(Outcome::Chosen),
            // A notice from before the menu was reopened must not close it again.
            PopupEvent::Deactivated => (!self.has_focus()).then_some(Outcome::Dismissed),
            PopupEvent::Key(key) => match VIRTUAL_KEY(key) {
                VK_ESCAPE => Some(Outcome::Dismissed),
                VK_RETURN | VK_SPACE => self.selected.map(Outcome::Chosen),
                VK_DOWN | VK_UP => {
                    let next = step(&self.entries, self.selected, VIRTUAL_KEY(key) == VK_DOWN);
                    self.select(next)?;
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

    fn entries() -> Menu<u8> {
        let mut menu = Menu::new();
        menu.separator();
        menu.header("h");
        menu.item("a", 1);
        menu.separator();
        menu.separator();
        menu.item_with("off", "", false, Some(2));
        menu.item("b", 3);
        menu
    }

    #[test]
    fn separators_are_never_leading_or_doubled() {
        let menu = entries();
        assert_eq!(menu.entries.len(), 5);
        assert_eq!(menu.entries[2], Entry::Separator);
        assert_eq!(
            (menu.action(1), menu.action(4), menu.action(9)),
            (Some(1), Some(3), None)
        );
    }

    #[test]
    fn arrows_skip_what_cannot_be_chosen() {
        let list = entries().entries;
        assert_eq!(step(&list, None, true), Some(1));
        assert_eq!(step(&list, Some(1), true), Some(4));
        assert_eq!(step(&list, Some(4), true), Some(1));
        assert_eq!(step(&list, None, false), Some(4));
        assert_eq!(step(&list, Some(1), false), Some(4));
        assert_eq!(step(&[], None, true), None);
        assert_eq!(step(&[Entry::Separator], None, false), None);
    }
}
