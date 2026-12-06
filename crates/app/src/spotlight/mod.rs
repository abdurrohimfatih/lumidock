//! Spotlight: a box in the middle of the screen where typing finds an app, does a sum,
//! converts a unit or runs a command. Up and Down choose, Enter does it, Esc closes.
//!
//! What to show for the typed text is decided by [`engine`]; this is the window around it.

pub mod calc;
pub mod engine;
pub mod files;
pub mod units;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::custom_icons::CustomIcons;

use shell::apps;
use shell::catalog::App;
use shell::clipboard;
use shell::icon_theme::IconTheme;
use shell::monitors::Monitor;
use shell::session;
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
use crate::launchpad::loader::{Done, Job, Loader};
use engine::{Action, Hit};

const MAX_QUERY: usize = 60;
const FADE: Duration = Duration::from_millis(120);
/// The longest line of detail shown, in characters.
const MAX_DETAIL: usize = 34;
/// How long the list of files is trusted before the next opening makes it again.
const FILES_FRESH: Duration = Duration::from_secs(60);

/// The blue of the chosen row, as macOS draws it.
const ACCENT: Color = Color {
    A: 255,
    R: 10,
    G: 132,
    B: 255,
};
const WHITE: Color = Color {
    A: 255,
    R: 255,
    G: 255,
    B: 255,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpotlightEvent {
    /// Window pixels.
    Move(f32, f32),
    Click(f32, f32),
    Char(u32),
    Key(u16),
    Deactivated,
}

/// What Spotlight needs the application to do.
pub enum Request {
    Run(engine::Command),
    /// What was chosen is on the clipboard and the focus is back where it was: press Ctrl+V.
    Paste,
}

extern "system" fn spotlight_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let x = f32::from((lp.0 & 0xFFFF) as u16 as i16);
    let y = f32::from(((lp.0 >> 16) & 0xFFFF) as u16 as i16);
    let send = |event| push(Command::Spotlight(event));
    match msg {
        WM_MOUSEMOVE => send(SpotlightEvent::Move(x, y)),
        WM_LBUTTONUP => send(SpotlightEvent::Click(x, y)),
        WM_CHAR => send(SpotlightEvent::Char(wp.0 as u32)),
        WM_KEYDOWN => send(SpotlightEvent::Key(wp.0 as u16)),
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => send(SpotlightEvent::Deactivated),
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

/// Where everything lies for a number of rows, at a scale. The box grows with its rows.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    width: f32,
    height: f32,
    scale: f32,
    rows: usize,
}

impl Layout {
    const WIDTH: f32 = 620.0;
    const PAD: f32 = 12.0;
    const QUERY: f32 = 58.0;
    const ROW: f32 = 46.0;
    const FOOT: f32 = 10.0;

    fn new(rows: usize, scale: f32) -> Self {
        let px = |logical: f32| (logical * scale).round();
        let list = if rows == 0 {
            0.0
        } else {
            // A hairline, the rows, and a margin under them.
            px(1.0) + rows as f32 * px(Self::ROW) + px(Self::FOOT)
        };
        Self {
            width: px(Self::WIDTH),
            height: px(Self::QUERY) + list,
            scale,
            rows,
        }
    }

    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    /// The side of an app's picture.
    fn icon(&self) -> f32 {
        self.px(30.0)
    }

    /// The line the text is typed on.
    fn query(&self) -> Rect {
        Rect {
            x: self.px(Self::PAD) + self.px(8.0),
            y: 0.0,
            width: self.width - 2.0 * self.px(Self::PAD) - self.px(16.0),
            height: self.px(Self::QUERY),
        }
    }

    /// The hairline between the line and the rows.
    fn line(&self) -> Rect {
        Rect {
            x: self.px(Self::PAD),
            y: self.px(Self::QUERY),
            width: self.width - 2.0 * self.px(Self::PAD),
            height: self.px(1.0),
        }
    }

    fn row(&self, index: usize) -> Rect {
        Rect {
            x: self.px(Self::PAD),
            y: self.px(Self::QUERY) + self.px(1.0) + index as f32 * self.px(Self::ROW),
            width: self.width - 2.0 * self.px(Self::PAD),
            height: self.px(Self::ROW),
        }
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.rows).find(|&i| self.row(i).contains(x, y))
    }
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

/// A glyph of the icon font for what a hit does.
fn glyph(action: &Action) -> &'static str {
    use engine::Command as Do;
    match action {
        Action::Open(_) => "\u{E71D}",
        Action::OpenFile(_) => "\u{E8A5}",
        Action::Paste(_) => "\u{E77F}",
        Action::Copy(_) => "\u{E8EF}",
        Action::Run(command) => match command {
            Do::Session(session::Action::Lock) => "\u{E72E}",
            Do::Session(session::Action::Sleep) => "\u{E708}",
            Do::Session(session::Action::SignOut) => "\u{E77B}",
            Do::Session(session::Action::Restart) => "\u{E72C}",
            Do::Session(session::Action::ShutDown) => "\u{E7E8}",
            Do::EmptyTrash => "\u{E74D}",
            Do::WindowsSettings | Do::Settings => "\u{E713}",
            Do::Launchpad => "\u{E71D}",
            Do::ClipboardHistory => "\u{E77F}",
            Do::ClearClipboard => "\u{E74D}",
            Do::Quit => "\u{E711}",
        },
    }
}

/// `text` cut to `max` characters, ending in "…" if it was longer.
fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{kept}\u{2026}")
}

pub struct Spotlight {
    window: GlassWindow,
    background: SpriteVisual,
    layers: ContainerVisual,
    loader: Option<Loader>,
    apps: Vec<App>,
    /// Indices into `apps` of the ones that may be found (those not hidden).
    visible: Vec<usize>,
    hidden: Vec<String>,
    query: String,
    hits: Vec<Hit>,
    selected: usize,
    layout: Layout,
    /// Window position of the top left corner, in screen pixels.
    origin: (i32, i32),
    theme: Theme,
    /// The pictures of apps, by app id, made for the scale in `layout`.
    icons: HashMap<String, CompositionSurfaceBrush>,
    /// Apps whose picture was asked for in this go.
    requested: HashSet<String>,
    icon_theme: Option<Arc<IconTheme>>,
    custom_icons: Arc<CustomIcons>,
    /// Counts the times the pictures were thrown away, so that late answers can be told.
    epoch: u32,
    /// The size the background picture was last made for.
    background_for: (f32, f32),
    /// Where the pointer last was, so that a window that moves under it is not taken for
    /// the pointer moving.
    pointer: (f32, f32),
    /// `None` when files are not to be found; else the folders searched besides the usual.
    file_folders: Option<Vec<String>>,
    /// The clipboard history, when the box is open as that and not as a search.
    clips: Option<Vec<engine::ClipRow>>,
    /// What is in the folders searched for files, as of `indexed`.
    files: files::Index,
    indexed: Option<Instant>,
    /// A listing of those folders on its way.
    scan: Option<files::Scan>,
    open: bool,
    /// Gets the focus back when the box closes.
    previous: isize,
    notify: Notify,
    owner: HWND,
}

impl Spotlight {
    pub fn new(gfx: &Gfx, owner: HWND, theme: Theme, notify: Notify) -> Result<Self> {
        let window =
            GlassWindow::new_focusable(gfx, w!("Lumidock.Spotlight"), Some(spotlight_proc))?;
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
            apps: Vec::new(),
            visible: Vec::new(),
            hidden: Vec::new(),
            query: String::new(),
            hits: Vec::new(),
            selected: 0,
            layout: Layout::new(0, 1.0),
            icons: HashMap::new(),
            requested: HashSet::new(),
            icon_theme: None,
            custom_icons: Arc::default(),
            epoch: 0,
            origin: (0, 0),
            theme,
            background_for: (0.0, 0.0),
            pointer: (-1.0, -1.0),
            file_folders: None,
            clips: None,
            files: files::Index::default(),
            indexed: None,
            scan: None,
            open: false,
            previous: 0,
            notify,
            owner,
        })
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Says whether files are found, and in which folders besides the usual; takes effect at
    /// the next opening.
    pub fn find_files_in(&mut self, folders: Option<Vec<String>>) {
        self.file_folders = folders;
    }

    /// Makes the next opening the clipboard history, with these rows (`None`: an ordinary search).
    pub fn show_clipboard(&mut self, rows: Option<Vec<engine::ClipRow>>) {
        self.clips = rows;
    }

    /// Opens an empty box in the upper middle of `screen`.
    pub fn open(
        &mut self,
        gfx: &Gfx,
        theme: Theme,
        icon_theme: Option<Arc<IconTheme>>,
        custom_icons: Arc<CustomIcons>,
        monitor: &Monitor,
        hidden: Vec<String>,
    ) -> Result<()> {
        let (scale, screen) = (monitor.scale(), monitor.rect);
        // The dock hands out the same `Arc` until its icon theme changes.
        let same_theme = match (&self.icon_theme, &icon_theme) {
            (None, None) => true,
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            _ => false,
        };
        if theme != self.theme
            || scale != self.layout.scale
            || !same_theme
            || custom_icons != self.custom_icons
        {
            self.epoch = self.epoch.wrapping_add(1);
            self.icons.clear();
        }
        self.requested.clear();
        self.icon_theme = icon_theme;
        self.custom_icons = custom_icons;
        self.theme = theme;
        self.hidden = hidden;
        self.query.clear();
        self.hits.clear();
        self.selected = 0;
        self.pointer = (-1.0, -1.0);
        self.layout = Layout::new(0, scale);
        self.list_visible();

        // A history needs neither the apps nor the files.
        let searching = self.clips.is_none();
        if searching {
            self.refresh_files();
        }

        // The list of apps is refreshed every time; the old one serves meanwhile.
        if searching && self.loader.is_none() {
            self.loader = Loader::start(self.notify)
                .inspect_err(|e| log::error!("no app loader for spotlight: {e}"))
                .ok();
        }
        if let Some(loader) = self.loader.as_ref().filter(|_| searching) {
            loader.send(Job::Scan);
        }

        let screen_width = (screen.right - screen.left) as f32;
        let screen_height = (screen.bottom - screen.top) as f32;
        self.origin = (
            screen.left + ((screen_width - self.layout.width) / 2.0) as i32,
            screen.top + (screen_height * 0.2) as i32,
        );
        self.window.set_theme(&theme)?;
        // The history has something to show before anything is typed.
        if searching {
            self.render(gfx)?;
        } else {
            self.search(gfx)?;
        }

        if !self.open {
            self.previous = unsafe { GetForegroundWindow().0 as isize };
        }
        self.open = true;
        self.window.set_visible(true);
        anim::fade_in(&gfx.compositor, &self.window.content().cast()?, FADE)?;
        unsafe {
            if !SetForegroundWindow(self.window.hwnd()).as_bool() {
                log::warn!("spotlight did not get the focus");
            }
        }
        Ok(())
    }

    /// `restore` gives the focus back to whatever had it; not wanted when something was started.
    pub fn close(&mut self, restore: bool) {
        self.clips = None;
        if !std::mem::take(&mut self.open) {
            return;
        }
        let ours = self.has_focus();
        self.window.set_visible(false);
        if restore && ours && self.previous != 0 {
            unsafe {
                let _ = SetForegroundWindow(HWND(self.previous as *mut _));
            }
        }
        // The thread rests while the box is shut; the list stays for the next time.
        self.loader = None;
        // Pictures asked for and not yet delivered will not come.
        self.requested.clear();
    }

    fn has_focus(&self) -> bool {
        unsafe { GetForegroundWindow() == self.window.hwnd() }
    }

    fn list_visible(&mut self) {
        self.visible = (0..self.apps.len())
            .filter(|&i| {
                !self
                    .hidden
                    .iter()
                    .any(|h| h.eq_ignore_ascii_case(&self.apps[i].name))
            })
            .collect();
    }

    /// A scan finished.
    pub fn loaded(&mut self, gfx: &Gfx) -> Result<()> {
        let mut reindexed = false;
        if let Some(index) = self.scan.as_ref().and_then(files::Scan::take) {
            self.files = index;
            self.indexed = Some(Instant::now());
            self.scan = None;
            reindexed = true;
        }
        let (mut listed, mut pictured) = (false, false);
        for done in self.loader.iter().flat_map(Loader::collect) {
            match done {
                Done::Apps(apps) if apps != self.apps => {
                    self.apps = apps;
                    listed = true;
                }
                Done::Apps(_) => {}
                Done::Icon {
                    id,
                    image,
                    themed,
                    epoch,
                } => {
                    let Some(image) = image.filter(|_| epoch == self.epoch) else {
                        continue;
                    };
                    // A theme's picture is a finished icon: no tile, no extra rounding.
                    let brush = gfx.icon(
                        Pixels {
                            width: image.width,
                            height: image.height,
                            bgra: &image.pixels,
                        },
                        self.layout.icon(),
                        !themed,
                    )?;
                    self.icons.insert(id, brush);
                    pictured = true;
                }
            }
        }
        if listed {
            log::info!("spotlight: {} applications", self.apps.len());
            self.list_visible();
        }
        if self.open {
            if listed || reindexed {
                self.search(gfx)?;
            } else if pictured {
                self.render(gfx)?;
            }
        }
        Ok(())
    }

    /// Makes sure the list of files is there or on its way: not asked for, it is dropped; asked
    /// for, it is made again when it is older than a minute.
    fn refresh_files(&mut self) {
        let Some(extra) = self.file_folders.clone() else {
            self.files = files::Index::default();
            self.indexed = None;
            self.scan = None;
            return;
        };
        let fresh = self.indexed.is_some_and(|at| at.elapsed() < FILES_FRESH);
        if fresh || self.scan.is_some() {
            return;
        }
        let mut roots = files::usual_folders();
        roots.extend(
            extra
                .iter()
                .map(std::path::PathBuf::from)
                .filter(|p| p.is_dir()),
        );
        self.scan = files::Scan::start(files::distinct(roots), self.notify)
            .inspect_err(|e| log::error!("no file index for spotlight: {e}"))
            .ok();
    }

    fn search(&mut self, gfx: &Gfx) -> Result<()> {
        if let Some(rows) = &self.clips {
            self.hits = engine::clipboard_hits(&self.query, rows);
            self.selected = 0;
            return self.render(gfx);
        }
        let names: Vec<&str> = self
            .visible
            .iter()
            .map(|&i| self.apps[i].name.as_str())
            .collect();
        self.hits = engine::find(&self.query, &names, &self.files);
        self.selected = 0;
        self.render(gfx)
    }

    // ----- drawing -----

    /// Asks the loader for the picture of `id`, once per opening. `source` is what it is
    /// taken from; for a file the same, and then no theme or chosen icon applies.
    fn request_picture(&mut self, id: &str, source: String, is_app: bool) {
        if !self.requested.insert(id.to_string()) {
            return;
        }
        if let Some(loader) = &self.loader {
            loader.send(Job::Icon {
                id: id.to_string(),
                source,
                theme: self.icon_theme.clone().filter(|_| is_app),
                custom: if is_app {
                    self.custom_icons.clone()
                } else {
                    Arc::default()
                },
                dark: self.theme.dark,
                epoch: self.epoch,
            });
        }
    }

    fn render(&mut self, gfx: &Gfx) -> Result<()> {
        let scale = self.layout.scale;
        let layout = Layout::new(self.hits.len(), scale);
        self.layout = layout;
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
        // Text needs more contrast than the glass alone gives.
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

        // The line being typed, with a magnifier in front.
        let query = layout.query();
        let glass = Rect {
            width: layout.px(26.0),
            ..query
        };
        let brush = gfx.text(
            "\u{E721}",
            font(Face::Icons, 18.0),
            with_alpha(theme.text, 150),
            glass.width,
            glass.height,
            Align::Left,
        )?;
        place(&brush.cast()?, glass)?;
        let words = Rect {
            x: query.x + layout.px(34.0),
            width: query.width - layout.px(34.0),
            ..query
        };
        let (text, color) = if self.query.is_empty() {
            let hint = match &self.clips {
                Some(rows) if rows.is_empty() => "Nothing copied yet",
                Some(_) => "Clipboard History",
                None => "Spotlight Search",
            };
            (hint.to_string(), with_alpha(theme.text, 120))
        } else {
            (format!("{}|", self.query), theme.text)
        };
        let brush = gfx.text(
            &text,
            font(Face::Text, 21.0),
            color,
            words.width,
            words.height,
            Align::Left,
        )?;
        place(&brush.cast()?, words)?;

        if self.hits.is_empty() {
            return Ok(());
        }
        let hairline = gfx
            .compositor
            .CreateColorBrushWithColor(with_alpha(theme.text, 36))?;
        place(&hairline.cast()?, layout.line())?;

        // Pictures to ask for: id, where from, whether it is an app.
        let mut wanted: Vec<(String, String, bool)> = Vec::new();
        for (index, hit) in self.hits.iter().enumerate() {
            let row = layout.row(index);
            let chosen = index == self.selected;
            let (ink, quiet) = if chosen {
                (WHITE, with_alpha(WHITE, 200))
            } else {
                (theme.text, with_alpha(theme.text, 140))
            };
            if chosen {
                let fill = gfx.round_rect(row.width, row.height, layout.px(10.0), ACCENT)?;
                place(&fill.cast()?, row)?;
            }
            let inset = layout.px(12.0);
            let icon = Rect {
                x: row.x + inset,
                width: layout.px(30.0),
                ..row
            };
            // An app shows its own picture once it is there, a glyph until then.
            let app = match &hit.action {
                Action::Open(index) => self.visible.get(*index).and_then(|&i| self.apps.get(i)),
                _ => None,
            };
            // A file is known by its path, an app by its id.
            let picture_of: Option<(String, String, bool)> = match (&hit.action, app) {
                (_, Some(app)) => Some((app.id.clone(), app.target(), true)),
                (Action::OpenFile(path), _) => Some((path.clone(), path.clone(), false)),
                _ => None,
            };
            let picture = picture_of.as_ref().and_then(|(id, ..)| self.icons.get(id));
            if let Some(picture) = picture {
                let side = layout.icon();
                let square = Rect {
                    y: row.y + (row.height - side) / 2.0,
                    width: side,
                    height: side,
                    ..icon
                };
                place(&picture.cast()?, square)?;
            } else {
                let brush = gfx.text(
                    glyph(&hit.action),
                    font(Face::Icons, 18.0),
                    ink,
                    icon.width,
                    icon.height,
                    Align::Center,
                )?;
                place(&brush.cast()?, icon)?;
                if let Some((id, source, is_app)) = picture_of
                    && !self.requested.contains(&id)
                {
                    wanted.push((id, source, is_app));
                }
            }

            let title = Rect {
                x: icon.x + icon.width + layout.px(10.0),
                width: row.width - (icon.width + inset * 2.0 + layout.px(10.0)),
                ..row
            };
            let brush = gfx.text(
                &shorten(&hit.title, 44),
                font(Face::Text, 15.0),
                ink,
                title.width,
                title.height,
                Align::Left,
            )?;
            place(&brush.cast()?, title)?;
            let detail = Rect {
                width: title.width,
                ..title
            };
            let brush = gfx.text(
                &shorten(&hit.detail, MAX_DETAIL),
                font(Face::Text, 11.5),
                quiet,
                detail.width,
                detail.height,
                Align::Right,
            )?;
            place(&brush.cast()?, detail)?;
        }
        for (id, source, is_app) in wanted {
            self.request_picture(&id, source, is_app);
        }
        Ok(())
    }

    // ----- input -----

    fn choose(&mut self, gfx: &Gfx, index: usize) -> Result<()> {
        if index != self.selected && index < self.hits.len() {
            self.selected = index;
            self.render(gfx)?;
        }
        Ok(())
    }

    /// Does what the chosen hit says.
    /// `reveal` shows a file in its folder instead of opening it.
    fn run(&mut self, gfx: &Gfx, reveal: bool) -> Result<Option<Request>> {
        let Some(hit) = self.hits.get(self.selected).cloned() else {
            return Ok(None);
        };
        let _ = gfx;
        match hit.action {
            Action::Open(index) => {
                let app = self
                    .visible
                    .get(index)
                    .and_then(|&i| self.apps.get(i))
                    .cloned();
                self.close(false);
                if let Some(app) = app {
                    apps::launch(self.owner, &app.target(), "", false);
                }
                Ok(None)
            }
            Action::OpenFile(path) => {
                self.close(false);
                if reveal {
                    apps::reveal(self.owner, &path);
                } else {
                    apps::launch(self.owner, &path, "", false);
                }
                Ok(None)
            }
            Action::Copy(text) => {
                if let Err(e) = clipboard::set_text(self.window.hwnd(), &text) {
                    log::warn!("could not copy to the clipboard: {e}");
                }
                self.close(true);
                Ok(None)
            }
            Action::Run(command) => {
                // The history opens over the window it will paste into: give the focus back
                // first, so that the next opening finds it.
                self.close(command == engine::Command::ClipboardHistory);
                Ok(Some(Request::Run(command)))
            }
            Action::Paste(text) => {
                if let Err(e) = clipboard::set_text(self.window.hwnd(), &text) {
                    log::warn!("could not put the clip on the clipboard: {e}");
                    self.close(true);
                    return Ok(None);
                }
                self.close(true);
                Ok(Some(Request::Paste))
            }
        }
    }

    fn key(&mut self, gfx: &Gfx, key: VIRTUAL_KEY) -> Result<Option<Request>> {
        match key {
            VK_ESCAPE if !self.query.is_empty() => {
                self.query.clear();
                self.search(gfx)?;
            }
            VK_ESCAPE => self.close(true),
            VK_BACK => {
                if self.query.pop().is_some() {
                    self.search(gfx)?;
                }
            }
            VK_DOWN | VK_TAB if !self.hits.is_empty() => {
                self.selected = (self.selected + 1) % self.hits.len();
                self.render(gfx)?;
            }
            VK_UP if !self.hits.is_empty() => {
                self.selected = (self.selected + self.hits.len() - 1) % self.hits.len();
                self.render(gfx)?;
            }
            VK_RETURN => {
                let reveal = unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0;
                return self.run(gfx, reveal);
            }
            _ => {}
        }
        Ok(None)
    }

    pub fn handle(&mut self, gfx: &Gfx, event: SpotlightEvent) -> Result<Option<Request>> {
        if !self.open {
            return Ok(None);
        }
        match event {
            SpotlightEvent::Move(x, y) => {
                if (x, y) != self.pointer {
                    self.pointer = (x, y);
                    if let Some(index) = self.layout.row_at(x, y) {
                        self.choose(gfx, index)?;
                    }
                }
            }
            SpotlightEvent::Click(x, y) => {
                if let Some(index) = self.layout.row_at(x, y) {
                    self.choose(gfx, index)?;
                    return self.run(gfx, false);
                }
            }
            SpotlightEvent::Char(code) => {
                // Control characters arrive as key presses instead.
                if let Some(c) = char::from_u32(code).filter(|c| !c.is_control())
                    && self.query.chars().count() < MAX_QUERY
                    && !(c == ' ' && self.query.is_empty())
                {
                    self.query.push(c);
                    self.search(gfx)?;
                }
            }
            SpotlightEvent::Key(key) => return self.key(gfx, VIRTUAL_KEY(key)),
            SpotlightEvent::Deactivated => {
                // A notice from before the box was reopened does not count.
                if !self.has_focus() {
                    self.close(false);
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_grows_with_its_rows_and_with_the_scale() {
        let empty = Layout::new(0, 1.0);
        let three = Layout::new(3, 1.0);
        assert_eq!(empty.height, Layout::QUERY);
        assert_eq!(
            three.height,
            Layout::QUERY + 1.0 + 3.0 * Layout::ROW + Layout::FOOT
        );
        let doubled = Layout::new(3, 2.0);
        assert_eq!(doubled.height, three.height * 2.0);
        assert_eq!(doubled.width, three.width * 2.0);
    }

    #[test]
    fn rows_lie_below_the_line_one_after_another_inside_the_box() {
        let layout = Layout::new(engine::MAX_HITS, 1.0);
        assert_eq!(layout.row(0).y, Layout::QUERY + 1.0);
        for i in 1..engine::MAX_HITS {
            assert_eq!(layout.row(i).y, layout.row(i - 1).y + Layout::ROW);
        }
        let last = layout.row(engine::MAX_HITS - 1);
        assert_eq!(last.y + last.height + Layout::FOOT, layout.height);
        assert!(last.x + last.width <= layout.width);
    }

    #[test]
    fn a_point_finds_its_row_and_nothing_outside_them() {
        let layout = Layout::new(3, 1.0);
        let middle = layout.row(1);
        assert_eq!(layout.row_at(middle.x + 5.0, middle.y + 5.0), Some(1));
        assert_eq!(layout.row_at(middle.x + 5.0, middle.y - 1.0), Some(0));
        // The line being typed, the margin on the sides and the one under the rows.
        assert_eq!(layout.row_at(100.0, 10.0), None);
        assert_eq!(layout.row_at(1.0, middle.y + 5.0), None);
        let last = layout.row(2);
        assert_eq!(layout.row_at(100.0, last.y + last.height + 1.0), None);
        // No rows, nothing to find.
        assert_eq!(Layout::new(0, 1.0).row_at(100.0, 80.0), None);
    }

    #[test]
    fn long_text_is_cut_with_an_ellipsis() {
        assert_eq!(shorten("short", 10), "short");
        assert_eq!(shorten("exactly ten", 11), "exactly ten");
        assert_eq!(shorten("a rather long line", 8), "a rathe\u{2026}");
        assert_eq!(shorten("", 5), "");
    }
}
