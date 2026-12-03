//! The system's "open file" window, for choosing a picture.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FileOpenDialog, IFileOpenDialog,
    SIGDN_FILESYSPATH,
};
use windows::core::w;

/// Asks the user for a picture file and returns its path; `None` if they cancel. Waits until
/// the window is closed. `owner` keeps the window in front of itself (`HWND::default()` for none).
pub fn choose_picture(owner: HWND) -> Option<String> {
    // A thread that already has COM in another mode answers with an error: nothing to undo then.
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let chosen = show(owner);
    if initialized {
        unsafe { CoUninitialize() };
    }
    chosen
}

fn show(owner: HWND) -> Option<String> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)
            .inspect_err(|e| log::warn!("no file window: {e}"))
            .ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST)
            .ok()?;
        dialog.SetTitle(w!("Choose an Icon")).ok()?;
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: w!("Pictures and icons"),
                pszSpec: w!("*.png;*.jpg;*.jpeg;*.bmp;*.ico"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("All files"),
                pszSpec: w!("*.*"),
            },
        ];
        dialog.SetFileTypes(&filters).ok()?;
        // An error here is the user cancelling.
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let path = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        text
    }
}
