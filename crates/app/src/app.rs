//! The UI thread: message loop, global events and (for now) a placeholder panel.
//!
//! Window procedures never touch application state. They queue a [`Command`], and the
//! main loop acts on it. This rules out re-entrancy bugs, where an API call made while
//! handling one message delivers another one half way through.

use std::cell::{Cell, RefCell};
use std::error::Error;

use common::config::{self, Config};
use shell::taskbar::{self, ShowWatcher};
use ui::gfx::Gfx;
use ui::glass::GlassPanel;
use ui::theme::{self, Theme};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CONTROLLER_CLASS: PCWSTR = w!("ImDock.Controller");
const PANEL_CLASS: PCWSTR = w!("ImDock.Panel");
const INSTANCE_MUTEX: PCWSTR = w!(r"Local\ImDock.Instance");
const HOTKEY_QUIT: i32 = 1;
const TIMER_HIDE: usize = 1;
const MENU_CONFIG: usize = 1;
const MENU_QUIT: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Command {
    Quit,
    HideTaskbar,
    TaskbarShown,
    ExplorerRestarted,
    Relayout,
    Retheme,
    Menu,
}

thread_local! {
    static COMMANDS: RefCell<Vec<Command>> = const { RefCell::new(Vec::new()) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

fn push(command: Command) {
    COMMANDS.with_borrow_mut(|queue| queue.push(command));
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
        WM_TIMER if wp.0 == TIMER_HIDE => {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_HIDE);
            }
            push(Command::HideTaskbar);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => push(Command::Relayout),
        WM_SETTINGCHANGE => push(Command::Retheme),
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

extern "system" fn panel_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_RBUTTONUP => push(Command::Menu),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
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
    watcher: Option<ShowWatcher>,
    panel: GlassPanel,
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
        self.watcher = ShowWatcher::new(Some(on_explorer_show));
        if self.watcher.is_none() {
            log::warn!("cannot watch Explorer; the taskbar may reappear");
        }
        self.schedule_hide(taskbar::SETTLE_MS);
    }

    fn schedule_hide(&self, delay_ms: u32) {
        unsafe {
            SetTimer(Some(self.controller), TIMER_HIDE, delay_ms, None);
        }
    }

    fn show_taskbar(&mut self) {
        self.watcher = None;
        unsafe {
            let _ = KillTimer(Some(self.controller), TIMER_HIDE);
        }
        taskbar::restore(&common::taskbar_state_file());
    }

    /// Placeholder until the dock arrives: a pill at the bottom centre of the primary screen.
    fn layout(&self) -> Result<()> {
        let scale = unsafe { GetDpiForWindow(self.panel.hwnd()) }.max(96) as f32 / 96.0;
        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            let handle = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            GetMonitorInfoW(handle, &mut monitor).ok()?;
        }
        let (width, height) = ((320.0 * scale) as i32, (64.0 * scale) as i32);
        let left = (monitor.rcMonitor.left + monitor.rcMonitor.right - width) / 2;
        let bottom = monitor.rcMonitor.bottom - (8.0 * scale) as i32;
        let rect = RECT {
            left,
            top: bottom - height,
            right: left + width,
            bottom,
        };
        self.panel.set_bounds(rect, 22.0 * scale)?;
        self.panel.set_theme(&self.theme)?;

        let label = self.gfx.compositor.CreateSpriteVisual()?;
        label.SetSize(self.panel.content().Size()?)?;
        label.SetBrush(&self.gfx.text(
            "im-dock  ·  klik kanan",
            15.0 * scale,
            self.theme.text,
            width as f32,
            height as f32,
        )?)?;
        let children = self.panel.content().Children()?;
        children.RemoveAll()?;
        children.InsertAtTop(&label)
    }

    fn retheme(&mut self) -> Result<()> {
        let theme = Theme::resolve(&self.config.appearance, theme::system_prefers_dark());
        if theme != self.theme {
            self.theme = theme;
            self.layout()?;
        }
        Ok(())
    }

    fn reload_config(&mut self) -> Result<()> {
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
        self.config = new;
        if hide_changed {
            if self.config.general.hide_taskbar {
                self.hide_taskbar();
            } else {
                self.show_taskbar();
            }
        }
        self.retheme()
    }

    fn menu(&self) -> Result<()> {
        unsafe {
            let menu = CreatePopupMenu()?;
            AppendMenuW(menu, MF_STRING, MENU_CONFIG, w!("Buka config"))?;
            AppendMenuW(menu, MF_SEPARATOR, 0, None)?;
            AppendMenuW(
                menu,
                MF_STRING,
                MENU_QUIT,
                w!("Keluar im-dock\tCtrl+Alt+Shift+Q"),
            )?;
            let mut at = POINT::default();
            GetCursorPos(&mut at)?;
            // Without a foreground window the menu would not close on an outside click.
            let _ = SetForegroundWindow(self.controller);
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN;
            let choice =
                TrackPopupMenu(menu, flags, at.x, at.y, None, self.controller, None).0 as usize;
            DestroyMenu(menu)?;
            match choice {
                MENU_CONFIG => {
                    let path = HSTRING::from(common::config_file().as_os_str());
                    ShellExecuteW(
                        None,
                        w!("open"),
                        w!("notepad.exe"),
                        &path,
                        None,
                        SW_SHOWNORMAL,
                    );
                }
                MENU_QUIT => push(Command::Quit),
                _ => {}
            }
        }
        Ok(())
    }

    /// Returns false when the application should exit.
    fn handle(&mut self, command: Command) -> bool {
        let result = match command {
            Command::Quit => return false,
            Command::HideTaskbar => {
                if self.config.general.hide_taskbar {
                    taskbar::hide_windows();
                }
                Ok(())
            }
            Command::TaskbarShown => {
                self.schedule_hide(150);
                Ok(())
            }
            Command::ExplorerRestarted => {
                log::info!("Explorer restarted");
                self.hide_taskbar();
                Ok(())
            }
            Command::Relayout => self.layout(),
            Command::Retheme => self.retheme(),
            Command::Menu => self.menu(),
        };
        // One failed feature must not take the whole application down.
        if let Err(e) = result {
            log::error!("{command:?} failed: {e}");
        }
        true
    }

    fn run(&mut self, watch: &DirectoryWatch) -> Result<()> {
        let mut message = MSG::default();
        loop {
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
                if let Err(e) = self.reload_config() {
                    log::error!("applying the new config failed: {e}");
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
            // Handling a command may queue more, hence the loop.
            loop {
                let pending = COMMANDS.with_borrow_mut(std::mem::take);
                if pending.is_empty() {
                    break;
                }
                for command in pending {
                    if !self.handle(command) {
                        return Ok(());
                    }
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
    let watch = DirectoryWatch::new(&common::config_dir())?;
    let theme = Theme::resolve(&config.appearance, theme::system_prefers_dark());
    let panel = GlassPanel::new(&gfx, PANEL_CLASS, Some(panel_proc))?;

    let modifiers = MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT;
    if let Err(e) =
        unsafe { RegisterHotKey(Some(controller), HOTKEY_QUIT, modifiers, u32::from(b'Q')) }
    {
        log::warn!("emergency hotkey Ctrl+Alt+Shift+Q is taken by another program: {e}");
    }

    // The watchdog must exist before the first change it may have to undo.
    crate::watchdog::spawn()?;

    let mut app = App {
        controller,
        config,
        theme,
        watcher: None,
        panel,
        gfx,
    };
    app.layout()?;
    app.panel.show();
    app.hide_taskbar();
    app.run(&watch)?;
    log::info!("exiting");
    Ok(())
}
