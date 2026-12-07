//! Names, icons and launching.

use std::path::Path;

use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::EnhancedStorage::{PKEY_Link_Arguments, PKEY_Link_TargetParsingPath};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM_READ,
};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, PCWSTR, w};

/// Premultiplied BGRA, top row first.
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub const APPS_FOLDER: &str = r"shell:AppsFolder\";
pub const RECYCLE_BIN: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

fn shell_item<T: Interface>(source: &str) -> windows::core::Result<T> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(source), None) }
}

/// True if Windows knows an installed app by this Application User Model ID.
pub fn is_installed_app(aumid: &str) -> bool {
    shell_item::<IShellItem>(&format!("{APPS_FOLDER}{aumid}")).is_ok()
}

/// The name Explorer shows for a shell item.
pub fn item_name(source: &str) -> Option<String> {
    let item: IShellItem = shell_item(source).ok()?;
    unsafe {
        let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let text = name.to_string().ok();
        CoTaskMemFree(Some(name.0.cast()));
        text
    }
}

/// The "File description" from an executable's version resource, e.g. "Google Chrome".
pub fn file_description(exe: &str) -> Option<String> {
    let path = HSTRING::from(exe);
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&path, None, size, data.as_mut_ptr().cast()).ok()?;

        let query = |key: &str| -> Option<(*const u16, usize)> {
            let key = HSTRING::from(key);
            let mut value = std::ptr::null_mut();
            let mut length = 0;
            VerQueryValueW(data.as_ptr().cast(), &key, &mut value, &mut length)
                .as_bool()
                .then_some((value.cast_const().cast(), length as usize))
        };
        // The first translation: language and code page.
        let (translation, bytes) = query(r"\VarFileInfo\Translation")?;
        if bytes < 4 {
            return None;
        }
        let (language, code_page) = (*translation, *translation.add(1));
        let (text, length) = query(&format!(
            r"\StringFileInfo\{language:04x}{code_page:04x}\FileDescription"
        ))?;
        let text = std::slice::from_raw_parts(text, length);
        let text = String::from_utf16_lossy(text)
            .trim_end_matches('\0')
            .trim()
            .to_string();
        (!text.is_empty()).then_some(text)
    }
}

pub fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string())
}

/// The program a shortcut points at.
pub fn shortcut_target(lnk: &str) -> Option<String> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>()
            .ok()?
            .Load(&HSTRING::from(lnk), STGM_READ)
            .ok()?;
        let mut buffer = [0u16; 1024];
        link.GetPath(&mut buffer, std::ptr::null_mut(), 0).ok()?;
        let length = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
        (length > 0).then(|| String::from_utf16_lossy(&buffer[..length]))
    }
}

fn is_picture(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".bmp"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// The icon of a program, shortcut, folder or shell item (or the picture itself).
pub fn icon(source: &str, size: u32) -> Option<Image> {
    image_of(source, size, SIIGBF_BIGGERSIZEOK, false)
}

/// What a file looks like, for a preview: the shell's thumbnail of it (a photo, a page of a
/// PDF, a frame of a video), and `None` for a file that has none (it would only be an icon).
pub fn thumbnail(source: &str, size: u32) -> Option<Image> {
    image_of(
        source,
        size,
        SIIGBF_BIGGERSIZEOK | SIIGBF_THUMBNAILONLY,
        true,
    )
}

/// Like [`icon`], but never a larger rendition than asked for.
pub fn small_icon(source: &str, size: u32) -> Option<Image> {
    image_of(source, size, SIIGBF_RESIZETOFIT, false)
}

fn image_of(source: &str, size: u32, fit: SIIGBF, thumbnail: bool) -> Option<Image> {
    let factory: IShellItemImageFactory = shell_item(source)
        .inspect_err(|e| log::warn!("no shell item for {source}: {e}"))
        .ok()?;
    // A thumbnail, not only an icon, for a picture and when a preview asks.
    let flags = if thumbnail || is_picture(source) {
        fit
    } else {
        SIIGBF_ICONONLY | fit
    };
    let wanted = SIZE {
        cx: size as i32,
        cy: size as i32,
    };
    unsafe {
        let bitmap = factory
            .GetImage(wanted, flags)
            .inspect_err(|e| {
                // Having no thumbnail is the ordinary case for most files, not a fault.
                if thumbnail {
                    log::debug!("no thumbnail: {e}");
                } else {
                    log::warn!("no icon for {source}: {e}");
                }
            })
            .ok()?;
        let mut image = read_bitmap(bitmap);
        if let (true, Some(image)) = (thumbnail || is_picture(source), image.as_mut()) {
            premultiply_if_straight(&mut image.pixels);
        }
        let _ = DeleteObject(bitmap.into());
        image
    }
}

unsafe fn read_bitmap(bitmap: HBITMAP) -> Option<Image> {
    unsafe {
        let mut shape = BITMAP::default();
        if GetObjectW(
            bitmap.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut shape).cast()),
        ) == 0
        {
            return None;
        }
        let (width, height) = (shape.bmWidth, shape.bmHeight.abs());
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let screen = GetDC(None);
        let lines = GetDIBits(
            screen,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        if lines != height {
            return None;
        }
        // Bitmaps without an alpha channel read as fully transparent: make them opaque.
        let (quads, _) = pixels.as_chunks_mut::<4>();
        if quads.iter().all(|p| p[3] == 0) {
            for pixel in quads {
                pixel[3] = 255;
            }
        }
        Some(Image {
            width: width as u32,
            height: height as u32,
            pixels,
        })
    }
}

/// Opens a program, document, folder or app. `elevated` asks for administrator rights.
pub fn launch(owner: HWND, target: &str, args: &str, elevated: bool) {
    let target_wide = HSTRING::from(target);
    let args_wide = HSTRING::from(args);
    // Programs expect to start in their own folder.
    let directory = Path::new(target)
        .parent()
        .filter(|p| p.is_absolute())
        .map(|p| HSTRING::from(p.as_os_str()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        hwnd: owner,
        lpVerb: if elevated {
            w!("runas")
        } else {
            PCWSTR::null()
        },
        lpFile: PCWSTR(target_wide.as_ptr()),
        lpParameters: if args.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(args_wide.as_ptr())
        },
        lpDirectory: directory
            .as_ref()
            .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // Windows shows its own error dialog if this fails.
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        log::warn!("could not open {target}: {e}");
    }
}

/// Opens the containing folder with the file selected.
pub fn reveal(owner: HWND, path: &str) {
    launch(owner, "explorer.exe", &format!("/select,\"{path}\""), false);
}

/// The executable behind an entry of the apps folder, if it is a desktop program.
pub fn program_behind(source: &str) -> Option<String> {
    let item: IShellItem2 = shell_item(source).ok()?;
    unsafe {
        let path = item.GetString(&PKEY_Link_TargetParsingPath).ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        text.filter(|t| t.to_ascii_lowercase().ends_with(".exe"))
    }
}

/// The arguments the shortcut of an entry of the apps folder starts its program with.
pub fn program_arguments(source: &str) -> Option<String> {
    let item: IShellItem2 = shell_item(source).ok()?;
    unsafe {
        let text = item.GetString(&PKEY_Link_Arguments).ok()?;
        let args = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        args
    }
}

/// The value of the attribute `name` in the text of an XML tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let mut from = 0;
    while let Some(at) = tag[from..].find(&key) {
        let start = from + at;
        // `uap10:Executable` is another attribute than `Executable`.
        if tag[..start].ends_with(|c: char| c.is_whitespace()) {
            let value = &tag[start + key.len()..];
            return value.split('"').next();
        }
        from = start + key.len();
    }
    None
}

/// The executable of the app `app_id` in the text of a package manifest, without folders.
fn manifest_executable(manifest: &str, app_id: &str) -> Option<String> {
    let mut rest = manifest;
    while let Some(at) = rest.find("<Application") {
        rest = &rest[at + "<Application".len()..];
        // `<Applications>` is the section holding them, not an app.
        if !rest.starts_with(|c: char| c.is_whitespace()) {
            continue;
        }
        let tag = &rest[..rest.find('>')?];
        if attribute(tag, "Id").is_some_and(|id| id.eq_ignore_ascii_case(app_id)) {
            let executable = attribute(tag, "Executable")?;
            return executable
                .rsplit(['\\', '/'])
                .next()
                .filter(|name| !name.is_empty())
                .map(str::to_string);
        }
    }
    None
}

/// The program of a Store app, as its package's manifest names it (`CalculatorApp.exe` for
/// the Calculator). `aumid` is the app's id in the apps folder: `Family!App`.
pub fn package_program(aumid: &str) -> Option<String> {
    use windows::Win32::Storage::Packaging::Appx::{
        FindPackagesByPackageFamily, GetPackagePathByFullName, PACKAGE_FILTER_HEAD,
    };
    use windows::core::PWSTR;

    let (family, app_id) = aumid.split_once('!')?;
    let family = HSTRING::from(family);
    let (mut count, mut length) = (0u32, 0u32);
    // SAFETY: the usual two calls, the first to learn the sizes, the second to fill buffers
    // of those sizes; every pointer is to a local that outlives the call.
    unsafe {
        let _ = FindPackagesByPackageFamily(
            &family,
            PACKAGE_FILTER_HEAD,
            &mut count,
            None,
            &mut length,
            None,
            None,
        );
        if count == 0 || length == 0 {
            return None;
        }
        let mut names = vec![PWSTR::null(); count as usize];
        let mut buffer = vec![0u16; length as usize];
        let result = FindPackagesByPackageFamily(
            &family,
            PACKAGE_FILTER_HEAD,
            &mut count,
            Some(names.as_mut_ptr()),
            &mut length,
            Some(PWSTR(buffer.as_mut_ptr())),
            None,
        );
        if result.0 != 0 || count == 0 {
            return None;
        }
        let full = PCWSTR(names[0].0);
        let mut size = 0u32;
        let _ = GetPackagePathByFullName(full, &mut size, None);
        let mut path = vec![0u16; size as usize];
        if size == 0
            || GetPackagePathByFullName(full, &mut size, Some(PWSTR(path.as_mut_ptr()))).0 != 0
        {
            return None;
        }
        let folder = String::from_utf16_lossy(&path[..size.saturating_sub(1) as usize]);
        let manifest = std::fs::read_to_string(Path::new(&folder).join("AppxManifest.xml")).ok()?;
        manifest_executable(&manifest, app_id)
    }
}

/// Previews of picture files come with straight alpha, while the renderer expects colours
/// already multiplied by it: a faint pixel of white would shine instead of fading. Pixels of
/// a premultiplied picture never exceed their alpha; straight ones often do.
fn premultiply_if_straight(pixels: &mut [u8]) {
    let (quads, _) = pixels.as_chunks_mut::<4>();
    let straight = quads
        .iter()
        .any(|p| p[0].max(p[1]).max(p[2]) > p[3].saturating_add(1));
    if !straight {
        return;
    }
    for p in quads {
        let alpha = u32::from(p[3]);
        for channel in &mut p[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_pictures_are_premultiplied() {
        // BGRA: opaque red, half-transparent white, transparent white.
        let mut pixels = vec![0, 0, 255, 255, 255, 255, 255, 128, 255, 255, 255, 0];
        premultiply_if_straight(&mut pixels);
        assert_eq!(pixels, [0, 0, 255, 255, 128, 128, 128, 128, 0, 0, 0, 0]);
    }

    #[test]
    fn premultiplied_pictures_are_left_alone() {
        let mut pixels = vec![0, 0, 255, 255, 128, 128, 128, 128, 0, 0, 0, 0];
        let before = pixels.clone();
        premultiply_if_straight(&mut pixels);
        assert_eq!(pixels, before);
    }

    const MANIFEST: &str = r#"<Package>
  <Applications>
    <Application Id="App" Executable="CalculatorApp.exe" EntryPoint="Windows.FullTrustApplication">
    </Application>
    <Application
        Id="Other"
        uap10:Executable="wrong.exe"
        Executable="bin\other.exe">
    </Application>
    <Application Id="NoProgram" EntryPoint="x.App" />
  </Applications>
</Package>"#;

    #[test]
    fn a_manifest_names_the_program_of_each_app() {
        assert_eq!(
            manifest_executable(MANIFEST, "App").as_deref(),
            Some("CalculatorApp.exe")
        );
        // Another attribute of the same tail, and a folder in front, do not confuse it.
        assert_eq!(
            manifest_executable(MANIFEST, "other").as_deref(),
            Some("other.exe")
        );
        assert_eq!(manifest_executable(MANIFEST, "NoProgram"), None);
        assert_eq!(manifest_executable(MANIFEST, "Missing"), None);
    }
}
