//! Hiding and restoring the Windows taskbar.
//!
//! The original auto-hide setting is written to a state file *before* anything changes,
//! so any later process (watchdog, next start, `--restore-taskbar`) can undo our work.

use std::io;
use std::path::Path;

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::UI::Accessibility::{
    HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent, WINEVENTPROC,
};
use windows::Win32::UI::Shell::{
    ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::monitors;

const CLASSES: [PCWSTR; 2] = [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")];

/// Explorer re-shows the taskbar if it is hidden while the auto-hide change is still in
/// progress, so wait this long between [`enable_autohide`] and [`hide_windows`].
pub const SETTLE_MS: u32 = 700;

fn windows_of(class: PCWSTR) -> Vec<HWND> {
    let mut found = Vec::new();
    let mut previous = None;
    while let Ok(hwnd) = unsafe { FindWindowExW(None, previous, class, None) } {
        found.push(hwnd);
        previous = Some(hwnd);
    }
    found
}

/// Explorer's taskbars only. Our own tray host (later) uses the same class name.
fn taskbars() -> Vec<HWND> {
    let explorer = explorer_pid();
    CLASSES
        .into_iter()
        .flat_map(windows_of)
        .filter(|&hwnd| Some(process_of(hwnd)) == explorer)
        .collect()
}

fn process_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// The process that owns the desktop, which is also the one owning the taskbar.
pub fn explorer_pid() -> Option<u32> {
    let desktop = unsafe { GetShellWindow() };
    (!desktop.is_invalid()).then(|| process_of(desktop))
}

pub fn is_taskbar(hwnd: HWND) -> bool {
    taskbars().contains(&hwnd)
}

fn appbar_data() -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    }
}

fn appbar_state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut appbar_data()) as u32 }
}

fn set_appbar_state(state: u32) {
    let Some(&primary) = taskbars().first() else {
        return;
    };
    let mut data = appbar_data();
    data.hWnd = primary;
    data.lParam = LPARAM(state as isize);
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut data);
    }
}

/// Records `state` unless a record exists. An existing record is older and therefore
/// holds the true original: the current state may be one we set ourselves.
fn remember(path: &Path, state: u32) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => io::Write::write_all(&mut file, state.to_string().as_bytes()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

fn recall(path: &Path) -> Option<u32> {
    // A damaged record still means "we changed something": fall back to a visible taskbar.
    match std::fs::read_to_string(path) {
        Ok(text) => Some(text.trim().parse().unwrap_or(0)),
        Err(_) => None,
    }
}

/// First step of hiding. Fails, changing nothing, if the original cannot be recorded.
pub fn enable_autohide(state_file: &Path) -> io::Result<()> {
    remember(state_file, appbar_state())?;
    set_appbar_state(ABS_AUTOHIDE);
    Ok(())
}

/// Second step, [`SETTLE_MS`] later. Safe to repeat.
pub fn hide_windows() {
    for hwnd in taskbars() {
        unsafe {
            if IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

/// Undoes both steps. Does nothing if we never changed the taskbar.
pub fn restore(state_file: &Path) {
    let Some(original) = recall(state_file) else {
        return;
    };
    if taskbars().is_empty() {
        log::warn!("no taskbar to restore (Explorer not running?); will retry next start");
        return;
    }
    set_appbar_state(original);
    for hwnd in taskbars() {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
    match std::fs::remove_file(state_file) {
        Ok(()) => log::info!("taskbar restored (appbar state {original})"),
        Err(e) => log::warn!(
            "taskbar restored, but {} remains: {e}",
            state_file.display()
        ),
    }
}

/// Where a window really is, as far as the system can tell.
struct Placement {
    shown: bool,
    cloaked: bool,
    rect: RECT,
    /// How much of it lies inside the monitor it is nearest to.
    visible: (i32, i32),
}

impl Placement {
    fn of(hwnd: HWND) -> Self {
        let mut rect = RECT::default();
        let mut cloaked = 0u32;
        unsafe {
            let _ = GetWindowRect(hwnd, &mut rect);
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut u32).cast(),
                size_of::<u32>() as u32,
            );
            Self {
                shown: IsWindowVisible(hwnd).as_bool(),
                cloaked: cloaked != 0,
                rect,
                visible: monitors::of_window(hwnd)
                    .map_or((0, 0), |monitor| monitors::visible_part(rect, monitor.rect)),
            }
        }
    }

    /// Shown, not cloaked, and with a real part of it on the screen: a taskbar that has slid
    /// away for auto-hide leaves a sliver at most.
    fn is_on_screen(&self) -> bool {
        self.shown && !self.cloaked && self.visible.0 >= 100 && self.visible.1 >= 20
    }

    fn describe(&self) -> String {
        format!(
            "shown={} cloaked={} rect=({},{},{},{}) on screen {}x{}",
            self.shown,
            self.cloaked,
            self.rect.left,
            self.rect.top,
            self.rect.right,
            self.rect.bottom,
            self.visible.0,
            self.visible.1
        )
    }
}

/// The window inside the taskbar that draws it (Windows 11).
fn content_of(taskbar: HWND) -> Option<HWND> {
    unsafe {
        FindWindowExW(
            Some(taskbar),
            None,
            w!("Windows.UI.Composition.DesktopWindowContentBridge"),
            PCWSTR::null(),
        )
    }
    .ok()
}

/// Whether the taskbar is back as the user had it. One that hides itself has slid off the
/// screen, with what draws it hidden, so only the window itself can be asked for.
fn is_back(taskbar: &Placement, content: Option<&Placement>, autohide: bool) -> bool {
    if autohide {
        taskbar.shown && !taskbar.cloaked
    } else {
        taskbar.is_on_screen() && content.is_none_or(Placement::is_on_screen)
    }
}

/// For the process that outlives the main one: once we are gone, checks that the taskbar is
/// really back, writes what it found to the log, and brings it back if it is not. Does
/// nothing while another copy of the program may be hiding it on purpose.
pub fn verify_after_exit(another_copy_runs: bool) {
    if another_copy_runs {
        return;
    }
    let bars = taskbars();
    for &hwnd in &bars {
        let content = content_of(hwnd).map(|c| Placement::of(c).describe());
        log::info!(
            "taskbar after exit: {}; content: {}; appbar state {}",
            Placement::of(hwnd).describe(),
            content.as_deref().unwrap_or("none"),
            appbar_state()
        );
    }
    let autohide = appbar_state() & ABS_AUTOHIDE != 0;
    let broken: Vec<HWND> = bars
        .iter()
        .copied()
        .filter(|&hwnd| {
            let content = content_of(hwnd).map(Placement::of);
            !is_back(&Placement::of(hwnd), content.as_ref(), autohide)
        })
        .collect();
    if broken.is_empty() {
        return;
    }
    log::warn!(
        "the taskbar was not back after exit; showing it again ({} of {})",
        broken.len(),
        bars.len()
    );
    for hwnd in broken {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    refresh();
    for &hwnd in &bars {
        log::info!(
            "taskbar after the repair: {}",
            Placement::of(hwnd).describe()
        );
    }
}

/// Lets Explorer lay the taskbar out and draw it again, the way switching its auto-hide on
/// and off in Settings does. Only for a taskbar that is not meant to hide.
fn refresh() {
    if appbar_state() & ABS_AUTOHIDE != 0 {
        return;
    }
    set_appbar_state(ABS_AUTOHIDE);
    std::thread::sleep(std::time::Duration::from_millis(500));
    set_appbar_state(0);
}

/// Calls back (through the message loop) whenever Explorer shows a window.
pub struct ShowWatcher(HWINEVENTHOOK);

impl ShowWatcher {
    pub fn new(callback: WINEVENTPROC) -> Option<Self> {
        let pid = explorer_pid()?;
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_SHOW,
                None,
                callback,
                pid,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        (!hook.is_invalid()).then_some(Self(hook))
    }
}

impl Drop for ShowWatcher {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempFile(std::path::PathBuf);

    impl TempFile {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("lumidock-test-{}-{name}", std::process::id()));
            let _ = std::fs::remove_file(&path);
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn placement(shown: bool, height: i32) -> Placement {
        Placement {
            shown,
            cloaked: false,
            rect: RECT::default(),
            visible: (1536, height),
        }
    }

    #[test]
    fn a_taskbar_that_hides_itself_is_back_when_slid_away() {
        let (bar, content) = (placement(true, 2), placement(false, 2));
        assert!(is_back(&bar, Some(&content), true));
        assert!(!is_back(&bar, Some(&content), false));
        assert!(!is_back(&placement(false, 2), Some(&content), true));
    }

    #[test]
    fn a_fixed_taskbar_needs_its_content_on_screen() {
        let bar = placement(true, 48);
        assert!(is_back(&bar, Some(&placement(true, 48)), false));
        assert!(is_back(&bar, None, false));
        assert!(!is_back(&bar, Some(&placement(false, 48)), false));
    }

    #[test]
    fn first_record_wins() {
        let file = TempFile::new("first");
        assert_eq!(recall(&file.0), None);
        remember(&file.0, 2).unwrap();
        remember(&file.0, ABS_AUTOHIDE).unwrap();
        assert_eq!(recall(&file.0), Some(2));
    }

    #[test]
    fn damaged_record_means_visible_taskbar() {
        let file = TempFile::new("damaged");
        std::fs::write(&file.0, "??").unwrap();
        assert_eq!(recall(&file.0), Some(0));
    }
}
