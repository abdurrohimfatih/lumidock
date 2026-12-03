//! Spike: which ways of minimizing reach a `WH_CBT` hook? A window of our own watches
//! itself (a hook on its own thread only; nothing is injected anywhere).
//!
//! With the argument `keys` it also presses Win+D and Win+M (each twice or undone), which
//! briefly shows the desktop.

use std::cell::RefCell;
use std::time::Duration;

use spikes::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

thread_local! {
    static SEEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn note(what: String) {
    SEEN.with_borrow_mut(|seen| {
        if seen.last() != Some(&what) {
            seen.push(what);
        }
    });
}

unsafe extern "system" fn cbt(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HCBT_MINMAX as i32 {
        note(format!("HCBT_MINMAX show={}", lp.0 & 0xFFFF));
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => unsafe {
            let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
            let dc = windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let brush = windows::Win32::Graphics::Gdi::CreateSolidBrush(COLORREF(0x0000C800));
            windows::Win32::Graphics::Gdi::FillRect(dc, &rc, brush);
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(brush.into());
            let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
            return LRESULT(0);
        },
        WM_SYSCOMMAND => note(format!("WM_SYSCOMMAND {:#x}", wp.0 & 0xFFF0)),
        WM_SIZE => note(format!("WM_SIZE {}", wp.0)),
        WM_WINDOWPOSCHANGING => {
            let p = unsafe { &*(lp.0 as *const WINDOWPOS) };
            if p.x <= -30000 {
                let iconic = unsafe { IsIconic(hwnd) }.as_bool();
                let shown = unsafe { IsWindowVisible(hwnd) }.as_bool();
                let picture = ui::capture::window(hwnd).map(|(picture, _)| {
                    let (w, h) = picture.size();
                    format!(
                        "{w}x{h} middle={:08X}",
                        picture.pixels()[w * (h / 2) + w / 2]
                    )
                });
                note(format!(
                    "POSCHANGING to minimized: iconic={iconic} visible={shown} flags={:#x} picture={:?}",
                    p.flags.0,
                    picture.ok()
                ));
            }
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn chord(key: VIRTUAL_KEY, shift: bool) {
    let input = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
    };
    let mut keys = vec![input(VK_LWIN, false)];
    if shift {
        keys.push(input(VK_SHIFT, false));
    }
    keys.extend([input(key, false), input(key, true)]);
    if shift {
        keys.push(input(VK_SHIFT, true));
    }
    keys.push(input(VK_LWIN, true));
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
}

fn report(hwnd: HWND, what: &str) {
    pump_for(Duration::from_millis(900));
    let iconic = unsafe { IsIconic(hwnd) }.as_bool();
    let front = unsafe { GetForegroundWindow() } == hwnd;
    let seen = SEEN.with_borrow_mut(std::mem::take);
    println!(
        "{what:<28} minimized={iconic:<5} foreground={front:<5} {}",
        seen.join(", ")
    );
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    let hwnd = create_window(
        w!("LumidockSpikeShowDesktop"),
        Some(window_proc),
        WINDOW_EX_STYLE(0),
        WS_OVERLAPPEDWINDOW,
        RECT {
            left: 300,
            top: 200,
            right: 900,
            bottom: 600,
        },
    )?;
    let hook = unsafe { SetWindowsHookExW(WH_CBT, Some(cbt), None, GetCurrentThreadId())? };
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    report(hwnd, "shown");

    let post = |command: u32| unsafe {
        let _ = PostMessageW(
            Some(hwnd),
            WM_SYSCOMMAND,
            WPARAM(command as usize),
            LPARAM(0),
        );
    };
    post(SC_MINIMIZE);
    report(hwnd, "SC_MINIMIZE (caption button)");
    post(SC_RESTORE);
    report(hwnd, "SC_RESTORE");
    unsafe {
        let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
    }
    report(hwnd, "ShowWindowAsync(minimize)");
    unsafe {
        let _ = ShowWindowAsync(hwnd, SW_RESTORE);
    }
    report(hwnd, "ShowWindowAsync(restore)");

    if std::env::args().nth(1).as_deref() == Some("keys") {
        unsafe {
            let _ = SetForegroundWindow(hwnd);
        }
        pump_for(Duration::from_millis(300));
        chord(VK_D, false);
        report(hwnd, "Win+D");
        chord(VK_D, false);
        report(hwnd, "Win+D again");
    }
    unsafe {
        let _ = UnhookWindowsHookEx(hook);
        DestroyWindow(hwnd)?;
    }
    Ok(())
}
