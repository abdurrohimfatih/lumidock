//! Light or dark mode for the whole of Windows, and which screens are used.

use std::os::windows::process::CommandExt;
use std::process::Command;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

const PERSONALIZE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Sets both the app and the system theme, then tells every window. The telling waits
/// on other programs, so call this from a worker thread.
pub fn set_dark_mode(dark: bool) -> Result<()> {
    let light = u32::from(!dark);
    for value in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PERSONALIZE,
                value,
                REG_DWORD.0,
                Some((&raw const light).cast()),
                size_of::<u32>() as u32,
            )
            .ok()?;
        }
    }
    let area = w!("ImmersiveColorSet");
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(area.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Projection {
    ThisScreen,
    Duplicate,
    Extend,
    OtherScreen,
}

impl Projection {
    pub fn argument(self) -> &'static str {
        match self {
            Projection::ThisScreen => "/internal",
            Projection::Duplicate => "/clone",
            Projection::Extend => "/extend",
            Projection::OtherScreen => "/external",
        }
    }
}

pub fn project(mode: Projection) {
    let started = Command::new("DisplaySwitch.exe")
        .arg(mode.argument())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    if let Err(e) = started {
        log::warn!("could not switch screens: {e}");
    }
}
