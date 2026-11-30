//! Spike: receive other apps' tray icons by posing as `Shell_TrayWnd`, without injection.
//! Every message is passed on to the real taskbar, so Explorer stays in sync.
//! Only executable names are printed (tooltips can hold private text).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::time::Duration;

use spikes::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// `dwData` of a WM_COPYDATA that carries a Shell_NotifyIcon call.
const COPYDATA_NOTIFY_ICON: usize = 1;
const SIGNATURE: u32 = 0x3475_3423;

#[derive(Debug, PartialEq)]
struct TrayMessage {
    /// NIM_ADD, NIM_MODIFY, NIM_DELETE, ...
    action: u32,
    /// Window handles are 32 bits wide in this protocol, on every architecture.
    owner: u32,
    id: u32,
    flags: u32,
}

/// Layout: signature, action, then NOTIFYICONDATA { cbSize, hWnd, uID, uFlags, ... }.
fn parse(bytes: &[u8]) -> Option<TrayMessage> {
    let word = |index: usize| {
        let start = index * 4;
        bytes
            .get(start..start + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if word(0)? != SIGNATURE {
        return None;
    }
    Some(TrayMessage {
        action: word(1)?,
        owner: word(3)?,
        id: word(4)?,
        flags: word(5)?,
    })
}

#[derive(Default)]
struct State {
    own: isize,
    messages: usize,
    forward_failures: usize,
    icons: BTreeMap<(u32, u32), String>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn exe_name(hwnd: HWND) -> String {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return format!("pid {pid}");
        };
        let mut buffer = [0u16; 520];
        let mut length = buffer.len() as u32;
        let ok = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(process);
        if ok.is_err() {
            return format!("pid {pid}");
        }
        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        path.rsplit('\\').next().unwrap_or_default().to_string()
    }
}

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

fn record(data: &COPYDATASTRUCT) {
    if data.dwData != COPYDATA_NOTIFY_ICON || data.lpData.is_null() {
        return;
    }
    // SAFETY: the system marshals `cbData` readable bytes at `lpData` for the duration of the message.
    let bytes =
        unsafe { std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize) };
    let Some(message) = parse(bytes) else { return };
    let name = exe_name(HWND(message.owner as i32 as isize as *mut _));
    STATE.with_borrow_mut(|state| {
        state.messages += 1;
        let key = (message.owner, message.id);
        if message.action == 2 {
            state.icons.remove(&key);
        } else if message.action <= 1 {
            state.icons.insert(key, name);
        }
    });
}

extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let forward =
            msg == WM_COPYDATA || msg == WM_ACTIVATEAPP || msg == WM_COMMAND || msg >= WM_USER;
        if !forward {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        if msg == WM_COPYDATA {
            record(&*(lp.0 as *const COPYDATASTRUCT));
        }
        let Some(real) = real_taskbar(hwnd) else {
            return DefWindowProcW(hwnd, msg, wp, lp);
        };
        let mut result = 0;
        let sent =
            SendMessageTimeoutW(real, msg, wp, lp, SMTO_ABORTIFHUNG, 1000, Some(&mut result));
        if sent.0 == 0 {
            STATE.with_borrow_mut(|state| state.forward_failures += 1);
        }
        LRESULT(result as isize)
    }
}

/// Asks every app to register its tray icons again.
fn announce_taskbar() {
    unsafe {
        let message = RegisterWindowMessageW(w!("TaskbarCreated"));
        let _ = SendNotifyMessageW(HWND_BROADCAST, message, WPARAM(0), LPARAM(0));
    }
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    let hwnd = create_window(
        w!("Shell_TrayWnd"),
        Some(tray_proc),
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        WS_POPUP,
        RECT::default(),
    )?;
    STATE.with_borrow_mut(|state| state.own = hwnd.0 as isize);
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )?;
    }
    announce_taskbar();
    pump_for(Duration::from_secs(8));
    unsafe {
        DestroyWindow(hwnd)?;
    }
    // Let apps resynchronise with Explorer once we are gone.
    announce_taskbar();

    STATE.with_borrow(|state| {
        println!(
            "notify messages: {}  forward failures: {}",
            state.messages, state.forward_failures
        );
        println!("icons: {}", state.icons.len());
        for name in state.icons.values() {
            println!("  {name}");
        }
    });
    print_stats("tray");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn reads_the_fields_of_a_notify_message() {
        let data = bytes(&[SIGNATURE, 0, 956, 0x1234, 7, 3]);
        assert_eq!(
            parse(&data),
            Some(TrayMessage {
                action: 0,
                owner: 0x1234,
                id: 7,
                flags: 3
            })
        );
    }

    #[test]
    fn rejects_wrong_signature_and_truncated_data() {
        assert_eq!(parse(&bytes(&[1, 0, 956, 0x1234, 7, 3])), None);
        assert_eq!(parse(&bytes(&[SIGNATURE, 0, 956])), None);
        assert_eq!(parse(&[]), None);
    }
}
