//! Spotlight: a bar in the middle of the screen, as macOS Tahoe draws it, where typing finds
//! an app, does a sum, converts a unit or runs a command. Round buttons beside the empty bar
//! narrow it to apps, files or actions. Up and Down choose, Enter does it, Esc goes back.
//!
//! What to show for the typed text is decided by [`engine`]; this is the window around it.

pub mod calc;
pub mod engine;
pub mod files;
mod pages;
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
use ui::symbol::Symbol;
use ui::theme::Theme;
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionBrush, CompositionSurfaceBrush, ContainerVisual, SpriteVisual, VisualCollection,
};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};
use crate::launchpad::loader::{Done, Job, Loader};
use crate::quicklook;
use crate::scroll::Fine;
use engine::{Action, Hit, Mode};

const MAX_QUERY: usize = 60;
const FADE: Duration = Duration::from_millis(120);
/// How far one notch of the wheel moves a long list.
const ROWS_PER_NOTCH: f32 = 3.0;
/// How opaque the glass is at least: text needs more contrast than a very clear one gives.
const MIN_TINT: u8 = 175;
/// Windows leaves this one out of the messages module.
const WM_MOUSELEAVE: u32 = 0x02A3;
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
    /// The raw value of `WM_MOUSEWHEEL`; positive is away from the user.
    Wheel(i32),
    Deactivated,
    /// The pointer is on the round button of this window.
    Hover(isize),
    Leave(isize),
    Press(isize),
}

/// What Spotlight needs the application to do.
pub enum Request {
    Run(engine::Command),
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
        WM_MOUSEWHEEL => {
            let delta = (wp.0 >> 16) as u16 as i16;
            send(SpotlightEvent::Wheel(i32::from(delta)));
        }
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => send(SpotlightEvent::Deactivated),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

extern "system" fn button_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let id = hwnd.0 as isize;
    let send = |event| push(Command::Spotlight(event));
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
            send(SpotlightEvent::Hover(id));
        }
        WM_MOUSELEAVE => send(SpotlightEvent::Leave(id)),
        // A click must leave the focus with the box, which closes when it loses it.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONUP => send(SpotlightEvent::Press(id)),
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

/// Where everything lies for a number of rows, at a scale. The box grows with its rows; with
/// buttons beside it, the bar is that much shorter.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    width: f32,
    height: f32,
    scale: f32,
    rows: usize,
}

impl Layout {
    const WIDTH: f32 = 660.0;
    const PAD: f32 = 8.0;
    const FIELD: f32 = 56.0;
    const ROW: f32 = 48.0;
    /// Above and under the rows.
    const MARGIN: f32 = 6.0;
    /// Between the bar and a button, and between two buttons; a button is as high as the bar.
    const GAP: f32 = 10.0;

    fn new(rows: usize, buttons: usize, scale: f32) -> Self {
        let px = |logical: f32| (logical * scale).round();
        let list = if rows == 0 {
            0.0
        } else {
            // A hairline, and the rows with a margin above and under them.
            px(1.0) + rows as f32 * px(Self::ROW) + 2.0 * px(Self::MARGIN)
        };
        Self {
            width: px(Self::WIDTH) - buttons as f32 * (px(Self::FIELD) + px(Self::GAP)),
            height: px(Self::FIELD) + list,
            scale,
            rows,
        }
    }

    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    /// The left edge of a button beside the bar, from the left edge of the bar.
    fn button_x(&self, index: usize) -> f32 {
        self.width + self.px(Self::GAP) + index as f32 * (self.px(Self::FIELD) + self.px(Self::GAP))
    }

    /// The corners: those of a capsule, kept when the box grows.
    fn radius(&self) -> f32 {
        self.px(Self::FIELD) / 2.0
    }

    /// The side of an app's picture.
    fn icon(&self) -> f32 {
        self.px(32.0)
    }

    /// The line the text is typed on.
    fn field(&self) -> Rect {
        Rect {
            x: 0.0,
            y: 0.0,
            width: self.width,
            height: self.px(Self::FIELD),
        }
    }

    /// The hairline between the line and the rows.
    fn line(&self) -> Rect {
        Rect {
            x: self.px(20.0),
            y: self.px(Self::FIELD),
            width: self.width - 2.0 * self.px(20.0),
            height: self.px(1.0),
        }
    }

    fn row(&self, index: usize) -> Rect {
        Rect {
            x: self.px(Self::PAD),
            y: self.px(Self::FIELD)
                + self.px(1.0)
                + self.px(Self::MARGIN)
                + index as f32 * self.px(Self::ROW),
            width: self.width - 2.0 * self.px(Self::PAD),
            height: self.px(Self::ROW),
        }
    }

    fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.rows).find(|&i| self.row(i).contains(x, y))
    }
}

/// The first row to show so that `chosen` is among the `visible` ones, moving no more than
/// needed from `top`.
fn scrolled_to(top: usize, chosen: usize, visible: usize) -> usize {
    if chosen < top {
        chosen
    } else if chosen >= top + visible {
        chosen + 1 - visible
    } else {
        top
    }
}

/// `chosen`, or the row nearest to it among the `visible` ones from `top` on.
fn in_view(chosen: usize, top: usize, visible: usize) -> usize {
    chosen.clamp(top, top + visible - 1)
}

/// What follows the typed text in the bar: the rest of the chosen title and what Enter does,
/// or, when the title does not start with the text, the title itself.
fn completion(query: &str, hit: &Hit) -> String {
    // Its title holds the text already.
    if matches!(hit.action, Action::Web(_)) {
        return " \u{2014} Search the web".into();
    }
    let mut title = hit.title.chars();
    let starts = query.chars().all(|typed| {
        title
            .next()
            .is_some_and(|c| c.to_lowercase().eq(typed.to_lowercase()))
    });
    if !starts {
        return format!(" \u{2014} {}", hit.title);
    }
    let verb = match hit.action {
        Action::Open(_) | Action::OpenFile(_) | Action::OpenPage(_) | Action::Visit(_) => "Open",
        Action::Copy(_) => "Copy",
        Action::Run(_) => "Run",
        Action::Web(_) => "Search",
    };
    format!("{} \u{2014} {verb}", title.as_str())
}

fn mode_symbol(mode: Mode) -> Symbol {
    match mode {
        Mode::All => Symbol::Search,
        Mode::Apps => Symbol::Grid,
        Mode::Files => Symbol::Folder,
        Mode::Actions => Symbol::Bolt,
    }
}

/// Puts a sprite showing `brush` over `rect` into `into`.
fn place(
    gfx: &Gfx,
    into: &VisualCollection,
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
    into.InsertAtTop(&sprite)?;
    Ok(sprite)
}

/// A round button beside the bar: a glass window of its own, which never takes the focus.
struct Button {
    mode: Mode,
    window: GlassWindow,
    layers: ContainerVisual,
}

impl Button {
    fn new(gfx: &Gfx, mode: Mode) -> Result<Self> {
        let window = GlassWindow::new(gfx, w!("Lumidock.SpotlightButton"), Some(button_proc))?;
        let layers = gfx.compositor.CreateContainerVisual()?;
        window.content().Children()?.InsertAtTop(&layers)?;
        Ok(Self {
            mode,
            window,
            layers,
        })
    }

    fn id(&self) -> isize {
        self.window.hwnd().0 as isize
    }

    fn draw(&self, gfx: &Gfx, theme: &Theme, rect: RECT, scale: f32, hovered: bool) -> Result<()> {
        let side = (rect.right - rect.left) as f32;
        self.window.set_window(rect)?;
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width: side,
                height: side,
            },
            side / 2.0,
        )?;
        let whole = Rect {
            x: 0.0,
            y: 0.0,
            width: side,
            height: side,
        };
        let children = self.layers.Children()?;
        children.RemoveAll()?;
        if hovered {
            let fill = gfx.dot(side, with_alpha(theme.text, 32))?;
            place(gfx, &children, &fill.cast()?, whole)?;
        }
        let symbol = gfx.symbol(
            mode_symbol(self.mode),
            (21.0 * scale).round(),
            with_alpha(theme.text, 210),
            side,
            side,
        )?;
        place(gfx, &children, &symbol.cast()?, whole)?;
        Ok(())
    }
}

fn with_alpha(color: Color, alpha: u8) -> Color {
    Color { A: alpha, ..color }
}

/// The symbol for what a hit does.
fn glyph(action: &Action) -> Symbol {
    use engine::Command as Do;
    match action {
        Action::Open(_) => Symbol::Grid,
        Action::OpenFile(_) => Symbol::Document,
        Action::OpenPage(_) => Symbol::Gear,
        Action::Web(_) | Action::Visit(_) => Symbol::Globe,
        Action::Copy(_) => Symbol::Copy,
        Action::Run(command) => match command {
            Do::Session(session::Action::Lock) => Symbol::Lock,
            Do::Session(session::Action::Sleep) => Symbol::Moon,
            Do::Session(session::Action::SignOut) => Symbol::SignOut,
            Do::Session(session::Action::Restart) => Symbol::Restart,
            Do::Session(session::Action::ShutDown) => Symbol::Power,
            Do::EmptyTrash => Symbol::Trash,
            Do::WindowsSettings | Do::Settings => Symbol::Gear,
            Do::Launchpad => Symbol::Grid,
            Do::Quit => Symbol::Close,
        },
    }
}

pub struct Spotlight {
    window: GlassWindow,
    layers: ContainerVisual,
    /// Apps, files and actions, in the order of Ctrl+1 to Ctrl+3.
    buttons: Vec<Button>,
    /// The button under the pointer.
    hovered: Option<isize>,
    mode: Mode,
    loader: Option<Loader>,
    apps: Vec<App>,
    /// Indices into `apps` of the ones that may be found (those not hidden).
    visible: Vec<usize>,
    hidden: Vec<String>,
    query: String,
    hits: Vec<Hit>,
    /// The hit Enter acts on, if any.
    selected: Option<usize>,
    /// The first hit shown, when there are more than rows.
    top: usize,
    /// Wheel movement not yet worth a row: a touchpad sends it in small pieces.
    wheel: Fine,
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
    /// Where the pointer last was, so that a window that moves under it is not taken for
    /// the pointer moving.
    pointer: (f32, f32),
    /// `None` when files are not to be found; else the folders searched besides the usual.
    file_folders: Option<Vec<String>>,
    /// The address that searches the web; empty when that is not offered.
    web_search: String,
    /// A Quick Look of the chosen file is up (Ctrl+Y); it follows the choice.
    looking: bool,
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
        let layers = gfx.compositor.CreateContainerVisual()?;
        window.content().Children()?.InsertAtTop(&layers)?;
        let buttons = [Mode::Apps, Mode::Files, Mode::Actions]
            .into_iter()
            .map(|mode| Button::new(gfx, mode))
            .collect::<Result<_>>()?;
        Ok(Self {
            window,
            layers,
            buttons,
            hovered: None,
            mode: Mode::All,
            loader: None,
            apps: Vec::new(),
            visible: Vec::new(),
            hidden: Vec::new(),
            query: String::new(),
            hits: Vec::new(),
            selected: None,
            top: 0,
            wheel: Fine::default(),
            layout: Layout::new(0, 0, 1.0),
            icons: HashMap::new(),
            requested: HashSet::new(),
            icon_theme: None,
            custom_icons: Arc::default(),
            epoch: 0,
            origin: (0, 0),
            theme,
            pointer: (-1.0, -1.0),
            file_folders: None,
            web_search: String::new(),
            looking: false,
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

    /// Says with which address the web is searched (see [`engine::web_url`]).
    pub fn search_web_with(&mut self, template: &str) {
        self.web_search = template.to_string();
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
        self.selected = None;
        self.top = 0;
        self.mode = Mode::All;
        self.hovered = None;
        self.pointer = (-1.0, -1.0);
        self.layout = Layout::new(0, 0, scale);
        self.list_visible();

        self.refresh_files();

        // The list of apps is refreshed every time; the old one serves meanwhile.
        if self.loader.is_none() {
            self.loader = Loader::start(self.notify)
                .inspect_err(|e| log::error!("no app loader for spotlight: {e}"))
                .ok();
        }
        if let Some(loader) = &self.loader {
            loader.send(Job::Scan);
        }

        let screen_width = (screen.right - screen.left) as f32;
        let screen_height = (screen.bottom - screen.top) as f32;
        // The left edge stays put, whether the buttons are there or the bar has their room.
        let full = Layout::new(0, 0, scale).width;
        self.origin = (
            screen.left + ((screen_width - full) / 2.0) as i32,
            screen.top + (screen_height * 0.2) as i32,
        );
        let mut glass = theme;
        glass.tint.A = glass.tint.A.max(MIN_TINT);
        self.window.set_theme(&glass)?;
        for button in &self.buttons {
            button.window.set_theme(&glass)?;
        }
        self.render(gfx)?;

        if !self.open {
            self.previous = unsafe { GetForegroundWindow().0 as isize };
        }
        self.open = true;
        self.window.set_visible(true);
        anim::fade_in(&gfx.compositor, &self.window.content().cast()?, FADE)?;
        // They show only once the box counts as open.
        self.render_buttons(gfx)?;
        for button in &self.buttons {
            anim::fade_in(&gfx.compositor, &button.window.content().cast()?, FADE)?;
        }
        unsafe {
            if !SetForegroundWindow(self.window.hwnd()).as_bool() {
                log::warn!("spotlight did not get the focus");
            }
        }
        Ok(())
    }

    /// `restore` gives the focus back to whatever had it; not wanted when something was started.
    pub fn close(&mut self, restore: bool) {
        self.stop_looking();
        if !std::mem::take(&mut self.open) {
            return;
        }
        let ours = self.has_focus();
        self.window.set_visible(false);
        for button in &self.buttons {
            button.window.set_visible(false);
        }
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
        let names: Vec<&str> = self
            .visible
            .iter()
            .map(|&i| self.apps[i].name.as_str())
            .collect();
        let web = engine::web_url(&self.web_search, "").is_some();
        self.hits = engine::search(self.mode, &self.query, &names, &self.files, web);
        let preselect = !self.hits.is_empty() && engine::preselects(self.mode, &self.query);
        self.selected = preselect.then_some(0);
        self.top = 0;
        self.sync_look();
        self.render(gfx)
    }

    // ----- a look at the chosen file -----

    /// The path of the chosen hit, if it is a file.
    fn chosen_file(&self) -> Option<String> {
        match &self.hits.get(self.selected?)?.action {
            Action::OpenFile(path) => Some(path.clone()),
            _ => None,
        }
    }

    /// While a look is up it shows what is chosen; with a choice that is not a file, it ends.
    fn sync_look(&mut self) {
        if !self.looking {
            return;
        }
        match self.chosen_file() {
            Some(path) => push(Command::QuickLook(quicklook::Request::Show(path))),
            None => self.stop_looking(),
        }
    }

    fn stop_looking(&mut self) {
        if std::mem::take(&mut self.looking) {
            push(Command::QuickLook(quicklook::Request::Hide));
        }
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

    /// The buttons there are; without file search, none for files.
    fn offered(&self) -> impl Iterator<Item = &Button> {
        self.buttons
            .iter()
            .filter(|b| b.mode != Mode::Files || self.file_folders.is_some())
    }

    /// How many buttons stand beside the bar: only beside the empty one.
    fn buttons_shown(&self) -> usize {
        if self.mode != Mode::All || !self.query.is_empty() {
            return 0;
        }
        self.offered().count()
    }

    /// Where the picture of a hit comes from: id, source, whether it is an app. A file is
    /// known by its path, an app by its id.
    fn picture_of(&self, hit: &Hit) -> Option<(String, String, bool)> {
        match &hit.action {
            Action::Open(index) => {
                let app = self.visible.get(*index).and_then(|&i| self.apps.get(i))?;
                Some((app.id.clone(), app.target(), true))
            }
            Action::OpenFile(path) => Some((path.clone(), path.clone(), false)),
            _ => None,
        }
    }

    /// The picture of a hit, a square at `area`; a glyph until it is there, and for what has
    /// none. Notes in `wanted` a picture still to be asked for.
    fn draw_picture(
        &self,
        gfx: &Gfx,
        into: &VisualCollection,
        hit: &Hit,
        area: Rect,
        ink: Color,
        wanted: &mut Vec<(String, String, bool)>,
    ) -> Result<()> {
        let picture_of = self.picture_of(hit);
        if let Some(picture) = picture_of.as_ref().and_then(|(id, ..)| self.icons.get(id)) {
            place(gfx, into, &picture.cast()?, area)?;
            return Ok(());
        }
        // A tile behind the glyph, so that it stands among the pictures as one of them.
        let side = area.width;
        let tile = gfx.round_rect(side, side, side * 0.25, with_alpha(ink, 30))?;
        place(gfx, into, &tile.cast()?, area)?;
        let glyph = gfx.symbol(glyph(&hit.action), (side * 0.55).round(), ink, side, side)?;
        place(gfx, into, &glyph.cast()?, area)?;
        if let Some((id, source, is_app)) = picture_of
            && !self.requested.contains(&id)
        {
            wanted.push((id, source, is_app));
        }
        Ok(())
    }

    fn render(&mut self, gfx: &Gfx) -> Result<()> {
        let scale = self.layout.scale;
        let rows = self.hits.len().min(engine::MAX_HITS);
        let layout = Layout::new(rows, self.buttons_shown(), scale);
        self.layout = layout;
        self.top = self.top.min(self.hits.len() - rows);

        self.window.set_window(RECT {
            left: self.origin.0,
            top: self.origin.1,
            right: self.origin.0 + layout.width as i32,
            bottom: self.origin.1 + layout.height as i32,
        })?;
        self.window.set_glass(
            Area {
                x: 0.0,
                y: 0.0,
                width: layout.width,
                height: layout.height,
            },
            layout.radius(),
        )?;
        self.render_buttons(gfx)?;

        let children = self.layers.Children()?;
        children.RemoveAll()?;
        let mut wanted = Vec::new();
        self.render_field(gfx, &children, &mut wanted)?;
        self.render_rows(gfx, &children, &mut wanted)?;
        for (id, source, is_app) in wanted {
            self.request_picture(&id, source, is_app);
        }
        Ok(())
    }

    fn font(&self, size: f32) -> Font {
        Font {
            face: Face::Text,
            px: size * self.layout.scale,
            bold: false,
        }
    }

    /// The line being typed: a magnifier (or the kind searched), the text, a cursor, what
    /// the text leads to, and at the end the picture of that.
    fn render_field(
        &self,
        gfx: &Gfx,
        children: &VisualCollection,
        wanted: &mut Vec<(String, String, bool)>,
    ) -> Result<()> {
        let layout = self.layout;
        let theme = self.theme;
        let chosen = self.selected.and_then(|i| self.hits.get(i));
        let field = layout.field();
        let magnifier = Rect {
            x: layout.px(18.0),
            width: layout.px(24.0),
            ..field
        };
        let brush = gfx.symbol(
            mode_symbol(self.mode),
            layout.px(21.0),
            with_alpha(theme.text, 160),
            magnifier.width,
            magnifier.height,
        )?;
        place(gfx, children, &brush.cast()?, magnifier)?;

        let start = magnifier.x + magnifier.width + layout.px(10.0);
        let end = layout.px(if chosen.is_some() { 62.0 } else { 18.0 });
        let room = layout.width - start - end;
        let large = self.font(22.0);
        // Text longer than the bar shows its end, where the cursor is.
        let mut typed = self.query.as_str();
        let mut typed_width = gfx.text_width(typed, large)?.ceil();
        while typed_width > room && !typed.is_empty() {
            let mut rest = typed.chars();
            rest.next();
            typed = rest.as_str();
            typed_width = gfx.text_width(typed, large)?.ceil();
        }
        if !typed.is_empty() {
            let words = Rect {
                x: start,
                width: typed_width + layout.px(2.0),
                ..field
            };
            let brush = gfx.text(
                typed,
                large,
                theme.text,
                words.width,
                words.height,
                Align::Left,
            )?;
            place(gfx, children, &brush.cast()?, words)?;
        }
        let cursor = Rect {
            x: start + typed_width,
            y: ((field.height - layout.px(26.0)) / 2.0).round(),
            width: layout.px(2.0),
            height: layout.px(26.0),
        };
        // With nothing typed, the name of what is searched or of the button pointed at.
        let after = if self.query.is_empty() {
            let pointed = self
                .offered()
                .enumerate()
                .find(|(_, b)| Some(b.id()) == self.hovered);
            match pointed {
                Some((n, button)) => format!("{}   Ctrl+{}", button.mode.name(), n + 1),
                None => self.mode.name().to_string(),
            }
        } else {
            chosen.map_or_else(String::new, |hit| completion(&self.query, hit))
        };
        // What completes the typed text follows it directly; the name shown in an empty bar
        // stands clear of the cursor.
        let x = if self.query.is_empty() {
            cursor.x + cursor.width + layout.px(1.0)
        } else {
            cursor.x
        };
        let hint = Rect {
            x,
            width: start + room - x,
            ..field
        };
        if !after.is_empty() && hint.width >= layout.px(24.0) {
            let brush = gfx.text(
                &after,
                large,
                with_alpha(theme.text, 110),
                hint.width,
                hint.height,
                Align::Left,
            )?;
            place(gfx, children, &brush.cast()?, hint)?;
        }
        let accent = gfx.compositor.CreateColorBrushWithColor(ACCENT)?;
        let caret = place(gfx, children, &accent.cast()?, cursor)?;
        anim::blink(&gfx.compositor, &caret.cast()?)?;
        if let Some(hit) = chosen {
            let side = layout.px(30.0);
            let picture = Rect {
                x: layout.width - layout.px(18.0) - side,
                y: ((field.height - side) / 2.0).round(),
                width: side,
                height: side,
            };
            self.draw_picture(gfx, children, hit, picture, theme.text, wanted)?;
        }
        Ok(())
    }

    /// The rows under the line, each with a picture, a name and where it is from.
    fn render_rows(
        &self,
        gfx: &Gfx,
        children: &VisualCollection,
        wanted: &mut Vec<(String, String, bool)>,
    ) -> Result<()> {
        let layout = self.layout;
        let theme = self.theme;
        let rows = layout.rows;
        if rows == 0 {
            return Ok(());
        }
        let hairline = gfx
            .compositor
            .CreateColorBrushWithColor(with_alpha(theme.text, 30))?;
        place(gfx, children, &hairline.cast()?, layout.line())?;

        for (position, hit) in self.hits.iter().skip(self.top).take(rows).enumerate() {
            let row = layout.row(position);
            let chosen = Some(self.top + position) == self.selected;
            let (ink, quiet) = if chosen {
                (WHITE, with_alpha(WHITE, 205))
            } else {
                (theme.text, with_alpha(theme.text, 135))
            };
            if chosen {
                let fill = gfx.round_rect(row.width, row.height, layout.px(14.0), ACCENT)?;
                place(gfx, children, &fill.cast()?, row)?;
            }
            let side = layout.icon();
            let icon = Rect {
                x: row.x + layout.px(10.0),
                y: row.y + ((row.height - side) / 2.0).round(),
                width: side,
                height: side,
            };
            self.draw_picture(gfx, children, hit, icon, ink, wanted)?;

            let x = icon.x + icon.width + layout.px(12.0);
            let title = Rect {
                x,
                y: row.y + layout.px(6.0),
                width: row.x + row.width - x - layout.px(14.0),
                height: layout.px(20.0),
            };
            let detail = Rect {
                y: row.y + layout.px(26.0),
                height: layout.px(16.0),
                ..title
            };
            for (text, size, color, area) in [
                (&hit.title, 14.5, ink, title),
                (&hit.detail, 11.5, quiet, detail),
            ] {
                if text.is_empty() {
                    continue;
                }
                let brush = gfx.text(
                    text,
                    self.font(size),
                    color,
                    area.width,
                    area.height,
                    Align::Left,
                )?;
                place(gfx, children, &brush.cast()?, area)?;
            }
        }

        // A thin bar at the side says there is more than is shown.
        if self.hits.len() > rows {
            let track = rows as f32 * layout.px(Layout::ROW) - layout.px(10.0);
            let total = self.hits.len() as f32;
            let length = (track * rows as f32 / total).max(layout.px(24.0)).round();
            let along = (track - length) * self.top as f32 / (total - rows as f32);
            let thumb = Rect {
                x: layout.width - layout.px(8.0),
                y: layout.row(0).y + along,
                width: layout.px(3.0),
                height: length,
            };
            let brush = gfx.round_rect(
                thumb.width,
                thumb.height,
                thumb.width / 2.0,
                with_alpha(theme.text, 60),
            )?;
            place(gfx, children, &brush.cast()?, thumb)?;
        }
        Ok(())
    }

    fn render_buttons(&self, gfx: &Gfx) -> Result<()> {
        let layout = self.layout;
        let side = layout.px(Layout::FIELD) as i32;
        let mut shown = Vec::new();
        if self.open && self.buttons_shown() > 0 {
            for (n, button) in self.offered().enumerate() {
                let left = self.origin.0 + layout.button_x(n) as i32;
                let rect = RECT {
                    left,
                    top: self.origin.1,
                    right: left + side,
                    bottom: self.origin.1 + side,
                };
                let hovered = Some(button.id()) == self.hovered;
                button.draw(gfx, &self.theme, rect, layout.scale, hovered)?;
                button.window.set_visible(true);
                shown.push(button.id());
            }
        }
        for button in &self.buttons {
            if !shown.contains(&button.id()) {
                button.window.set_visible(false);
            }
        }
        Ok(())
    }

    // ----- input -----

    fn choose(&mut self, gfx: &Gfx, index: usize) -> Result<()> {
        if Some(index) != self.selected && index < self.hits.len() {
            self.selected = Some(index);
            self.top = scrolled_to(self.top, index, engine::MAX_HITS);
            self.sync_look();
            self.render(gfx)?;
        }
        Ok(())
    }

    /// Moves a long list by `rows`, down when positive. The choice stays in sight: Enter
    /// must never act on a row that has been scrolled away.
    fn scroll(&mut self, gfx: &Gfx, rows: isize) -> Result<()> {
        let most = self.hits.len().saturating_sub(engine::MAX_HITS);
        let top = self.top.saturating_add_signed(rows).min(most);
        if top != self.top {
            self.top = top;
            self.selected = self
                .selected
                .map(|chosen| in_view(chosen, top, engine::MAX_HITS));
            self.sync_look();
            self.render(gfx)?;
        }
        Ok(())
    }

    /// Chooses the next hit (`step` 1) or the one before (-1), round the ends.
    fn step(&mut self, gfx: &Gfx, step: isize) -> Result<()> {
        let count = self.hits.len() as isize;
        if count == 0 {
            return Ok(());
        }
        let from = match self.selected {
            Some(selected) => selected as isize,
            // With nothing chosen, Down takes the first and Up the last.
            None if step > 0 => -1,
            None => 0,
        };
        self.choose(gfx, (from + step).rem_euclid(count) as usize)
    }

    /// Narrows the search to one kind, or widens it to all; the typed text goes.
    fn enter(&mut self, gfx: &Gfx, mode: Mode) -> Result<()> {
        self.stop_looking();
        self.mode = mode;
        self.hovered = None;
        self.query.clear();
        self.search(gfx)
    }

    /// Does what the chosen hit says.
    /// `reveal` shows a file in its folder instead of opening it.
    fn run(&mut self, gfx: &Gfx, reveal: bool) -> Result<Option<Request>> {
        let Some(hit) = self.selected.and_then(|i| self.hits.get(i)).cloned() else {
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
            Action::OpenPage(page) => {
                self.close(false);
                apps::launch(self.owner, &format!("ms-settings:{page}"), "", false);
                Ok(None)
            }
            Action::Web(query) => {
                self.close(false);
                if let Some(url) = engine::web_url(&self.web_search, &query) {
                    apps::launch(self.owner, &url, "", false);
                }
                Ok(None)
            }
            Action::Visit(url) => {
                self.close(false);
                apps::launch(self.owner, &url, "", false);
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
                self.close(false);
                Ok(Some(Request::Run(command)))
            }
        }
    }

    fn key(&mut self, gfx: &Gfx, key: VIRTUAL_KEY) -> Result<Option<Request>> {
        match key {
            // The first Esc ends a Quick Look.
            VK_ESCAPE if self.looking => self.stop_looking(),
            // Ctrl+Y: a look at the chosen file (Space is for typing).
            VK_Y if unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0 => {
                if self.looking {
                    self.stop_looking();
                } else if self.chosen_file().is_some() {
                    self.looking = true;
                    self.sync_look();
                }
            }
            VK_ESCAPE if !self.query.is_empty() => {
                self.query.clear();
                self.search(gfx)?;
            }
            VK_ESCAPE if self.mode != Mode::All => self.enter(gfx, Mode::All)?,
            VK_ESCAPE => self.close(true),
            VK_BACK => {
                if self.query.pop().is_some() {
                    self.search(gfx)?;
                } else if self.mode != Mode::All {
                    self.enter(gfx, Mode::All)?;
                }
            }
            // Ctrl+1 to Ctrl+3: the same as the buttons.
            VIRTUAL_KEY(code)
                if (VK_1.0..=VK_3.0).contains(&code)
                    && unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0 =>
            {
                let wanted = self.offered().nth(usize::from(code - VK_1.0));
                if let Some(mode) = wanted.map(|b| b.mode) {
                    self.enter(gfx, mode)?;
                }
            }
            VK_DOWN | VK_TAB => self.step(gfx, 1)?,
            VK_UP => self.step(gfx, -1)?,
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
                    if let Some(row) = self.layout.row_at(x, y) {
                        self.choose(gfx, self.top + row)?;
                    }
                }
            }
            SpotlightEvent::Click(x, y) => {
                if let Some(row) = self.layout.row_at(x, y) {
                    self.choose(gfx, self.top + row)?;
                    return self.run(gfx, false);
                }
            }
            SpotlightEvent::Wheel(delta) => {
                if let Some(notches) = self.wheel.take(delta) {
                    self.scroll(gfx, -(notches * ROWS_PER_NOTCH).round() as isize)?;
                }
            }
            SpotlightEvent::Hover(id) => {
                if self.hovered != Some(id) {
                    self.hovered = Some(id);
                    self.render(gfx)?;
                }
            }
            SpotlightEvent::Leave(id) => {
                if self.hovered == Some(id) {
                    self.hovered = None;
                    self.render(gfx)?;
                }
            }
            SpotlightEvent::Press(id) => {
                let wanted = self.offered().find(|b| b.id() == id).map(|b| b.mode);
                if let Some(mode) = wanted {
                    self.enter(gfx, mode)?;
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
        let empty = Layout::new(0, 0, 1.0);
        let three = Layout::new(3, 0, 1.0);
        assert_eq!(empty.height, Layout::FIELD);
        assert_eq!(
            three.height,
            Layout::FIELD + 1.0 + 3.0 * Layout::ROW + 2.0 * Layout::MARGIN
        );
        let doubled = Layout::new(3, 0, 2.0);
        assert_eq!(doubled.height, three.height * 2.0);
        assert_eq!(doubled.width, three.width * 2.0);
    }

    #[test]
    fn the_bar_and_its_buttons_take_the_width_of_the_box() {
        for scale in [1.0, 1.25, 1.5] {
            let full = Layout::new(0, 0, scale);
            let bar = Layout::new(0, 3, scale);
            assert!(bar.button_x(0) > bar.width);
            assert_eq!(bar.button_x(2) + bar.px(Layout::FIELD), full.width);
        }
    }

    #[test]
    fn rows_lie_below_the_line_one_after_another_inside_the_box() {
        let layout = Layout::new(engine::MAX_HITS, 0, 1.0);
        assert_eq!(layout.row(0).y, Layout::FIELD + 1.0 + Layout::MARGIN);
        for i in 1..engine::MAX_HITS {
            assert_eq!(layout.row(i).y, layout.row(i - 1).y + Layout::ROW);
        }
        let last = layout.row(engine::MAX_HITS - 1);
        assert_eq!(last.y + last.height + Layout::MARGIN, layout.height);
        assert!(last.x + last.width <= layout.width);
    }

    #[test]
    fn a_point_finds_its_row_and_nothing_outside_them() {
        let layout = Layout::new(3, 0, 1.0);
        let middle = layout.row(1);
        assert_eq!(layout.row_at(middle.x + 5.0, middle.y + 5.0), Some(1));
        assert_eq!(layout.row_at(middle.x + 5.0, middle.y - 1.0), Some(0));
        // The line being typed, the margin on the sides and the one under the rows.
        assert_eq!(layout.row_at(100.0, layout.row(0).y - 1.0), None);
        assert_eq!(layout.row_at(100.0, 10.0), None);
        assert_eq!(layout.row_at(1.0, middle.y + 5.0), None);
        let last = layout.row(2);
        assert_eq!(layout.row_at(100.0, last.y + last.height + 1.0), None);
        // No rows, nothing to find.
        assert_eq!(Layout::new(0, 0, 1.0).row_at(100.0, 80.0), None);
    }

    #[test]
    fn the_list_moves_only_as_far_as_the_choice_needs() {
        assert_eq!(scrolled_to(0, 7, 8), 0);
        assert_eq!(scrolled_to(0, 8, 8), 1);
        assert_eq!(scrolled_to(5, 6, 8), 5);
        assert_eq!(scrolled_to(5, 2, 8), 2);
        // Round from the first to the last.
        assert_eq!(scrolled_to(0, 29, 8), 22);
    }

    #[test]
    fn a_choice_scrolled_away_moves_to_the_nearest_row_in_sight() {
        assert_eq!(in_view(0, 2, 8), 2);
        assert_eq!(in_view(5, 2, 8), 5);
        assert_eq!(in_view(11, 2, 8), 9);
    }

    #[test]
    fn the_bar_completes_the_chosen_title() {
        let hit = |title: &str, action| Hit {
            title: title.into(),
            detail: String::new(),
            action,
        };
        let app = hit("Calculator", Action::Open(0));
        assert_eq!(completion("ca", &app), "lculator \u{2014} Open");
        assert_eq!(completion("calculator", &app), " \u{2014} Open");
        // Found by something else than its start.
        assert_eq!(completion("lat", &app), " \u{2014} Calculator");
        assert_eq!(completion("calculators", &app), " \u{2014} Calculator");
        let sum = hit("4", Action::Copy("4".into()));
        assert_eq!(completion("2+2", &sum), " \u{2014} 4");
    }
}
