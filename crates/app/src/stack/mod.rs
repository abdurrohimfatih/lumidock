//! Stacks: a folder pinned in the Dock shows its newest contents in a grid above its icon.
//! Click or Enter opens an item, the arrow keys and the pointer choose, Esc closes.
//!
//! The folder is read on another thread; the grid appears when the list is there, and the
//! pictures arrive one by one after it.

pub(crate) mod listing;
mod loader;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::dock_file::{StackSort, StackView};
use shell::apps;
use system::Notify;
use ui::anim;
use ui::gfx::{Align, Face, Font, Gfx, Pixels};
use ui::glass::{Area, GlassWindow};
use ui::theme::Theme;
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionBrush, CompositionSurfaceBrush, ContainerVisual, SpriteVisual,
};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};
use crate::quicklook;
use listing::Listing;
use loader::{Done, Loader};

/// The most items shown as a grid, and as a list (which is taller for as many).
const MAX_ITEMS: usize = 20;
const MAX_LIST_ITEMS: usize = 14;
const FADE: Duration = Duration::from_millis(120);
/// A click on the icon that closed the stack must not open it again at once.
const REOPEN_GUARD: Duration = Duration::from_millis(300);
/// The longest folder name in the footer, in characters.
const MAX_NAME: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StackEvent {
    /// Window pixels.
    Move(f32, f32),
    Click(f32, f32),
    Key(u16),
    Deactivated,
}

/// Where a stack opens: above the icon of a folder in the Dock.
#[derive(Debug, Clone, PartialEq)]
pub struct Anchor {
    pub path: String,
    pub name: String,
    /// The monitor of the Dock, in screen pixels, and its scale.
    pub screen: RECT,
    pub scale: f32,
    /// Screen pixels: the middle of the icon, and the line the stack stands on.
    pub center: i32,
    pub bottom: i32,
    /// How this folder's items are ordered and laid out.
    pub sort: StackSort,
    pub view: StackView,
}

extern "system" fn stack_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = f32::from((lp.0 & 0xFFFF) as u16 as i16);
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Stack(event));
    match msg {
        WM_MOUSEMOVE => send(StackEvent::Move(x, y)),
        WM_LBUTTONUP => send(StackEvent::Click(x, y)),
        WM_KEYDOWN => send(StackEvent::Key(wp.0 as u16)),
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => send(StackEvent::Deactivated),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

/// Left, top, width and height in window pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Rect {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// Where everything lies for a number of items, at a scale.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    width: f32,
    height: f32,
    scale: f32,
    count: usize,
    columns: usize,
    view: StackView,
}

impl Layout {
    const PAD: f32 = 14.0;
    const CELL_W: f32 = 96.0;
    const CELL_H: f32 = 100.0;
    const MAX_COLUMNS: usize = 5;
    /// Enough for the footer even with one item.
    const MIN_COLUMNS: usize = 3;
    /// The room for "empty" when there is nothing to show.
    const EMPTY: f32 = 90.0;
    const FOOT: f32 = 46.0;
    const ICON: f32 = 56.0;
    /// A list: one wide row for each item.
    const LIST_W: f32 = 300.0;
    const LIST_ROW: f32 = 34.0;
    const LIST_ICON: f32 = 24.0;

    /// A grid.
    #[cfg(test)]
    fn new(count: usize, scale: f32) -> Self {
        Self::with_view(count, scale, StackView::Grid)
    }

    fn with_view(count: usize, scale: f32, view: StackView) -> Self {
        let px = |logical: f32| (logical * scale).round();
        let columns = match view {
            StackView::Grid => count.clamp(Self::MIN_COLUMNS, Self::MAX_COLUMNS),
            StackView::List => 1,
        };
        let (cell_w, cell_h) = Self::cell_size(view);
        let rows = count.div_ceil(columns);
        let body = if count == 0 {
            px(Self::EMPTY)
        } else {
            rows as f32 * px(cell_h)
        };
        Self {
            width: 2.0 * px(Self::PAD) + columns as f32 * px(cell_w),
            height: px(Self::PAD) + body + px(Self::FOOT),
            scale,
            count,
            columns,
            view,
        }
    }

    /// One item's width and height, in logical pixels.
    fn cell_size(view: StackView) -> (f32, f32) {
        match view {
            StackView::Grid => (Self::CELL_W, Self::CELL_H),
            StackView::List => (Self::LIST_W, Self::LIST_ROW),
        }
    }

    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    fn icon(&self) -> f32 {
        match self.view {
            StackView::Grid => self.px(Self::ICON),
            StackView::List => self.px(Self::LIST_ICON),
        }
    }

    fn cell(&self, index: usize) -> Rect {
        let (row, column) = (index / self.columns, index % self.columns);
        let (cell_w, cell_h) = Self::cell_size(self.view);
        Rect {
            x: self.px(Self::PAD) + column as f32 * self.px(cell_w),
            y: self.px(Self::PAD) + row as f32 * self.px(cell_h),
            width: self.px(cell_w),
            height: self.px(cell_h),
        }
    }

    fn cell_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.count).find(|&i| self.cell(i).contains(x, y))
    }

    fn footer(&self) -> Rect {
        Rect {
            x: self.px(Self::PAD),
            y: self.height - self.px(Self::FOOT),
            width: self.width - 2.0 * self.px(Self::PAD),
            height: self.px(Self::FOOT),
        }
    }

    /// "Open in Explorer", at the right of the footer.
    fn button(&self) -> Rect {
        let footer = self.footer();
        let (width, height) = (self.px(128.0), self.px(26.0));
        Rect {
            x: footer.x + footer.width - width,
            y: footer.y + (footer.height - height) / 2.0,
            width,
            height,
        }
    }
}

/// Where the window's top left corner goes: the stack stands on `bottom`, in the middle of
/// `center`, and stays on the screen.
fn place(width: f32, height: f32, center: i32, bottom: i32, screen: RECT) -> (i32, i32) {
    let margin = 8;
    let left = (center - (width / 2.0) as i32)
        .min(screen.right - margin - width as i32)
        .max(screen.left + margin);
    let top = (bottom - height as i32).max(screen.top + margin);
    (left, top)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Left,
    Right,
    Up,
    Down,
    First,
    Last,
}

/// The item chosen after a key, among `count` laid out in `columns`.
fn step(chosen: Option<usize>, count: usize, columns: usize, how: Step) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let last = count - 1;
    let Some(at) = chosen else {
        return Some(if how == Step::Last { last } else { 0 });
    };
    Some(match how {
        Step::Left => at.saturating_sub(1),
        Step::Right => (at + 1).min(last),
        Step::Up if at >= columns => at - columns,
        Step::Up => at,
        Step::Down if at + columns <= last => at + columns,
        // A short last row below: its end is the nearest.
        Step::Down if at / columns < last / columns => last,
        Step::Down => at,
        Step::First => 0,
        Step::Last => last,
    })
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{kept}\u{2026}")
}

pub struct Stack {
    window: GlassWindow,
    background: SpriteVisual,
    layers: ContainerVisual,
    loader: Option<Loader>,
    anchor: Option<Anchor>,
    listing: Listing,
    /// The pictures of the items, by their place in the listing, made for the scale in
    /// `layout`.
    pictures: HashMap<usize, CompositionSurfaceBrush>,
    layout: Layout,
    origin: (i32, i32),
    theme: Theme,
    chosen: Option<usize>,
    /// The pointer is on the "Open in Explorer" button.
    on_button: bool,
    pointer: (f32, f32),
    background_for: (f32, f32),
    /// Visible, as opposed to waiting for the list.
    open: bool,
    /// Gets the focus back when the stack closes without having started anything.
    previous: isize,
    /// A Quick Look of the chosen item is up (Space); it follows the arrow keys.
    looking: bool,
    /// What closed last, and when: see `REOPEN_GUARD`.
    closed: Option<(String, Instant)>,
    notify: Notify,
    owner: HWND,
}

impl Stack {
    pub fn new(gfx: &Gfx, owner: HWND, theme: Theme, notify: Notify) -> Result<Self> {
        let window = GlassWindow::new_focusable(gfx, w!("Lumidock.Stack"), Some(stack_proc))?;
        window.set_edge_visible(false)?;
        let background = gfx.compositor.CreateSpriteVisual()?;
        let layers = gfx.compositor.CreateContainerVisual()?;
        let children = window.content().Children()?;
        children.InsertAtTop(&background)?;
        children.InsertAtTop(&layers)?;
        Ok(Self {
            window,
            background,
            layers,
            loader: None,
            anchor: None,
            listing: Listing::default(),
            pictures: HashMap::new(),
            layout: Layout::with_view(0, 1.0, StackView::Grid),
            origin: (0, 0),
            theme,
            chosen: None,
            on_button: false,
            pointer: (-1.0, -1.0),
            background_for: (0.0, 0.0),
            open: false,
            previous: 0,
            looking: false,
            closed: None,
            notify,
            owner,
        })
    }

    /// Shown, or on its way (the folder is being read).
    pub fn is_open(&self) -> bool {
        self.open || self.loader.is_some()
    }

    /// Opens the stack of a folder above its icon; the same folder again closes it.
    pub fn open(&mut self, theme: Theme, anchor: Anchor) {
        let same = self
            .anchor
            .as_ref()
            .is_some_and(|a| a.path.eq_ignore_ascii_case(&anchor.path));
        if self.is_open() && same {
            self.close(true);
            return;
        }
        if let Some((path, when)) = &self.closed
            && path.eq_ignore_ascii_case(&anchor.path)
            && when.elapsed() < REOPEN_GUARD
        {
            return;
        }
        let was_open = self.open;
        self.close(false);
        if !was_open {
            self.previous = unsafe { GetForegroundWindow().0 as isize };
        }
        self.theme = theme;
        self.pictures.clear();
        self.listing = Listing::default();
        self.chosen = None;
        self.on_button = false;
        self.pointer = (-1.0, -1.0);
        let limit = match anchor.view {
            StackView::Grid => MAX_ITEMS,
            StackView::List => MAX_LIST_ITEMS,
        };
        self.loader = Loader::start(PathBuf::from(&anchor.path), limit, anchor.sort, self.notify)
            .inspect_err(|e| log::error!("no stack loader: {e}"))
            .ok();
        if self.loader.is_none() {
            // Without the thread, the folder at least opens.
            apps::launch(self.owner, &anchor.path, "", false);
            return;
        }
        self.anchor = Some(anchor);
    }

    /// `restore` gives the focus back to what had it; not wanted when something was started.
    pub fn close(&mut self, restore: bool) {
        self.stop_looking();
        let was_open = std::mem::take(&mut self.open);
        self.loader = None;
        if !was_open {
            self.anchor = None;
            return;
        }
        let ours = self.has_focus();
        self.window.set_visible(false);
        if restore && ours && self.previous != 0 {
            unsafe {
                let _ = SetForegroundWindow(HWND(self.previous as *mut _));
            }
        }
        if let Some(anchor) = self.anchor.take() {
            self.closed = Some((anchor.path, Instant::now()));
        }
        self.pictures.clear();
    }

    fn has_focus(&self) -> bool {
        unsafe { GetForegroundWindow() == self.window.hwnd() }
    }

    /// The loader has something: the list, or a picture.
    pub fn loaded(&mut self, gfx: &Gfx) -> Result<()> {
        let Some(loader) = &self.loader else {
            return Ok(());
        };
        let mut changed = false;
        let mut listed = false;
        for done in loader.collect() {
            match done {
                Done::Listed(listing) => {
                    self.listing = listing;
                    listed = true;
                }
                Done::Failed => {
                    // Explorer will say what is wrong with it.
                    if let Some(anchor) = self.anchor.take() {
                        apps::launch(self.owner, &anchor.path, "", false);
                    }
                    self.loader = None;
                    return Ok(());
                }
                Done::Picture { index, image } => {
                    let Some(image) = image else {
                        continue;
                    };
                    let side =
                        Layout::with_view(self.listing.entries.len(), self.scale(), self.view())
                            .icon();
                    // Pictures are shown as they are: no tile, the shape is the file's own.
                    let brush = gfx.icon(
                        Pixels {
                            width: image.width,
                            height: image.height,
                            bgra: &image.pixels,
                        },
                        side,
                        false,
                    )?;
                    self.pictures.insert(index, brush);
                    changed = true;
                }
            }
        }
        if listed {
            self.show(gfx)?;
        } else if changed && self.open {
            self.render(gfx)?;
        }
        Ok(())
    }

    fn scale(&self) -> f32 {
        self.anchor.as_ref().map_or(1.0, |a| a.scale)
    }

    fn view(&self) -> StackView {
        self.anchor.as_ref().map(|a| a.view).unwrap_or_default()
    }

    /// The list is here: put the window up.
    fn show(&mut self, gfx: &Gfx) -> Result<()> {
        let Some(anchor) = self.anchor.clone() else {
            return Ok(());
        };
        log::info!(
            "stack: {} items of {} in {} ({:?}, {:?})",
            self.listing.entries.len(),
            self.listing.total,
            anchor.path,
            anchor.sort,
            anchor.view
        );
        self.layout = Layout::with_view(self.listing.entries.len(), anchor.scale, anchor.view);
        self.origin = place(
            self.layout.width,
            self.layout.height,
            anchor.center,
            anchor.bottom,
            anchor.screen,
        );
        self.window.set_theme(&self.theme)?;
        self.render(gfx)?;
        self.open = true;
        self.window.set_visible(true);
        anim::fade_in(&gfx.compositor, &self.window.content().cast()?, FADE)?;
        unsafe {
            if !SetForegroundWindow(self.window.hwnd()).as_bool() {
                log::warn!("the stack did not get the focus");
            }
        }
        Ok(())
    }

    // ----- drawing -----

    fn render(&mut self, gfx: &Gfx) -> Result<()> {
        let layout = self.layout;
        let scale = layout.scale;
        let theme = self.theme;
        let font = |face, size: f32| Font {
            face,
            px: size * scale,
            bold: false,
        };
        self.window.set_window(RECT {
            left: self.origin.0,
            top: self.origin.1,
            right: self.origin.0 + layout.width as i32,
            bottom: self.origin.1 + layout.height as i32,
        })?;
        let radius = layout.px(18.0);
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width: layout.width,
                height: layout.height,
            },
            radius,
        )?;
        self.background.SetSize(Vector2 {
            X: layout.width,
            Y: layout.height,
        })?;
        if self.background_for != (layout.width, layout.height) {
            self.background_for = (layout.width, layout.height);
            self.background.SetBrush(&gfx.round_rect(
                layout.width,
                layout.height,
                radius,
                with_alpha(theme.tint, 190),
            )?)?;
        }

        let children = self.layers.Children()?;
        children.RemoveAll()?;
        let place = |brush: &CompositionBrush, rect: Rect| -> Result<()> {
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
            children.InsertAtTop(&sprite)
        };

        if self.listing.entries.is_empty() {
            let area = Rect {
                x: layout.px(Layout::PAD),
                y: layout.px(Layout::PAD),
                width: layout.width - 2.0 * layout.px(Layout::PAD),
                height: layout.px(Layout::EMPTY),
            };
            let brush = gfx.text(
                "This folder is empty",
                font(Face::Text, 13.0),
                with_alpha(theme.text, 150),
                area.width,
                area.height,
                Align::Center,
            )?;
            place(&brush.cast()?, area)?;
        }
        for (index, entry) in self.listing.entries.iter().enumerate() {
            let cell = layout.cell(index);
            if self.chosen == Some(index) {
                let fill = gfx.round_rect(
                    cell.width,
                    cell.height,
                    layout.px(10.0),
                    with_alpha(theme.text, 34),
                )?;
                place(&fill.cast()?, cell)?;
            }
            if layout.view == StackView::List {
                let side = layout.icon();
                let square = Rect {
                    x: cell.x + layout.px(8.0),
                    y: cell.y + (cell.height - side) / 2.0,
                    width: side,
                    height: side,
                };
                if let Some(picture) = self.pictures.get(&index) {
                    place(&picture.cast()?, square)?;
                }
                let left = square.x + side + layout.px(10.0);
                let label = Rect {
                    x: left,
                    y: cell.y,
                    width: cell.x + cell.width - left - layout.px(8.0),
                    height: cell.height,
                };
                let brush = gfx.text(
                    &shorten(&entry.name, 38),
                    font(Face::Text, 12.5),
                    theme.text,
                    label.width,
                    label.height,
                    Align::Left,
                )?;
                place(&brush.cast()?, label)?;
                continue;
            }
            let side = layout.icon();
            let square = Rect {
                x: cell.x + (cell.width - side) / 2.0,
                y: cell.y + layout.px(8.0),
                width: side,
                height: side,
            };
            if let Some(picture) = self.pictures.get(&index) {
                place(&picture.cast()?, square)?;
            }
            let top = square.y + side + layout.px(4.0);
            let label = Rect {
                x: cell.x + layout.px(4.0),
                y: top,
                width: cell.width - layout.px(8.0),
                height: cell.y + cell.height - top - layout.px(4.0),
            };
            let brush = gfx.paragraph(
                &entry.name,
                font(Face::Text, 11.0),
                theme.text,
                label.width,
                label.height,
                Align::Center,
            )?;
            place(&brush.cast()?, label)?;
        }

        // The footer: which folder and how much of it, and the way to Explorer.
        let footer = layout.footer();
        let line = gfx
            .compositor
            .CreateColorBrushWithColor(with_alpha(theme.text, 36))?;
        place(
            &line.cast()?,
            Rect {
                height: layout.px(1.0),
                ..footer
            },
        )?;
        let name = self
            .anchor
            .as_ref()
            .map(|a| shorten(&a.name, MAX_NAME))
            .unwrap_or_default();
        let shown = self.listing.entries.len();
        let count = if self.listing.total > shown {
            format!("{shown} of {}", self.listing.total)
        } else if shown == 1 {
            "1 item".to_string()
        } else {
            format!("{shown} items")
        };
        let button = layout.button();
        let text = Rect {
            width: button.x - footer.x - layout.px(8.0),
            ..footer
        };
        let brush = gfx.text(
            &format!("{name}  \u{b7}  {count}"),
            font(Face::Text, 11.5),
            with_alpha(theme.text, 170),
            text.width,
            text.height,
            Align::Left,
        )?;
        place(&brush.cast()?, text)?;
        let tint = with_alpha(theme.text, if self.on_button { 46 } else { 24 });
        let pill = gfx.round_rect(button.width, button.height, layout.px(8.0), tint)?;
        place(&pill.cast()?, button)?;
        let brush = gfx.text(
            "Open in Explorer",
            font(Face::Text, 11.5),
            theme.text,
            button.width,
            button.height,
            Align::Center,
        )?;
        place(&brush.cast()?, button)
    }

    // ----- input -----

    fn choose(&mut self, gfx: &Gfx, index: Option<usize>, on_button: bool) -> Result<()> {
        if index != self.chosen || on_button != self.on_button {
            self.chosen = index;
            self.on_button = on_button;
            self.render(gfx)?;
        }
        Ok(())
    }

    /// Space: a look at the chosen item, or an end to it.
    fn toggle_look(&mut self) {
        if self.looking {
            self.stop_looking();
        } else {
            self.looking = true;
            self.look_at_chosen();
        }
    }

    /// The Quick Look shows what is chosen; with nothing chosen it goes away.
    fn look_at_chosen(&mut self) {
        let path = self
            .chosen
            .and_then(|i| self.listing.entries.get(i))
            .map(|e| e.path.clone());
        match path {
            Some(path) => push(Command::QuickLook(quicklook::Request::Show(path))),
            None => self.stop_looking(),
        }
    }

    fn stop_looking(&mut self) {
        if std::mem::take(&mut self.looking) {
            push(Command::QuickLook(quicklook::Request::Hide));
        }
    }

    fn open_item(&mut self, index: usize) {
        let Some(entry) = self.listing.entries.get(index).cloned() else {
            return;
        };
        // Only the place, not the name: file names may be private.
        log::info!("stack: opened item {index}");
        self.close(false);
        apps::launch(self.owner, &entry.path, "", false);
    }

    fn open_folder(&mut self) {
        let path = self.anchor.as_ref().map(|a| a.path.clone());
        self.close(false);
        if let Some(path) = path {
            apps::launch(self.owner, &path, "", false);
        }
    }

    fn key(&mut self, gfx: &Gfx, key: VIRTUAL_KEY) -> Result<()> {
        let how = match key {
            // The first Esc ends a Quick Look, as the second closes the stack.
            VK_ESCAPE if self.looking => {
                self.stop_looking();
                return Ok(());
            }
            VK_ESCAPE => {
                self.close(true);
                return Ok(());
            }
            VK_SPACE => {
                // Nothing chosen: nothing to look at; the first key chooses.
                if self.chosen.is_some() || self.looking {
                    self.toggle_look();
                }
                return Ok(());
            }
            VK_RETURN => {
                match self.chosen {
                    Some(index) => self.open_item(index),
                    None if self.listing.entries.is_empty() => self.open_folder(),
                    None => self.open_item(0),
                }
                return Ok(());
            }
            VK_LEFT => Step::Left,
            VK_RIGHT | VK_TAB => Step::Right,
            VK_UP => Step::Up,
            VK_DOWN => Step::Down,
            VK_HOME => Step::First,
            VK_END => Step::Last,
            _ => return Ok(()),
        };
        let next = step(
            self.chosen,
            self.listing.entries.len(),
            self.layout.columns,
            how,
        );
        let result = self.choose(gfx, next, false);
        if self.looking {
            self.look_at_chosen();
        }
        result
    }

    pub fn handle(&mut self, gfx: &Gfx, event: StackEvent) -> Result<()> {
        if !self.open {
            return Ok(());
        }
        match event {
            StackEvent::Move(x, y) => {
                // A window that appears under a resting pointer is not the pointer moving.
                if (x, y) != self.pointer {
                    self.pointer = (x, y);
                    if let Some(index) = self.layout.cell_at(x, y) {
                        self.choose(gfx, Some(index), false)?;
                    } else if self.layout.button().contains(x, y) {
                        self.choose(gfx, None, true)?;
                    } else {
                        self.choose(gfx, None, false)?;
                    }
                }
            }
            StackEvent::Click(x, y) => {
                if let Some(index) = self.layout.cell_at(x, y) {
                    self.open_item(index);
                } else if self.layout.button().contains(x, y) {
                    self.open_folder();
                }
            }
            StackEvent::Key(key) => self.key(gfx, VIRTUAL_KEY(key))?,
            StackEvent::Deactivated => {
                // A notice from before the stack was reopened does not count.
                if !self.has_focus() {
                    self.close(false);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: RECT = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };

    #[test]
    fn the_grid_has_up_to_five_columns_and_grows_by_rows() {
        let one = Layout::new(1, 1.0);
        assert_eq!(one.columns, Layout::MIN_COLUMNS);
        let twenty = Layout::new(20, 1.0);
        assert_eq!(twenty.columns, Layout::MAX_COLUMNS);
        assert_eq!(
            twenty.height,
            Layout::PAD + 4.0 * Layout::CELL_H + Layout::FOOT
        );
        assert_eq!(Layout::new(6, 1.0).height, Layout::new(10, 1.0).height);
        assert!(Layout::new(11, 1.0).height > Layout::new(10, 1.0).height);
        let doubled = Layout::new(20, 2.0);
        assert_eq!(doubled.height, twenty.height * 2.0);
        assert_eq!(doubled.width, twenty.width * 2.0);
    }

    #[test]
    fn an_empty_folder_gets_room_for_its_words() {
        let empty = Layout::new(0, 1.0);
        assert_eq!(empty.height, Layout::PAD + Layout::EMPTY + Layout::FOOT);
        assert_eq!(empty.cell_at(100.0, 50.0), None);
    }

    #[test]
    fn cells_follow_each_other_across_and_down_inside_the_window() {
        let layout = Layout::new(13, 1.0);
        assert_eq!(layout.cell(0).x, Layout::PAD);
        assert_eq!(layout.cell(1).x, Layout::PAD + Layout::CELL_W);
        assert_eq!(layout.cell(5).x, layout.cell(0).x);
        assert_eq!(layout.cell(5).y, layout.cell(0).y + Layout::CELL_H);
        for i in 0..13 {
            let cell = layout.cell(i);
            assert!(cell.x + cell.width <= layout.width);
            assert!(cell.y + cell.height + Layout::FOOT <= layout.height);
        }
    }

    #[test]
    fn a_point_finds_its_cell_and_the_footer_is_none() {
        let layout = Layout::new(7, 1.0);
        let second = layout.cell(6);
        assert_eq!(layout.cell_at(second.x + 3.0, second.y + 3.0), Some(6));
        // The empty place after the last cell of the second row.
        let beyond = layout.cell(7);
        assert_eq!(layout.cell_at(beyond.x + 3.0, beyond.y + 3.0), None);
        let button = layout.button();
        assert_eq!(layout.cell_at(button.x + 3.0, button.y + 3.0), None);
        assert!(layout.footer().contains(button.x, button.y));
        assert!(button.x + button.width <= layout.footer().x + layout.footer().width);
    }

    #[test]
    fn the_stack_stands_on_the_line_in_the_middle_of_its_icon() {
        let (left, top) = place(500.0, 300.0, 960, 1000, SCREEN);
        assert_eq!((left, top), (710, 700));
    }

    #[test]
    fn the_stack_stays_on_the_screen() {
        // An icon at the far left or right.
        assert_eq!(place(500.0, 300.0, 20, 1000, SCREEN).0, 8);
        assert_eq!(place(500.0, 300.0, 1900, 1000, SCREEN).0, 1920 - 8 - 500);
        // A tall stack on a short screen.
        assert_eq!(place(500.0, 2000.0, 960, 1000, SCREEN).1, 8);
        // On a monitor that is not at the origin.
        let right = RECT {
            left: 1920,
            right: 3840,
            ..SCREEN
        };
        assert_eq!(place(500.0, 300.0, 1930, 1000, right).0, 1928);
    }

    #[test]
    fn the_arrow_keys_move_over_the_grid() {
        // 8 items in five columns: 0-4 over 5-7.
        let at = |from, how| step(Some(from), 8, 5, how);
        assert_eq!(at(0, Step::Right), Some(1));
        assert_eq!(at(7, Step::Right), Some(7));
        assert_eq!(at(0, Step::Left), Some(0));
        assert_eq!(at(3, Step::Left), Some(2));
        assert_eq!(at(1, Step::Down), Some(6));
        assert_eq!(at(6, Step::Up), Some(1));
        assert_eq!(at(1, Step::Up), Some(1));
        // Down from a place with nothing under it goes to the end of the short row.
        assert_eq!(at(4, Step::Down), Some(7));
        assert_eq!(at(7, Step::Down), Some(7));
        assert_eq!(at(3, Step::First), Some(0));
        assert_eq!(at(3, Step::Last), Some(7));
    }

    #[test]
    fn a_first_key_chooses_the_first_item_and_nothing_is_chosen_in_an_empty_stack() {
        assert_eq!(step(None, 8, 5, Step::Down), Some(0));
        assert_eq!(step(None, 8, 5, Step::Right), Some(0));
        assert_eq!(step(None, 8, 5, Step::Last), Some(7));
        assert_eq!(step(None, 0, 5, Step::Down), None);
        assert_eq!(step(Some(0), 0, 5, Step::Right), None);
    }

    #[test]
    fn a_list_is_one_row_for_each_item_and_taller_than_wide() {
        let list = Layout::with_view(10, 1.0, StackView::List);
        assert_eq!(list.columns, 1);
        assert_eq!(list.width, 2.0 * Layout::PAD + Layout::LIST_W);
        assert_eq!(
            list.height,
            Layout::PAD + 10.0 * Layout::LIST_ROW + Layout::FOOT
        );
        // The rows lie one under another, as wide as the window less its padding.
        for i in 0..10 {
            let row = list.cell(i);
            assert_eq!(row.x, Layout::PAD);
            assert_eq!(row.width, Layout::LIST_W);
            assert_eq!(row.y, Layout::PAD + i as f32 * Layout::LIST_ROW);
        }
        let second = list.cell(1);
        assert_eq!(list.cell_at(second.x + 5.0, second.y + 5.0), Some(1));
        assert_eq!(list.cell_at(second.x + second.width + 5.0, second.y), None);
        // Smaller pictures than in a grid, and an empty list is as wide as a full one.
        assert!(list.icon() < Layout::new(10, 1.0).icon());
        assert_eq!(Layout::with_view(0, 1.0, StackView::List).width, list.width);
    }

    #[test]
    fn the_arrow_keys_walk_down_a_list() {
        // One column: Down and Up move by one, and Left and Right do the same.
        assert_eq!(step(Some(2), 14, 1, Step::Down), Some(3));
        assert_eq!(step(Some(2), 14, 1, Step::Up), Some(1));
        assert_eq!(step(Some(13), 14, 1, Step::Down), Some(13));
        assert_eq!(step(Some(0), 14, 1, Step::Up), Some(0));
        assert_eq!(step(Some(2), 14, 1, Step::Right), Some(3));
    }

    #[test]
    fn a_list_shows_fewer_items_than_a_grid() {
        const { assert!(MAX_LIST_ITEMS < MAX_ITEMS) };
        let tallest_list = Layout::with_view(MAX_LIST_ITEMS, 1.0, StackView::List).height;
        let tallest_grid = Layout::new(MAX_ITEMS, 1.0).height;
        // A list of fourteen is not much taller than a grid of twenty.
        assert!(tallest_list < 2.0 * tallest_grid);
    }

    #[test]
    fn long_names_are_cut_with_an_ellipsis() {
        assert_eq!(shorten("Downloads", 24), "Downloads");
        assert_eq!(
            shorten("A very long folder name indeed", 10),
            "A very lo\u{2026}"
        );
    }
}
