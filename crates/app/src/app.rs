//! The UI thread: message loop and global events.
//!
//! Window procedures never touch application state. They queue a [`Command`], and the
//! main loop acts on it. This rules out re-entrancy bugs, where an API call made while
//! handling one message delivers another one half way through.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::sync::Arc;

use common::config::{self, Config};
use common::custom_icons::{self, CustomIcons};
use common::dock_file::{self, AppPin};
use shell::center::Centerer;
use shell::monitors::{self, Monitor};
use shell::taskbar::{self, ShowWatcher};
use shell::tasks::{self, EventHooks};
use ui::gfx::Gfx;
use ui::theme::{self, Theme};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::corners::{self, Dwell};
use crate::dialog::{self, Dialog, DialogEvent};
use crate::dock::{self, DockEvent, Docks, PreviewEvent};
use crate::genie::{self, Genie};
use crate::launchpad::{self, Launchpad, LaunchpadEvent};
use crate::menubar::{self, BarEvent, MenuBar};
use crate::overflow::{self, Overflow, OverflowEvent};
use crate::panel::{Panel, PanelEvent};
use crate::popup::{Anchor, Entry, Menu, Outcome, Popup, PopupEvent};
use crate::quicklook::{self, QuickLook};
use crate::settings::{Settings, SettingsEvent};
use crate::spotlight::{self, Spotlight, SpotlightEvent};
use crate::stack::{self, Stack, StackEvent};

const CONTROLLER_CLASS: PCWSTR = w!("Lumidock.Controller");
const INSTANCE_MUTEX: PCWSTR = w!(r"Local\Lumidock.Instance");
const HOTKEY_QUIT: i32 = 1;
const HOTKEY_LAUNCHPAD: i32 = 2;
const HOTKEY_SPOTLIGHT: i32 = 3;
const WM_APP_SHELL_CHANGE: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const WM_APP_AUDIO: u32 = WM_APP + 3;
const WM_APP_NETWORK: u32 = WM_APP + 4;
const WM_APP_BLUETOOTH: u32 = WM_APP + 5;
const WM_APP_WORKER: u32 = WM_APP + 6;
const WM_APP_LAUNCHPAD: u32 = WM_APP + 7;
const WM_APP_APPS: u32 = WM_APP + 8;
/// Something started or stopped moving into or out of the dock.
const WM_APP_ANIMATING: u32 = WM_APP + 9;
const WM_APP_SETTINGS: u32 = WM_APP + 10;
const WM_APP_SPOTLIGHT_APPS: u32 = WM_APP + 11;
const WM_APP_STACK: u32 = WM_APP + 12;
const WM_APP_MEDIA: u32 = WM_APP + 14;
const WM_APP_QUICKLOOK: u32 = WM_APP + 15;
// + 16 is `dock::WM_APP_DOWNLOADS`.
const WM_APP_ICON_CHOSEN: u32 = WM_APP + 17;

const TIMER_HIDE: usize = 1;
/// Window events come in bursts: act once, shortly after the first.
const TIMER_REFRESH: usize = 2;
const TIMER_PRESENCE: usize = 3;
const TIMER_TRASH: usize = 4;
/// Reads the colour the menu bar follows.
const TIMER_BAR_COLOR: usize = 5;
/// Looks for new windows to center, and again while some are still settling.
const TIMER_CENTER: usize = 6;
/// Monitors came or went or changed: handled once the burst of messages is over.
const TIMER_DISPLAY: usize = 7;
/// How long the display must be quiet before it is laid out again. Windows reports one
/// change as several messages, and the monitors are not all ready at the first.
const DISPLAY_QUIET_MS: u32 = 500;
/// Looks at where the pointer is, while some corner of the screen has an action.
const TIMER_CORNERS: usize = 8;
const CORNER_POLL_MS: u32 = 100;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Quit,
    TaskbarShown,
    ExplorerRestarted,
    DisplayChanged,
    Retheme,
    /// From the dock whose window this is.
    Dock(isize, DockEvent),
    /// From the menu bar whose window this is.
    Bar(isize, BarEvent),
    Popup(PopupEvent),
    /// Restart, shut down or sign out: asked about first, then done.
    Session(shell::session::Action),
    Dialog(DialogEvent),
    Panel(PanelEvent),
    Overflow(OverflowEvent),
    Preview(isize, PreviewEvent),
    Launchpad(LaunchpadEvent),
    ToggleLaunchpad,
    Spotlight(SpotlightEvent),
    ToggleSpotlight,
    /// The app loader of Spotlight has results.
    SpotlightApps,
    Stack(StackEvent),
    /// Open the stack of a folder in the Dock.
    OpenStack(stack::Anchor),
    /// The loader of the stack has results.
    StackLoaded,
    /// New pictures of pinned folders are ready.
    FolderPiles,
    /// Choose a picture for the app known by these names (see `custom_icons::keys`).
    ChangeIcon(Vec<String>),
    /// The file window for it has been closed.
    IconChosen,
    /// Back to the app's own icon.
    ResetIcon(Vec<String>),
    /// The app loader has results.
    AppsLoaded,
    Animating(bool),
    Settings(SettingsEvent),
    OpenSettings,
    /// The system worker has answers.
    SystemReplies,
    WindowsChanged,
    /// This window flashes to ask for attention.
    WindowFlashed(isize),
    /// The number of downloads in the Downloads folder changed.
    DownloadsChanged,
    /// The window the system says came to the front; asking right then may still name the old one.
    ForegroundChanged(isize),
    ForegroundMoved,
    ShellChanged,
    TrayChanged,
    AudioChanged(usize),
    NetworkChanged,
    BluetoothChanged(usize),
    /// What is playing changed.
    MediaChanged,
    /// A file is to be looked at, or the look is over.
    QuickLook(quicklook::Request),
    /// The file to look at has been read.
    QuickLookLoaded,
    PowerChanged,
    Timer(usize),
}

/// Who asked for the open menu.
enum MenuOwner {
    Dock,
    /// The actions of the menu bar with this window, by entry.
    Bar(isize, Menu<menubar::Action>),
    Launchpad(Menu<launchpad::MenuAction>),
}

thread_local! {
    static COMMANDS: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    /// The message Windows sends to a registered shell hook window.
    static SHELL_HOOK: Cell<u32> = const { Cell::new(0) };
}

/// `HSHELL_FLASH`: a window flashes in the taskbar (`HSHELL_REDRAW` with the high bit).
const HSHELL_FLASH: usize = 0x8006;

pub fn push(command: Command) {
    COMMANDS.with_borrow_mut(|queue| {
        // Only the newest pointer position matters, and a repeated notice is one notice.
        match (queue.last_mut(), command) {
            (
                Some(Command::Dock(window, last @ DockEvent::Move(..))),
                Command::Dock(new_window, new @ DockEvent::Move(..)),
            ) if *window == new_window => *last = new,
            (
                Some(Command::Dock(window, last @ DockEvent::FileOver(..))),
                Command::Dock(new_window, new @ DockEvent::FileOver(..)),
            ) if *window == new_window => *last = new,
            (Some(Command::WindowsChanged), Command::WindowsChanged)
            | (Some(Command::ForegroundMoved), Command::ForegroundMoved) => {}
            (_, command) => queue.push(command),
        }
    });
}

pub fn error_box(text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(wide.as_ptr()),
            w!("lumidock"),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Whether a copy of the program has its controller window up.
pub fn is_running() -> bool {
    unsafe { FindWindowW(CONTROLLER_CLASS, None) }.is_ok()
}

pub fn quit_running_instance() {
    unsafe {
        match FindWindowW(CONTROLLER_CLASS, None) {
            Ok(hwnd) => {
                if let Err(e) = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) {
                    log::error!("could not ask the running instance to quit: {e}");
                }
            }
            Err(_) => log::info!("no running instance"),
        }
    }
}

extern "system" fn controller_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => push(Command::Quit),
        WM_HOTKEY if wp.0 == HOTKEY_QUIT as usize => push(Command::Quit),
        WM_HOTKEY if wp.0 == HOTKEY_LAUNCHPAD as usize => push(Command::ToggleLaunchpad),
        WM_HOTKEY if wp.0 == HOTKEY_SPOTLIGHT as usize => push(Command::ToggleSpotlight),
        WM_APP_SPOTLIGHT_APPS => push(Command::SpotlightApps),
        WM_APP_STACK => push(Command::StackLoaded),
        dock::WM_APP_FOLDER_PILE => push(Command::FolderPiles),
        dock::WM_APP_DOWNLOADS => push(Command::DownloadsChanged),
        WM_APP_LAUNCHPAD => push(Command::ToggleLaunchpad),
        WM_APP_APPS => push(Command::AppsLoaded),
        WM_APP_ANIMATING => push(Command::Animating(wp.0 != 0)),
        WM_APP_SETTINGS => push(Command::OpenSettings),
        WM_TIMER => {
            // The launch timer repeats until the dock stops it; the rest fire once.
            if wp.0 % dock::TIMER_STRIDE != dock::TIMER_LAUNCH {
                unsafe {
                    let _ = KillTimer(Some(hwnd), wp.0);
                }
            }
            push(Command::Timer(wp.0));
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => push(Command::DisplayChanged),
        WM_SETTINGCHANGE => push(Command::Retheme),
        WM_APP_SHELL_CHANGE => push(Command::ShellChanged),
        WM_APP_TRAY => push(Command::TrayChanged),
        WM_APP_AUDIO => push(Command::AudioChanged(wp.0)),
        WM_APP_NETWORK => push(Command::NetworkChanged),
        WM_APP_BLUETOOTH => push(Command::BluetoothChanged(wp.0)),
        WM_APP_MEDIA => push(Command::MediaChanged),
        WM_APP_QUICKLOOK => push(Command::QuickLookLoaded),
        WM_APP_ICON_CHOSEN => push(Command::IconChosen),
        WM_APP_WORKER => push(Command::SystemReplies),
        // Percentage, cable and power source changes all arrive as this.
        WM_POWERBROADCAST if wp.0 as u32 == PBT_APMPOWERSTATUSCHANGE => {
            push(Command::PowerChanged);
            return LRESULT(1);
        }
        WM_QUERYENDSESSION => return LRESULT(1),
        // The process may be ended as soon as this returns, so restore here and now.
        WM_ENDSESSION => {
            if wp.0 != 0 {
                taskbar::restore(&common::taskbar_state_file());
            }
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.get() => push(Command::ExplorerRestarted),
        _ if msg != 0 && msg == SHELL_HOOK.get() => {
            if wp.0 == HSHELL_FLASH {
                push(Command::WindowFlashed(lp.0));
            }
        }
        _ => return unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
    LRESULT(0)
}

unsafe extern "system" fn on_explorer_show(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object == OBJID_WINDOW.0 && taskbar::is_taskbar(hwnd) {
        push(Command::TaskbarShown);
    }
}

unsafe extern "system" fn on_window_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    // The desktop reorders its children when any top-level window changes place.
    if event == EVENT_OBJECT_REORDER {
        if hwnd == unsafe { GetDesktopWindow() } {
            push(Command::ForegroundMoved);
        }
        return;
    }
    // Events about carets, cursors, list items and so on are of no interest.
    if object != OBJID_WINDOW.0 || child != 0 {
        return;
    }
    match event {
        EVENT_SYSTEM_FOREGROUND => push(Command::ForegroundChanged(hwnd.0 as isize)),
        EVENT_SYSTEM_MOVESIZEEND => push(Command::ForegroundMoved),
        EVENT_OBJECT_LOCATIONCHANGE => {
            if tasks::foreground() == hwnd.0 as isize {
                push(Command::ForegroundMoved);
            }
        }
        // A destroyed window can no longer be asked whether it was top-level.
        EVENT_OBJECT_DESTROY => push(Command::WindowsChanged),
        _ => {
            if unsafe { GetAncestor(hwnd, GA_ROOT) } == hwnd {
                push(Command::WindowsChanged);
            }
        }
    }
}

/// Signalled when something in the config directory changes.
struct DirectoryWatch(HANDLE);

impl DirectoryWatch {
    fn new(path: &std::path::Path) -> Result<Self> {
        let path = HSTRING::from(path.as_os_str());
        let filter = FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME;
        unsafe { FindFirstChangeNotificationW(&path, false, filter) }.map(Self)
    }
}

impl Drop for DirectoryWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = FindCloseChangeNotification(self.0);
        }
    }
}

/// How the animation thread reaches the main loop.
fn animating_notice(controller: HWND) -> crate::genie::Notify {
    (controller.0 as isize, WM_APP_ANIMATING)
}

struct App {
    controller: HWND,
    config: Config,
    /// The pictures chosen for single apps (`icons.toml`).
    custom_icons: Arc<CustomIcons>,
    /// The app whose picture is being chosen in a file window, and the answer to come.
    choosing_icon: Option<(Vec<String>, std::sync::mpsc::Receiver<Option<String>>)>,
    theme: Theme,
    /// The colour along the top of the active window, while the menu bar follows it.
    window_color: Option<[u8; 3]>,
    /// Whether to read it once more soon: a window that has just come forward may not
    /// have painted yet.
    recolor_again: bool,
    taskbar_watch: Option<ShowWatcher>,
    _window_hooks: EventHooks,
    /// Windows met so far, for centering the new ones.
    centerer: Centerer,
    /// Move events of the active window's process.
    location_hooks: Option<EventHooks>,
    /// Timers already running, so a stream of events cannot postpone them forever.
    pending: Vec<usize>,
    /// Distinguishes a restarted Explorer from our own request for tray icons.
    explorer: Option<u32>,
    menu_owner: Option<MenuOwner>,
    popup: Popup,
    dialog: Dialog,
    panel: Panel,
    /// The tray icons kept behind the menu bar's arrow.
    overflow: Overflow,
    settings: Settings,
    launchpad: Launchpad,
    spotlight: Spotlight,
    stack: Stack,
    quicklook: QuickLook,
    /// How long the pointer has rested in a corner of the screen.
    dwell: Dwell,
    /// The monitors' rectangles, for telling the corners of the screen.
    corner_rects: Vec<RECT>,
    /// For the clock `dwell` counts by.
    started: std::time::Instant,
    bar: Option<MenuBar>,
    /// The menu bars of the other monitors, which have a few segments only.
    extra_bars: Vec<MenuBar>,
    /// Minimize and restore animations; `None` when switched off.
    genie: Option<Genie>,
    docks: Docks,
    gfx: Gfx,
}

fn new_bar(
    gfx: &Gfx,
    controller: HWND,
    settings: config::MenuBar,
    theme: Theme,
    secondary: Option<Monitor>,
) -> Result<MenuBar> {
    let messages = menubar::Messages {
        tray: WM_APP_TRAY,
        audio: WM_APP_AUDIO,
        network: WM_APP_NETWORK,
        bluetooth: WM_APP_BLUETOOTH,
        media: WM_APP_MEDIA,
    };
    let bar = MenuBar::new(gfx, controller, messages, settings, theme, secondary)?;
    log::info!("menu bar: {}", bar.describe());
    Ok(bar)
}

impl App {
    fn hide_taskbar(&mut self) {
        if !self.config.general.hide_taskbar {
            return;
        }
        if let Err(e) = taskbar::enable_autohide(&common::taskbar_state_file()) {
            log::error!("leaving the taskbar alone, cannot record its state: {e}");
            return;
        }
        self.taskbar_watch = ShowWatcher::new(Some(on_explorer_show));
        if self.taskbar_watch.is_none() {
            log::warn!("cannot watch Explorer; the taskbar may reappear");
        }
        self.start_timer(TIMER_HIDE, taskbar::SETTLE_MS);
    }

    fn start_timer(&self, id: usize, delay_ms: u32) {
        unsafe {
            SetTimer(Some(self.controller), id, delay_ms, None);
        }
    }

    /// Starts a one-shot timer unless it is already counting down.
    fn soon(&mut self, id: usize, delay_ms: u32) {
        if !self.pending.contains(&id) {
            self.pending.push(id);
            self.start_timer(id, delay_ms);
        }
    }

    fn show_taskbar(&mut self) {
        self.taskbar_watch = None;
        unsafe {
            let _ = KillTimer(Some(self.controller), TIMER_HIDE);
        }
        taskbar::restore(&common::taskbar_state_file());
    }

    fn current_theme(&self) -> Theme {
        Theme::resolve(&self.config.appearance, theme::system_prefers_dark())
    }

    fn configure_dock(&mut self) -> Result<()> {
        self.theme = self.current_theme();
        self.docks.configure(
            &self.gfx,
            self.config.dock.clone(),
            self.theme.tinted(&self.config.dock.color),
            self.config.launchpad.show_in_dock,
        )
    }

    /// The theme of the menu bar: with its own colour, or that of the window under it.
    fn bar_theme(&self) -> Theme {
        let color = &self.config.menubar.color;
        if config::follows_window(color) {
            // The window's own colour, as it is: nothing of the wallpaper may show through.
            self.window_color
                .map_or(self.theme, |rgb| self.theme.tinted_rgb(rgb).solid())
        } else {
            self.theme.tinted(color)
        }
    }

    /// While the menu bar follows the window under it: reads the colour along the top of
    /// the active window and lets the bar take it on.
    fn follow_window_color(&mut self) -> Result<()> {
        if !config::follows_window(&self.config.menubar.color) || self.bar.is_none() {
            return Ok(());
        }
        // Opening one of our own menus or windows must not change the colour.
        if tasks::foreground_is_own() {
            return Ok(());
        }
        let scale = unsafe { GetDpiForWindow(self.controller) }.max(96) as f32 / 96.0;
        let bar = (self.config.menubar.height * scale).round() as i32;
        // Only a maximized window gives its colour, even when a smaller window (a file
        // dialog, say) is the active one; with none, the bar looks as it does on the desktop.
        let Some(backdrop) = tasks::maximized_backdrop().filter(|b| !b.fullscreen) else {
            return self.apply_window_color(None);
        };
        let Some(area) = strip_of(backdrop.rect, primary_screen(), bar, scale) else {
            return self.apply_window_color(None);
        };
        // A window in front of the strip would be read instead of the maximized one.
        if backdrop.in_front.iter().any(|front| overlaps(*front, area)) {
            return Ok(());
        }
        let found = match ui::capture::screen_color(area) {
            Ok(color) => Some(color),
            Err(e) => {
                log::debug!("window colour unreadable: {e}");
                None
            }
        };
        self.apply_window_color(found)
    }

    /// Takes on `new` unless it is hardly different from what the bar has.
    fn apply_window_color(&mut self, new: Option<[u8; 3]>) -> Result<()> {
        let close = match (self.window_color, new) {
            (Some(a), Some(b)) => a.iter().zip(&b).all(|(x, y)| x.abs_diff(*y) <= 4),
            (None, None) => true,
            _ => false,
        };
        if close {
            return Ok(());
        }
        self.window_color = new;
        log::info!(
            "menu bar follows the window: {}",
            new.map_or("theme color".to_string(), |[r, g, b]| format!(
                "#{r:02X}{g:02X}{b:02X}"
            ))
        );
        let theme = self.bar_theme();
        self.with_bar(|bar, gfx| bar.retint(gfx, theme))
    }

    /// Creates, reconfigures or removes the menu bars to match the settings.
    fn configure_bar(&mut self) -> Result<()> {
        self.configure_main_bar()?;
        self.sync_bars()
    }

    /// The theme of the menu bars of the other monitors. They have no window of their own to
    /// follow: with a colour that follows the window, they keep the plain theme.
    fn secondary_bar_theme(&self) -> Theme {
        let color = &self.config.menubar.color;
        if config::follows_window(color) {
            self.theme
        } else {
            self.theme.tinted(color)
        }
    }

    /// Gives each monitor that should have a secondary menu bar one, and takes it from the
    /// others: those that are the primary monitor, are unplugged, or are not wanted.
    fn sync_bars(&mut self) -> Result<()> {
        let primary = monitors::primary().handle;
        let wanted: Vec<Monitor> = if self.bar.is_some()
            && self.config.menubar.enabled
            && self.config.general.displays == config::Displays::All
        {
            monitors::list()
                .into_iter()
                .filter(|m| m.handle != primary)
                .collect()
        } else {
            Vec::new()
        };
        let have: Vec<isize> = self
            .extra_bars
            .iter()
            .map(MenuBar::monitor_handle)
            .collect();
        let want: Vec<isize> = wanted.iter().map(|m| m.handle).collect();
        let changes = monitors::changes(&have, &want);
        self.extra_bars
            .retain(|bar| !changes.remove.contains(&bar.monitor_handle()));
        let settings = self.config.menubar.clone();
        let theme = self.secondary_bar_theme();
        for bar in &mut self.extra_bars {
            // One bar's trouble must not keep the others from being set up.
            if let Err(e) = bar.configure(&self.gfx, settings.clone(), theme) {
                log::error!("menu bar of another monitor not configured: {e}");
            }
        }
        for monitor in wanted
            .into_iter()
            .filter(|m| changes.add.contains(&m.handle))
        {
            log::info!(
                "menu bar for the monitor at ({}, {})",
                monitor.rect.left,
                monitor.rect.top
            );
            match new_bar(
                &self.gfx,
                self.controller,
                settings.clone(),
                theme,
                Some(monitor),
            ) {
                Ok(bar) => self.extra_bars.push(bar),
                Err(e) => log::error!("no menu bar for that monitor: {e}"),
            }
        }
        Ok(())
    }

    fn configure_main_bar(&mut self) -> Result<()> {
        let settings = self.config.menubar.clone();
        let bar_theme = self.bar_theme();
        match &mut self.bar {
            Some(bar) if settings.enabled => {
                let result = bar.configure(&self.gfx, settings, bar_theme);
                self.soon(TIMER_BAR_COLOR, 150);
                result
            }
            Some(_) => {
                self.bar = None;
                Ok(())
            }
            None if settings.enabled => {
                self.bar = Some(new_bar(
                    &self.gfx,
                    self.controller,
                    settings,
                    bar_theme,
                    None,
                )?);
                Ok(())
            }
            None => Ok(()),
        }
    }

    /// The monitors have stopped changing: lay everything out for the ones there are now.
    /// Each step is tried even if an earlier one failed, so one monitor's trouble does not
    /// leave the others half done.
    fn display_settled(&mut self) -> Result<()> {
        self.close_menu()?;
        self.launchpad.close(false);
        self.spotlight.close(false);
        self.stack.close(false);
        self.quicklook.hide();
        self.settings.close();
        if let Some(genie) = &mut self.genie {
            genie.display_changed();
        }
        log::info!("display changed: {} monitor(s)", monitors::list().len());
        let displays = self.config.general.displays;
        let results = [
            self.docks.display_changed(&self.gfx, displays),
            self.sync_bars(),
            self.with_bars(MenuBar::display_changed),
        ];
        // A monitor that has just been plugged in gets a taskbar of Explorer's; hide it too.
        if self.config.general.hide_taskbar {
            self.soon(TIMER_HIDE, taskbar::SETTLE_MS);
        }
        self.watch_corners();
        let presence = self.update_presence();
        let mut failed = None;
        for result in results.into_iter().chain([presence]) {
            if let Err(e) = result {
                log::error!("after the display change: {e}");
                failed.get_or_insert(e);
            }
        }
        failed.map_or(Ok(()), Err)
    }

    fn retheme(&mut self) -> Result<()> {
        if self.current_theme() != self.theme {
            self.close_menu()?;
            self.configure_dock()?;
            if self.bar.is_some() {
                self.configure_bar()?;
            }
        }
        Ok(())
    }

    /// Something changed in the config directory.
    fn reload(&mut self) -> Result<()> {
        match dock_file::load(&common::dock_file()) {
            Ok(file) => self.docks.set_pins(&self.gfx, file.items)?,
            Err(e) => log::warn!("keeping the previous dock: {e}"),
        }
        self.reload_custom_icons()?;
        let new = match config::load(&common::config_file()) {
            Ok(new) => new,
            Err(e) => {
                log::warn!("keeping the previous settings: {e}");
                return Ok(());
            }
        };
        if new == self.config {
            return Ok(());
        }
        log::info!("config reloaded");
        self.close_menu()?;
        let hide_changed = new.general.hide_taskbar != self.config.general.hide_taskbar;
        let displays_changed = new.general.displays != self.config.general.displays;
        let dock_changed = new.dock != self.config.dock
            || new.launchpad.show_in_dock != self.config.launchpad.show_in_dock;
        let hotkey_changed = new.launchpad.hotkey != self.config.launchpad.hotkey;
        let corners_changed = new.hotcorners != self.config.hotcorners;
        let spotlight_changed = new.spotlight != self.config.spotlight;
        let bar_changed = new.menubar != self.config.menubar;
        let windows_changed = new.windows != self.config.windows;
        self.config = new;
        if hide_changed {
            if self.config.general.hide_taskbar {
                self.hide_taskbar();
            } else {
                self.show_taskbar();
            }
        }
        if displays_changed {
            self.docks
                .sync_monitors(&self.gfx, self.config.general.displays)?;
            self.sync_bars()?;
        }
        if dock_changed {
            self.configure_dock()?;
        }
        if hotkey_changed {
            register_launchpad_hotkey(self.controller, &self.config.launchpad.hotkey);
        }
        if corners_changed {
            self.watch_corners();
        }
        if spotlight_changed {
            register_spotlight_hotkey(self.controller, &self.config.spotlight);
            if !self.config.spotlight.enabled {
                self.spotlight.close(false);
            }
        }
        self.retheme()?;
        if bar_changed {
            self.configure_bar()?;
        }
        if windows_changed {
            // The old one releases its hooks and thread first.
            self.genie = None;
            self.genie = Genie::start(&self.config.windows, animating_notice(self.controller));
        }
        self.settings
            .config_changed(&self.gfx, self.theme, self.config.clone())?;
        Ok(())
    }

    // ----- icons chosen per app -----

    /// Reads `icons.toml` again and gives the dock and Launchpad what changed.
    fn reload_custom_icons(&mut self) -> Result<()> {
        match custom_icons::load(&common::icons_file()) {
            Ok(icons) => self.use_custom_icons(icons),
            Err(e) => {
                log::warn!("keeping the previous icons: {e}");
                Ok(())
            }
        }
    }

    fn use_custom_icons(&mut self, icons: CustomIcons) -> Result<()> {
        if icons == *self.custom_icons {
            return Ok(());
        }
        log::info!("icons.toml: pictures changed");
        self.custom_icons = Arc::new(icons);
        self.docks
            .set_custom_icons(&self.gfx, self.custom_icons.clone())?;
        self.launchpad
            .set_custom_icons(&self.gfx, self.custom_icons.clone())
    }

    /// Opens a file window to ask which picture the app known by `keys` is to show. It runs on
    /// a thread of its own, so that the dock and the bars go on working while it is up.
    fn change_icon(&mut self, keys: Vec<String>) -> Result<()> {
        if keys.is_empty() {
            log::warn!("change icon: nothing identifies this app");
            return Ok(());
        }
        if self.choosing_icon.is_some() {
            // One window at a time; the one that is up asks the question already.
            return Ok(());
        }
        // A file window belongs to Launchpad while that is up, or it would hide behind it.
        let owner = if self.launchpad.is_open() {
            self.launchpad.hwnd().0 as isize
        } else {
            0
        };
        let (outbox, answer) = std::sync::mpsc::channel();
        let notify = system::Notify::new(self.controller, WM_APP_ICON_CHOSEN);
        let spawned = std::thread::Builder::new()
            .name("icon-picker".into())
            .spawn(move || {
                let chosen = shell::picker::choose_picture(HWND(owner as *mut _));
                let _ = outbox.send(chosen);
                notify.post(0);
            });
        match spawned {
            Ok(_) => {
                self.launchpad.set_picking(owner != 0);
                self.choosing_icon = Some((keys, answer));
            }
            Err(e) => log::warn!("change icon: no thread for the file window: {e}"),
        }
        Ok(())
    }

    /// The file window is closed: remembers the picture chosen in it, if any.
    fn icon_chosen(&mut self) -> Result<()> {
        let Some((keys, answer)) = self.choosing_icon.take() else {
            return Ok(());
        };
        self.launchpad.set_picking(false);
        let Ok(Some(picture)) = answer.try_recv() else {
            return Ok(());
        };
        let mut icons = (*self.custom_icons).clone();
        icons.set(&keys, &picture);
        self.save_custom_icons(icons)
    }

    fn reset_icon(&mut self, keys: Vec<String>) -> Result<()> {
        let mut icons = (*self.custom_icons).clone();
        icons.remove(&keys);
        self.save_custom_icons(icons)
    }

    fn save_custom_icons(&mut self, icons: CustomIcons) -> Result<()> {
        if let Err(e) = custom_icons::save(&common::icons_file(), &icons) {
            log::error!("icons.toml not saved: {e}");
        }
        self.use_custom_icons(icons)
    }

    // ----- menus -----

    fn open_menu(&mut self, owner: MenuOwner, entries: Vec<Entry>, anchor: Anchor) -> Result<()> {
        // On the monitor the menu opens on, which is the one of the bar or dock it came from.
        let monitor = monitors::at_point(anchor.x, anchor.y);
        let (scale, screen) = (monitor.scale(), monitor.rect);
        self.menu_owner = Some(owner);
        self.popup
            .open(&self.gfx, &self.theme, scale, screen, entries, anchor)
    }

    /// Closes the drop-down menu, the control center and the tray icons, whichever is open.
    fn close_menu(&mut self) -> Result<()> {
        self.popup.close();
        if self.panel.is_open() || self.overflow.is_open() {
            self.panel.close();
            self.overflow.close();
            self.panel_closed()?;
        }
        self.menu_finished(None)
    }

    fn overflow_event(&mut self, event: OverflowEvent) -> Result<()> {
        let Some(outcome) = self.overflow.handle(&self.gfx, event)? else {
            return Ok(());
        };
        let Some(bar) = &mut self.bar else {
            return Ok(());
        };
        bar.menu_closed()?;
        if let overflow::Outcome::Chosen(key, button) = outcome {
            bar.tray_click(key, button);
        }
        Ok(())
    }

    fn panel_closed(&mut self) -> Result<()> {
        match &mut self.bar {
            Some(bar) => bar.menu_closed(),
            None => Ok(()),
        }
    }

    fn panel_event(&mut self, event: PanelEvent) -> Result<()> {
        let speaker = self.bar.as_ref().and_then(MenuBar::speaker);
        if self.panel.handle(&self.gfx, event, speaker)? {
            self.panel_closed()?;
        }
        Ok(())
    }

    fn panel_system_changed(&mut self) -> Result<()> {
        let speaker = self.bar.as_ref().and_then(MenuBar::speaker);
        self.panel.system_changed(&self.gfx, speaker)
    }

    /// The popup is gone; tell its owner what was chosen.
    fn menu_finished(&mut self, choice: Option<usize>) -> Result<()> {
        match self.menu_owner.take() {
            Some(MenuOwner::Dock) => self.docks.menu_closed(&self.gfx, choice),
            Some(MenuOwner::Bar(window, actions)) => {
                let Some(bar) = pick_bar(&mut self.bar, &mut self.extra_bars, window) else {
                    return Ok(());
                };
                bar.menu_closed()?;
                if let Some(action) = choice.and_then(|i| actions.action(i)) {
                    bar.perform(action);
                }
                Ok(())
            }
            Some(MenuOwner::Launchpad(actions)) => {
                let chosen = choice.and_then(|i| actions.action(i));
                let request = self.launchpad.menu_closed(chosen);
                self.launchpad_request(request)
            }
            None => Ok(()),
        }
    }

    /// Asks first when the action would lose work; Lock and Sleep just happen.
    fn session(&mut self, action: shell::session::Action) -> Result<()> {
        if !dialog::needs_question(action) {
            shell::session::perform(action);
            return Ok(());
        }
        // On the monitor the pointer is on: the menu that asked is there.
        let monitor = monitors::at_cursor();
        self.dialog.open(
            &self.gfx,
            &self.theme,
            monitor.scale(),
            monitor.rect,
            action,
        )
    }

    fn dialog_event(&mut self, event: DialogEvent) -> Result<()> {
        if let Some(dialog::Outcome::Confirmed(action)) = self.dialog.handle(event)? {
            shell::session::perform(action);
        }
        Ok(())
    }

    fn popup_event(&mut self, event: PopupEvent) -> Result<()> {
        match self.popup.handle(event)? {
            Some(Outcome::Chosen(index)) => self.menu_finished(Some(index)),
            Some(Outcome::Dismissed) => self.menu_finished(None),
            None => Ok(()),
        }
    }

    /// A menu, the control center or the tray icons are showing.
    fn floating_open(&self) -> bool {
        self.menu_owner.is_some() || self.panel.is_open() || self.overflow.is_open()
    }

    fn dock_event(&mut self, window: isize, event: DockEvent) -> Result<()> {
        // A click on the dock closes whatever menu is open.
        let click = matches!(event, DockEvent::Down(..) | DockEvent::Menu(..));
        if click && self.floating_open() {
            self.close_menu()?;
        }
        if let Some(request) = self.docks.handle(&self.gfx, window, event)? {
            self.open_menu(MenuOwner::Dock, request.menu.entries, request.anchor)?;
        }
        Ok(())
    }

    fn bar_event(&mut self, window: isize, event: BarEvent) -> Result<()> {
        let press = matches!(event, BarEvent::Press(..));
        if press && self.docks.is_menu_open() {
            self.close_menu()?;
        }
        let Some(bar) = pick_bar(&mut self.bar, &mut self.extra_bars, window) else {
            return Ok(());
        };
        if bar.is_open_title(&event) {
            return self.close_menu();
        }
        // Moving from one drop-down to another replaces it: closing first would lose
        // track of which segment is open and flicker the focus.
        match bar.handle(&self.gfx, event)? {
            Some(menubar::Request::Menu(request)) => {
                self.panel.close();
                self.overflow.close();
                let entries = request.menu.entries.clone();
                self.open_menu(
                    MenuOwner::Bar(window, request.menu),
                    entries,
                    request.anchor,
                )
            }
            Some(menubar::Request::Panel(page, corner)) => {
                let (screen, scale) = bar.screen();
                self.popup.close();
                self.overflow.close();
                self.menu_owner = None;
                self.panel.open(
                    &self.gfx,
                    self.theme,
                    scale,
                    screen,
                    page,
                    corner,
                    bar.speaker(),
                )
            }
            Some(menubar::Request::Overflow(icons, corner)) => {
                let (screen, scale) = bar.screen();
                self.popup.close();
                self.panel.close();
                self.menu_owner = None;
                self.overflow
                    .open(&self.gfx, &self.theme, scale, screen, icons, corner)
            }
            // A click on something else on the bar dismisses what is floating.
            None if press && self.floating_open() => self.close_menu(),
            None => Ok(()),
        }
    }

    fn open_settings(&mut self) -> Result<()> {
        self.close_menu()?;
        self.launchpad.close(false);
        let monitor = monitors::at_cursor();
        self.settings.open(
            &self.gfx,
            self.theme,
            self.config.clone(),
            monitor.scale(),
            monitor.rect,
        )?;
        // Our own windows raise no events for the dock.
        self.soon(TIMER_REFRESH, 120);
        Ok(())
    }

    // ----- launchpad -----

    fn toggle_launchpad(&mut self) -> Result<()> {
        if self.launchpad.is_open() {
            self.launchpad.close(true);
            return Ok(());
        }
        self.close_menu()?;
        // On the monitor the pointer is on: where the hotkey was pressed or the dock clicked.
        let monitor = monitors::at_cursor();
        let hidden = self.config.launchpad.hidden.clone();
        self.launchpad.open(
            &self.gfx,
            self.theme,
            self.docks.icon_theme(),
            monitor.scale(),
            monitor.rect,
            hidden,
        )
    }

    // ----- spotlight -----

    fn toggle_spotlight(&mut self) -> Result<()> {
        if self.spotlight.is_open() {
            self.spotlight.close(true);
            return Ok(());
        }
        if !self.config.spotlight.enabled {
            return Ok(());
        }
        self.close_menu()?;
        self.launchpad.close(false);
        // On the monitor the pointer is on, where the shortcut was pressed.
        let monitor = monitors::at_cursor();
        let hidden = self.config.launchpad.hidden.clone();
        let folders = self
            .config
            .spotlight
            .files
            .then(|| self.config.spotlight.folders.clone());
        self.spotlight.find_files_in(folders);
        self.spotlight
            .search_web_with(&self.config.spotlight.web_search);
        self.spotlight.open(
            &self.gfx,
            self.theme,
            self.docks.icon_theme(),
            self.custom_icons.clone(),
            &monitor,
            hidden,
        )
    }

    fn spotlight_event(&mut self, event: SpotlightEvent) -> Result<()> {
        match self.spotlight.handle(&self.gfx, event)? {
            Some(spotlight::Request::Run(command)) => self.run_spotlight_command(command),
            None => Ok(()),
        }
    }

    /// Spotlight has closed; this does what it was asked.
    fn run_spotlight_command(&mut self, command: spotlight::engine::Command) -> Result<()> {
        use spotlight::engine::Command as Do;
        match command {
            Do::Session(action) => self.session(action),
            Do::EmptyTrash => {
                shell::recycle::empty(self.controller);
                Ok(())
            }
            Do::WindowsSettings => {
                shell::apps::launch(self.controller, "ms-settings:", "", false);
                Ok(())
            }
            Do::Settings => self.open_settings(),
            Do::Launchpad => self.toggle_launchpad(),
            Do::Quit => {
                push(Command::Quit);
                Ok(())
            }
        }
    }

    // ----- hot corners -----

    /// Starts or stops watching the pointer, as the corners have actions or not; and learns
    /// where the monitors are.
    fn watch_corners(&mut self) {
        self.corner_rects = monitors::list().iter().map(|m| m.rect).collect();
        if self.config.hotcorners.any() {
            self.soon(TIMER_CORNERS, CORNER_POLL_MS);
        } else {
            self.dwell.spent(0, None);
        }
    }

    fn corner_tick(&mut self) -> Result<()> {
        let settings = self.config.hotcorners.clone();
        if !settings.any() {
            return Ok(());
        }
        // Again first, so that a failure below does not end the watching.
        self.soon(TIMER_CORNERS, CORNER_POLL_MS);
        let mut at = POINT::default();
        if unsafe { GetCursorPos(&mut at) }.is_err() {
            return Ok(());
        }
        let now = self.started.elapsed().as_millis() as u64;
        let corner = corners::at(&self.corner_rects, at.x, at.y);
        // With a button down a window is being dragged (to snap it, say): not a gesture.
        let held = unsafe {
            GetAsyncKeyState(i32::from(VK_LBUTTON.0)) < 0
                || GetAsyncKeyState(i32::from(VK_RBUTTON.0)) < 0
        };
        if held {
            self.dwell.spent(now, corner);
            return Ok(());
        }
        let Some(corner) = self.dwell.feed(now, corner, settings.delay_ms.into()) else {
            return Ok(());
        };
        use crate::corners::Corner;
        use common::config::CornerAction;
        let action = match corner {
            Corner::TopLeft => settings.top_left,
            Corner::TopRight => settings.top_right,
            Corner::BottomLeft => settings.bottom_left,
            Corner::BottomRight => settings.bottom_right,
        };
        // A game or video in full screen keeps its corners.
        if action == CornerAction::None || tasks::foreground_state().fullscreen {
            return Ok(());
        }
        log::info!("hot corner {corner:?}: {action:?}");
        match action {
            CornerAction::None => Ok(()),
            CornerAction::TaskView => {
                shell::keys::send("win+tab");
                Ok(())
            }
            CornerAction::Desktop => {
                shell::keys::send("win+d");
                Ok(())
            }
            CornerAction::Launchpad => self.toggle_launchpad(),
            CornerAction::Spotlight => self.toggle_spotlight(),
        }
    }

    fn launchpad_request(&mut self, request: Option<launchpad::Request>) -> Result<()> {
        match request {
            Some(launchpad::Request::Menu(menu, anchor)) => {
                let entries = menu.entries.clone();
                self.open_menu(MenuOwner::Launchpad(menu), entries, anchor)
            }
            Some(launchpad::Request::Pin(app)) => {
                let target = app.target();
                let pin = AppPin {
                    name: app.name,
                    exe: shell::apps::program_behind(&target).unwrap_or_default(),
                    ids: vec![app.id],
                    target,
                    ..Default::default()
                };
                self.docks.add_pin(&self.gfx, pin)
            }
            Some(launchpad::Request::ChangeIcon(keys)) => {
                push(Command::ChangeIcon(keys));
                Ok(())
            }
            Some(launchpad::Request::ResetIcon(keys)) => {
                push(Command::ResetIcon(keys));
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn launchpad_event(&mut self, event: LaunchpadEvent) -> Result<()> {
        // A click on the sheet while its menu is open only closes the menu.
        if self.launchpad.is_menu_open() {
            if matches!(event, LaunchpadEvent::Click(..)) {
                self.close_menu()?;
            }
            return Ok(());
        }
        let request = self.launchpad.handle(&self.gfx, event)?;
        self.launchpad_request(request)
    }

    fn with_bar(&mut self, act: impl FnOnce(&mut MenuBar, &Gfx) -> Result<()>) -> Result<()> {
        match &mut self.bar {
            Some(bar) => act(bar, &self.gfx),
            None => Ok(()),
        }
    }

    /// Like `with_bar`, for the menu bars of the other monitors as well.
    fn with_bars(&mut self, act: impl Fn(&mut MenuBar, &Gfx) -> Result<()>) -> Result<()> {
        if let Some(bar) = &mut self.bar {
            act(bar, &self.gfx)?;
        }
        for bar in &mut self.extra_bars {
            act(bar, &self.gfx)?;
        }
        Ok(())
    }

    // ----- events -----

    fn update_presence(&mut self) -> Result<()> {
        // While our menu has the focus, the "active window" tells nothing.
        if self.popup.is_open()
            || self.dialog.is_open()
            || self.panel.is_open()
            || self.overflow.is_open()
            || self.launchpad.is_open()
            || self.spotlight.is_open()
            || self.stack.is_open()
        {
            return Ok(());
        }
        if let Some(genie) = &mut self.genie {
            genie.set_fullscreen(tasks::foreground_state().fullscreen);
        }
        if let Some(bar) = &mut self.bar {
            bar.update_presence();
        }
        for bar in &mut self.extra_bars {
            bar.update_presence();
        }
        self.docks.update_presence()
    }

    /// Puts windows that have just opened in the middle of the screen, once they have
    /// stopped moving. Windows seen while the setting is off are noted too, so that turning
    /// it on moves nothing already open.
    fn center_new_windows(&mut self) {
        let windows = &self.config.windows;
        let on = windows.center_new;
        let waiting = self
            .centerer
            .poll(|exe| on && !genie::excluded(exe, &windows.exclude));
        if waiting > 0 {
            self.soon(TIMER_CENTER, 150);
        }
    }

    fn timer(&mut self, id: usize) -> Result<()> {
        self.pending.retain(|&pending| pending != id);
        match id {
            TIMER_HIDE => {
                if self.config.general.hide_taskbar {
                    taskbar::hide_windows();
                }
                Ok(())
            }
            TIMER_REFRESH => {
                self.docks.refresh(&self.gfx)?;
                self.update_presence()
            }
            TIMER_CENTER => {
                self.center_new_windows();
                Ok(())
            }
            TIMER_PRESENCE => self.update_presence(),
            TIMER_DISPLAY => self.display_settled(),
            TIMER_CORNERS => self.corner_tick(),
            TIMER_BAR_COLOR => {
                let result = self.follow_window_color();
                if std::mem::take(&mut self.recolor_again) {
                    self.soon(TIMER_BAR_COLOR, 700);
                }
                result
            }
            TIMER_TRASH => self.docks.trash_changed(&self.gfx),
            id if dock::dock_timer(id).is_some() => {
                self.docks.timer(&self.gfx, id).unwrap_or(Ok(()))
            }
            launchpad::TIMER_RELEASE => self.launchpad.release(),
            menubar::TIMER_CLOCK => self.with_bars(MenuBar::tick),
            _ => Ok(()),
        }
    }

    fn follow_foreground(&mut self) {
        self.location_hooks = Some(EventHooks::location(
            tasks::foreground(),
            Some(on_window_event),
        ));
    }

    /// Returns false when the application should exit.
    fn handle(&mut self, command: Command) -> bool {
        let what = format!("{command:?}");
        let result = match command {
            Command::Quit => return false,
            Command::TaskbarShown => {
                self.start_timer(TIMER_HIDE, 150);
                Ok(())
            }
            Command::ExplorerRestarted => {
                let explorer = taskbar::explorer_pid();
                if explorer != self.explorer {
                    self.explorer = explorer;
                    log::info!("Explorer restarted");
                    self.hide_taskbar();
                    self.follow_foreground();
                }
                Ok(())
            }
            Command::DisplayChanged => {
                // Not `soon`: every message restarts the wait, so the last one decides.
                self.start_timer(TIMER_DISPLAY, DISPLAY_QUIET_MS);
                Ok(())
            }
            Command::Retheme => self.retheme(),
            Command::Dock(window, event) => self.dock_event(window, event),
            Command::Bar(window, event) => self.bar_event(window, event),
            Command::Popup(event) => self.popup_event(event),
            Command::Session(action) => self.session(action),
            Command::Dialog(event) => self.dialog_event(event),
            Command::Panel(event) => self.panel_event(event),
            Command::Overflow(event) => self.overflow_event(event),
            Command::Preview(window, event) => self.docks.preview_event(&self.gfx, window, event),
            Command::Launchpad(event) => self.launchpad_event(event),
            Command::ToggleLaunchpad => self.toggle_launchpad(),
            Command::Spotlight(event) => self.spotlight_event(event),
            Command::ToggleSpotlight => self.toggle_spotlight(),
            Command::SpotlightApps => self.spotlight.loaded(&self.gfx),
            Command::Stack(event) => self.stack.handle(&self.gfx, event),
            Command::OpenStack(anchor) => {
                self.stack.open(self.current_theme(), anchor);
                Ok(())
            }
            Command::StackLoaded => self.stack.loaded(&self.gfx),
            Command::FolderPiles => self.docks.piles_ready(&self.gfx),
            Command::ChangeIcon(keys) => self.change_icon(keys),
            Command::IconChosen => self.icon_chosen(),
            Command::ResetIcon(keys) => self.reset_icon(keys),
            Command::AppsLoaded => self.launchpad.loaded(&self.gfx),
            Command::Animating(animating) => self.docks.hold_visible(animating),
            Command::Settings(event) => {
                let was_open = self.settings.is_open();
                let result = self.settings.handle(&self.gfx, event);
                if was_open != self.settings.is_open() {
                    self.soon(TIMER_REFRESH, 120);
                }
                result
            }
            Command::OpenSettings => self.open_settings(),
            Command::SystemReplies => self.panel.collect(&self.gfx),
            Command::WindowsChanged => {
                self.soon(TIMER_CENTER, 150);
                self.soon(TIMER_REFRESH, 120);
                Ok(())
            }
            Command::WindowFlashed(window) => self.docks.flashed(&self.gfx, window),
            Command::DownloadsChanged => self.docks.downloads_changed(&self.gfx),
            Command::ForegroundChanged(window) => {
                self.follow_foreground();
                self.soon(TIMER_REFRESH, 120);
                self.recolor_again = true;
                self.soon(TIMER_BAR_COLOR, 150);
                self.docks
                    .attended(&self.gfx, window)
                    .and_then(|()| self.with_bars(|bar, gfx| bar.foreground_changed(gfx, window)))
                    .and_then(|()| self.update_presence())
            }
            Command::ForegroundMoved => {
                self.soon(TIMER_PRESENCE, 150);
                self.soon(TIMER_BAR_COLOR, 400);
                Ok(())
            }
            Command::ShellChanged => {
                self.soon(TIMER_TRASH, 1000);
                Ok(())
            }
            Command::TrayChanged => self.with_bar(MenuBar::tray_changed),
            Command::AudioChanged(what) => self
                .with_bar(|bar, gfx| bar.audio_changed(gfx, what))
                .and_then(|()| self.panel_system_changed()),
            Command::NetworkChanged => self.with_bar(MenuBar::network_changed),
            Command::MediaChanged => self.with_bar(MenuBar::media_changed),
            Command::QuickLook(quicklook::Request::Show(path)) => {
                let monitor = monitors::at_cursor();
                self.quicklook.show(self.theme, &path, &monitor);
                Ok(())
            }
            Command::QuickLook(quicklook::Request::Hide) => {
                self.quicklook.hide();
                Ok(())
            }
            Command::QuickLookLoaded => self.quicklook.loaded(&self.gfx),
            Command::BluetoothChanged(state) => {
                self.with_bar(|bar, gfx| bar.bluetooth_changed(gfx, state))
            }
            Command::PowerChanged => self
                .with_bar(MenuBar::power_changed)
                .and_then(|()| self.panel_system_changed()),
            Command::Timer(id) => self.timer(id),
        };
        // One failed feature must not take the whole application down.
        if let Err(e) = result {
            log::error!("{what} failed: {e}");
        }
        true
    }

    /// Returns false when the application should exit.
    fn drain(&mut self) -> bool {
        // Handling a command may queue more, hence the loop.
        loop {
            let pending = COMMANDS.with_borrow_mut(std::mem::take);
            if pending.is_empty() {
                if let Some(genie) = &mut self.genie {
                    genie.update(&self.docks.targets(), &self.docks.windows());
                }
                return true;
            }
            for command in pending {
                if !self.handle(command) {
                    return false;
                }
            }
        }
    }

    fn run(&mut self, watch: &DirectoryWatch) -> Result<()> {
        let mut message = MSG::default();
        loop {
            if !self.drain() {
                return Ok(());
            }
            if self.docks.animating() {
                if let Err(e) = self.docks.frame(&self.gfx) {
                    log::error!("dock frame failed: {e}");
                }
                // Handling messages hands the new frame to the compositor.
                if !pump(&mut message) {
                    return Ok(());
                }
                unsafe {
                    let _ = DwmFlush();
                }
                continue;
            }
            let woke = unsafe {
                MsgWaitForMultipleObjectsEx(
                    Some(&[watch.0]),
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            if woke == WAIT_FAILED {
                return Err(windows::core::Error::from_thread());
            }
            if woke == WAIT_OBJECT_0 {
                unsafe { FindNextChangeNotification(watch.0)? };
                if let Err(e) = self.reload() {
                    log::error!("applying the changed files failed: {e}");
                }
            }
            if !pump(&mut message) {
                return Ok(());
            }
        }
    }
}

/// Dispatches what is waiting; false once the application was told to quit.
fn pump(message: &mut MSG) -> bool {
    unsafe {
        while PeekMessageW(message, None, 0, 0, PM_REMOVE).as_bool() {
            if message.message == WM_QUIT {
                return false;
            }
            let _ = TranslateMessage(message);
            DispatchMessageW(message);
        }
    }
    true
}

impl Drop for App {
    /// Also runs while unwinding from a panic.
    fn drop(&mut self) {
        self.show_taskbar();
    }
}

fn primary_screen() -> RECT {
    shell::monitors::primary().rect
}

/// The menu bar with this window: the main one, or one of the other monitors'.
fn pick_bar<'a>(
    main: &'a mut Option<MenuBar>,
    extra: &'a mut [MenuBar],
    window: isize,
) -> Option<&'a mut MenuBar> {
    main.iter_mut()
        .chain(extra.iter_mut())
        .find(|bar| bar.hwnd().0 as isize == window)
}

fn overlaps(a: RECT, b: RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

/// The thin strip inside the top of `frame` that the menu bar takes its colour from: below
/// the bar (which may cover the top of a maximized window), without the rounded corners.
fn strip_of(frame: RECT, screen: RECT, bar: i32, scale: f32) -> Option<RECT> {
    let inset = (8.0 * scale) as i32;
    let left = frame.left.max(screen.left) + inset;
    let right = frame.right.min(screen.right) - inset;
    // A few pixels in, clear of the window's edge; thin, so that it stays inside the title
    // bar and does not reach the menu or toolbar below it.
    let top = frame.top.max(screen.top + bar) + (3.0 * scale) as i32;
    let bottom = (top + (8.0 * scale) as i32)
        .min(frame.bottom)
        .min(screen.bottom);
    (right - left >= 40 && bottom - top >= 4).then_some(RECT {
        left,
        top,
        right,
        bottom,
    })
}

/// Replaces the Launchpad shortcut; empty text means none.
fn register_launchpad_hotkey(controller: HWND, shortcut: &str) {
    register_hotkey(controller, HOTKEY_LAUNCHPAD, "launchpad", shortcut);
}

/// Replaces the Spotlight shortcut; none while Spotlight is off.
fn register_spotlight_hotkey(controller: HWND, spotlight: &config::Spotlight) {
    let shortcut = if spotlight.enabled {
        spotlight.hotkey.as_str()
    } else {
        ""
    };
    register_hotkey(controller, HOTKEY_SPOTLIGHT, "spotlight", shortcut);
}

fn register_hotkey(controller: HWND, id: i32, what: &str, shortcut: &str) {
    unsafe {
        // Fails if none was registered, which is fine.
        let _ = UnregisterHotKey(Some(controller), id);
    }
    if shortcut.trim().is_empty() {
        return;
    }
    let Some((modifiers, key)) = shell::keys::hotkey(shortcut) else {
        log::warn!("{what} hotkey {shortcut:?} is not a shortcut");
        return;
    };
    let modifiers = modifiers | MOD_NOREPEAT;
    let registered = unsafe { RegisterHotKey(Some(controller), id, modifiers, key.into()) };
    if let Err(e) = registered {
        log::warn!("{what} hotkey {shortcut} is taken by another program: {e}");
    }
}

/// `--launchpad`: ask the running instance to open or close Launchpad.
pub fn toggle_launchpad_of_running_instance() {
    unsafe {
        let Ok(hwnd) = FindWindowW(CONTROLLER_CLASS, None) else {
            log::info!("no running instance");
            return;
        };
        // Lets it take the keyboard focus for the search field.
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        if let Err(e) = PostMessageW(Some(hwnd), WM_APP_LAUNCHPAD, WPARAM(0), LPARAM(0)) {
            log::error!("could not reach the running instance: {e}");
        }
    }
}

pub fn open_settings_of_running_instance() {
    unsafe {
        let Ok(hwnd) = FindWindowW(CONTROLLER_CLASS, None) else {
            log::info!("no running instance");
            return;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        if let Err(e) = PostMessageW(Some(hwnd), WM_APP_SETTINGS, WPARAM(0), LPARAM(0)) {
            log::error!("could not reach the running instance: {e}");
        }
    }
}

/// Waits (not for ever) until Explorer has its taskbar, which logon may take a while
/// to bring.
pub fn wait_for_taskbar() {
    let begin = std::time::Instant::now();
    while taskbar::explorer_pid().is_none() && begin.elapsed().as_secs() < 90 {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    log::info!(
        "started at logon; taskbar after {} s",
        begin.elapsed().as_secs()
    );
}

fn create_controller() -> Result<HWND> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(controller_proc),
            hInstance: instance,
            lpszClassName: CONTROLLER_CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        // A hidden top-level window, not a message-only one: it must receive broadcasts.
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CONTROLLER_CLASS,
            w!("lumidock"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
    }
}

pub fn run() -> std::result::Result<(), Box<dyn Error>> {
    // Held until the process ends.
    let _mutex = unsafe { CreateMutexW(None, false, INSTANCE_MUTEX)? };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        log::info!("already running");
        return Ok(());
    }
    if shell::conflicts::other_dock_running() {
        log::warn!("another dock is running; exiting");
        error_box("Another dock is still running. Quit it first, then start lumidock again.");
        return Ok(());
    }
    log::info!("starting {}", env!("CARGO_PKG_VERSION"));
    log::info!(
        "sleep: {}",
        if shell::session::has_modern_standby() {
            "modern standby (lock, then display off)"
        } else {
            "classic suspend"
        }
    );

    // Undo whatever an interrupted earlier run left behind.
    shell::peek::cancel();
    shell::transitions::restore_all();
    taskbar::restore(&common::taskbar_state_file());

    config::ensure_exists(&common::config_file())?;
    let config = config::load(&common::config_file()).unwrap_or_else(|e| {
        log::warn!("using default settings: {e}");
        Config::default()
    });

    // OLE, for files dragged over the dock from other programs; before anything else may start
    // COM on this thread in another way.
    if let Err(e) = unsafe { windows::Win32::System::Ole::OleInitialize(None) } {
        log::warn!("OLE did not start, so the dock only sees files dropped on it: {e}");
    }
    let gfx = Gfx::new()?;
    TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    let controller = create_controller()?;
    // Windows that flash for attention are told to the shell hook windows only.
    SHELL_HOOK.set(unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) });
    if !unsafe { RegisterShellHookWindow(controller) }.as_bool() {
        log::warn!("no badges on the dock: the shell hook did not register");
    }
    let theme = Theme::resolve(&config.appearance, theme::system_prefers_dark());
    let pins = dock::load_pins();
    // Watch only after our own first writes.
    let watch = DirectoryWatch::new(&common::config_dir())?;

    let modifiers = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
    if let Err(e) =
        unsafe { RegisterHotKey(Some(controller), HOTKEY_QUIT, modifiers, u32::from(b'Q')) }
    {
        log::warn!("emergency hotkey Ctrl+Alt+Shift+Q is taken by another program: {e}");
    }

    // The watchdog must exist before the first change it may have to undo.
    crate::watchdog::spawn()?;

    // The bar is optional: without it the dock still works. It reserves its strip
    // before the dock measures the screen.
    let bar = if config.menubar.enabled {
        new_bar(
            &gfx,
            controller,
            config.menubar.clone(),
            theme.tinted(&config.menubar.color),
            None,
        )
        .inspect_err(|e| log::error!("no menu bar: {e}"))
        .ok()
    } else {
        None
    };
    let docks = Docks::new(
        &gfx,
        controller,
        config.general.displays,
        config.dock.clone(),
        theme.tinted(&config.dock.color),
        pins,
        config.launchpad.show_in_dock,
    )?;
    shell::recycle::watch(controller, WM_APP_SHELL_CHANGE);
    let popup = Popup::new(&gfx)?;
    let dialog = Dialog::new(&gfx)?;
    let apps_loaded = system::Notify::new(controller, WM_APP_APPS);
    // Created after the dock and bar, so it covers them.
    let launchpad = Launchpad::new(&gfx, controller, theme, apps_loaded)?;
    register_launchpad_hotkey(controller, &config.launchpad.hotkey);
    let spotlight = Spotlight::new(
        &gfx,
        controller,
        theme,
        system::Notify::new(controller, WM_APP_SPOTLIGHT_APPS),
    )?;
    register_spotlight_hotkey(controller, &config.spotlight);
    let stack = Stack::new(
        &gfx,
        controller,
        theme,
        system::Notify::new(controller, WM_APP_STACK),
    )?;
    // After the stack and Spotlight, so that it lies over them.
    let quicklook = QuickLook::new(
        &gfx,
        theme,
        system::Notify::new(controller, WM_APP_QUICKLOOK),
    )?;
    let notify = system::Notify::new(controller, WM_APP_WORKER);
    let panel = Panel::new(&gfx, controller, theme, notify)?;
    let overflow = Overflow::new(&gfx, theme)?;
    let settings = Settings::new(&gfx, controller, theme)?;
    let genie = Genie::start(&config.windows, animating_notice(controller));
    let mut app = App {
        controller,
        config,
        custom_icons: Arc::default(),
        choosing_icon: None,
        theme,
        window_color: None,
        recolor_again: false,
        taskbar_watch: None,
        _window_hooks: EventHooks::window_list(Some(on_window_event)),
        centerer: Centerer::new(),
        location_hooks: None,
        pending: Vec::new(),
        explorer: taskbar::explorer_pid(),
        menu_owner: None,
        popup,
        dialog,
        launchpad,
        spotlight,
        stack,
        quicklook,
        dwell: Dwell::default(),
        corner_rects: Vec::new(),
        started: std::time::Instant::now(),
        panel,
        overflow,
        settings,
        bar,
        extra_bars: Vec::new(),
        genie,
        docks,
        gfx,
    };
    app.reload_custom_icons()?;
    app.sync_bars()?;
    app.watch_corners();
    app.follow_foreground();
    app.hide_taskbar();
    app.soon(TIMER_BAR_COLOR, 600);
    // For screenshots: magnify as if the pointer were this far from the centre.
    if let Some(offset) = std::env::var("LUMIDOCK_PREVIEW_POINTER")
        .ok()
        .and_then(|value| value.parse().ok())
    {
        app.docks.preview_pointer(&app.gfx, offset)?;
    }
    // For the peek test: peek at the previewed window without a pointer on it.
    if std::env::var_os("LUMIDOCK_PREVIEW_PEEK").is_some() {
        app.docks.peek_on_preview();
    }
    if let Ok(name) = std::env::var("LUMIDOCK_PREVIEW_ITEM") {
        app.docks.preview_named(&app.gfx, &name)?;
    }
    // For screenshots and tests: show the question asked before a restart, shut down or
    // sign out. Nothing is confirmed by this.
    if let Ok(name) = std::env::var("LUMIDOCK_PREVIEW_DIALOG") {
        use shell::session::Action;
        let action = match name.as_str() {
            "shutdown" => Action::ShutDown,
            "signout" => Action::SignOut,
            _ => Action::Restart,
        };
        app.session(action)?;
    }
    app.run(&watch)?;
    log::info!("exiting");
    Ok(())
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

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn the_strip_starts_below_the_bar_and_clear_of_the_corners() {
        // A maximized window reaching up under a 35 px bar.
        let strip = strip_of(rect(0, 26, 1920, 1080), SCREEN, 35, 1.0).unwrap();
        assert_eq!((strip.left, strip.top), (8, 38));
        assert_eq!((strip.right, strip.bottom), (1912, 46));
        // A floating window keeps its own top.
        let strip = strip_of(rect(300, 200, 900, 700), SCREEN, 35, 1.0).unwrap();
        assert_eq!((strip.top, strip.bottom), (203, 211));
        // The strip scales with the display.
        let strip = strip_of(rect(300, 200, 900, 700), SCREEN, 44, 1.25).unwrap();
        assert_eq!(strip.bottom - strip.top, 10);
    }

    #[test]
    fn no_strip_where_there_is_nothing_to_read() {
        // Too narrow, hidden under the bar, or off the screen.
        assert!(strip_of(rect(0, 100, 30, 400), SCREEN, 35, 1.0).is_none());
        assert!(strip_of(rect(0, 0, 800, 30), SCREEN, 35, 1.0).is_none());
        assert!(strip_of(rect(0, 100, 800, 105), SCREEN, 35, 1.0).is_none());
        assert!(strip_of(rect(2000, 100, 2600, 400), SCREEN, 35, 1.0).is_none());
    }
}
