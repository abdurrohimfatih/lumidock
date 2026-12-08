//! The dock: one full-width window along the bottom of the primary screen. Only the part
//! it currently occupies takes the mouse (see [`GlassWindow::set_clickable`]).

mod docks;
mod droptarget;
pub(crate) mod jump;
mod layout;
mod model;
mod pile;
mod preview;
mod view;
mod visibility;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::config::{self, AutoHide, FolderClick};
use common::custom_icons::{self, CustomIcons};
use common::dock_file::{self, AppPin, DockFile, Pin, StackSort, StackView};
use shell::appbar::{Edge, Strip};
use shell::appmenu;
use shell::apps::{self, APPS_FOLDER, RECYCLE_BIN};
use shell::downloads;
use shell::icon_theme::IconTheme;
use shell::monitors;
use shell::peek::Peek;
use shell::recycle;
use shell::tasks::{self, Foreground, Passing, Scanner, WindowInfo};
use shell::zorder::Raiser;

/// Stands for the picture drawn for lumidock's own Settings window.
const SETTINGS_ICON: &str = "lumidock:settings";
use system::Notify;
use ui::gfx::{Face, Font, Gfx, Pixels};
use ui::glass::{Area, GlassWindow};
use ui::mask;
use ui::theme::Theme;
use ui::warp::Frame;
use windows::UI::Color;
use windows::UI::Composition::{CompositionSurfaceBrush, ContainerVisual, SpriteVisual};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, HDROP,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};
use windows_numerics::{Vector2, Vector3};

use crate::app::{Command, push};
use crate::popup::{Anchor, Menu};
pub use docks::Docks;
use layout::{Layout, Metrics};
use model::{Item, Key, Kind};
pub use preview::PreviewEvent;

use crate::genie;
use preview::{Aim, Choice, Preview, Under};
use view::{GLIDE, Glides, View};
use visibility::Presence;

/// Where a dock stands.
pub struct Seat {
    pub monitor: monitors::Monitor,
    /// Counting from 0 (the primary monitor's dock).
    pub slot: usize,
}

/// Controller timer IDs the dock owns.
pub const TIMER_SETTLE: usize = 10;
pub const TIMER_LAUNCH: usize = 11;
pub const TIMER_TRACK: usize = 12;
pub const TIMER_NAMES: usize = 13;
pub const TIMER_PREVIEW: usize = 14;
pub const TIMER_PREVIEW_HIDE: usize = 15;
pub const TIMER_PEEK: usize = 16;
pub const TIMER_PEEK_CHECK: usize = 17;
/// The timers of the dock on monitor number `n` (the slot) are these plus `n * TIMER_STRIDE`;
/// every other timer of the controller is below it.
/// Posted to the controller when a folder's pile of pictures has been made.
pub const WM_APP_FOLDER_PILE: u32 = WM_APP + 13;
/// The number of downloads in the Downloads folder changed.
pub const WM_APP_DOWNLOADS: u32 = WM_APP + 16;

pub const TIMER_STRIDE: usize = 100;
const PEEK_CHECK_MS: u32 = 400;
/// How long a preview outlives the pointer leaving it.
const PREVIEW_GRACE_MS: u32 = 450;
/// How long the pointer must rest on another icon before its preview takes over.
const PREVIEW_SWITCH_MS: u32 = 180;

const SETTLE_MS: u32 = 240;
/// How long a window must cover the screen before the dock goes away for it: a window being
/// maximized covers it for a moment, and the dock must not flicker out and back.
const FULLSCREEN_WAIT: Duration = Duration::from_millis(200);
const LAUNCH_POLL_MS: u32 = 400;
/// An app that shows no window within this time stops bouncing.
const LAUNCH_PATIENCE: Duration = Duration::from_secs(8);
/// How long an app that asks for attention hops: a few hops, then the dot stays.
const ATTENTION_HOPS: Duration = Duration::from_millis(3300);
const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Debug, Clone, PartialEq)]
pub enum DockEvent {
    Move(f32, f32),
    Leave,
    Down(f32, f32),
    Up(f32, f32),
    CaptureLost,
    Menu(f32, f32),
    /// Middle click.
    NewInstance(f32, f32),
    Drop(Vec<String>, f32, f32),
    /// Files are being dragged over the dock from another program: the paths, and where.
    FileEnter(Vec<String>, f32, f32),
    FileOver(f32, f32),
    /// The drag went away without dropping.
    FileLeave,
}

fn point_of(lp: LPARAM) -> (f32, f32) {
    // Signed: coordinates go negative during capture.
    let x = (lp.0 & 0xFFFF) as u16 as i16;
    let y = ((lp.0 >> 16) & 0xFFFF) as u16 as i16;
    (f32::from(x), f32::from(y))
}

fn dropped_files(drop: HDROP) -> DockEvent {
    let mut at = POINT::default();
    let mut paths = Vec::new();
    unsafe {
        let _ = DragQueryPoint(drop, &mut at);
        for index in 0..DragQueryFileW(drop, u32::MAX, None) {
            let mut buffer = [0u16; 1024];
            let length = DragQueryFileW(drop, index, Some(&mut buffer));
            paths.push(String::from_utf16_lossy(&buffer[..length as usize]));
        }
        DragFinish(drop);
    }
    DockEvent::Drop(paths, at.x as f32, at.y as f32)
}

/// Splits a controller timer ID into the slot of the dock it belongs to and its `TIMER_*`;
/// `None` for the timers of everything else.
pub fn dock_timer(id: usize) -> Option<(usize, usize)> {
    let base = id % TIMER_STRIDE;
    (TIMER_SETTLE..=TIMER_PEEK_CHECK)
        .contains(&base)
        .then_some((id / TIMER_STRIDE, base))
}

extern "system" fn dock_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let send = |event| push(Command::Dock(hwnd.0 as isize, event));
    let (x, y) = point_of(lp);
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
            send(DockEvent::Move(x, y));
        }
        WM_MOUSELEAVE => send(DockEvent::Leave),
        WM_LBUTTONDOWN => {
            unsafe {
                SetCapture(hwnd);
            }
            send(DockEvent::Down(x, y));
        }
        WM_LBUTTONUP => {
            // Queued before releasing, which reports "capture lost" synchronously.
            send(DockEvent::Up(x, y));
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        WM_CAPTURECHANGED => send(DockEvent::CaptureLost),
        WM_RBUTTONUP => send(DockEvent::Menu(x, y)),
        WM_MBUTTONUP => send(DockEvent::NewInstance(x, y)),
        WM_DROPFILES => send(dropped_files(HDROP(wp.0 as *mut _))),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

/// What can be pinned: a program, a shortcut or a folder.
fn pinnable(path: &String) -> bool {
    is_program(path) || std::path::Path::new(path).is_dir()
}

fn is_program(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".exe") || lower.ends_with(".lnk")
}

fn exists(path: &str) -> bool {
    std::path::Path::new(path).exists()
}

fn pin_for_path(path: &str) -> Option<Pin> {
    if std::path::Path::new(path).is_dir() {
        let name = apps::item_name(path).unwrap_or_else(|| apps::file_stem(path));
        return Some(Pin::Folder {
            name,
            path: path.to_string(),
            sort: StackSort::default(),
            view: StackView::default(),
        });
    }
    if !is_program(path) {
        return None;
    }
    let exe = if path.to_ascii_lowercase().ends_with(".lnk") {
        apps::shortcut_target(path).unwrap_or_default()
    } else {
        path.to_string()
    };
    Some(Pin::App(AppPin {
        name: apps::file_stem(path),
        target: path.to_string(),
        exe,
        ..Default::default()
    }))
}

/// What a pin made from a running app launches: the installed app if Windows knows it.
fn target_of(window: &WindowInfo) -> String {
    match &window.aumid {
        Some(aumid) if apps::is_installed_app(aumid) => format!("{APPS_FOLDER}{aumid}"),
        _ => window.exe.clone(),
    }
}

fn running_name(window: &WindowInfo) -> String {
    let installed = window
        .aumid
        .as_ref()
        .and_then(|id| apps::item_name(&format!("{APPS_FOLDER}{id}")));
    installed
        .or_else(|| apps::file_description(&window.exe))
        .unwrap_or_else(|| {
            if window.exe.is_empty() {
                window.title.clone()
            } else {
                apps::file_stem(&window.exe)
            }
        })
}

/// Window titles can be very long.
fn shorten(text: &str) -> String {
    if text.chars().count() <= 60 {
        return text.to_string();
    }
    text.chars().take(59).chain(['…']).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Action {
    Activate(isize),
    NewInstance,
    /// Start the app again with these arguments: a browser's private window.
    Task(&'static str),
    Elevated,
    /// An entry of the menu Windows gives the app in the Start menu (by its place in the list).
    Verb(usize),
    Keep,
    Remove,
    Reveal,
    ChangeIcon,
    ResetIcon,
    CloseAll,
    /// Minimize every window of the app.
    Hide,
    /// Minimize every window of every other app.
    HideOthers,
    Open,
    /// A folder's stack, whatever a click on it does.
    ShowStack,
    /// A folder in Explorer, whatever a click on it does.
    OpenFolder,
    /// How the stack of a folder is ordered, and then shown.
    StackSort(StackSort),
    /// How the stack of a folder is laid out, and then shown.
    StackView(StackView),
    EmptyTrash,
    AddSeparator,
    EditConfig,
    EditPins,
    Quit,
}

/// The app whose Start menu entries the menu shows, and the verbs of those entries in order.
struct Native {
    id: String,
    verbs: Vec<String>,
}

/// A menu the dock wants shown.
pub struct Request {
    pub menu: Menu<()>,
    pub anchor: Anchor,
}

/// What the open menu's choices mean.
struct Pending {
    actions: Menu<Action>,
    /// What Windows offered for the app, to carry out the entry chosen.
    native: Option<Native>,
    /// The item it was opened on.
    key: Option<Key>,
    x: f32,
}

/// What the dock knows of files being dragged over it.
struct FileDrag {
    /// Every one can be pinned (a program or a folder); otherwise dropping on an app opens them
    /// with it.
    all_pinnable: bool,
    /// Where the row opens up for them, in display order; none over the Recycle Bin and over an
    /// app that would open them.
    gap: Option<usize>,
}

struct Press {
    key: Key,
    from: (f32, f32),
    at: (f32, f32),
    dragging: bool,
    /// Index in the row without the dragged item.
    insert: usize,
}

pub struct Dock {
    owner: HWND,
    // Declared before the window: the reservation must be released first.
    strip: Option<Strip>,
    /// Lets other programs drag files over the window; revoked before the window goes.
    _drop_target: Option<droptarget::Registration>,
    window: GlassWindow,
    /// Holds the item visuals, below the name tag.
    row: ContainerVisual,
    label: SpriteVisual,
    labelled: Option<Key>,
    /// Rendered name tags and their widths.
    names: HashMap<Key, (CompositionSurfaceBrush, f32)>,
    glides: Glides,
    /// False while the icons follow the pointer directly.
    gliding: bool,
    dot: Option<CompositionSurfaceBrush>,
    badge: Option<CompositionSurfaceBrush>,
    badge_busy: Option<CompositionSurfaceBrush>,
    badge_done: Option<CompositionSurfaceBrush>,
    /// Watches the Downloads folder while it is pinned, for the badge on its icon.
    downloads: Option<downloads::Watch>,
    /// The path of the Downloads folder, as asked once.
    downloads_folder: Option<String>,
    /// Something was downloading at the last look.
    downloads_busy: bool,
    /// A download has finished and the folder has not been looked at since.
    downloads_done: bool,
    /// Windows that flashed to ask for attention and have not been looked at since.
    attention: HashSet<isize>,
    settings: config::Dock,
    theme: Theme,
    pins: Vec<Pin>,
    /// Which of the docks this is, counting from 0 (the primary monitor's).
    slot: usize,
    /// The monitor this dock stands on (an `HMONITOR`).
    monitor: isize,
    screen: RECT,
    scale: f32,
    metrics: Metrics,
    /// Window height; its width is the screen's.
    height: f32,
    items: Vec<Item>,
    views: HashMap<Key, View>,
    icons: HashMap<(String, u32), CompositionSurfaceBrush>,
    /// The pictures of the newest files of the pinned folders, made in the background.
    piles: pile::Piles,
    /// Pictures of an icon theme, in place of the programs' own icons.
    icon_theme: Option<Arc<IconTheme>>,
    /// Pictures the user chose for single apps; they come before everything else.
    custom_icons: Arc<CustomIcons>,
    current: Layout,
    scanner: Scanner,
    /// Open windows as of the last refresh.
    listed: Vec<WindowInfo>,
    order: Vec<String>,
    /// Pointer x relative to the dock centre while hovering.
    pointer: Option<f32>,
    hovering: bool,
    /// Files from another program are being dragged over the dock.
    file_drag: Option<FileDrag>,
    /// Strength of the magnification now, 0 to 1.
    amount: f32,
    /// Swelling or subsiding: from, to, since.
    ramp: Option<(f32, f32, Instant)>,
    menu: Option<Pending>,
    press: Option<Press>,
    presence: Presence,
    /// The last active window that told where the dock belongs (see `visibility::judged`).
    beneath: Foreground,
    /// Since when there is no active window at all.
    no_window_since: Option<Instant>,
    /// Since when a window covers the screen, while the dock still waits to see if it stays.
    covered_since: Option<Instant>,
    launching: HashMap<Key, Instant>,
    /// Apps that hop to ask for attention, and until when.
    calling: HashMap<Key, Instant>,
    trash_empty: bool,
    show_launchpad: bool,
    preview: Preview,
    /// The item the preview shows.
    preview_item: Option<Key>,
    /// Scheduled change: show that item's preview, or (`Some(None)`) close.
    preview_next: Option<Option<Key>>,
    /// The window being shown on screen from its thumbnail.
    peek: Option<Peek>,
    /// The window to peek at once the pointer has rested on its card.
    peek_next: Option<isize>,
    peek_requested: bool,
    /// Something is on its way into or out of the dock, which therefore shows.
    held: bool,
    /// The icon just clicked: no preview of it until the pointer has been elsewhere.
    quiet: Option<Key>,
    /// Brings the dock back when another window is "always on top" of it.
    raiser: Raiser,
}

/// Reads `dock.toml`, creating it with a default dock on first run.
pub fn load_pins() -> Vec<Pin> {
    let path = common::dock_file();
    if path.exists() {
        return match dock_file::load(&path) {
            Ok(file) => file.items,
            Err(e) => {
                log::error!("dock.toml is invalid, using an empty dock: {e}");
                Vec::new()
            }
        };
    }
    log::info!("starting with a default dock");
    let explorer = r"C:\Windows\explorer.exe";
    let pins = vec![Pin::App(AppPin {
        name: "Explorer".into(),
        target: explorer.into(),
        exe: explorer.into(),
        ids: vec!["Microsoft.Windows.Explorer".into()],
        ..Default::default()
    })];
    if let Err(e) = dock_file::save(
        &path,
        &DockFile {
            items: pins.clone(),
        },
    ) {
        log::error!("could not write dock.toml: {e}");
    }
    pins
}

impl Dock {
    pub fn new(
        gfx: &Gfx,
        owner: HWND,
        seat: Seat,
        settings: config::Dock,
        theme: Theme,
        pins: Vec<Pin>,
        show_launchpad: bool,
    ) -> Result<Self> {
        let mut window = GlassWindow::new(gfx, w!("Lumidock.Dock"), Some(dock_proc))?;
        let row = gfx.compositor.CreateContainerVisual()?;
        let label = gfx.compositor.CreateSpriteVisual()?;
        label.SetIsVisible(false)?;
        window.content().Children()?.InsertAtTop(&row)?;
        window.content().Children()?.InsertAtTop(&label)?;
        window.animate(&gfx.compositor, GLIDE)?;
        // A drag in progress is seen by the OLE target; the plain message only reports the drop.
        let drop_target = droptarget::register(window.hwnd());
        if drop_target.is_none() {
            unsafe { DragAcceptFiles(window.hwnd(), true) };
        }

        // Created after the dock window, so it is above it.
        let preview = Preview::new(gfx)?;
        let icon_theme = IconTheme::open(&settings.icon_theme).map(Arc::new);
        let mut dock = Self {
            show_launchpad,
            preview,
            preview_item: None,
            preview_next: None,
            peek: None,
            peek_next: None,
            peek_requested: false,
            held: false,
            quiet: None,
            raiser: Raiser::default(),
            owner,
            strip: None,
            _drop_target: drop_target,
            window,
            row,
            label,
            labelled: None,
            names: HashMap::new(),
            glides: Glides::new(gfx)?,
            gliding: true,
            dot: None,
            badge: None,
            badge_busy: None,
            badge_done: None,
            downloads: None,
            downloads_folder: downloads::folder().and_then(|p| p.to_str().map(String::from)),
            downloads_busy: false,
            downloads_done: false,
            attention: HashSet::new(),
            settings,
            theme,
            pins,
            slot: seat.slot,
            monitor: seat.monitor.handle,
            screen: RECT::default(),
            scale: 1.0,
            metrics: Metrics {
                icon: 1.0,
                magnified: 1.0,
                gap: 0.0,
                separator: 0.0,
            },
            height: 0.0,
            items: Vec::new(),
            views: HashMap::new(),
            icons: HashMap::new(),
            piles: pile::Piles::new(Notify::new(owner, WM_APP_FOLDER_PILE)),
            icon_theme,
            custom_icons: Arc::default(),
            current: layout::layout(
                &[],
                &Metrics {
                    icon: 1.0,
                    magnified: 1.0,
                    gap: 0.0,
                    separator: 0.0,
                },
                None,
            ),
            scanner: Scanner::default(),
            listed: Vec::new(),
            order: Vec::new(),
            pointer: None,
            hovering: false,
            file_drag: None,
            amount: 0.0,
            ramp: None,
            menu: None,
            press: None,
            presence: Presence::Shown,
            beneath: Foreground::default(),
            no_window_since: None,
            covered_since: None,
            launching: HashMap::new(),
            calling: HashMap::new(),
            trash_empty: recycle::is_empty(),
        };
        dock.rebuild(gfx)?;
        dock.window.set_visible(true);
        dock.update_presence()?;
        dock.update_region();
        Ok(dock)
    }

    // ----- geometry -----

    fn px(&self, logical: f32) -> f32 {
        (logical * self.scale).round()
    }

    fn width(&self) -> f32 {
        (self.screen.right - self.screen.left) as f32
    }

    fn center(&self) -> f32 {
        self.width() / 2.0
    }

    fn pad(&self) -> f32 {
        self.px(7.0)
    }

    fn margin(&self) -> f32 {
        self.px(6.0)
    }

    fn glass_height(&self) -> f32 {
        self.metrics.icon + 2.0 * self.pad()
    }

    fn glass_top(&self) -> f32 {
        self.height - self.margin() - self.glass_height()
    }

    fn label_height(&self) -> f32 {
        self.px(28.0)
    }

    fn label_gap(&self) -> f32 {
        self.px(8.0)
    }

    /// The y coordinate icons stand on.
    fn baseline(&self) -> f32 {
        self.height - self.margin() - self.pad()
    }

    fn separators(&self) -> Vec<bool> {
        self.items
            .iter()
            .map(|i| i.kind == Kind::Separator)
            .collect()
    }

    fn resting(&self) -> Layout {
        layout::layout(&self.separators(), &self.metrics, None)
    }

    fn measure_screen(&mut self) -> Result<()> {
        // A monitor that has just been unplugged: fall back to the primary one until
        // whoever owns this dock removes it.
        let monitor = monitors::info(self.monitor).unwrap_or_else(monitors::primary);
        self.screen = monitor.rect;
        // The DPI of the monitor, not of the window: the window may not have moved there yet.
        self.scale = monitor.scale();
        Ok(())
    }

    /// Icon sizes, shrunk if the row would not fit on the screen.
    fn measure_icons(&mut self) -> Result<()> {
        let icon = self.px(self.settings.icon_size);
        let magnified = if self.settings.magnification {
            self.px(self.settings.magnified_size)
        } else {
            icon
        };
        let mut metrics = Metrics {
            icon,
            magnified,
            gap: self.px(4.0),
            separator: self.px(12.0),
        };
        self.metrics = metrics;
        let resting = self.resting();
        let wanted = resting.right - resting.left;
        let room = self.width() - 4.0 * (self.margin() + self.pad()) - 2.0 * (magnified - icon);
        if wanted > room && wanted > 0.0 {
            let factor = (room / wanted).max(0.3);
            metrics.icon = (metrics.icon * factor).floor();
            metrics.magnified = (metrics.magnified * factor).floor();
            metrics.gap = (metrics.gap * factor).floor();
            metrics.separator = (metrics.separator * factor).floor();
            self.metrics = metrics;
        }
        // Room for the bounce or the name tag, whichever is taller.
        let headroom = (self.metrics.icon * 0.5).max(self.label_gap() + self.label_height() + 2.0);
        let height = self.margin() + 2.0 * self.pad() + self.metrics.magnified + headroom;
        if height != self.height {
            self.height = height;
            self.window.set_window(RECT {
                top: self.screen.bottom - height as i32,
                ..self.screen
            })?;
            self.reserve();
        }
        Ok(())
    }

    /// In "never hide" mode maximized windows must stop above the dock.
    fn reserve(&mut self) {
        self.strip = None;
        if self.settings.auto_hide == AutoHide::Never {
            let height = (self.glass_height() + self.margin()) as i32;
            self.strip = Some(Strip::reserve(
                self.window.hwnd(),
                self.screen,
                Edge::Bottom,
                height,
            ));
        }
    }

    // ----- content -----

    /// Discards every visual and builds the dock again (new theme, size or settings).
    fn rebuild(&mut self, gfx: &Gfx) -> Result<()> {
        self.close_preview();
        self.row.Children()?.RemoveAll()?;
        self.views.clear();
        self.icons.clear();
        self.names.clear();
        self.items.clear();
        self.labelled = None;
        self.height = 0.0;
        self.measure_screen()?;
        self.window.set_theme(&self.theme)?;
        self.apply_border()?;
        self.label.SetIsVisible(false)?;
        let side = (4.0 * self.scale).round().max(3.0);
        self.dot = Some(gfx.dot(side, self.theme.text)?);
        let dot = |r, g, b| Color {
            A: 255,
            R: r,
            G: g,
            B: b,
        };
        self.badge = Some(gfx.badge(48.0, dot(255, 59, 48))?);
        self.badge_busy = Some(gfx.badge(48.0, dot(10, 132, 255))?);
        self.badge_done = Some(gfx.badge(48.0, dot(48, 209, 88))?);
        self.refresh(gfx)
    }

    /// Rescans the open windows and updates the row.
    pub fn refresh(&mut self, gfx: &Gfx) -> Result<()> {
        let windows = self.scanner.scan();
        let mut items = model::build(
            &self.pins,
            &windows,
            &mut self.order,
            self.settings.show_trash,
        );
        if self.show_launchpad {
            items.insert(0, model::launchpad());
        }
        // The pinned folders show their newest files, once the background has looked.
        if self.settings.stack_icon {
            for pin in &self.pins {
                if let Pin::Folder { path, .. } = pin {
                    self.piles.want(path);
                }
            }
        }
        // A window that is gone asks for nothing.
        self.attention
            .retain(|&window| unsafe { IsWindow(Some(tasks::handle(window))).as_bool() });
        self.sync_downloads();
        self.listed = windows;
        let same_row = items.len() == self.items.len()
            && items.iter().zip(&self.items).all(|(a, b)| a.key == b.key);
        self.items = items;

        self.launching.retain(|key, _| {
            self.items
                .iter()
                .any(|i| i.key == *key && i.windows.is_empty())
        });
        if !same_row {
            self.rearrange(gfx)?;
            // Names and window counts only: titles may be private.
            log::info!("dock: {}", self.describe());
            if self.lead() > 0 {
                // For the end-to-end test, which clicks it.
                let x = self.screen.left + (self.center() + self.current.slots[0].center()) as i32;
                log::info!("launchpad item at x={x}");
            }
            // The same for the first folder, which opens as a stack.
            let order = self.display_order();
            if let Some(position) = order
                .iter()
                .position(|&i| self.items[i].kind == Kind::Folder)
                && let Some(slot) = self.current.slots.get(position)
            {
                let x = self.screen.left + (self.center() + slot.center()) as i32;
                log::info!("folder item at x={x}");
            }
        }
        self.update_indicators(gfx)?;
        self.update_preview(gfx)
    }

    /// Every window with a dock icon, and where that icon is when the dock shows.
    pub fn targets(&self) -> Vec<genie::Target> {
        let order = self.display_order();
        let bottom = self.screen.bottom as f32 - (self.height - self.baseline());
        let side = self.metrics.icon;
        let mut targets = Vec::with_capacity(self.listed.len());
        for (slot, &index) in self.current.slots.iter().zip(&order) {
            let left = self.screen.left as f32 + self.center() + slot.center() - side / 2.0;
            for window in &self.items[index].windows {
                if let Some(listed) = self.listed.iter().find(|w| w.hwnd == window.hwnd) {
                    targets.push(genie::Target {
                        window: window.hwnd,
                        exe: listed.exe.clone(),
                        icon: Frame {
                            left,
                            top: bottom - side,
                            right: left + side,
                            bottom,
                        },
                    });
                }
            }
        }
        targets
    }

    /// Adds and removes visuals to match `items`, then places everything.
    fn rearrange(&mut self, gfx: &Gfx) -> Result<()> {
        let children = self.row.Children()?;
        let gone: Vec<Key> = self
            .views
            .keys()
            .filter(|key| !self.items.iter().any(|i| i.key == **key))
            .cloned()
            .collect();
        for key in gone {
            if let Some(view) = self.views.remove(&key) {
                children.Remove(&view.slot)?;
            }
        }
        let old_side = self.metrics.magnified;
        self.measure_screen()?;
        self.measure_icons()?;
        if old_side != self.metrics.magnified {
            // Icons were rendered for another size.
            children.RemoveAll()?;
            self.views.clear();
            self.icons.clear();
        }

        let mut added = Vec::new();
        for index in 0..self.items.len() {
            let key = self.items[index].key.clone();
            if self.views.contains_key(&key) {
                continue;
            }
            let view = View::new(gfx)?;
            if self.items[index].kind == Kind::Separator {
                view.fill_separator(gfx, self.theme.text)?;
            } else {
                let brush = self.icon_for(gfx, index)?;
                view.set_picture(&brush)?;
            }
            children.InsertAtTop(&view.slot)?;
            self.views.insert(key.clone(), view);
            added.push(key);
        }
        self.relayout()?;
        self.start_timer(TIMER_NAMES, 300);
        for key in added {
            if let Some(view) = self.views.get(&key) {
                view.set_gliding(self.gliding.then_some(&self.glides))?;
            }
        }
        self.update_region();
        Ok(())
    }

    fn update_indicators(&mut self, gfx: &Gfx) -> Result<()> {
        let height = self.metrics.icon * 0.4;
        for entry in &self.items {
            let downloads = self.downloads_badge(entry).cloned();
            let Some(view) = self.views.get_mut(&entry.key) else {
                continue;
            };
            view.set_running(self.dot.as_ref().filter(|_| !entry.windows.is_empty()))?;
            let asks = self.settings.badges
                && entry
                    .windows
                    .iter()
                    .any(|w| self.attention.contains(&w.hwnd));
            let brush = if asks {
                self.badge.as_ref()
            } else {
                downloads.as_ref()
            };
            view.set_badge(brush)?;
            view.set_bouncing(
                gfx,
                (self.launching.contains_key(&entry.key) || self.calling.contains_key(&entry.key))
                    .then_some(height),
            )?;
        }
        Ok(())
    }

    /// Whether this item is the folder whose downloads are being watched.
    fn is_downloads(&self, entry: &Item) -> bool {
        let Some(watch) = &self.downloads else {
            return false;
        };
        entry.kind == Kind::Folder
            && matches!(
                entry.pin.and_then(|i| self.pins.get(i)),
                Some(Pin::Folder { path, .. }) if downloads::same_folder(path, watch.folder())
            )
    }

    /// A blue dot while something downloads into the folder, a green one once it is done and
    /// until the folder is looked at.
    fn downloads_badge(&self, entry: &Item) -> Option<&CompositionSurfaceBrush> {
        if !self.is_downloads(entry) {
            return None;
        }
        let active = self.downloads.as_ref().map_or(0, downloads::Watch::active);
        if active > 0 {
            self.badge_busy.as_ref()
        } else if self.downloads_done {
            self.badge_done.as_ref()
        } else {
            None
        }
    }

    /// Starts or ends the watch of the Downloads folder: it runs while that folder is pinned
    /// and badges are on.
    fn sync_downloads(&mut self) {
        let wanted = self
            .settings
            .badges
            .then(|| {
                self.pins.iter().find_map(|pin| match pin {
                    Pin::Folder { path, .. }
                        if self
                            .downloads_folder
                            .as_deref()
                            .is_some_and(|folder| downloads::same_folder(path, folder)) =>
                    {
                        Some(path.clone())
                    }
                    _ => None,
                })
            })
            .flatten();
        if self.downloads.as_ref().map(downloads::Watch::folder) == wanted.as_deref() {
            return;
        }
        let notify = Notify::new(self.owner, WM_APP_DOWNLOADS);
        self.downloads =
            wanted.and_then(|path| downloads::Watch::start(&path, move || notify.post(0)));
        self.downloads_busy = self.downloads.as_ref().is_some_and(|w| w.active() > 0);
        self.downloads_done = false;
    }

    /// The number of downloads changed.
    pub fn downloads_changed(&mut self, gfx: &Gfx) -> Result<()> {
        let busy = self.downloads.as_ref().is_some_and(|w| w.active() > 0);
        if busy {
            self.downloads_done = false;
        } else if self.downloads_busy {
            self.downloads_done = true;
        }
        self.downloads_busy = busy;
        self.update_indicators(gfx)
    }

    /// The folder was opened: whatever finished downloading has been seen.
    fn folder_seen(&mut self, gfx: &Gfx, index: usize) -> Result<()> {
        if self.downloads_done && self.is_downloads(&self.items[index]) {
            self.downloads_done = false;
            self.update_indicators(gfx)?;
        }
        Ok(())
    }

    fn app_pin(&self, index: usize) -> Option<&AppPin> {
        match self.pins.get(self.items.get(index)?.pin?)? {
            Pin::App(app) => Some(app),
            _ => None,
        }
    }

    fn name_of(&self, index: usize) -> String {
        let entry = &self.items[index];
        if let Some(Pin::App(AppPin { name, .. }) | Pin::Folder { name, .. }) =
            entry.pin.and_then(|i| self.pins.get(i))
        {
            return name.clone();
        }
        match entry.kind {
            Kind::Launchpad => "Launchpad".into(),
            Kind::Trash => "Recycle Bin".into(),
            _ => entry.windows.first().map(running_name).unwrap_or_default(),
        }
    }

    /// Items left of the pins, which pin positions do not count.
    fn lead(&self) -> usize {
        usize::from(
            self.items
                .first()
                .is_some_and(|i| i.kind == Kind::Launchpad),
        )
    }

    /// The pin position a pointer at window x would insert at.
    fn insertion_at(&self, x: f32) -> usize {
        layout::insertion(&self.current, x - self.center())
            .saturating_sub(self.lead())
            .min(self.pins.len())
    }

    /// The executable an app item stands for, without the extension, in lowercase.
    fn exe_name(&self, index: usize) -> Option<String> {
        let path = self.exe_path(index)?;
        let name = std::path::Path::new(&path).file_stem()?.to_str()?;
        Some(name.to_lowercase())
    }

    /// The executable an app item stands for, with its path.
    fn exe_path(&self, index: usize) -> Option<String> {
        let pin = self.app_pin(index);
        let from_pin = pin.map(|p| p.exe.clone()).filter(|e| !e.is_empty());
        let from_window = self.items[index]
            .windows
            .first()
            .map(|w| w.exe.clone())
            .filter(|e| !e.is_empty());
        let from_target = pin.and_then(|p| {
            let lower = p.target.to_ascii_lowercase();
            if lower.ends_with(".exe") {
                Some(p.target.clone())
            } else if lower.ends_with(".lnk") {
                apps::shortcut_target(&p.target)
            } else {
                None
            }
        });
        from_pin.or(from_window).or(from_target)
    }

    /// The tasks of a browser (a private window) for this item; none for a web app, which
    /// shares its browser's program but is not a window of it.
    fn browser_tasks(&self, index: usize) -> &'static [jump::Task] {
        let web_app = self.items[index]
            .windows
            .iter()
            .filter_map(|w| w.aumid.as_deref())
            .chain(
                self.app_pin(index)
                    .into_iter()
                    .flat_map(|p| p.ids.iter().map(String::as_str)),
            )
            .any(model::is_web_app);
        if web_app {
            return &[];
        }
        self.exe_name(index)
            .map_or(&[][..], |name| jump::tasks_of(&name))
    }

    /// The picture the icon theme has for this item, if one is in use and has it.
    fn themed_source(&self, index: usize) -> Option<String> {
        let theme = self.icon_theme.as_ref()?;
        let dark = self.theme.dark;
        let picture = match self.items[index].kind {
            Kind::Launchpad => theme.launchpad(dark),
            Kind::Trash => theme.trash(!self.trash_empty, dark),
            Kind::Folder => theme.folder(dark),
            Kind::App => theme.program(&self.exe_name(index)?, dark),
            Kind::Separator => None,
        }?;
        Some(picture.to_string_lossy().into_owned())
    }

    /// The outline of the glass as the settings have it.
    fn apply_border(&self) -> Result<()> {
        let settings = &self.settings;
        self.window.set_edge_visible(settings.border)?;
        let color =
            config::parse_color(&settings.border_color).map(|[r, g, b]| windows::UI::Color {
                A: 255,
                R: r,
                G: g,
                B: b,
            });
        self.window.set_edge_style(settings.border_width, color)
    }

    /// The names the item's app is known by in `icons.toml`: the ids of its pin and windows,
    /// then its program.
    fn icon_keys(&self, index: usize) -> Vec<String> {
        let entry = &self.items[index];
        let pin = self.app_pin(index);
        let mut ids: Vec<&str> = pin
            .iter()
            .flat_map(|p| &p.ids)
            .map(String::as_str)
            .collect();
        ids.extend(entry.windows.iter().filter_map(|w| w.aumid.as_deref()));
        let exe = pin
            .map(|p| p.exe.as_str())
            .filter(|e| !e.is_empty())
            .or_else(|| entry.windows.first().map(|w| w.exe.as_str()));
        let mut keys = custom_icons::keys(&ids, exe);
        if keys.is_empty()
            && let Some(pin) = pin
        {
            keys = custom_icons::keys(&[pin.target.as_str()], None);
        }
        keys
    }

    /// Where the item's picture comes from, and whether to give it the uniform shape.
    fn icon_source(&self, index: usize) -> (String, bool) {
        let entry = &self.items[index];
        let uniform = self.settings.icon_mask;
        // The user's own choice for this app comes before anything else. It is a finished
        // picture: no tile, no extra rounding.
        if entry.kind == Kind::App
            && let Some(chosen) = self.custom_icons.find(&self.icon_keys(index))
        {
            return (chosen.to_string(), false);
        }
        // An icon the user chose for this very item comes before the theme.
        let chosen = self
            .app_pin(index)
            .is_some_and(|app| !app.icon.is_empty() && exists(&app.icon));
        if !chosen && let Some(themed) = self.themed_source(index) {
            // Theme pictures are made as finished icons: no tile, no extra rounding.
            return (themed, false);
        }
        // Our own Settings window has no icon in the program file: we draw one.
        if entry.kind == Kind::App && self.exe_name(index).as_deref() == Some("lumidock") {
            return (SETTINGS_ICON.to_string(), false);
        }
        match entry.kind {
            Kind::Trash => (RECYCLE_BIN.into(), false),
            // Drawn by us; see `icon_for`.
            Kind::Separator | Kind::Launchpad => (String::new(), false),
            Kind::Folder => match entry.pin.and_then(|i| self.pins.get(i)) {
                Some(Pin::Folder { path, .. }) => (path.clone(), false),
                _ => (String::new(), false),
            },
            Kind::App => {
                let source = match self.app_pin(index) {
                    Some(app) if !app.icon.is_empty() && exists(&app.icon) => app.icon.clone(),
                    Some(app) if app.target.to_ascii_lowercase().ends_with(".lnk") => {
                        // The shortcut's own icon carries an arrow overlay.
                        apps::shortcut_target(&app.target)
                            .filter(|t| exists(t))
                            .unwrap_or_else(|| app.target.clone())
                    }
                    Some(app) => app.target.clone(),
                    None => entry.windows.first().map(target_of).unwrap_or_default(),
                };
                (source, uniform)
            }
        }
    }

    /// The folder an item is, if its icon is to show the files in it and they are known: not
    /// when the settings say no, and not over a picture of the icon theme.
    fn pile_folder(&self, index: usize) -> Option<String> {
        if !self.settings.stack_icon || self.items[index].kind != Kind::Folder {
            return None;
        }
        let Some(Pin::Folder { path, .. }) = self.items[index].pin.and_then(|i| self.pins.get(i))
        else {
            return None;
        };
        (self.themed_source(index).is_none() && self.piles.image(path).is_some())
            .then(|| path.clone())
    }

    fn icon_for(&mut self, gfx: &Gfx, index: usize) -> Result<CompositionSurfaceBrush> {
        let side = self.metrics.magnified.max(1.0);
        if let Some(path) = self.pile_folder(index) {
            let key = (
                format!("pile:{path}:{:x}", self.piles.revision(&path)),
                side as u32,
            );
            if let Some(brush) = self.icons.get(&key) {
                return Ok(brush.clone());
            }
            if let Some(image) = self.piles.image(&path) {
                let brush = gfx.icon(
                    Pixels {
                        width: image.width,
                        height: image.height,
                        bgra: &image.pixels,
                    },
                    side,
                    false,
                )?;
                self.icons.insert(key, brush.clone());
                return Ok(brush);
            }
        }
        let (source, uniform) = self.icon_source(index);
        // Without a theme picture, the Launchpad icon is drawn by us.
        if self.items[index].kind == Kind::Launchpad && source.is_empty() {
            return gfx.launchpad_icon(side);
        }
        let key = (source, side as u32);
        if let Some(brush) = self.icons.get(&key) {
            return Ok(brush.clone());
        }
        if key.0 == SETTINGS_ICON {
            let brush = gfx.settings_icon(side)?;
            self.icons.insert(key, brush.clone());
            return Ok(brush);
        }
        let mut image = (!key.0.is_empty())
            .then(|| apps::icon(&key.0, 256))
            .flatten();
        if image
            .as_ref()
            .is_some_and(|i| mask::is_framed_small_icon(&i.pixels, i.width, i.height))
        {
            image = apps::small_icon(&key.0, 48).or(image);
        }
        let brush = match &image {
            Some(image) => gfx.icon(
                Pixels {
                    width: image.width,
                    height: image.height,
                    bgra: &image.pixels,
                },
                side,
                uniform,
            )?,
            // No icon available: a blank tile keeps the item usable.
            None => gfx.icon(
                Pixels {
                    width: 1,
                    height: 1,
                    bgra: &[0; 4],
                },
                side,
                true,
            )?,
        };
        self.icons.insert(key, brush.clone());
        Ok(brush)
    }

    /// The background has made new pictures of folders: the icons of those folders change.
    pub fn piles_ready(&mut self, gfx: &Gfx) -> Result<()> {
        let changed = self.piles.collect();
        if changed.is_empty() || !self.settings.stack_icon {
            return Ok(());
        }
        for folder in &changed {
            let prefix = format!("pile:{folder}:");
            self.icons
                .retain(|(source, _), _| !source.starts_with(&prefix));
        }
        for index in 0..self.items.len() {
            let Some(Pin::Folder { path, .. }) = self.items[index]
                .pin
                .filter(|_| self.items[index].kind == Kind::Folder)
                .and_then(|i| self.pins.get(i))
            else {
                continue;
            };
            if !changed.contains(path) {
                continue;
            }
            let brush = self.icon_for(gfx, index)?;
            if let Some(view) = self.views.get(&self.items[index].key) {
                view.set_picture(&brush)?;
            }
        }
        Ok(())
    }

    pub fn trash_changed(&mut self, gfx: &Gfx) -> Result<()> {
        let empty = recycle::is_empty();
        if empty == self.trash_empty {
            return Ok(());
        }
        self.trash_empty = empty;
        self.icons.retain(|(source, _), _| source != RECYCLE_BIN);
        if let Some(index) = self.items.iter().position(|i| i.kind == Kind::Trash) {
            let brush = self.icon_for(gfx, index)?;
            if let Some(view) = self.views.get(&Key::Trash) {
                view.set_picture(&brush)?;
            }
        }
        Ok(())
    }

    // ----- placement -----

    /// The row in display order, which differs from `items` while dragging.
    fn display_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.items.len()).collect();
        if let Some(press) = self.press.as_ref().filter(|p| p.dragging)
            && let Some(from) = self.items.iter().position(|i| i.key == press.key)
        {
            order.remove(from);
            order.insert(press.insert.min(order.len()), from);
        }
        order
    }

    fn relayout(&mut self) -> Result<()> {
        let order = self.display_order();
        let separators: Vec<bool> = order
            .iter()
            .map(|&i| self.items[i].kind == Kind::Separator)
            .collect();
        let dragged = self
            .press
            .as_ref()
            .filter(|p| p.dragging)
            .map(|p| (p.key.clone(), p.at));
        // Nothing magnifies while something is being dragged over the dock.
        let pointer = self
            .pointer
            .filter(|_| dragged.is_none() && self.file_drag.is_none());
        let metrics = layout::scaled(&self.metrics, self.amount);
        // What the rest of the dock goes by (where an icon is, where a drop would insert) is the
        // row as it is; what is drawn has a gap in it for files being dragged in.
        let placed = layout::layout(&separators, &metrics, pointer);
        let gap = self
            .file_drag
            .as_ref()
            .and_then(|d| d.gap)
            .map(|g| g.min(separators.len()));
        let shown = match gap {
            Some(at) => {
                let mut with_gap = separators.clone();
                with_gap.insert(at, false);
                layout::layout(&with_gap, &metrics, pointer)
            }
            None => placed.clone(),
        };
        let mut slots = shown.slots.clone();
        if let Some(at) = gap {
            slots.remove(at);
        }

        let (center, baseline, pad) = (self.center(), self.baseline(), self.pad());
        let dot = (4.0 * self.scale).round().max(3.0);
        let drop = ((pad - dot) / 2.0).round();
        let line = self.scale.round().max(1.0);
        for (slot, &index) in slots.iter().zip(&order) {
            let entry = &self.items[index];
            let Some(view) = self.views.get(&entry.key) else {
                continue;
            };
            let x = center + slot.left;
            if entry.kind == Kind::Separator {
                let height = self.metrics.icon * 0.82;
                let y = baseline - self.metrics.icon + (self.metrics.icon - height) / 2.0;
                view.place_separator(x, y, slot.width, height, line)?;
            } else if let Some((_, at)) = dragged.as_ref().filter(|(key, _)| *key == entry.key) {
                let size = self.metrics.icon;
                view.place_icon(at.0 - size / 2.0, at.1 - size / 2.0, size, dot, drop)?;
            } else {
                view.place_icon(x, baseline - slot.width, slot.width, dot, drop)?;
            }
        }
        self.window.set_glass(
            Area {
                x: center + shown.left - pad,
                y: self.glass_top(),
                width: (shown.right - shown.left + 2.0 * pad).max(self.glass_height()),
                height: self.glass_height(),
            },
            self.glass_height() * 0.32,
        )?;
        self.current = placed;
        Ok(())
    }

    // ----- auto-hide and input region -----

    fn in_use(&self) -> bool {
        self.hovering
            || self.menu.is_some()
            || self.press.is_some()
            || self.file_drag.is_some()
            || self.preview.is_open()
    }

    // ----- window previews -----

    /// The controller timer for `base` (one of the `TIMER_*` above), told apart from the
    /// same timer of the docks on the other monitors.
    fn timer_id(&self, base: usize) -> usize {
        base + self.slot * TIMER_STRIDE
    }

    fn start_timer(&self, base: usize, delay_ms: u32) {
        unsafe {
            SetTimer(Some(self.owner), self.timer_id(base), delay_ms, None);
        }
    }

    fn stop_timer(&self, base: usize) {
        unsafe {
            let _ = KillTimer(Some(self.owner), self.timer_id(base));
        }
    }

    fn close_preview(&mut self) {
        // Every way of closing the preview comes through here, so a peek never lingers.
        self.end_peek();
        self.cancel_pending_preview();
        self.stop_timer(TIMER_PREVIEW_HIDE);
        self.preview.close();
        self.preview_item = None;
    }

    // ----- peeking at a window -----

    fn end_peek(&mut self) {
        if self.peek_next.take().is_some() {
            self.stop_timer(TIMER_PEEK);
        }
        if self.peek.take().is_some() {
            self.stop_timer(TIMER_PEEK_CHECK);
            log::info!("peek off");
        }
    }

    /// The pointer is on the card of `window` (or on none). The first peek waits a
    /// moment; once peeking, moving to another card switches at once.
    fn aim_peek(&mut self, window: Option<isize>) {
        if !self.settings.peek {
            return;
        }
        match (window, &mut self.peek) {
            (Some(window), Some(peek)) => {
                if peek.target() != window {
                    peek.switch(window);
                }
            }
            (Some(window), None) => {
                if self.peek_next != Some(window) {
                    self.peek_next = Some(window);
                    self.start_timer(TIMER_PEEK, self.settings.peek_delay_ms);
                }
            }
            // Between cards: keep what is shown, but start nothing new.
            (None, _) => {
                if self.peek_next.take().is_some() {
                    self.stop_timer(TIMER_PEEK);
                }
            }
        }
    }

    fn start_peek(&mut self, window: isize) {
        self.peek = Peek::show(window, self.preview.hwnd());
        if self.peek.is_some() {
            log::info!("peek on");
        }
    }

    pub fn peek_due(&mut self) {
        if let Some(window) = self.peek_next.take()
            && self.preview.is_open()
        {
            self.start_peek(window);
            self.start_timer(TIMER_PEEK_CHECK, PEEK_CHECK_MS);
        }
    }

    /// A safety net while peeking: should the "pointer left" notice ever get lost, the
    /// desktop must not stay in outlines.
    pub fn peek_check(&mut self) {
        if self.peek.is_none() {
            return;
        }
        if self.pointer_on_preview() {
            self.start_timer(TIMER_PEEK_CHECK, PEEK_CHECK_MS);
        } else {
            self.end_peek();
        }
    }

    /// For the end-to-end test: peek at the first window of the next preview, with no
    /// pointer there (and so without the safety net).
    pub fn peek_on_preview(&mut self) {
        self.peek_requested = true;
    }

    fn pointer_on_preview(&self) -> bool {
        let mut at = POINT::default();
        unsafe { GetCursorPos(&mut at).is_ok() && WindowFromPoint(at) == self.preview.hwnd() }
    }

    fn cancel_pending_preview(&mut self) {
        if self.preview_next.take().is_some() {
            self.stop_timer(TIMER_PREVIEW);
        }
    }

    /// `next` replaces the preview after `delay_ms`, unless the pointer moves elsewhere
    /// first. Repeated moves over the same icon do not restart the wait.
    fn schedule_preview(&mut self, next: Option<Key>, delay_ms: u32) {
        let next = Some(next);
        if self.preview_next != next {
            self.preview_next = next;
            self.start_timer(TIMER_PREVIEW, delay_ms);
        }
    }

    /// What a preview should make of the pointer at (`x`, `y`).
    fn under(&self, x: f32, y: f32) -> Under<Key> {
        let Some(index) = self.hit(x, y) else {
            return Under::Elsewhere;
        };
        let item = &self.items[index];
        let shown = self.preview.is_open() && self.preview_item.as_ref() == Some(&item.key);
        // The way to a wide preview slants across the tops of the neighbouring icons.
        let size = self
            .display_order()
            .iter()
            .position(|&i| i == index)
            .map_or(self.metrics.icon, |p| self.current.slots[p].width);
        let near_top = y < self.baseline() - size * 0.6;
        match item.kind {
            Kind::Separator => Under::Elsewhere,
            _ if self.preview.is_open() && !shown && near_top => Under::Elsewhere,
            Kind::App if !item.windows.is_empty() => Under::App(item.key.clone()),
            _ => Under::Other,
        }
    }

    /// The pointer moved on the dock.
    fn aim_preview(&mut self, x: f32, y: f32) {
        self.stop_timer(TIMER_PREVIEW_HIDE);
        if !self.settings.previews {
            return;
        }
        let over = self.hit(x, y).map(|index| &self.items[index].key);
        if preview::silenced(&mut self.quiet, over) {
            self.cancel_pending_preview();
            return;
        }
        let shown = self
            .preview
            .is_open()
            .then_some(())
            .and(self.preview_item.as_ref());
        match preview::aim(shown, &self.under(x, y)) {
            Aim::Stay => self.cancel_pending_preview(),
            Aim::Open(key) => self.schedule_preview(Some(key), self.settings.preview_delay_ms),
            Aim::Switch(key) => self.schedule_preview(Some(key), PREVIEW_SWITCH_MS),
            Aim::Dismiss => self.schedule_preview(None, PREVIEW_SWITCH_MS),
        }
    }

    /// The wait is over: show or close what was scheduled.
    pub fn preview_due(&mut self, gfx: &Gfx) -> Result<()> {
        match self.preview_next.take() {
            Some(Some(key)) => {
                self.preview_item = Some(key);
                self.show_preview(gfx)
            }
            Some(None) => {
                self.close_preview();
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// Where something hanging above the icon at `position` (in display order) goes: the
    /// middle of the icon and the line to stand on, in screen pixels. That is above the
    /// largest an icon gets, so it never covers one and the way up to it does not move while
    /// the icons magnify.
    fn above_icon(&self, position: usize) -> Option<(i32, i32)> {
        let slot = self.current.slots.get(position)?;
        let center = self.screen.left + (self.center() + slot.center()) as i32;
        let tallest = self.height - self.baseline() + self.metrics.magnified;
        let icon_top = self.screen.bottom - tallest as i32;
        Some((center, icon_top - self.px(8.0) as i32))
    }

    /// Opens the stack of the folder at `index` above its icon.
    fn show_stack(&mut self, index: usize) {
        let Some(Pin::Folder {
            name,
            path,
            sort,
            view,
        }) = self.items[index].pin.and_then(|i| self.pins.get(i))
        else {
            return;
        };
        let Some((center, bottom)) = self
            .display_order()
            .iter()
            .position(|&i| i == index)
            .and_then(|position| self.above_icon(position))
        else {
            return;
        };
        push(Command::OpenStack(crate::stack::Anchor {
            path: path.clone(),
            name: name.clone(),
            screen: self.screen,
            scale: self.scale,
            center,
            bottom,
            sort: *sort,
            view: *view,
        }));
    }

    /// The folder at `index` is to be ordered or laid out differently: that is kept with the pin,
    /// and the stack opens so that the change is seen.
    fn set_stack_look(&mut self, gfx: &Gfx, index: usize, action: Action) -> Result<()> {
        let Some(pin) = self.items[index].pin else {
            return Ok(());
        };
        if let Some(Pin::Folder { sort, view, .. }) = self.pins.get_mut(pin) {
            match action {
                Action::StackSort(new) => *sort = new,
                Action::StackView(new) => *view = new,
                _ => return Ok(()),
            }
            self.pins_changed(gfx)?;
        }
        self.show_stack(index);
        Ok(())
    }

    /// Opens the folder at `index` in Explorer.
    fn open_folder(&self, index: usize) {
        if let Some(Pin::Folder { path, .. }) = self.items[index].pin.and_then(|i| self.pins.get(i))
        {
            apps::launch(self.owner, path, "", false);
        }
    }

    /// Shows the preview of `preview_item` above its icon.
    fn show_preview(&mut self, gfx: &Gfx) -> Result<()> {
        let Some(index) = self
            .preview_item
            .as_ref()
            .and_then(|key| self.items.iter().position(|i| i.key == *key))
        else {
            self.close_preview();
            return Ok(());
        };
        if self.menu.is_some() || self.press.is_some() || self.presence != Presence::Shown {
            return Ok(());
        }
        let Some(position) = self.display_order().iter().position(|&i| i == index) else {
            return Ok(());
        };
        let Some((center, above)) = self.above_icon(position) else {
            return Ok(());
        };
        let windows = self.items[index].windows.clone();
        self.hide_label();
        self.end_peek();
        self.preview.show(
            gfx,
            &self.theme,
            self.scale,
            self.screen,
            &windows,
            center,
            above,
        )?;
        if std::mem::take(&mut self.peek_requested)
            && let Some(first) = windows.first()
        {
            self.start_peek(first.hwnd);
        }
        Ok(())
    }

    /// The open windows changed: keep the preview truthful.
    fn update_preview(&mut self, gfx: &Gfx) -> Result<()> {
        if !self.preview.is_open() {
            return Ok(());
        }
        let current: Option<Vec<isize>> = self
            .preview_item
            .as_ref()
            .and_then(|key| self.items.iter().find(|i| i.key == *key))
            .map(|item| item.windows.iter().map(|w| w.hwnd).collect());
        let shown = self.preview.windows();
        match current {
            Some(windows) if !windows.is_empty() => {
                // Order follows recent use and may change on its own: compare as sets.
                let same =
                    windows.len() == shown.len() && windows.iter().all(|w| shown.contains(w));
                if same { Ok(()) } else { self.show_preview(gfx) }
            }
            _ => {
                self.close_preview();
                self.settle_later();
                Ok(())
            }
        }
    }

    /// The grace period after the pointer left both dock and preview is over.
    pub fn hide_preview(&mut self) -> Result<()> {
        // "Left the dock" can be reported after "moved on the preview", so look where
        // the pointer really is before taking the preview away from under it.
        if self.pointer_on_preview() {
            return Ok(());
        }
        self.close_preview();
        self.settle_later();
        Ok(())
    }

    pub fn preview_event(&mut self, gfx: &Gfx, event: PreviewEvent) -> Result<()> {
        if !self.preview.is_open() {
            return Ok(());
        }
        match event {
            PreviewEvent::Move(x, y) => {
                // Arrived: nothing scheduled on the way here applies any more.
                self.cancel_pending_preview();
                self.stop_timer(TIMER_PREVIEW_HIDE);
                self.preview.hover(gfx, &self.theme, x, y)?;
                self.aim_peek(self.preview.window_at(x, y));
            }
            PreviewEvent::Leave => {
                // The desktop returns at once; the preview itself lingers a moment.
                self.end_peek();
                self.start_timer(TIMER_PREVIEW_HIDE, PREVIEW_GRACE_MS);
            }
            PreviewEvent::Click(x, y) | PreviewEvent::Dismiss(x, y) => {
                let dismiss = matches!(event, PreviewEvent::Dismiss(..));
                self.end_peek();
                match self.preview.choice(x, y, dismiss) {
                    Some(Choice::Activate(window)) => {
                        self.close_preview();
                        self.settle_later();
                        tasks::activate(window);
                    }
                    // The preview updates once the window is gone.
                    Some(Choice::Close(window)) => tasks::close(window),
                    None => {}
                }
            }
        }
        Ok(())
    }

    /// Adds an application chosen elsewhere (Launchpad) at the end of the pins.
    pub fn add_pin(&mut self, gfx: &Gfx, pin: AppPin) -> Result<()> {
        let known = self
            .pins
            .iter()
            .any(|p| matches!(p, Pin::App(app) if app.target.eq_ignore_ascii_case(&pin.target)));
        if known {
            return Ok(());
        }
        self.pins.push(Pin::App(pin));
        self.pins_changed(gfx)
    }

    /// Shows the dock, whatever the auto-hide setting says, while windows animate.
    pub fn hold_visible(&mut self, held: bool) -> Result<()> {
        self.held = held;
        if held {
            self.update_presence()
        } else {
            self.settle_later();
            Ok(())
        }
    }

    /// Another program's large "always on top" window would leave no way to the dock, not
    /// even at the screen edge.
    fn keep_reachable(&mut self, area: RECT) {
        // Our preview and the minimize animation are meant to stay above the dock.
        if self.held || self.menu.is_some() || self.preview.is_open() {
            return;
        }
        let own = self.window.hwnd().0 as isize;
        if let Some(other) = self.raiser.keep_reachable(own, area) {
            let exe = tasks::program_of(other).map_or_else(String::new, |w| w.exe);
            let name = exe.rsplit('\\').next().unwrap_or_default();
            log::info!("dock: was covered by a window of {name} that is always on top; raised");
        }
    }

    /// The active window, as far as it says where the dock belongs.
    fn judged_foreground(&mut self) -> Foreground {
        let now = tasks::foreground_state();
        let empty_for = if now.passing == Some(Passing::NoWindow) {
            let since = *self.no_window_since.get_or_insert_with(Instant::now);
            if since.elapsed() < visibility::NO_WINDOW_WAIT {
                self.settle_later();
            }
            since.elapsed()
        } else {
            self.no_window_since = None;
            Duration::ZERO
        };
        self.beneath = visibility::judged(now, self.beneath, empty_for);
        self.beneath
    }

    pub fn update_presence(&mut self) -> Result<()> {
        let resting = self.resting();
        let dock = RECT {
            left: self.screen.left + (self.center() + resting.left - self.pad()) as i32,
            right: self.screen.left + (self.center() + resting.right + self.pad()) as i32,
            top: self.screen.bottom - (self.glass_height() + self.margin()) as i32,
            bottom: self.screen.bottom,
        };
        let active = self.judged_foreground();
        let mut next = if self.held {
            Presence::Shown
        } else {
            visibility::presence(self.settings.auto_hide, self.in_use(), active, dock)
        };
        if next == Presence::Gone && self.presence != Presence::Gone {
            let since = *self.covered_since.get_or_insert_with(Instant::now);
            if since.elapsed() < FULLSCREEN_WAIT {
                // Not yet: look again shortly, and stay as we are meanwhile.
                self.settle_later();
                next = self.presence;
            }
        }
        if next != Presence::Gone {
            self.covered_since = None;
        }
        if next != Presence::Gone {
            self.keep_reachable(dock);
        }
        if next == self.presence {
            return Ok(());
        }
        let previous = std::mem::replace(&mut self.presence, next);
        match next {
            Presence::Gone => {
                self.window.set_visible(false);
                self.hide_label();
                self.close_preview();
                return Ok(());
            }
            Presence::Shown => self.window.slide(0.0)?,
            Presence::Tucked => {
                self.window
                    .slide(self.glass_height() + 2.0 * self.margin())?;
                self.hide_label();
            }
        }
        if previous == Presence::Gone {
            self.window.set_visible(true);
        }
        if next == Presence::Tucked {
            // Shrinking the region now would cut off the slide.
            self.settle_later();
        } else {
            self.update_region();
        }
        Ok(())
    }

    fn update_region(&self) {
        let (center, height, pad) = (self.center(), self.height, self.pad());
        let resting = self.resting();
        let rows = |left: f32, right: f32, top: f32| RECT {
            left: (center + left - pad).floor() as i32,
            right: (center + right + pad).ceil() as i32,
            top: top.floor() as i32,
            bottom: height.ceil() as i32,
        };
        let region = if self.press.as_ref().is_some_and(|p| p.dragging) || self.file_drag.is_some()
        {
            RECT {
                left: 0,
                top: 0,
                right: self.width() as i32,
                bottom: height as i32,
            }
        } else if self.presence == Presence::Tucked {
            // A sliver on the screen edge that brings the dock back.
            rows(resting.left, resting.right, height - 2.0)
        } else if self.hovering || self.menu.is_some() {
            let extent = layout::max_extent(&self.separators(), &self.metrics);
            rows(
                -extent,
                extent,
                self.baseline()
                    - self.metrics.magnified
                    - self.label_gap()
                    - self.label_height()
                    - 2.0,
            )
        } else if !self.launching.is_empty() || !self.calling.is_empty() {
            // Room for the bounce.
            rows(
                resting.left,
                resting.right,
                self.glass_top() - self.metrics.icon * 0.5,
            )
        } else {
            rows(resting.left, resting.right, self.glass_top())
        };
        self.window.set_clickable(region);
    }

    fn settle_later(&self) {
        self.start_timer(TIMER_SETTLE, SETTLE_MS);
    }

    /// Runs a moment after the dock fell out of use, once animations have finished.
    pub fn settle(&mut self) -> Result<()> {
        let before = self.presence;
        self.update_presence()?;
        // If it only now started to slide away, that call scheduled another round.
        if !(self.presence == Presence::Tucked && before != Presence::Tucked) {
            self.update_region();
        }
        Ok(())
    }

    // ----- label -----

    fn hide_label(&mut self) {
        if self.labelled.take().is_some()
            && let Err(e) = self.label.SetIsVisible(false)
        {
            log::warn!("could not hide the label: {e}");
        }
    }

    /// The rendered name tag of an item and its width, drawn on first use.
    fn name_tag(
        &mut self,
        gfx: &Gfx,
        index: usize,
    ) -> Result<Option<(CompositionSurfaceBrush, f32)>> {
        let key = &self.items[index].key;
        if let Some(tag) = self.names.get(key) {
            return Ok(Some(tag.clone()));
        }
        let name = shorten(&self.name_of(index));
        if name.is_empty() {
            return Ok(None);
        }
        let font = Font {
            face: Face::Text,
            px: 13.0 * self.scale,
            bold: true,
        };
        let width = (gfx.text_width(&name, font)? + 24.0 * self.scale).ceil();
        let brush = gfx.pill(&name, font, &self.theme, width, self.label_height())?;
        let tag = (brush, width);
        self.names
            .insert(self.items[index].key.clone(), tag.clone());
        Ok(Some(tag))
    }

    /// Draws every name tag ahead of time: doing it on first hover drops a frame.
    pub fn prepare_names(&mut self, gfx: &Gfx) -> Result<()> {
        for index in 0..self.items.len() {
            if self.items[index].kind != Kind::Separator {
                self.name_tag(gfx, index)?;
            }
        }
        Ok(())
    }

    fn show_label(&mut self, gfx: &Gfx, index: Option<usize>) -> Result<()> {
        let Some(index) = index.filter(|&i| self.items[i].kind != Kind::Separator) else {
            self.hide_label();
            return Ok(());
        };
        let Some(position) = self.display_order().iter().position(|&i| i == index) else {
            return Ok(());
        };
        let slot = self.current.slots[position];
        let key = self.items[index].key.clone();
        let height = self.label_height();
        let Some((brush, width)) = self.name_tag(gfx, index)? else {
            self.hide_label();
            return Ok(());
        };
        // Keep it inside the area the window region allows while hovering.
        let extent = layout::max_extent(&self.separators(), &self.metrics) + self.pad();
        let left = self.center() + slot.center() - width / 2.0;
        let right_limit = (self.center() + extent - width).max(self.center() - extent);
        let left = left.clamp(self.center() - extent, right_limit).round();
        let top = self.baseline() - slot.width - self.label_gap() - height;
        self.label.SetOffset(Vector3 {
            X: left,
            Y: top.max(0.0),
            Z: 0.0,
        })?;
        if self.labelled.as_ref() != Some(&key) {
            self.label.SetSize(Vector2 {
                X: width,
                Y: height,
            })?;
            self.label.SetBrush(&brush)?;
            self.label.SetIsVisible(true)?;
            self.labelled = Some(key);
        }
        Ok(())
    }

    // ----- tracking -----

    // ----- magnification coming and going -----
    //
    // Not left to implicit animations: Windows would move every icon, size and the
    // glass each on its own, restarted by every pointer move, and they arrive out of
    // step. Instead only the strength changes over time, and each frame places the whole
    // row from it.

    fn magnify_to(&mut self, target: f32) -> Result<()> {
        let heading = self.ramp.map_or(self.amount, |(_, to, _)| to);
        if heading != target {
            self.set_gliding(false)?;
            // Turned back before the first frame: nothing to animate.
            self.ramp = (self.amount != target).then(|| (self.amount, target, Instant::now()));
            if self.ramp.is_none() && target == 0.0 && !self.hovering {
                self.pointer = None;
            }
        }
        Ok(())
    }

    /// Whether the main loop should call [`Self::frame`] once per screen frame.
    pub fn animating(&self) -> bool {
        self.ramp.is_some()
    }

    pub fn frame(&mut self, gfx: &Gfx) -> Result<()> {
        let Some((from, to, since)) = self.ramp else {
            return Ok(());
        };
        let elapsed = since.elapsed();
        self.amount = layout::ramp(from, to, elapsed);
        if elapsed >= layout::RAMP {
            self.ramp = None;
            if to == 0.0 && !self.hovering {
                self.pointer = None;
            }
        }
        self.relayout()?;
        // The name tag rides on the icon as it grows.
        let labelled = self
            .labelled
            .as_ref()
            .and_then(|key| self.items.iter().position(|i| i.key == *key));
        if labelled.is_some() {
            self.show_label(gfx, labelled)?;
        }
        Ok(())
    }

    /// Gliding smooths reordering. While icons follow the pointer it must be off, or
    /// they lag behind and stutter. (Entering and leaving are drawn frame by frame, see
    /// [`Self::frame`].)
    fn set_gliding(&mut self, on: bool) -> Result<()> {
        if on == self.gliding {
            return Ok(());
        }
        self.gliding = on;
        let glides = on.then_some(&self.glides);
        for view in self.views.values() {
            view.set_gliding(glides)?;
        }
        self.window.set_gliding(on)
    }

    fn track_later(&self) {
        self.start_timer(TIMER_TRACK, GLIDE.as_millis() as u32 + 20);
    }

    /// The entry animation is over: follow the pointer directly from now on.
    pub fn start_tracking(&mut self) -> Result<()> {
        if self.hovering && self.press.is_none() {
            self.set_gliding(false)?;
        }
        Ok(())
    }

    // ----- input -----

    /// The item at window position (`x`, `y`).
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let position = layout::slot_at(&self.current, x - self.center())?;
        let index = *self.display_order().get(position)?;
        let reach = self.current.slots[position].width.max(self.metrics.icon);
        (y >= self.baseline() - reach - 2.0).then_some(index)
    }

    /// Returns a menu to show, if the event asks for one.
    pub fn handle(&mut self, gfx: &Gfx, event: DockEvent) -> Result<Option<Request>> {
        if let DockEvent::Menu(x, y) = event {
            return Ok(self.menu(x, y));
        }
        // The icons hold still while their menu is open.
        if self.menu.is_some() {
            return Ok(None);
        }
        match event {
            DockEvent::Move(x, y) => self.moved(gfx, x, y),
            DockEvent::Leave => self.left(),
            DockEvent::Down(x, y) => self.down(x, y),
            DockEvent::Up(x, y) => self.up(gfx, x, y),
            DockEvent::CaptureLost => self.cancel(),
            DockEvent::Menu(..) => Ok(()),
            DockEvent::NewInstance(x, y) => {
                if let Some(index) = self.hit(x, y)
                    && self.items[index].kind == Kind::App
                {
                    self.launch(gfx, index, false)?;
                }
                Ok(())
            }
            DockEvent::Drop(paths, x, y) => self.dropped(gfx, &paths, x, y),
            DockEvent::FileEnter(paths, x, y) => self.file_enter(gfx, &paths, x, y),
            DockEvent::FileOver(x, y) => self.file_over(x, y),
            DockEvent::FileLeave => self.file_left(),
        }?;
        Ok(None)
    }

    fn moved(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<()> {
        if self.press.is_some() {
            return self.drag(x, y);
        }
        if !self.hovering {
            self.hovering = true;
            self.update_presence()?;
            self.update_region();
        }
        self.pointer = Some(x - self.center());
        self.magnify_to(1.0)?;
        self.relayout()?;
        let hit = self.hit(x, y);
        self.aim_preview(x, y);
        // The preview's titles say it better than a label would.
        if self.preview.is_open() {
            self.hide_label();
            return Ok(());
        }
        self.show_label(gfx, hit)
    }

    fn left(&mut self) -> Result<()> {
        if self.press.is_some() || self.menu.is_some() {
            return Ok(());
        }
        self.hovering = false;
        self.hide_label();
        self.quiet = None;
        // The pointer's last place stays while the magnification subsides there.
        self.magnify_to(0.0)?;
        self.relayout()?;
        if self.preview.is_open() {
            self.cancel_pending_preview();
            // Time to travel from the icon into the preview.
            self.start_timer(TIMER_PREVIEW_HIDE, PREVIEW_GRACE_MS);
        } else {
            self.close_preview();
        }
        self.settle_later();
        Ok(())
    }

    /// After a drag or menu no "mouse left" arrives if the pointer is already away.
    fn check_pointer(&mut self) -> Result<()> {
        let mut at = POINT::default();
        let over =
            unsafe { GetCursorPos(&mut at).is_ok() && WindowFromPoint(at) == self.window.hwnd() };
        if over {
            self.settle_later();
            // A drag turns gliding back on; resume tracking once things settle.
            self.track_later();
            Ok(())
        } else {
            self.left()
        }
    }

    fn down(&mut self, x: f32, y: f32) -> Result<()> {
        self.close_preview();
        let Some(index) = self.hit(x, y) else {
            return Ok(());
        };
        let key = self.items[index].key.clone();
        if let Some(view) = self.views.get(&key) {
            view.set_pressed(true)?;
        }
        // The click minimizes or brings back: a preview popping up now is in the way.
        self.quiet = Some(key.clone());
        self.press = Some(Press {
            key,
            from: (x, y),
            at: (x, y),
            dragging: false,
            insert: index,
        });
        Ok(())
    }

    fn drag(&mut self, x: f32, y: f32) -> Result<()> {
        let threshold = unsafe { GetSystemMetrics(SM_CXDRAG) }.max(4) as f32 * 1.5;
        let center = self.center();
        let lead = self.lead();
        let Some(press) = self.press.as_mut() else {
            return Ok(());
        };
        let Some(from) = self.items.iter().position(|i| i.key == press.key) else {
            return Ok(());
        };
        press.at = (x, y);
        let entry = &self.items[from];
        // Pins can be rearranged; running apps can be dragged in among them.
        let movable = entry.pin.is_some() || entry.kind == Kind::App;
        let far = (x - press.from.0).hypot(y - press.from.1) > threshold;
        let started = !press.dragging && movable && far;
        press.dragging |= started;
        if !press.dragging {
            return Ok(());
        }
        let others: Vec<bool> = self
            .items
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != from)
            .map(|(_, item)| item.kind == Kind::Separator)
            .collect();
        let resting = layout::layout(&others, &self.metrics, None);
        let pinned_others = self.pins.len() - usize::from(entry.pin.is_some());
        // Positions in the row; pins start after the leading items.
        let wanted = layout::insertion(&resting, x - center).saturating_sub(lead);
        press.insert = if wanted <= pinned_others {
            lead + wanted
        } else if entry.pin.is_some() {
            lead + pinned_others
        } else {
            // A running app dragged elsewhere stays where it was.
            from
        };
        if started {
            let dragged = press.key.clone();
            self.pointer = None;
            self.amount = 0.0;
            self.ramp = None;
            self.hide_label();
            self.update_region();
            self.set_gliding(true)?;
            if let Some(view) = self.views.get(&dragged) {
                view.set_gliding(None)?;
            }
        }
        self.relayout()
    }

    fn release(&mut self) -> Result<Option<Press>> {
        let press = self.press.take();
        if let Some(view) = press.as_ref().and_then(|p| self.views.get(&p.key)) {
            view.set_pressed(false)?;
            if press.as_ref().is_some_and(|p| p.dragging) {
                view.set_gliding(self.gliding.then_some(&self.glides))?;
            }
        }
        Ok(press)
    }

    fn up(&mut self, gfx: &Gfx, x: f32, y: f32) -> Result<()> {
        let Some(press) = self.release()? else {
            return Ok(());
        };
        let index = self.items.iter().position(|i| i.key == press.key);
        if press.dragging {
            if let Some(index) = index {
                self.finish_drag(gfx, index, &press, y)?;
            }
            self.relayout()?;
            self.update_region();
        } else if let Some(index) = index.filter(|&i| self.hit(x, y) == Some(i)) {
            self.activate(gfx, index)?;
        }
        self.check_pointer()
    }

    fn cancel(&mut self) -> Result<()> {
        if self.release()?.is_some() {
            self.relayout()?;
            self.check_pointer()?;
        }
        Ok(())
    }

    fn finish_drag(&mut self, gfx: &Gfx, index: usize, press: &Press, y: f32) -> Result<()> {
        let pulled_away = y < self.glass_top() - self.metrics.icon * 0.4;
        let pin = self.items[index].pin;
        let insert = press.insert.saturating_sub(self.lead());
        match pin {
            Some(from) if pulled_away => {
                self.pins.remove(from);
            }
            Some(from) => model::move_pin(&mut self.pins, from, insert),
            None if !pulled_away && insert <= self.pins.len() => {
                match self.pin_from_running(index) {
                    Some(new) => self.pins.insert(insert, new),
                    None => return Ok(()),
                }
            }
            None => return Ok(()),
        }
        self.pins_changed(gfx)
    }

    // ----- actions -----

    fn pin_from_running(&self, index: usize) -> Option<Pin> {
        let window = self.items.get(index)?.windows.first()?;
        let target = target_of(window);
        if target.is_empty() {
            return None;
        }
        Some(Pin::App(AppPin {
            name: running_name(window),
            target,
            exe: window.exe.clone(),
            ids: window.aumid.iter().cloned().collect(),
            ..Default::default()
        }))
    }

    fn pins_changed(&mut self, gfx: &Gfx) -> Result<()> {
        let path = common::dock_file();
        // Never overwrite hand edits that do not parse.
        if path.exists() && dock_file::load(&path).is_err() {
            let kept = path.with_extension("toml.bad");
            match std::fs::rename(&path, &kept) {
                Ok(()) => log::warn!("invalid dock.toml kept as {}", kept.display()),
                Err(e) => log::warn!("could not set invalid dock.toml aside: {e}"),
            }
        }
        let file = DockFile {
            items: self.pins.clone(),
        };
        if let Err(e) = dock_file::save(&path, &file) {
            log::error!("could not save the dock: {e}");
        }
        // Keys depend on pin positions, so build the row afresh.
        self.rebuild(gfx)
    }

    /// `dock.toml` was changed on disk.
    pub fn set_pins(&mut self, gfx: &Gfx, pins: Vec<Pin>) -> Result<()> {
        if pins != self.pins {
            log::info!("dock.toml reloaded");
        }
        self.adopt_pins(gfx, pins)
    }

    /// Takes over `pins` (from the file, or from another dock) without saying so.
    pub fn adopt_pins(&mut self, gfx: &Gfx, pins: Vec<Pin>) -> Result<()> {
        if pins == self.pins {
            return Ok(());
        }
        self.pins = pins;
        self.rebuild(gfx)?;
        self.update_region();
        Ok(())
    }

    /// `icons.toml` changed: the pictures chosen for single apps.
    pub fn set_custom_icons(&mut self, gfx: &Gfx, icons: Arc<CustomIcons>) -> Result<()> {
        if *icons == *self.custom_icons {
            return Ok(());
        }
        self.custom_icons = icons;
        self.rebuild(gfx)?;
        self.update_region();
        Ok(())
    }

    /// The icon theme in use, which Launchpad draws its icons from as well.
    pub fn icon_theme(&self) -> Option<Arc<IconTheme>> {
        self.icon_theme.clone()
    }

    pub fn configure(
        &mut self,
        gfx: &Gfx,
        settings: config::Dock,
        theme: Theme,
        show_launchpad: bool,
    ) -> Result<()> {
        if settings.icon_theme != self.settings.icon_theme
            || (self.icon_theme.is_none() && !settings.icon_theme.is_empty())
        {
            self.icon_theme = IconTheme::open(&settings.icon_theme).map(Arc::new);
        }
        self.settings = settings;
        self.theme = theme;
        self.show_launchpad = show_launchpad;
        self.rebuild(gfx)?;
        self.reserve();
        self.update_presence()?;
        self.update_region();
        Ok(())
    }

    /// The monitor this dock stands on (an `HMONITOR`).
    pub fn monitor(&self) -> isize {
        self.monitor
    }

    /// Which of the docks this is; see [`TIMER_STRIDE`].
    pub fn slot(&self) -> usize {
        self.slot
    }

    /// Whether `hwnd` is this dock's window or its preview.
    /// The dock's own window.
    pub fn handle_of_window(&self) -> isize {
        self.window.hwnd().0 as isize
    }

    pub fn owns(&self, hwnd: isize) -> bool {
        self.window.hwnd().0 as isize == hwnd || self.preview.hwnd().0 as isize == hwnd
    }

    pub fn pins(&self) -> &[Pin] {
        &self.pins
    }

    /// A timer of this dock went off; `base` is the `TIMER_*` it was started as.
    pub fn timer(&mut self, gfx: &Gfx, base: usize) -> Result<()> {
        match base {
            TIMER_SETTLE => self.settle(),
            TIMER_LAUNCH => self.check_launches(gfx),
            TIMER_TRACK => self.start_tracking(),
            TIMER_NAMES => self.prepare_names(gfx),
            TIMER_PREVIEW => self.preview_due(gfx),
            TIMER_PREVIEW_HIDE => self.hide_preview(),
            TIMER_PEEK => {
                self.peek_due();
                Ok(())
            }
            TIMER_PEEK_CHECK => {
                self.peek_check();
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// Resolution or scaling changed.
    pub fn display_changed(&mut self, gfx: &Gfx) -> Result<()> {
        self.rebuild(gfx)?;
        self.update_presence()?;
        self.update_region();
        Ok(())
    }

    fn launch(&mut self, gfx: &Gfx, index: usize, elevated: bool) -> Result<()> {
        let (target, args) = match self.app_pin(index) {
            Some(app) => (app.target.clone(), app.args.clone()),
            None => match self.items[index].windows.first() {
                Some(window) => (target_of(window), String::new()),
                None => return Ok(()),
            },
        };
        if self.items[index].windows.is_empty() {
            self.launching.insert(
                self.items[index].key.clone(),
                Instant::now() + LAUNCH_PATIENCE,
            );
            self.update_indicators(gfx)?;
            self.update_region();
            self.start_timer(TIMER_LAUNCH, LAUNCH_POLL_MS);
        }
        apps::launch(self.owner, &target, &args, elevated);
        Ok(())
    }

    /// A window flashed to ask for attention. The one in front is already being looked at.
    pub fn flashed(&mut self, gfx: &Gfx, window: isize) -> Result<()> {
        if window == tasks::foreground() || !self.attention.insert(window) {
            return Ok(());
        }
        if self.settings.badges
            && let Some(entry) = self
                .items
                .iter()
                .find(|i| i.windows.iter().any(|w| w.hwnd == window))
        {
            self.calling
                .insert(entry.key.clone(), Instant::now() + ATTENTION_HOPS);
            self.start_timer(TIMER_LAUNCH, LAUNCH_POLL_MS);
        }
        self.update_indicators(gfx)
    }

    /// The window came to the front: whatever it asked for, it has it.
    pub fn attended(&mut self, gfx: &Gfx, window: isize) -> Result<()> {
        if self.attention.remove(&window) {
            self.calling.retain(|key, _| {
                self.items.iter().any(|i| {
                    i.key == *key && i.windows.iter().any(|w| self.attention.contains(&w.hwnd))
                })
            });
            self.update_indicators(gfx)?;
        }
        Ok(())
    }

    /// Stops bounces that have run out of patience.
    pub fn check_launches(&mut self, gfx: &Gfx) -> Result<()> {
        let now = Instant::now();
        self.launching.retain(|_, deadline| *deadline > now);
        self.calling.retain(|_, deadline| *deadline > now);
        self.update_indicators(gfx)?;
        if self.launching.is_empty() && self.calling.is_empty() {
            self.stop_timer(TIMER_LAUNCH);
            self.settle_later();
        }
        Ok(())
    }

    fn activate(&mut self, gfx: &Gfx, index: usize) -> Result<()> {
        let key = self.items[index].key.clone();
        // The row may be a moment behind: look again before deciding.
        self.refresh(gfx)?;
        let Some(index) = self.items.iter().position(|i| i.key == key) else {
            return Ok(());
        };
        let entry = &self.items[index];
        match entry.kind {
            Kind::App => match model::click(&entry.windows, tasks::foreground()) {
                model::Click::Launch => return self.launch(gfx, index, false),
                model::Click::Activate(window) => tasks::activate(window),
                model::Click::Minimize(window) => tasks::minimize(window),
            },
            Kind::Folder => {
                self.folder_seen(gfx, index)?;
                if self.settings.folder_click == FolderClick::Stack {
                    self.show_stack(index);
                } else {
                    self.open_folder(index);
                }
            }
            Kind::Trash => apps::launch(self.owner, RECYCLE_BIN, "", false),
            Kind::Launchpad => push(Command::ToggleLaunchpad),
            Kind::Separator => {}
        }
        Ok(())
    }

    fn menu_entries(&self, index: Option<usize>) -> (Menu<Action>, Option<Native>) {
        let mut menu = Menu::new();
        let mut native = None;
        let Some(entry) = index.map(|i| &self.items[i]) else {
            menu.item("Add Separator", Action::AddSeparator);
            menu.separator();
            menu.item("Settings…", Action::EditConfig);
            menu.item("Pinned Items (dock.toml)", Action::EditPins);
            menu.separator();
            menu.item_with(
                "Quit lumidock",
                "Ctrl+Alt+Shift+Q",
                true,
                Some(Action::Quit),
            );
            return (menu, None);
        };
        match entry.kind {
            Kind::Launchpad => {
                menu.item("Open Launchpad", Action::Open);
                menu.item("Settings…", Action::EditConfig);
            }
            Kind::Trash => {
                menu.item("Open", Action::Open);
                let full = !self.trash_empty;
                menu.item_with("Empty Recycle Bin…", "", full, Some(Action::EmptyTrash));
            }
            Kind::Separator => {
                if entry.pin.is_some() {
                    menu.item("Remove Separator", Action::Remove);
                } else {
                    return self.menu_entries(None);
                }
            }
            Kind::Folder => {
                menu.item("Show as Stack", Action::ShowStack);
                menu.item("Open in Explorer", Action::OpenFolder);
                menu.separator();
                // What the folder has now is marked.
                let (sort, view) = match entry.pin.and_then(|i| self.pins.get(i)) {
                    Some(Pin::Folder { sort, view, .. }) => (*sort, *view),
                    _ => Default::default(),
                };
                let mark = |on: bool| if on { "\u{2713}" } else { "" };
                menu.header("Sort by");
                for (label, value) in [
                    ("Date Modified", StackSort::Date),
                    ("Name", StackSort::Name),
                    ("Kind", StackSort::Kind),
                ] {
                    menu.item_with(
                        label,
                        mark(sort == value),
                        true,
                        Some(Action::StackSort(value)),
                    );
                }
                menu.separator();
                menu.header("View as");
                for (label, value) in [("Grid", StackView::Grid), ("List", StackView::List)] {
                    menu.item_with(
                        label,
                        mark(view == value),
                        true,
                        Some(Action::StackView(value)),
                    );
                }
                menu.separator();
                menu.item("Remove from Dock", Action::Remove);
            }
            Kind::App => {
                for window in entry.windows.iter().take(12) {
                    menu.item(shorten(&window.title), Action::Activate(window.hwnd));
                }
                menu.separator();
                let tasks = index.map_or(&[][..], |i| self.browser_tasks(i));
                if entry.windows.is_empty() {
                    menu.item("Open", Action::NewInstance);
                } else if tasks.is_empty() {
                    menu.item("New Window", Action::NewInstance);
                }
                // A browser's own "New Window" comes with them.
                for task in tasks {
                    menu.item(task.label, Action::Task(task.args));
                }
                let store_app = self
                    .app_pin(index.unwrap_or_default())
                    .is_some_and(|app| app.target.starts_with(APPS_FOLDER));
                if !store_app {
                    menu.item("Run as Administrator", Action::Elevated);
                }
                menu.item("Show File Location", Action::Reveal);
                if let Some(index) = index
                    && let Some((id, entries)) = self.start_menu_entries(index)
                {
                    menu.separator();
                    for (position, entry) in entries.iter().enumerate() {
                        menu.item(entry.label.clone(), Action::Verb(position));
                    }
                    native = Some(Native {
                        id,
                        verbs: entries.into_iter().map(|e| e.verb).collect(),
                    });
                    menu.separator();
                }
                menu.item("Change Icon…", Action::ChangeIcon);
                if let Some(index) = index
                    && self.custom_icons.has(&self.icon_keys(index))
                {
                    menu.item("Reset Icon", Action::ResetIcon);
                }
                menu.separator();
                if entry.pin.is_some() {
                    menu.item("Remove from Dock", Action::Remove);
                } else {
                    menu.item("Keep in Dock", Action::Keep);
                }
                if !entry.windows.is_empty() {
                    let at = index.unwrap_or_default();
                    let can = |ids: Vec<isize>| !ids.is_empty();
                    menu.item_with(
                        "Hide",
                        "",
                        can(model::to_hide(&self.items, at)),
                        Some(Action::Hide),
                    );
                    menu.item_with(
                        "Hide Others",
                        "",
                        can(model::to_hide_others(&self.items, at)),
                        Some(Action::HideOthers),
                    );
                    menu.item("Close All Windows", Action::CloseAll);
                }
            }
        }
        (menu, native)
    }

    /// What Windows offers for the app in the Start menu (Uninstall, Pin to Start, whatever the
    /// app adds), beyond what this menu has itself, with the app's id in the apps folder.
    fn start_menu_entries(&self, index: usize) -> Option<(String, Vec<appmenu::Entry>)> {
        let pin = self.app_pin(index);
        // The dock has its own for these: the folder of the program, and a new window.
        let wanted = |id: String| {
            let entries: Vec<_> = appmenu::entries(&id)
                .into_iter()
                .filter(|e| {
                    !["OpenFileLocation", "OpenNewWindow"]
                        .iter()
                        .any(|v| v.eq_ignore_ascii_case(&e.verb))
                })
                .collect();
            (!entries.is_empty()).then_some((id, entries))
        };
        pin.and_then(|p| p.target.strip_prefix(APPS_FOLDER).map(str::to_string))
            .and_then(&wanted)
            // Most apps are known by the program they start.
            .or_else(|| {
                self.exe_path(index)
                    .and_then(|exe| appmenu::id_for_exe(&exe))
                    .and_then(&wanted)
            })
            .or_else(|| {
                let ids = pin.into_iter().flat_map(|p| p.ids.iter().cloned());
                let aumids = self.items[index]
                    .windows
                    .iter()
                    .filter_map(|w| w.aumid.clone());
                ids.chain(aumids).find_map(&wanted)
            })
    }

    fn menu(&mut self, x: f32, y: f32) -> Option<Request> {
        if self.press.is_some() {
            return None;
        }
        self.close_preview();
        let hit = self.hit(x, y);
        let (actions, native) = self.menu_entries(hit);
        let mut shown = Menu::new();
        shown.entries = actions.entries.clone();
        // Above the icon under the pointer, or above the glass.
        let top = hit
            .and_then(|index| self.display_order().iter().position(|&i| i == index))
            .map(|position| self.baseline() - self.current.slots[position].width)
            .unwrap_or_else(|| self.glass_top());
        let anchor = Anchor {
            x: self.screen.left + x as i32 - self.px(20.0) as i32,
            y: self.screen.bottom - (self.height - top + self.px(8.0)) as i32,
            above: true,
        };
        self.hide_label();
        self.menu = Some(Pending {
            actions,
            native,
            key: hit.map(|i| self.items[i].key.clone()),
            x,
        });
        self.update_region();
        Some(Request {
            menu: shown,
            anchor,
        })
    }

    pub fn is_menu_open(&self) -> bool {
        self.menu.is_some()
    }

    /// `choice` is the index of the chosen entry, if any.
    pub fn menu_closed(&mut self, gfx: &Gfx, choice: Option<usize>) -> Result<()> {
        let Some(pending) = self.menu.take() else {
            return Ok(());
        };
        if let Some(action) = choice.and_then(|i| pending.actions.action(i)) {
            self.refresh(gfx)?;
            let index = pending
                .key
                .and_then(|key| self.items.iter().position(|i| i.key == key));
            self.perform(gfx, action, index, pending.x, pending.native.as_ref())?;
        }
        self.check_pointer()
    }

    fn perform(
        &mut self,
        gfx: &Gfx,
        action: Action,
        index: Option<usize>,
        x: f32,
        native: Option<&Native>,
    ) -> Result<()> {
        match action {
            Action::Verb(position) => {
                if let Some(native) = native
                    && let Some(verb) = native.verbs.get(position)
                {
                    appmenu::invoke(self.owner, &native.id, verb);
                }
            }
            Action::Activate(window) => tasks::activate(window),
            Action::Quit => push(Command::Quit),
            Action::EditConfig => push(Command::OpenSettings),
            Action::EditPins => self.edit(&common::dock_file()),
            Action::EmptyTrash => {
                recycle::empty(self.owner);
                self.trash_changed(gfx)?;
            }
            Action::AddSeparator => {
                let at = self.insertion_at(x);
                self.pins.insert(at, Pin::Separator);
                self.pins_changed(gfx)?;
            }
            Action::NewInstance | Action::Elevated => {
                if let Some(index) = index {
                    self.launch(gfx, index, matches!(action, Action::Elevated))?;
                }
            }
            Action::Task(task) => {
                if let (Some(index), Some(exe)) = (index, index.and_then(|i| self.exe_path(i))) {
                    let pinned = self
                        .app_pin(index)
                        .map(|p| p.args.clone())
                        .unwrap_or_default();
                    apps::launch(self.owner, &exe, &jump::arguments(&pinned, task), false);
                }
            }
            Action::Open => {
                if let Some(index) = index {
                    self.activate(gfx, index)?;
                }
            }
            Action::ShowStack => {
                if let Some(index) = index {
                    self.folder_seen(gfx, index)?;
                    self.show_stack(index);
                }
            }
            Action::OpenFolder => {
                if let Some(index) = index {
                    self.folder_seen(gfx, index)?;
                    self.open_folder(index);
                }
            }
            Action::StackSort(_) | Action::StackView(_) => {
                if let Some(index) = index {
                    self.set_stack_look(gfx, index, action)?;
                }
            }
            Action::Keep => {
                if let Some(pin) = index.and_then(|i| self.pin_from_running(i)) {
                    self.pins.push(pin);
                    self.pins_changed(gfx)?;
                }
            }
            Action::Remove => {
                if let Some(pin) = index.and_then(|i| self.items[i].pin) {
                    self.pins.remove(pin);
                    self.pins_changed(gfx)?;
                }
            }
            Action::Reveal => {
                if let Some(index) = index {
                    let running = self.items[index].windows.first().map(|w| w.exe.clone());
                    let pinned = self.app_pin(index).map(|a| a.exe.clone());
                    if let Some(path) = running.into_iter().chain(pinned).find(|p| exists(p)) {
                        apps::reveal(self.owner, &path);
                    }
                }
            }
            Action::ChangeIcon | Action::ResetIcon => {
                if let Some(index) = index {
                    let keys = self.icon_keys(index);
                    push(if matches!(action, Action::ChangeIcon) {
                        Command::ChangeIcon(keys)
                    } else {
                        Command::ResetIcon(keys)
                    });
                }
            }
            Action::Hide | Action::HideOthers => {
                if let Some(index) = index {
                    let windows = if action == Action::Hide {
                        model::to_hide(&self.items, index)
                    } else {
                        model::to_hide_others(&self.items, index)
                    };
                    for window in windows {
                        tasks::minimize(window);
                    }
                }
            }
            Action::CloseAll => {
                if let Some(index) = index {
                    for window in &self.items[index].windows {
                        tasks::close(window.hwnd);
                    }
                }
            }
        }
        Ok(())
    }

    fn edit(&self, file: &std::path::Path) {
        apps::launch(
            self.owner,
            "notepad.exe",
            &format!("\"{}\"", file.display()),
            false,
        );
    }

    // ----- files dragged in from other programs -----

    /// Where the row opens up for files dragged to (x, y): at the pointer, but not over the
    /// Recycle Bin and not over an app that would open them.
    fn gap_for(&self, x: f32, y: f32, all_pinnable: bool) -> Option<usize> {
        match self.hit(x, y).map(|i| self.items[i].kind) {
            Some(Kind::Trash) => None,
            Some(Kind::App) if !all_pinnable => None,
            _ => Some((self.lead() + self.insertion_at(x)).min(self.items.len())),
        }
    }

    /// Files came over the dock: it comes up if it was hidden, and makes room.
    fn file_enter(&mut self, _gfx: &Gfx, paths: &[String], x: f32, y: f32) -> Result<()> {
        self.close_preview();
        self.hide_label();
        let all_pinnable = paths.iter().all(pinnable);
        log::info!("files dragged over the dock");
        self.file_drag = Some(FileDrag {
            all_pinnable,
            gap: None,
        });
        self.update_presence()?;
        self.update_region();
        self.file_over(x, y)
    }

    fn file_over(&mut self, x: f32, y: f32) -> Result<()> {
        let Some(all_pinnable) = self.file_drag.as_ref().map(|d| d.all_pinnable) else {
            return Ok(());
        };
        let gap = self.gap_for(x, y, all_pinnable);
        if let Some(drag) = self.file_drag.as_mut()
            && drag.gap != gap
        {
            drag.gap = gap;
            self.relayout()?;
        }
        Ok(())
    }

    /// The files went away: the row closes up, and the dock hides again if it is meant to.
    fn file_left(&mut self) -> Result<()> {
        if self.file_drag.take().is_some() {
            self.relayout()?;
            self.update_region();
            self.settle_later();
        }
        Ok(())
    }

    /// Files dropped from Explorer: onto the trash, onto an app, or to pin them.
    fn dropped(&mut self, gfx: &Gfx, paths: &[String], x: f32, y: f32) -> Result<()> {
        // Looked at before the row closes up again, so that it is the row the person saw.
        let hit = self.hit(x, y);
        let at = self.insertion_at(x);
        if self.file_drag.take().is_some() {
            self.relayout()?;
            self.update_region();
            self.settle_later();
        }
        match hit.map(|i| (i, self.items[i].kind)) {
            Some((_, Kind::Trash)) => {
                recycle::discard(self.owner, paths);
                return self.trash_changed(gfx);
            }
            Some((index, Kind::App)) if !paths.iter().all(pinnable) => {
                if let Some(app) = self.app_pin(index) {
                    let quoted: Vec<String> = paths.iter().map(|p| format!("\"{p}\"")).collect();
                    let args = format!("{} {}", app.args, quoted.join(" "));
                    apps::launch(self.owner, &app.target, args.trim(), false);
                }
                return Ok(());
            }
            _ => {}
        }
        let new: Vec<Pin> = paths.iter().filter_map(|p| pin_for_path(p)).collect();
        if !new.is_empty() {
            self.pins.splice(at..at, new);
            self.pins_changed(gfx)?;
        }
        Ok(())
    }

    // ----- diagnostics -----

    /// One line per item, for the log.
    pub fn describe(&self) -> String {
        self.items
            .iter()
            .enumerate()
            .map(|(i, item)| match item.kind {
                Kind::Separator => "|".to_string(),
                _ => format!("{}({})", self.name_of(i), item.windows.len()),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Shows the dock as if the pointer were `offset` logical pixels from its centre.
    /// For screenshots; the real pointer is not moved.
    pub fn preview_pointer(&mut self, gfx: &Gfx, offset: f32) -> Result<()> {
        let x = self.center() + offset * self.scale;
        let y = self.baseline() - 4.0;
        self.moved(gfx, x, y)
    }

    /// Hovers the first item whose name contains `name`, as if the pointer rested there.
    /// For screenshots of window previews.
    pub fn preview_named(&mut self, gfx: &Gfx, name: &str) -> Result<()> {
        let found = (0..self.items.len())
            .find(|&i| self.items[i].kind == Kind::App && self.name_of(i).contains(name));
        let Some(index) = found else {
            log::info!("no dock item named like {name}");
            return Ok(());
        };
        let x = self.center() + self.current.slots[index].center();
        log::info!(
            "previewing an item with {} window(s) at x={}",
            self.items[index].windows.len(),
            x as i32
        );
        self.moved(gfx, x, self.baseline() - 4.0)
    }
}

impl Drop for Dock {
    /// A repeating timer would otherwise keep firing at a dock that is no longer there.
    fn drop(&mut self) {
        for base in TIMER_SETTLE..=TIMER_PEEK_CHECK {
            self.stop_timer(base);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_dock_keeps_its_timer_ids() {
        assert_eq!(dock_timer(TIMER_SETTLE), Some((0, TIMER_SETTLE)));
        assert_eq!(dock_timer(TIMER_PEEK_CHECK), Some((0, TIMER_PEEK_CHECK)));
    }

    #[test]
    fn other_docks_have_their_own_timer_ids() {
        assert_eq!(
            dock_timer(TIMER_NAMES + TIMER_STRIDE),
            Some((1, TIMER_NAMES))
        );
        assert_eq!(
            dock_timer(TIMER_LAUNCH + 3 * TIMER_STRIDE),
            Some((3, TIMER_LAUNCH))
        );
    }

    #[test]
    fn timers_of_everything_else_are_not_the_docks() {
        // The controller's own (1..=6), the menu bar clock (20) and Launchpad (30).
        for id in [1, 2, 3, 4, 5, 6, 20, 30] {
            assert_eq!(dock_timer(id), None, "{id}");
            assert_eq!(dock_timer(id + TIMER_STRIDE), None, "{id}");
        }
    }
}
