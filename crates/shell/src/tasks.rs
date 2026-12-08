//! The windows a taskbar would list, which application each belongs to, and what can be
//! done with them.

use std::collections::HashMap;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, PWSTR};

use crate::monitors;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    /// Application User Model ID, if the window or its process declares one.
    pub aumid: Option<String>,
    /// Full path of the executable; empty if it cannot be read.
    pub exe: String,
    pub minimized: bool,
}

/// What decides whether a window gets a place on the dock.
#[derive(Debug, Default)]
pub struct WindowFacts {
    pub visible: bool,
    /// Hidden by DWM: another virtual desktop, or a suspended Store app.
    pub cloaked: bool,
    pub owned: bool,
    pub ex_style: u32,
    pub has_title: bool,
    pub class: String,
}

const SHELL_CLASSES: [&str; 5] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
];

/// Windows of this program that are listed like those of any application.
const LISTED_OWN_CLASSES: [&str; 1] = ["Lumidock.Settings"];

/// The rules the Windows taskbar follows.
pub fn is_app_window(facts: &WindowFacts) -> bool {
    let has = |style: WINDOW_EX_STYLE| facts.ex_style & style.0 != 0;
    let forced = has(WS_EX_APPWINDOW);
    facts.visible
        && !facts.cloaked
        && facts.has_title
        && !SHELL_CLASSES.contains(&facts.class.as_str())
        && (forced || (!facts.owned && !has(WS_EX_TOOLWINDOW) && !has(WS_EX_NOACTIVATE)))
}

pub fn handle(hwnd: isize) -> HWND {
    HWND(hwnd as *mut _)
}

fn class_of(hwnd: HWND) -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetClassNameW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

fn title_of(hwnd: HWND) -> String {
    let mut buffer = [0u16; 512];
    let length = unsafe { GetWindowTextW(hwnd, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let read = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        )
    };
    read.is_ok() && cloaked != 0
}

pub(crate) fn facts_of(hwnd: HWND) -> WindowFacts {
    unsafe {
        // Cheap tests first: most top-level windows are invisible.
        if !IsWindowVisible(hwnd).as_bool() {
            return WindowFacts::default();
        }
        WindowFacts {
            visible: true,
            cloaked: is_cloaked(hwnd),
            owned: GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()),
            ex_style: GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
            has_title: GetWindowTextLengthW(hwnd) > 0,
            class: class_of(hwnd),
        }
    }
}

fn process_path(process: HANDLE) -> String {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let result = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )
    };
    match result {
        Ok(()) => String::from_utf16_lossy(&buffer[..length as usize]),
        Err(_) => String::new(),
    }
}

fn process_aumid(process: HANDLE) -> Option<String> {
    let mut buffer = [0u16; 512];
    let mut length = buffer.len() as u32;
    let status = unsafe {
        GetApplicationUserModelId(process, &mut length, Some(PWSTR(buffer.as_mut_ptr())))
    };
    // `length` includes the terminator.
    (status == ERROR_SUCCESS && length > 1)
        .then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
}

fn window_aumid(hwnd: HWND) -> Option<String> {
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let id = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        id.filter(|id| !id.is_empty())
    }
}

#[derive(Clone)]
struct Identity {
    pid: u32,
    exe: String,
    aumid: Option<String>,
}

/// Full path of a process's executable; empty if it cannot be read.
pub fn executable_of(pid: u32) -> String {
    let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return String::new();
    };
    let path = process_path(process);
    unsafe {
        let _ = CloseHandle(process);
    }
    path
}

fn identify(hwnd: HWND, pid: u32) -> Identity {
    let mut exe = String::new();
    let mut packaged = None;
    if let Ok(process) = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        exe = process_path(process);
        packaged = process_aumid(process);
        unsafe {
            let _ = CloseHandle(process);
        }
    }
    Identity {
        pid,
        exe,
        aumid: window_aumid(hwnd).or(packaged),
    }
}

/// Lists app windows, remembering each window's identity so that is read only once.
#[derive(Default)]
pub struct Scanner {
    known: HashMap<isize, Identity>,
}

unsafe extern "system" fn collect(hwnd: HWND, out: LPARAM) -> BOOL {
    // SAFETY: `out` is the Vec passed by `top_level_windows`, alive for the whole call.
    let list = unsafe { &mut *(out.0 as *mut Vec<HWND>) };
    list.push(hwnd);
    true.into()
}

pub(crate) fn top_level_windows() -> Vec<HWND> {
    let mut list: Vec<HWND> = Vec::with_capacity(256);
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM((&raw mut list) as isize));
    }
    list
}

impl Scanner {
    /// App windows in z-order, the most recently used first.
    pub fn scan(&mut self) -> Vec<WindowInfo> {
        let own = std::process::id();
        let mut windows = Vec::new();
        let mut seen = HashMap::new();
        for hwnd in top_level_windows() {
            if !is_app_window(&facts_of(hwnd)) {
                continue;
            }
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            // Our own windows are not apps, except the one the user opens as a window.
            if pid == own && !LISTED_OWN_CLASSES.contains(&class_of(hwnd).as_str()) {
                continue;
            }
            let key = hwnd.0 as isize;
            let identity = match self.known.get(&key) {
                // Handles are recycled, so the process must match too.
                Some(identity) if identity.pid == pid => identity.clone(),
                _ => identify(hwnd, pid),
            };
            windows.push(WindowInfo {
                hwnd: key,
                title: title_of(hwnd),
                aumid: identity.aumid.clone(),
                exe: identity.exe.clone(),
                minimized: unsafe { IsIconic(hwnd).as_bool() },
            });
            // A Store app's frame gets its ID a moment after it appears; ask again then.
            let incomplete = identity
                .exe
                .to_ascii_lowercase()
                .ends_with("applicationframehost.exe")
                && identity.aumid.is_none();
            if !incomplete {
                seen.insert(key, identity);
            }
        }
        self.known = seen;
        windows
    }
}

/// Whether `class` is the desktop, the taskbar or another surface of the shell: not a program.
fn is_shell_surface(class: &str) -> bool {
    SHELL_CLASSES[..4].contains(&class)
}

/// Whether the active window is the desktop: no window at all, or a shell surface that gets
/// the focus when the last window is minimized or the desktop is shown.
pub fn is_desktop(hwnd: isize) -> bool {
    hwnd == 0 || is_shell_surface(&class_of(handle(hwnd)))
}

/// Executable and Application User Model ID of any window; `None` for our own windows
/// and for shell surfaces such as the desktop.
pub fn program_of(hwnd: isize) -> Option<WindowInfo> {
    let window = handle(hwnd);
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() || is_shell_surface(&class_of(window)) {
        return None;
    }
    let identity = identify(window, pid);
    Some(WindowInfo {
        hwnd,
        title: title_of(window),
        aumid: identity.aumid,
        exe: identity.exe,
        minimized: unsafe { IsIconic(window).as_bool() },
    })
}

/// The size of a window is toggled the way its title bar button would.
pub fn toggle_maximize(hwnd: isize) {
    let zoomed = unsafe { IsZoomed(handle(hwnd)).as_bool() };
    system_command(hwnd, if zoomed { SC_RESTORE } else { SC_MAXIMIZE });
}

/// Closes the active window when it is a maximized program window (not the desktop, not
/// one of ours). Returns whether a close request was sent.
pub fn close_foreground_if_maximized() -> bool {
    let hwnd = foreground();
    let window = handle(hwnd);
    let maximized = hwnd != 0
        && unsafe { IsZoomed(window).as_bool() && !IsIconic(window).as_bool() }
        && program_of(hwnd).is_some();
    if maximized {
        close(hwnd);
    }
    maximized
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

pub fn activate(hwnd: isize) {
    let window = handle(hwnd);
    unsafe {
        if IsIconic(window).as_bool() && !ShowWindowAsync(window, SW_RESTORE).as_bool() {
            // Windows refuses that for a window of a program with more rights than ours (Task
            // Manager), and the window stays minimized although the focus call below succeeds.
            // The window takes a system command from us, as it does for minimize.
            system_command(hwnd, SC_RESTORE);
        }
        if !SetForegroundWindow(window).as_bool() {
            SwitchToThisWindow(window, true);
        }
    }
}

/// Posted, so a hung program cannot freeze the dock.
fn system_command(hwnd: isize, command: u32) {
    unsafe {
        if let Err(e) = PostMessageW(
            Some(handle(hwnd)),
            WM_SYSCOMMAND,
            WPARAM(command as usize),
            LPARAM(0),
        ) {
            log::warn!("window did not accept command {command:#x}: {e}");
        }
    }
}

pub fn minimize(hwnd: isize) {
    system_command(hwnd, SC_MINIMIZE);
}

/// `WM_CLOSE`, not `SC_CLOSE`: Windows (seen on build 26300) silently drops the latter
/// when a background program posts it, while still reporting success.
pub fn close(hwnd: isize) {
    unsafe {
        if let Err(e) = PostMessageW(Some(handle(hwnd)), WM_CLOSE, WPARAM(0), LPARAM(0)) {
            log::warn!("window did not accept the close request: {e}");
        }
    }
}

/// An active window, or the lack of one, that says nothing about what lies under the dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Passing {
    /// A panel of Windows floating over the others: calendar and notifications, Quick Settings.
    SystemPanel,
    /// No window at all, as for a moment while the focus changes hands.
    NoWindow,
}

/// How the active window relates to the screen, for auto-hiding.
#[derive(Debug, Clone, Copy, Default)]
pub struct Foreground {
    /// Visible bounds; `None` for the desktop or when there is no real window.
    pub rect: Option<RECT>,
    pub fullscreen: bool,
    /// Set for the cases above; `rect` is then `None`.
    pub passing: Option<Passing>,
}

/// Covers the whole monitor without a resizable frame (which maximized windows keep).
pub fn covers_as_fullscreen(window: RECT, monitor: RECT, style: u32) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
        && style & WS_THICKFRAME.0 == 0
}

/// Whether `window` covers its whole monitor the way games and videos do.
pub fn is_fullscreen(window: isize) -> bool {
    let hwnd = handle(window);
    unsafe {
        let mut rect = RECT::default();
        !IsIconic(hwnd).as_bool()
            && GetWindowRect(hwnd, &mut rect).is_ok()
            && monitors::of_window(hwnd).is_some_and(|monitor| {
                covers_as_fullscreen(rect, monitor.rect, GetWindowLongW(hwnd, GWL_STYLE) as u32)
            })
    }
}

/// The maximized window that fills the primary screen, with what lies in front of it.
#[derive(Debug, Clone, Default)]
pub struct Backdrop {
    pub rect: RECT,
    /// Covers the monitor without a frame: a video or game, not a normal maximized window.
    pub fullscreen: bool,
    /// Bounds of the other program windows in front of it.
    pub in_front: Vec<RECT>,
}

/// Visible bounds of a window, without the invisible resize margins.
fn frame_of(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
        .is_ok()
            || GetWindowRect(hwnd, &mut rect).is_ok()
        {
            Some(rect)
        } else {
            None
        }
    }
}

/// The frontmost maximized program window on the primary screen, whether or not it is the
/// active one; `None` when every window is smaller or minimized, so the desktop shows.
pub fn maximized_backdrop() -> Option<Backdrop> {
    let own = std::process::id();
    let primary = monitors::primary();
    let mut in_front = Vec::new();
    for hwnd in top_level_windows() {
        unsafe {
            if IsIconic(hwnd).as_bool() || !is_app_window(&facts_of(hwnd)) {
                continue;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == own {
                continue;
            }
            let Some(rect) = frame_of(hwnd) else {
                continue;
            };
            if !IsZoomed(hwnd).as_bool()
                || monitors::of_window(hwnd).map(|m| m.handle) != Some(primary.handle)
            {
                in_front.push(rect);
                continue;
            }
            let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
            return Some(Backdrop {
                rect,
                fullscreen: covers_as_fullscreen(rect, primary.rect, style),
                in_front,
            });
        }
    }
    None
}

/// Whether a `CoreWindow` of this program is a panel of Windows itself. Store apps have such
/// windows too, so the class alone does not tell.
fn is_panel_host(exe: &str) -> bool {
    let name = exe.rsplit('\\').next().unwrap_or_default();
    name.eq_ignore_ascii_case("ShellExperienceHost.exe")
}

pub fn foreground_state() -> Foreground {
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let passing = |why| Foreground {
            passing: Some(why),
            ..Default::default()
        };
        if hwnd.is_invalid() {
            return passing(Passing::NoWindow);
        }
        // Before the checks below: such a panel is still cloaked when it takes the focus.
        let class = class_of(hwnd);
        // The class first, so that the program is only looked up for the few that match.
        if class == "Windows.UI.Core.CoreWindow" && is_panel_host(&executable_of(pid)) {
            return passing(Passing::SystemPanel);
        }
        if pid == std::process::id()
            || SHELL_CLASSES[..4].contains(&class.as_str())
            || IsIconic(hwnd).as_bool()
            || !IsWindowVisible(hwnd).as_bool()
            || is_cloaked(hwnd)
        {
            return Foreground::default();
        }
        let mut rect = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
        .is_err()
            && GetWindowRect(hwnd, &mut rect).is_err()
        {
            return Foreground::default();
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let monitor = monitors::of_window(hwnd);
        let fullscreen = monitor
            .as_ref()
            .is_some_and(|monitor| covers_as_fullscreen(rect, monitor.rect, style));
        // A window that is being maximized grows into the work area over a moment. Judge it
        // by where it ends up, or the dock would slide away and come back for nothing.
        if !fullscreen
            && IsZoomed(hwnd).as_bool()
            && let Some(monitor) = &monitor
        {
            rect = monitor.work;
        }
        Foreground {
            rect: Some(rect),
            fullscreen,
            passing: None,
        }
    }
}

/// Out-of-context event hooks; callbacks arrive through the message loop.
pub struct EventHooks(Vec<HWINEVENTHOOK>);

impl EventHooks {
    fn add(&mut self, first: u32, last: u32, pid: u32, callback: WINEVENTPROC) {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let hook = unsafe { SetWinEventHook(first, last, None, callback, pid, 0, flags) };
        if hook.is_invalid() {
            log::warn!("could not watch window events {first:#x}-{last:#x}");
        } else {
            self.0.push(hook);
        }
    }

    /// Windows appearing, disappearing, changing title, focus or minimize state.
    pub fn window_list(callback: WINEVENTPROC) -> Self {
        let mut hooks = Self(Vec::new());
        hooks.add(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            0,
            callback,
        );
        hooks.add(
            EVENT_SYSTEM_MOVESIZEEND,
            EVENT_SYSTEM_MOVESIZEEND,
            0,
            callback,
        );
        hooks.add(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            0,
            callback,
        );
        // Through reordering, which is how a window made "always on top" is noticed.
        hooks.add(EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER, 0, callback);
        hooks.add(
            EVENT_OBJECT_NAMECHANGE,
            EVENT_OBJECT_NAMECHANGE,
            0,
            callback,
        );
        hooks.add(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, 0, callback);
        hooks
    }

    /// Moves and resizes of one process only: system wide this event is far too frequent.
    pub fn location(of_window: isize, callback: WINEVENTPROC) -> Self {
        let mut hooks = Self(Vec::new());
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(handle(of_window), Some(&mut pid)) };
        if pid != 0 {
            hooks.add(
                EVENT_OBJECT_LOCATIONCHANGE,
                EVENT_OBJECT_LOCATIONCHANGE,
                pid,
                callback,
            );
        }
        hooks
    }
}

impl Drop for EventHooks {
    fn drop(&mut self) {
        for &hook in &self.0 {
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
    }
}

/// Whether the active window belongs to this program: its menus and its Settings window.
pub fn foreground_is_own() -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
    pid == std::process::id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_shell_experience_host_hosts_system_panels() {
        assert!(is_panel_host(
            r"C:\Windows\SystemApps\ShellExperienceHost_cw5n1h2txyewy\ShellExperienceHost.exe"
        ));
        assert!(!is_panel_host(
            r"C:\Windows\System32\ApplicationFrameHost.exe"
        ));
        assert!(!is_panel_host(""));
    }

    #[test]
    fn the_desktop_and_taskbar_are_shell_surfaces_not_programs() {
        for class in [
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
        ] {
            assert!(is_shell_surface(class), "{class}");
        }
        for class in ["Notepad", "Lumidock.Dock", "Windows.UI.Core.CoreWindow", ""] {
            assert!(!is_shell_surface(class), "{class}");
        }
        // No window at all counts as the desktop.
        assert!(is_desktop(0));
    }

    fn normal() -> WindowFacts {
        WindowFacts {
            visible: true,
            has_title: true,
            class: "Notepad".into(),
            ..Default::default()
        }
    }

    #[test]
    fn taskbar_rules() {
        assert!(is_app_window(&normal()));
        assert!(!is_app_window(&WindowFacts {
            visible: false,
            ..normal()
        }));
        assert!(!is_app_window(&WindowFacts {
            cloaked: true,
            ..normal()
        }));
        assert!(!is_app_window(&WindowFacts {
            has_title: false,
            ..normal()
        }));
        assert!(!is_app_window(&WindowFacts {
            owned: true,
            ..normal()
        }));
        assert!(!is_app_window(&WindowFacts {
            class: "Progman".into(),
            ..normal()
        }));
        assert!(!is_app_window(&WindowFacts {
            ex_style: WS_EX_TOOLWINDOW.0,
            ..normal()
        }));
    }

    #[test]
    fn appwindow_style_overrides_owner_and_tool_style() {
        let forced = WindowFacts {
            owned: true,
            ex_style: WS_EX_APPWINDOW.0 | WS_EX_TOOLWINDOW.0,
            ..normal()
        };
        assert!(is_app_window(&forced));
    }

    #[test]
    fn maximized_windows_are_not_fullscreen() {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert!(covers_as_fullscreen(monitor, monitor, WS_POPUP.0));
        assert!(!covers_as_fullscreen(
            monitor,
            monitor,
            WS_THICKFRAME.0 | WS_MAXIMIZE.0
        ));
        let smaller = RECT {
            bottom: 1040,
            ..monitor
        };
        assert!(!covers_as_fullscreen(smaller, monitor, WS_POPUP.0));
    }
}
