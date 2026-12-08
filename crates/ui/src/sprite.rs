//! A throwaway, click-through, always-on-top window showing the frames of one animation.
//! Everything it holds is released when it is dropped.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_EXCLUDED_FROM_PEEK, DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SW_SHOWNOACTIVATE, ShowWindow,
    ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, PCWSTR, Result, w};

use crate::capture::Dib;
use crate::warp::{Canvas, Effect, Frame, Picture};

const CLASS: PCWSTR = w!("LumidockSprite");

extern "system" fn sprite_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

pub struct Sprite {
    hwnd: HWND,
    dib: Dib,
    dirty: Vec<(usize, usize)>,
    origin: (i32, i32),
    width: usize,
    height: usize,
    shown: bool,
}

impl Sprite {
    /// A surface covering `area`, hidden until the first [`Sprite::frame`].
    pub fn new(area: Frame) -> Result<Self> {
        let origin = (area.left.floor() as i32, area.top.floor() as i32);
        let width = (area.right.ceil() as i32 - origin.0).clamp(1, 16384) as usize;
        let height = (area.bottom.ceil() as i32 - origin.1).clamp(1, 16384) as usize;
        let dib = Dib::new(width, height)?;
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(sprite_proc),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            // Fails harmlessly once the class exists.
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE,
                CLASS,
                PCWSTR::null(),
                WS_POPUP,
                origin.0,
                origin.1,
                width as i32,
                height as i32,
                None,
                None,
                Some(instance),
                None,
            )?;
            let yes = BOOL(1);
            for attribute in [DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_EXCLUDED_FROM_PEEK] {
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    attribute,
                    (&raw const yes).cast(),
                    size_of::<BOOL>() as u32,
                );
            }
            hwnd
        };
        Ok(Self {
            hwnd,
            dib,
            dirty: Vec::new(),
            origin,
            width,
            height,
            shown: false,
        })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Draws and presents the animation at time `t`; returns how long the drawing took,
    /// without the presenting.
    pub fn frame(
        &mut self,
        picture: &Picture,
        effect: Effect,
        window: Frame,
        icon: Frame,
        t: f32,
    ) -> Result<Duration> {
        let begun = Instant::now();
        let mut canvas = Canvas {
            pixels: self.dib.pixels(),
            width: self.width,
            height: self.height,
            origin: self.origin,
            dirty: &mut self.dirty,
        };
        crate::warp::draw(&mut canvas, picture, effect, window, icon, t);
        let computing = begun.elapsed();
        self.present(255)?;
        Ok(computing)
    }

    /// Shows the last frame again, faded to `opacity`.
    pub fn fade(&mut self, opacity: u8) -> Result<()> {
        self.present(opacity)
    }

    fn present(&mut self, opacity: u8) -> Result<()> {
        let position = POINT {
            x: self.origin.0,
            y: self.origin.1,
        };
        let size = SIZE {
            cx: self.width as i32,
            cy: self.height as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&position),
                Some(&size),
                Some(self.dib.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
            if !self.shown {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.shown = true;
            }
        }
        Ok(())
    }
}

impl Drop for Sprite {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
