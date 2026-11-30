//! The UI thread: message loop and global events.
//!
//! Window procedures never touch application state. They queue a [`Command`], and the
//! main loop acts on it. This rules out re-entrancy bugs, where an API call made while
//! handling one message delivers another one half way through.

use std::cell::{Cell, RefCell};
use std::error::Error;

use common::config::{self, Config};
use common::dock_file;
use shell::taskbar::{self, ShowWatcher};
use shell::tasks::{self, EventHooks};
use ui::gfx::Gfx;
use ui::theme::{self, Theme};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

use crate::dock::{self, Dock, DockEvent};

const CONTROLLER_CLASS: PCWSTR = w!("ImDock.Controller");
const INSTANCE_MUTEX: PCWSTR = w!(r"Local\ImDock.Instance");
const HOTKEY_QUIT: i32 = 1;
const WM_APP_SHELL_CHANGE: u32 = WM_APP + 1;

const TIMER_HIDE: usize = 1;
/// Window events come in bursts: act once, shortly after the first.
const TIMER_REFRESH: usize = 2;
const TIMER_PRESENCE: usize = 3;
const TIMER_TRASH: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Quit,
    TaskbarShown,
    ExplorerRestarted,
    DisplayChanged,
    Retheme,
    Dock(DockEvent),
    WindowsChanged,
    ForegroundChanged,
    ForegroundMoved,
    ShellChanged,
    Timer(usize),
}

thread_local! {
    static COMMANDS: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

pub fn push(command: Command) {
    COMMANDS.with_borrow_mut(|queue| {
        // Only the newest pointer position matters, and a repeated notice is one notice.
        match (queue.last_mut(), command) {
            (
                Some(Command::Dock(last @ DockEvent::Move(..))),
                Command::Dock(new @ DockEvent::Move(..)),
            ) => *last = new,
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
            w!("im-dock"),
            MB_OK | MB_ICONERROR,
        );
    }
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
        WM_TIMER => {
            // The launch timer repeats until the dock stops it; the rest fire once.
            if wp.0 != dock::TIMER_LAUNCH {
                unsafe {
                    let _ = KillTimer(Some(hwnd), wp.0);
                }
            }
            push(Command::Timer(wp.0));
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => push(Command::DisplayChanged),
        WM_SETTINGCHANGE => push(Command::Retheme),
        WM_APP_SHELL_CHANGE => push(Command::ShellChanged),
        WM_QUERYENDSESSION => return LRESULT(1),
        // The process may be ended as soon as this returns, so restore here and now.
        WM_ENDSESSION => {
            if wp.0 != 0 {
                taskbar::restore(&common::taskbar_state_file());
            }
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.get() => push(Command::ExplorerRestarted),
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
    // Events about carets, cursors, list items and so on are of no interest.
    if object != OBJID_WINDOW.0 || child != 0 {
        return;
    }
    match event {
        EVENT_SYSTEM_FOREGROUND => push(Command::ForegroundChanged),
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

struct App {
    controller: HWND,
    config: Config,
    theme: Theme,
    taskbar_watch: Option<ShowWatcher>,
    _window_hooks: EventHooks,
    /// Move events of the active window's process.
    location_hooks: Option<EventHooks>,
    /// Timers already running, so a stream of events cannot postpone them forever.
    pending: Vec<usize>,
    dock: Dock,
    gfx: Gfx,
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
        self.dock
            .configure(&self.gfx, self.config.dock.clone(), self.theme)
    }

    fn retheme(&mut self) -> Result<()> {
        if self.current_theme() != self.theme {
            self.configure_dock()?;
        }
        Ok(())
    }

    /// Something changed in the config directory.
    fn reload(&mut self) -> Result<()> {
        match dock_file::load(&common::dock_file()) {
            Ok(file) => self.dock.set_pins(&self.gfx, file.items)?,
            Err(e) => log::warn!("keeping the previous dock: {e}"),
        }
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
        let hide_changed = new.general.hide_taskbar != self.config.general.hide_taskbar;
        let dock_changed = new.dock != self.config.dock;
        self.config = new;
        if hide_changed {
            if self.config.general.hide_taskbar {
                self.hide_taskbar();
            } else {
                self.show_taskbar();
            }
        }
        if dock_changed {
            return self.configure_dock();
        }
        self.retheme()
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
                self.dock.refresh(&self.gfx)?;
                self.dock.update_presence()
            }
            TIMER_PRESENCE => self.dock.update_presence(),
            TIMER_TRASH => self.dock.trash_changed(&self.gfx),
            dock::TIMER_SETTLE => self.dock.settle(),
            dock::TIMER_LAUNCH => self.dock.check_launches(&self.gfx),
            dock::TIMER_TRACK => self.dock.start_tracking(),
            dock::TIMER_NAMES => self.dock.prepare_names(&self.gfx),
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
                log::info!("Explorer restarted");
                self.hide_taskbar();
                self.follow_foreground();
                Ok(())
            }
            Command::DisplayChanged => self.dock.display_changed(&self.gfx),
            Command::Retheme => self.retheme(),
            Command::Dock(event) => self.dock.handle(&self.gfx, event),
            Command::WindowsChanged => {
                self.soon(TIMER_REFRESH, 120);
                Ok(())
            }
            Command::ForegroundChanged => {
                self.follow_foreground();
                self.soon(TIMER_REFRESH, 120);
                self.dock.update_presence()
            }
            Command::ForegroundMoved => {
                self.soon(TIMER_PRESENCE, 150);
                Ok(())
            }
            Command::ShellChanged => {
                self.soon(TIMER_TRASH, 1000);
                Ok(())
            }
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
            unsafe {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    if message.message == WM_QUIT {
                        return Ok(());
                    }
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
    }
}

impl Drop for App {
    /// Also runs while unwinding from a panic.
    fn drop(&mut self) {
        self.show_taskbar();
    }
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
            w!("im-dock"),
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
    if shell::conflicts::mydockfinder_running() {
        log::warn!("MyDockFinder is running; exiting");
        error_box(
            "MyDockFinder masih berjalan. Keluar dari MyDockFinder dulu, lalu jalankan im-dock lagi.",
        );
        return Ok(());
    }
    log::info!("starting {}", env!("CARGO_PKG_VERSION"));

    // Undo whatever an interrupted earlier run left behind.
    taskbar::restore(&common::taskbar_state_file());

    config::ensure_exists(&common::config_file())?;
    let config = config::load(&common::config_file()).unwrap_or_else(|e| {
        log::warn!("using default settings: {e}");
        Config::default()
    });

    let gfx = Gfx::new()?;
    TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    let controller = create_controller()?;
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

    let dock = Dock::new(&gfx, controller, config.dock.clone(), theme, pins)?;
    shell::recycle::watch(controller, WM_APP_SHELL_CHANGE);
    let mut app = App {
        controller,
        config,
        theme,
        taskbar_watch: None,
        _window_hooks: EventHooks::window_list(Some(on_window_event)),
        location_hooks: None,
        pending: Vec::new(),
        dock,
        gfx,
    };
    app.follow_foreground();
    app.hide_taskbar();
    // For screenshots: magnify as if the pointer were this far from the centre.
    if let Some(offset) = std::env::var("IMDOCK_PREVIEW_POINTER")
        .ok()
        .and_then(|value| value.parse().ok())
    {
        app.dock.preview_pointer(&app.gfx, offset)?;
    }
    app.run(&watch)?;
    log::info!("exiting");
    Ok(())
}
