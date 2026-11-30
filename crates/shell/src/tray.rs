//! Hosting other programs' tray icons, without injecting into anything.
//!
//! `Shell_NotifyIcon` sends its data to the first window of class `Shell_TrayWnd`. We
//! create one above Explorer's, note what passes through and hand every message on, so
//! Explorer stays complete and nothing is lost if we exit or crash.
//!
//! The window lives on its own thread: programs wait for the answer to their call, so a
//! busy user interface must never be in the way.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{SHAllocShared, SHFreeShared, SHLockShared, SHUnlockShared};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::apps::Image;

/// `dwData` of a `WM_COPYDATA` carrying a `Shell_NotifyIcon` call.
const COPYDATA_NOTIFY_ICON: usize = 1;
const SIGNATURE: u32 = 0x3475_3423;
const ICON_SIDE: i32 = 32;
const TIMER_STAY_ON_TOP: usize = 1;

const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;
const NIF_STATE: u32 = 0x08;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x01;

/// One `Shell_NotifyIcon` call as it travels between processes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Message {
    pub action: u32,
    /// Window handles are 32 bits wide in this protocol, on every architecture.
    pub owner: u32,
    pub id: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: u32,
    pub tip: String,
    pub state: u32,
    pub state_mask: u32,
    pub version: u32,
    pub guid: u128,
}

/// Layout: signature, action, then a `NOTIFYICONDATAW` with 32-bit handles. Older
/// programs send shorter structures, so everything past the flags is optional.
pub fn parse(bytes: &[u8]) -> Option<Message> {
    let word = |at: usize| {
        let b = bytes.get(at..at + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let text = |at: usize, units: usize| {
        let available = bytes.get(at..).unwrap_or_default();
        let wide: Vec<u16> = available
            .as_chunks::<2>()
            .0
            .iter()
            .take(units)
            .map(|pair| u16::from_le_bytes(*pair))
            .take_while(|&c| c != 0)
            .collect();
        String::from_utf16_lossy(&wide)
    };
    if word(0)? != SIGNATURE {
        return None;
    }
    let mut guid = [0u8; 16];
    if let Some(found) = bytes.get(944..960) {
        guid.copy_from_slice(found);
    }
    Some(Message {
        action: word(4)?,
        owner: word(12)?,
        id: word(16)?,
        flags: word(20)?,
        callback: word(24).unwrap_or(0),
        icon: word(28).unwrap_or(0),
        tip: text(32, 128),
        state: word(288).unwrap_or(0),
        state_mask: word(292).unwrap_or(0),
        version: word(808).unwrap_or(0),
        guid: u128::from_le_bytes(guid),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconKey {
    Guid(u128),
    Window(u32, u32),
}

#[derive(Debug, Clone)]
pub struct TrayIcon {
    pub key: IconKey,
    pub owner: u32,
    pub id: u32,
    pub callback: u32,
    pub version: u32,
    pub tip: String,
    pub hidden: bool,
    pub image: Option<Image>,
    /// Bumped whenever the picture changes.
    pub revision: u32,
}

/// Explorer registers its own volume, network and battery icons the same way. The menu
/// bar draws its own indicators for those.
pub fn is_system_status(key: IconKey) -> bool {
    // {7820AE73|74|75-23E3-4229-82C1-E41CB67D5B9C}, as the bytes arrive.
    [0x7820_AE73u32, 0x7820_AE74, 0x7820_AE75]
        .into_iter()
        .any(|first| key == IconKey::Guid(guid_value(first, 0x23E3, 0x4229, 0x82C1_E41C_B67D_5B9C)))
}

/// A GUID in its in-memory layout: the first three fields little-endian.
fn guid_value(data1: u32, data2: u16, data3: u16, data4: u64) -> u128 {
    let mut bytes = [0u8; 16];
    bytes[..4].copy_from_slice(&data1.to_le_bytes());
    bytes[4..6].copy_from_slice(&data2.to_le_bytes());
    bytes[6..8].copy_from_slice(&data3.to_le_bytes());
    bytes[8..].copy_from_slice(&data4.to_be_bytes());
    u128::from_le_bytes(bytes)
}

/// The icons currently registered, in the order they appeared.
#[derive(Debug, Default)]
pub struct Registry {
    icons: Vec<TrayIcon>,
}

impl Registry {
    pub fn icons(&self) -> &[TrayIcon] {
        &self.icons
    }

    fn find(&self, message: &Message) -> Option<usize> {
        if message.flags & NIF_GUID != 0 {
            let key = IconKey::Guid(message.guid);
            return self.icons.iter().position(|i| i.key == key);
        }
        self.icons
            .iter()
            .position(|i| i.owner == message.owner && i.id == message.id)
    }

    /// Applies a call; `image` is the picture it carried, if any. True if anything
    /// visible changed.
    pub fn apply(&mut self, message: &Message, image: Option<Image>) -> bool {
        let found = self.find(message);
        match message.action {
            NIM_ADD | NIM_MODIFY => {
                let index = match found {
                    Some(index) => index,
                    // A change to an icon we never saw: Explorer has it, adopt it too.
                    None => {
                        let key = if message.flags & NIF_GUID != 0 {
                            IconKey::Guid(message.guid)
                        } else {
                            IconKey::Window(message.owner, message.id)
                        };
                        self.icons.push(TrayIcon {
                            key,
                            owner: message.owner,
                            id: message.id,
                            callback: 0,
                            version: 0,
                            tip: String::new(),
                            hidden: false,
                            image: None,
                            revision: 0,
                        });
                        self.icons.len() - 1
                    }
                };
                let icon = &mut self.icons[index];
                // An icon identified by GUID may move to a new window.
                (icon.owner, icon.id) = (message.owner, message.id);
                if message.flags & NIF_MESSAGE != 0 {
                    icon.callback = message.callback;
                }
                if message.flags & NIF_TIP != 0 {
                    icon.tip = message.tip.clone();
                }
                if message.flags & NIF_STATE != 0 && message.state_mask & NIS_HIDDEN != 0 {
                    icon.hidden = message.state & NIS_HIDDEN != 0;
                }
                if message.flags & NIF_ICON != 0 {
                    icon.image = image;
                    icon.revision = icon.revision.wrapping_add(1);
                }
                true
            }
            NIM_DELETE => found.map(|index| self.icons.remove(index)).is_some(),
            NIM_SETVERSION => {
                if let Some(index) = found {
                    self.icons[index].version = message.version;
                }
                false
            }
            _ => false,
        }
    }

    /// Forgets icons whose window is gone (programs that exited without saying so).
    pub fn retain_alive(&mut self, alive: impl Fn(u32) -> bool) -> bool {
        let before = self.icons.len();
        self.icons.retain(|icon| alive(icon.owner));
        before != self.icons.len()
    }
}

/// Recovers transparency from the same icon painted on black and on white. The result is
/// premultiplied BGRA, and works for icons with or without an alpha channel.
pub fn alpha_from_backgrounds(on_black: &[u8], on_white: &[u8]) -> Vec<u8> {
    on_black
        .as_chunks::<4>()
        .0
        .iter()
        .zip(on_white.as_chunks::<4>().0)
        .flat_map(|(black, white)| {
            // The background shows through by (1 - alpha), so white - black = 1 - alpha.
            let alpha = 255 - white[1].saturating_sub(black[1]);
            [
                black[0].min(alpha),
                black[1].min(alpha),
                black[2].min(alpha),
                alpha,
            ]
        })
        .collect()
}

fn paint_icon(icon: HICON, background: u8) -> Option<Vec<u8>> {
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: ICON_SIDE,
                biHeight: -ICON_SIDE,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok();
        let pixels = bitmap.and_then(|bitmap| {
            let old = SelectObject(dc, bitmap.into());
            let length = (ICON_SIDE * ICON_SIDE * 4) as usize;
            std::ptr::write_bytes(bits.cast::<u8>(), background, length);
            let drawn = DrawIconEx(dc, 0, 0, icon, ICON_SIDE, ICON_SIDE, 0, None, DI_NORMAL);
            let _ = GdiFlush();
            let pixels = drawn
                .is_ok()
                .then(|| std::slice::from_raw_parts(bits.cast::<u8>(), length).to_vec());
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            pixels
        });
        let _ = DeleteDC(dc);
        pixels
    }
}

/// The picture of another program's icon. It must be taken while the program is still
/// waiting for our answer, as it may destroy the icon right afterwards.
fn picture(handle: u32) -> Option<Image> {
    if handle == 0 {
        return None;
    }
    // USER handles are 32 bit and valid across processes.
    let icon = HICON(handle as i32 as isize as *mut _);
    let pixels = alpha_from_backgrounds(&paint_icon(icon, 0x00)?, &paint_icon(icon, 0xFF)?);
    Some(Image {
        width: ICON_SIDE as u32,
        height: ICON_SIDE as u32,
        pixels,
    })
}

fn window_of(handle: u32) -> HWND {
    HWND(handle as i32 as isize as *mut _)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Double,
    Middle,
}

/// The `(message, wparam, lparam)` triples an icon's owner expects for a click at screen
/// position (`x`, `y`). Their shape depends on the version the program asked for.
pub fn click_messages(icon: &TrayIcon, button: Button, x: i32, y: i32) -> Vec<(u32, usize, isize)> {
    let events: &[u32] = match button {
        Button::Left if icon.version >= 3 => &[WM_LBUTTONDOWN, WM_LBUTTONUP, WM_USER],
        Button::Left => &[WM_LBUTTONDOWN, WM_LBUTTONUP],
        Button::Right if icon.version >= 3 => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        Button::Right => &[WM_RBUTTONDOWN, WM_RBUTTONUP],
        Button::Double => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        Button::Middle => &[WM_MBUTTONDOWN, WM_MBUTTONUP],
    };
    let pack = |low: u32, high: u32| ((high & 0xFFFF) << 16) | (low & 0xFFFF);
    events
        .iter()
        .map(|&event| {
            if icon.version >= 4 {
                let at = pack(x as u32, y as u32);
                (
                    icon.callback,
                    at as usize,
                    pack(event, icon.id) as i32 as isize,
                )
            } else {
                (icon.callback, icon.id as usize, event as isize)
            }
        })
        .collect()
}

/// Passes a click on to the program that owns the icon.
pub fn click(icon: &TrayIcon, button: Button, x: i32, y: i32) {
    if icon.callback == 0 {
        return;
    }
    let owner = window_of(icon.owner);
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(owner, Some(&mut pid));
        // Without this its menu would open behind and not close properly.
        let _ = AllowSetForegroundWindow(pid);
        for (message, wparam, lparam) in click_messages(icon, button, x, y) {
            if let Err(e) = SendNotifyMessageW(owner, message, WPARAM(wparam), LPARAM(lparam)) {
                // Typically a program running as administrator.
                log::warn!("tray icon did not accept the click: {e}");
                break;
            }
        }
    }
}

struct Shared {
    registry: Mutex<Registry>,
    /// A change notice is on its way and not yet read.
    notified: AtomicBool,
}

struct Worker {
    shared: Arc<Shared>,
    notify: isize,
    message: u32,
}

impl Worker {
    fn changed(&self) {
        if !self.shared.notified.swap(true, Ordering::SeqCst) {
            let window = HWND(self.notify as *mut _);
            if let Err(e) =
                unsafe { PostMessageW(Some(window), self.message, WPARAM(0), LPARAM(0)) }
            {
                self.shared.notified.store(false, Ordering::SeqCst);
                log::warn!("could not report a tray change: {e}");
            }
        }
    }
}

thread_local! {
    static WORKER: RefCell<Option<Worker>> = const { RefCell::new(None) };
}

fn registry(shared: &Shared) -> std::sync::MutexGuard<'_, Registry> {
    shared.registry.lock().unwrap_or_else(|e| e.into_inner())
}

fn observe(data: &COPYDATASTRUCT) {
    if data.dwData != COPYDATA_NOTIFY_ICON || data.lpData.is_null() {
        return;
    }
    // SAFETY: the system keeps `cbData` bytes at `lpData` readable during the message.
    let bytes =
        unsafe { std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize) };
    let Some(message) = parse(bytes) else { return };
    let image = (message.action <= NIM_MODIFY && message.flags & NIF_ICON != 0)
        .then(|| picture(message.icon))
        .flatten();
    WORKER.with_borrow(|worker| {
        let Some(worker) = worker else { return };
        if registry(&worker.shared).apply(&message, image) {
            worker.changed();
        }
    });
}

/// Explorer's taskbar: the first window of the class that is not ours.
fn real_taskbar(own: HWND) -> Option<HWND> {
    let mut previous = None;
    while let Ok(hwnd) = unsafe { FindWindowExW(None, previous, w!("Shell_TrayWnd"), None) } {
        if hwnd != own {
            return Some(hwnd);
        }
        previous = Some(hwnd);
    }
    None
}

fn stay_on_top(own: HWND) {
    unsafe {
        if FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|first| first != own) {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            if let Err(e) = SetWindowPos(own, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) {
                log::warn!("could not keep the tray host in front: {e}");
            }
        }
    }
}

/// `dwData` of a `WM_COPYDATA` carrying an `SHAppBarMessage` call.
const COPYDATA_APPBAR: usize = 0;

/// An app bar call is `APPBARDATA` (40 bytes, 32-bit handles), the message number, and
/// the handle of a shared memory block for the answer.
const APPBAR_MESSAGE_BYTES: usize = 64;
const APPBAR_HANDLE_AT: usize = 48;
/// Largest answer we will carry across; `APPBARDATA` is far smaller.
const SHARED_LIMIT: usize = 64;

/// The size of the answer and the shared memory handle holding it, if the call has one.
fn shared_answer(bytes: &[u8]) -> Option<(usize, u64)> {
    if bytes.len() != APPBAR_MESSAGE_BYTES {
        return None;
    }
    let size = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    let handle = u64::from_le_bytes(
        bytes[APPBAR_HANDLE_AT..APPBAR_HANDLE_AT + 8]
            .try_into()
            .ok()?,
    );
    (handle != 0 && (1..=SHARED_LIMIT).contains(&size)).then_some((size, handle))
}

/// Windows puts an app bar call's shared memory in the process that owns the first
/// `Shell_TrayWnd`, which is us. Explorer cannot open that, and would silently ignore
/// the call, so give it a copy of its own and bring the answer back.
///
/// Returns `None` if the message needs no translation.
fn forward_appbar(real: HWND, wp: WPARAM, data: &COPYDATASTRUCT) -> Option<LRESULT> {
    if data.dwData != COPYDATA_APPBAR || data.lpData.is_null() {
        return None;
    }
    // SAFETY: the system keeps `cbData` bytes at `lpData` readable during the message.
    let original =
        unsafe { std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize) };
    let (size, handle) = shared_answer(original)?;
    unsafe {
        let own = GetCurrentProcessId();
        let mut explorer = 0;
        GetWindowThreadProcessId(real, Some(&mut explorer));
        let ours = SHLockShared(HANDLE(handle as isize as *mut _), own);
        if ours.is_null() {
            return None;
        }
        let theirs = SHAllocShared(Some(ours), size as u32, explorer);
        let mut result = None;
        if !theirs.is_invalid() {
            let mut message = original.to_vec();
            message[APPBAR_HANDLE_AT..APPBAR_HANDLE_AT + 8]
                .copy_from_slice(&(theirs.0 as u64).to_le_bytes());
            let translated = COPYDATASTRUCT {
                dwData: data.dwData,
                cbData: data.cbData,
                lpData: message.as_mut_ptr().cast(),
            };
            let reply = forward(
                real,
                WM_COPYDATA,
                wp,
                LPARAM((&raw const translated) as isize),
            );
            let answer = SHLockShared(theirs, explorer);
            if !answer.is_null() {
                std::ptr::copy_nonoverlapping(answer.cast::<u8>(), ours.cast::<u8>(), size);
                let _ = SHUnlockShared(answer);
            }
            let _ = SHFreeShared(theirs, explorer);
            result = Some(reply);
        }
        let _ = SHUnlockShared(ours);
        result
    }
}

fn forward(real: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let mut result = 0;
    unsafe {
        SendMessageTimeoutW(real, msg, wp, lp, SMTO_ABORTIFHUNG, 2000, Some(&mut result));
    }
    LRESULT(result as isize)
}

extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_TIMER && wp.0 == TIMER_STAY_ON_TOP {
        stay_on_top(hwnd);
        WORKER.with_borrow(|worker| {
            let Some(worker) = worker else { return };
            let alive = |owner| unsafe { IsWindow(Some(window_of(owner))).as_bool() };
            if registry(&worker.shared).retain_alive(alive) {
                worker.changed();
            }
        });
        return LRESULT(0);
    }
    if msg == WM_CLOSE {
        unsafe {
            let _ = DestroyWindow(hwnd);
            PostQuitMessage(0);
        }
        return LRESULT(0);
    }
    let relayed = matches!(msg, WM_COPYDATA | WM_ACTIVATEAPP | WM_COMMAND) || msg >= WM_USER;
    if !relayed {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    }
    if msg == WM_COPYDATA && lp.0 != 0 {
        // SAFETY: for WM_COPYDATA the system passes a valid COPYDATASTRUCT.
        observe(unsafe { &*(lp.0 as *const COPYDATASTRUCT) });
    }
    let Some(real) = real_taskbar(hwnd) else {
        return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
    };
    if msg == WM_COPYDATA && lp.0 != 0 {
        // SAFETY: as above.
        let data = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
        if let Some(reply) = forward_appbar(real, wp, data) {
            return reply;
        }
    }
    forward(real, msg, wp, lp)
}

fn create_window() -> windows::core::Result<HWND> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class: PCWSTR = w!("Shell_TrayWnd");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(tray_proc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class,
            None,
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

/// Asks every program to register its tray icons again.
fn announce() {
    unsafe {
        let message = RegisterWindowMessageW(w!("TaskbarCreated"));
        if let Err(e) = SendNotifyMessageW(HWND_BROADCAST, message, WPARAM(0), LPARAM(0)) {
            log::warn!("could not ask for tray icons: {e}");
        }
    }
}

pub struct TrayHost {
    shared: Arc<Shared>,
    window: isize,
    thread: Option<JoinHandle<()>>,
}

impl TrayHost {
    /// Starts hosting. `message` is posted to `notify` when the icons change.
    pub fn start(notify: HWND, message: u32) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            registry: Mutex::default(),
            notified: AtomicBool::new(false),
        });
        let worker = Worker {
            shared: shared.clone(),
            notify: notify.0 as isize,
            message,
        };
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("tray-host".into())
            .spawn(move || {
                WORKER.set(Some(worker));
                let window = match create_window() {
                    Ok(window) => window,
                    Err(e) => {
                        log::error!("tray host window: {e}");
                        let _ = ready.send(0);
                        return;
                    }
                };
                stay_on_top(window);
                unsafe {
                    SetTimer(Some(window), TIMER_STAY_ON_TOP, 1000, None);
                }
                let _ = ready.send(window.0 as isize);
                announce();
                let mut message = MSG::default();
                while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {
                    unsafe {
                        DispatchMessageW(&message);
                    }
                }
            })?;
        let window = started.recv().unwrap_or(0);
        if window == 0 {
            return Err(std::io::Error::other("the tray host could not start"));
        }
        Ok(Self {
            shared,
            window,
            thread: Some(thread),
        })
    }

    /// The icons to show, and acknowledges the last change notice.
    pub fn icons(&self) -> Vec<TrayIcon> {
        self.shared.notified.store(false, Ordering::SeqCst);
        registry(&self.shared).icons().to_vec()
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        let window = HWND(self.window as *mut _);
        unsafe {
            if PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).is_err() {
                return;
            }
        }
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("the tray host thread panicked");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(action: u32, owner: u32, id: u32, flags: u32, tip: &str) -> Vec<u8> {
        let mut bytes = vec![0u8; 964];
        let mut put =
            |at: usize, value: u32| bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        put(0, SIGNATURE);
        put(4, action);
        put(8, 956);
        put(12, owner);
        put(16, id);
        put(20, flags);
        put(24, 0x401);
        put(808, 4);
        for (i, unit) in tip.encode_utf16().enumerate() {
            bytes[32 + i * 2..34 + i * 2].copy_from_slice(&unit.to_le_bytes());
        }
        bytes
    }

    fn message(action: u32, owner: u32, id: u32, flags: u32, tip: &str) -> Message {
        parse(&packet(action, owner, id, flags, tip)).unwrap()
    }

    #[test]
    fn reads_fields_and_rejects_junk() {
        let m = message(NIM_ADD, 0x1234, 7, NIF_MESSAGE | NIF_TIP, "Halo");
        assert_eq!(
            (m.owner, m.id, m.callback, m.tip.as_str()),
            (0x1234, 7, 0x401, "Halo")
        );
        assert_eq!(parse(&[0; 64]), None);
        assert_eq!(parse(&packet(0, 1, 1, 0, "")[..12]), None);
    }

    #[test]
    fn short_structures_from_old_programs_are_accepted() {
        let short = &packet(NIM_ADD, 5, 6, NIF_MESSAGE, "")[..32];
        let m = parse(short).unwrap();
        assert_eq!(
            (m.owner, m.callback, m.tip.as_str(), m.version),
            (5, 0x401, "", 0)
        );
    }

    #[test]
    fn add_modify_delete() {
        let mut registry = Registry::default();
        assert!(registry.apply(&message(NIM_ADD, 1, 1, NIF_MESSAGE | NIF_TIP, "a"), None));
        assert!(registry.apply(&message(NIM_ADD, 2, 1, NIF_TIP, "b"), None));
        assert!(registry.apply(&message(NIM_MODIFY, 1, 1, NIF_TIP, "a2"), None));
        let tips: Vec<&str> = registry.icons().iter().map(|i| i.tip.as_str()).collect();
        assert_eq!(tips, ["a2", "b"]);
        assert_eq!(registry.icons()[0].callback, 0x401);
        assert!(registry.apply(&message(NIM_DELETE, 1, 1, 0, ""), None));
        assert!(!registry.apply(&message(NIM_DELETE, 1, 1, 0, ""), None));
        assert_eq!(registry.icons().len(), 1);
    }

    #[test]
    fn version_is_remembered_and_dead_owners_dropped() {
        let mut registry = Registry::default();
        registry.apply(&message(NIM_ADD, 1, 1, 0, ""), None);
        registry.apply(&message(NIM_SETVERSION, 1, 1, 0, ""), None);
        assert_eq!(registry.icons()[0].version, 4);
        assert!(!registry.retain_alive(|_| true));
        assert!(registry.retain_alive(|_| false));
        assert!(registry.icons().is_empty());
    }

    #[test]
    fn click_format_follows_the_version() {
        let mut registry = Registry::default();
        registry.apply(&message(NIM_ADD, 1, 9, NIF_MESSAGE, ""), None);
        let mut icon = registry.icons()[0].clone();
        assert_eq!(
            click_messages(&icon, Button::Left, 10, 20),
            [
                (0x401, 9, WM_LBUTTONDOWN as isize),
                (0x401, 9, WM_LBUTTONUP as isize)
            ]
        );
        icon.version = 4;
        let right = click_messages(&icon, Button::Right, 10, 20);
        assert_eq!(right.len(), 3);
        assert_eq!(
            right[2],
            (
                0x401,
                (20 << 16) | 10,
                ((9 << 16) | WM_CONTEXTMENU) as isize
            )
        );
    }

    #[test]
    fn transparency_from_two_paintings() {
        // Opaque red, fully clear, and half-transparent white.
        let black = [0, 0, 255, 0, 0, 0, 0, 0, 128, 128, 128, 0];
        let white = [0, 0, 255, 0, 255, 255, 255, 0, 255, 255, 255, 0];
        assert_eq!(
            alpha_from_backgrounds(&black, &white),
            [0, 0, 255, 255, 0, 0, 0, 0, 128, 128, 128, 128]
        );
    }

    #[test]
    fn recognises_explorers_status_icons() {
        let mut packet = packet(NIM_ADD, 1, 1, NIF_GUID, "");
        // {7820AE73-23E3-4229-82C1-E41CB67D5B9C} as laid out in memory.
        packet[944..960].copy_from_slice(&[
            0x73, 0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D,
            0x5B, 0x9C,
        ]);
        let mut registry = Registry::default();
        registry.apply(&parse(&packet).unwrap(), None);
        assert!(is_system_status(registry.icons()[0].key));
        assert!(!is_system_status(IconKey::Guid(1)));
        assert!(!is_system_status(IconKey::Window(1, 1)));
    }

    #[test]
    fn finds_the_shared_answer_of_an_appbar_call() {
        let mut call = vec![0u8; 64];
        call[0..4].copy_from_slice(&40u32.to_le_bytes());
        assert_eq!(
            shared_answer(&call),
            None,
            "no handle, nothing to translate"
        );
        call[48..56].copy_from_slice(&0x1234u64.to_le_bytes());
        assert_eq!(shared_answer(&call), Some((40, 0x1234)));
        call[0..4].copy_from_slice(&100_000u32.to_le_bytes());
        assert_eq!(shared_answer(&call), None);
        assert_eq!(shared_answer(&call[..60]), None);
    }
}
