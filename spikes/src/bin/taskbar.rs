//! Spike: hide the Windows taskbar and put it back exactly as it was.
//! Run `taskbar restore` to recover manually if a test is interrupted.

use std::time::{Duration, Instant};

use spikes::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

fn taskbars() -> Vec<HWND> {
    let mut found = Vec::new();
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut previous = None;
        while let Ok(hwnd) = unsafe { FindWindowExW(None, previous, class, None) } {
            found.push(hwnd);
            previous = Some(hwnd);
        }
    }
    found
}

fn appbar_data() -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        ..Default::default()
    }
}

fn get_state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut appbar_data()) as u32 }
}

fn set_state(state: u32) {
    let mut data = appbar_data();
    data.lParam = LPARAM(state as isize);
    if let Some(&primary) = taskbars().first() {
        data.hWnd = primary;
    }
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut data);
    }
}

fn show(visible: bool) {
    for hwnd in taskbars() {
        unsafe {
            let _ = ShowWindow(hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}

fn report(label: &str) {
    let mut work = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut work).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
    }
    let visible: Vec<bool> = taskbars()
        .iter()
        .map(|&h| unsafe { IsWindowVisible(h).as_bool() })
        .collect();
    println!(
        "[{label}] appbar_state={} visible={visible:?} work_area=({},{})-({},{})",
        get_state(),
        work.left,
        work.top,
        work.right,
        work.bottom
    );
}

/// Restores the taskbar even if the test panics.
struct Restore(u32);

impl Drop for Restore {
    fn drop(&mut self) {
        set_state(self.0);
        show(true);
    }
}

fn primary_state() -> (bool, i32) {
    let Some(&hwnd) = taskbars().first() else {
        return (false, 0);
    };
    let mut rect = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut rect);
        (IsWindowVisible(hwnd).as_bool(), rect.top)
    }
}

/// Hides the taskbar once and logs every change, to see whether Explorer shows it again.
fn watch_after(label: &str, hide: impl Fn(HWND)) {
    for hwnd in taskbars() {
        hide(hwnd);
    }
    let start = Instant::now();
    let mut last = None;
    while start.elapsed() < Duration::from_secs(3) {
        let state = primary_state();
        if last != Some(state) {
            println!(
                "  {label} +{} ms: visible={} top={}",
                start.elapsed().as_millis(),
                state.0,
                state.1
            );
            last = Some(state);
        }
        pump_for(Duration::from_millis(20));
    }
}

/// Which way of hiding the taskbar sticks on this Windows build?
fn probe() {
    let _guard = Restore(get_state());
    set_state(ABS_AUTOHIDE);
    pump_for(Duration::from_secs(2));
    println!("autohide settled: {:?}", primary_state());

    watch_after("ShowWindow", |hwnd| unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    });
    watch_after("SetWindowPos", |hwnd| unsafe {
        let flags = SWP_HIDEWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        if let Err(e) = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags) {
            println!("  SetWindowPos failed: {e}");
        }
    });
}

fn main() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let _queue = init()?;
    if std::env::args().nth(1).as_deref() == Some("restore") {
        set_state(0);
        show(true);
        report("restored");
        return Ok(());
    }
    report("before");
    if std::env::args().nth(1).as_deref() == Some("probe") {
        probe();
        pump_for(Duration::from_secs(1));
        report("after restore");
        return Ok(());
    }
    {
        let _guard = Restore(get_state());
        set_state(ABS_AUTOHIDE);
        show(false);
        pump_for(Duration::from_secs(3));
        report("hidden, 3 s");
        pump_for(Duration::from_secs(5));
        report("hidden, 8 s");
    }
    pump_for(Duration::from_secs(1));
    report("after restore");
    Ok(())
}
