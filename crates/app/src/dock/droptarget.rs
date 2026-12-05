//! The dock as a target of drag and drop from other programs (files from Explorer).
//!
//! `DragAcceptFiles` only reports the drop itself. This reports the drag on the way in, so that
//! a hidden dock can come up under the pointer and make room for what is being dragged. It
//! needs OLE on the thread of the window, which is started in `app`.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, POINT, POINTL};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl,
    RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::{Ref, Result, implement};

use super::DockEvent;
use crate::app::{Command, push};

fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// The paths in what is being dragged, if it is files.
fn paths_in(data: &IDataObject) -> Option<Vec<String>> {
    let format = format();
    unsafe {
        data.QueryGetData(&format).ok().ok()?;
        let mut medium: STGMEDIUM = data.GetData(&format).ok()?;
        let drop = HDROP(medium.u.hGlobal.0);
        let mut paths = Vec::new();
        for index in 0..DragQueryFileW(drop, u32::MAX, None) {
            let mut buffer = [0u16; 1024];
            let length = DragQueryFileW(drop, index, Some(&mut buffer));
            paths.push(String::from_utf16_lossy(&buffer[..length as usize]));
        }
        ReleaseStgMedium(&mut medium);
        Some(paths)
    }
}

#[implement(IDropTarget)]
struct Target {
    window: isize,
    /// Whether the drag now over the window carries files.
    files: Cell<bool>,
    /// Where it was last reported, so that a pointer at rest is not a stream of events.
    last: Cell<(i32, i32)>,
}

impl Target {
    fn client(&self, pt: &POINTL) -> (f32, f32) {
        let mut at = POINT { x: pt.x, y: pt.y };
        unsafe {
            let _ = ScreenToClient(HWND(self.window as *mut _), &mut at);
        }
        (at.x as f32, at.y as f32)
    }

    fn send(&self, event: DockEvent) {
        push(Command::Dock(self.window, event));
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let paths = data.as_ref().and_then(paths_in);
        let files = paths.is_some();
        self.files.set(files);
        self.last.set((pt.x, pt.y));
        unsafe {
            *effect = if files {
                DROPEFFECT_LINK
            } else {
                DROPEFFECT_NONE
            };
        }
        if let Some(paths) = paths {
            let (x, y) = self.client(pt);
            self.send(DockEvent::FileEnter(paths, x, y));
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        let files = self.files.get();
        unsafe {
            *effect = if files {
                DROPEFFECT_LINK
            } else {
                DROPEFFECT_NONE
            };
        }
        if files && self.last.get() != (pt.x, pt.y) {
            self.last.set((pt.x, pt.y));
            let (x, y) = self.client(pt);
            self.send(DockEvent::FileOver(x, y));
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if self.files.replace(false) {
            self.send(DockEvent::FileLeave);
        }
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.files.set(false);
        let paths = data.as_ref().and_then(paths_in);
        unsafe {
            *effect = if paths.is_some() {
                DROPEFFECT_LINK
            } else {
                DROPEFFECT_NONE
            };
        }
        match paths {
            Some(paths) => {
                let (x, y) = self.client(pt);
                self.send(DockEvent::Drop(paths, x, y));
            }
            None => self.send(DockEvent::FileLeave),
        }
        Ok(())
    }
}

/// Makes `window` take files dragged over it; undone by dropping the returned guard.
pub fn register(window: HWND) -> Option<Registration> {
    let target: IDropTarget = Target {
        window: window.0 as isize,
        files: Cell::new(false),
        last: Cell::new((i32::MIN, i32::MIN)),
    }
    .into();
    match unsafe { RegisterDragDrop(window, &target) } {
        Ok(()) => Some(Registration(window)),
        Err(e) => {
            log::warn!("the dock cannot take a drag in progress, only a drop: {e}");
            None
        }
    }
}

pub struct Registration(HWND);

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(self.0);
        }
    }
}
