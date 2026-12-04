//! Which window threads carry the hook DLL.
//!
//! The DLL is never installed system-wide: only on the threads of windows the dock
//! lists, never on games or excluded programs. Windows removes the hooks by itself if
//! lumidock dies.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::{IMAGE_FILE_MACHINE, IMAGE_FILE_MACHINE_UNKNOWN};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, IsWow64Process2, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR};

use super::protocol;

const DLL: &str = "lumidock_hook.dll";
const DLL32: &str = "lumidock_hook32.dll";
const HOST32: &str = "lumidock-hook32.exe";

/// Folders of game launchers: anti-cheat systems do not like foreign DLLs.
const NEVER: [&str; 5] = [
    r"\steamapps\common\",
    r"\epic games\",
    r"\riot games\",
    r"\xboxgames\",
    r"\easyanticheat\",
];

/// Whether the program at `exe` must be left alone.
pub fn excluded(exe: &str, names: &[String]) -> bool {
    let exe = exe.to_ascii_lowercase();
    let file = exe.rsplit('\\').next().unwrap_or(&exe);
    NEVER.iter().any(|fragment| exe.contains(fragment))
        || names.iter().any(|name| name.eq_ignore_ascii_case(file))
}

/// Copies a DLL out of the program folder, so that applications still holding the old
/// one do not block rebuilding or updating lumidock.
fn staged(source: &Path) -> std::io::Result<PathBuf> {
    let meta = std::fs::metadata(source)?;
    let stamp = meta
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let stem = source
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("hook");
    let folder = common::data_dir().join("hook");
    std::fs::create_dir_all(&folder)?;
    let target = folder.join(format!("{stem}-{stamp}-{}.dll", meta.len()));
    if !target.exists() {
        std::fs::copy(source, &target)?;
    }
    // Older copies go once nothing uses them; a failure means something still does.
    for entry in std::fs::read_dir(&folder)?.flatten() {
        let path = entry.path();
        let same_kind = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(&format!("{stem}-")));
        if same_kind && path != target {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(target)
}

fn beside_us(name: &str) -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.parent()?.join(name);
    path.exists().then_some(path)
}

/// Whether the process is 32-bit; `None` if it cannot be asked.
fn is_32_bit(process: u32) -> Option<bool> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut machine = IMAGE_FILE_MACHINE::default();
        let asked = IsWow64Process2(handle, &mut machine, None);
        let _ = CloseHandle(handle);
        asked.ok()?;
        Some(machine != IMAGE_FILE_MACHINE_UNKNOWN)
    }
}

enum Hook {
    Own(HHOOK),
    /// Installed by the 32-bit helper.
    Helper,
    /// Refused; not tried again while the thread lives.
    Failed,
}

pub struct Hooks {
    module: HINSTANCE,
    procedure: HOOKPROC,
    installed: HashMap<u32, Hook>,
    /// The 32-bit helper, started when first needed.
    helper: Option<Child>,
    helper_missing: bool,
    /// For tests: hook nothing but these processes.
    only: Option<HashSet<u32>>,
}

impl Hooks {
    pub fn new() -> Result<Self, String> {
        let source = beside_us(DLL).ok_or_else(|| format!("{DLL} is not beside lumidock"))?;
        let path = staged(&source).map_err(|e| format!("copying {DLL}: {e}"))?;
        let (module, procedure) = unsafe {
            let module = LoadLibraryW(&HSTRING::from(path.as_os_str()))
                .map_err(|e| format!("loading {DLL}: {e}"))?;
            let name: Vec<u8> = protocol::EXPORT.bytes().chain([0]).collect();
            let address = GetProcAddress(module, PCSTR(name.as_ptr()))
                .ok_or_else(|| format!("{DLL} lacks {}", protocol::EXPORT))?;
            // SAFETY: the export has the `HOOKPROC` signature (see the hook crate).
            let procedure: HOOKPROC = Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT,
            >(address));
            (HINSTANCE::from(module), procedure)
        };
        let only = std::env::var("LUMIDOCK_HOOK_ONLY").ok().map(|list| {
            list.split(',')
                .filter_map(|p| p.trim().parse().ok())
                .collect()
        });
        Ok(Self {
            module,
            procedure,
            installed: HashMap::new(),
            helper: None,
            helper_missing: false,
            only,
        })
    }

    /// Whether the thread of `window` carries the DLL.
    pub fn hooked(&self, window: isize) -> bool {
        let thread = unsafe { GetWindowThreadProcessId(HWND(window as *mut _), None) };
        matches!(
            self.installed.get(&thread),
            Some(Hook::Own(_) | Hook::Helper)
        )
    }

    /// Makes the hooked threads exactly those of `windows` (with their programs).
    pub fn sync(&mut self, windows: &[(isize, &str)], names: &[String]) {
        let own = std::process::id();
        let mut wanted = HashMap::new();
        for &(window, exe) in windows {
            let mut process = 0;
            let thread =
                unsafe { GetWindowThreadProcessId(HWND(window as *mut _), Some(&mut process)) };
            let allowed = self
                .only
                .as_ref()
                .is_none_or(|only| only.contains(&process));
            // A window that is full screen already is likely a game: left alone.
            let new_fullscreen =
                !self.installed.contains_key(&thread) && shell::tasks::is_fullscreen(window);
            if thread != 0 && process != own && allowed && !new_fullscreen && !excluded(exe, names)
            {
                wanted.insert(thread, process);
            }
        }
        let gone: Vec<u32> = self
            .installed
            .keys()
            .filter(|thread| !wanted.contains_key(thread))
            .copied()
            .collect();
        for thread in gone {
            self.remove(thread);
        }
        for (thread, process) in wanted {
            if !self.installed.contains_key(&thread) {
                let hook = self.install(thread, process);
                self.installed.insert(thread, hook);
            }
        }
    }

    fn install(&mut self, thread: u32, process: u32) -> Hook {
        // Windows accepts a hook for such a thread and then never loads the DLL into it, so
        // it would look hooked and do nothing; say so instead.
        if shell::integrity::outranks_us(process) {
            let exe = shell::tasks::executable_of(process);
            let name = std::path::Path::new(&exe)
                .file_name()
                .map_or_else(|| process.to_string(), |n| n.to_string_lossy().into_owned());
            log::info!("no animation for {name}: it runs as administrator and lumidock does not");
            return Hook::Failed;
        }
        match is_32_bit(process) {
            None => Hook::Failed,
            Some(false) => {
                match unsafe {
                    SetWindowsHookExW(WH_CBT, self.procedure, Some(self.module), thread)
                } {
                    Ok(hook) => {
                        log::info!("hooked a window thread of process {process}");
                        Hook::Own(hook)
                    }
                    Err(e) => {
                        log::debug!("cannot hook process {process}: {e}");
                        Hook::Failed
                    }
                }
            }
            Some(true) => {
                if self.tell_helper('+', thread) {
                    log::info!("hooked a window thread of 32-bit process {process}");
                    Hook::Helper
                } else {
                    Hook::Failed
                }
            }
        }
    }

    fn remove(&mut self, thread: u32) {
        match self.installed.remove(&thread) {
            Some(Hook::Own(hook)) => unsafe {
                let _ = UnhookWindowsHookEx(hook);
                // Lets the thread release the DLL.
                let _ = PostThreadMessageW(thread, WM_NULL, WPARAM(0), LPARAM(0));
            },
            Some(Hook::Helper) => {
                self.tell_helper('-', thread);
            }
            Some(Hook::Failed) | None => {}
        }
    }

    fn start_helper(&mut self) -> Option<Child> {
        let (Some(host), Some(dll)) = (beside_us(HOST32), beside_us(DLL32)) else {
            log::warn!("no 32-bit hook beside lumidock; 32-bit programs are not animated");
            return None;
        };
        let started = staged(&dll).and_then(|dll| {
            Command::new(host)
                .arg(dll)
                .stdin(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW.0)
                .spawn()
        });
        started
            .inspect_err(|e| log::warn!("cannot start the 32-bit hook helper: {e}"))
            .ok()
    }

    fn tell_helper(&mut self, action: char, thread: u32) -> bool {
        if self.helper.is_none() && !self.helper_missing && action == '+' {
            self.helper = self.start_helper();
            self.helper_missing = self.helper.is_none();
        }
        // A helper that ended (a wrong or broken build) must not go unnoticed.
        if let Some(status) = self
            .helper
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
        {
            log::warn!("the 32-bit hook helper ended ({status}); 32-bit programs are not animated");
            self.helper = None;
            self.helper_missing = true;
        }
        self.helper
            .as_mut()
            .and_then(|child| child.stdin.as_mut())
            .is_some_and(|input| writeln!(input, "{action}{thread}").is_ok())
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        let threads: Vec<u32> = self.installed.keys().copied().collect();
        for thread in threads {
            self.remove(thread);
        }
        // Closing its input ends the helper.
        if let Some(mut helper) = self.helper.take() {
            drop(helper.stdin.take());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn games_and_listed_programs_are_left_alone() {
        let names = vec!["Game.exe".to_string()];
        assert!(excluded(r"D:\SteamLibrary\SteamApps\Common\x\x.exe", &[]));
        assert!(excluded(r"C:\Anything\game.EXE", &names));
        assert!(!excluded(r"C:\Windows\notepad.exe", &names));
        assert!(!excluded(r"C:\Anything\mygame.exe", &names));
    }
}
