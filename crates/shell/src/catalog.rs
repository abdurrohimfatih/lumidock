//! The installed applications, as the Start menu knows them (`shell:AppsFolder`),
//! desktop programs and Store apps alike. Needs COM; listing takes a moment, so call it
//! off the UI thread.

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY,
    SIGDN_PARENTRELATIVEPARSING,
};
use windows::core::{PWSTR, Result, w};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    /// Name inside the apps folder: an Application User Model ID or similar.
    pub id: String,
}

impl App {
    /// What to launch, and where its icon comes from.
    pub fn target(&self) -> String {
        format!("{}{}", crate::apps::APPS_FOLDER, self.id)
    }
}

const JUNK_WORDS: [&str; 9] = [
    "uninstall",
    "readme",
    "read me",
    "release notes",
    "documentation",
    "license",
    "website",
    "web site",
    "manual",
];

/// Start menu entries that are not applications: web links, manuals, uninstallers.
pub fn is_junk(name: &str, id: &str) -> bool {
    let (name, id) = (name.to_lowercase(), id.to_lowercase());
    let link = id.starts_with("http:") || id.starts_with("https:");
    let document = [".url", ".txt", ".htm", ".html", ".pdf", ".chm", ".rtf"]
        .iter()
        .any(|ext| id.ends_with(ext));
    // Help files are documents; "help" in a name alone also catches real apps.
    name.is_empty() || link || document || JUNK_WORDS.iter().any(|word| name.contains(word))
}

fn take(text: PWSTR) -> String {
    // SAFETY: a NUL-terminated string allocated by the shell, ours to free.
    unsafe {
        let value = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast()));
        value
    }
}

/// Applications sorted by name.
pub fn list() -> Result<Vec<App>> {
    let mut apps = Vec::new();
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let mut next = [None];
            let mut count = 0;
            items.Next(&mut next, Some(&mut count))?;
            let Some(item) = next[0].take().filter(|_| count == 1) else {
                break;
            };
            let name = item.GetDisplayName(SIGDN_NORMALDISPLAY).map(take);
            let id = item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(take);
            if let (Ok(name), Ok(id)) = (name, id)
                && !is_junk(&name, &id)
            {
                apps.push(App { name, id });
            }
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.id == b.id);
    Ok(apps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_applications_from_start_menu_clutter() {
        for (name, id) in [
            ("Uninstall Foo", r"{guid}\Foo\unins000.exe"),
            ("Foo Website", "foo.site"),
            ("Foo", "https://example.com/"),
            ("Foo", r"C:\Foo\foo.url"),
            ("Read me", r"C:\Foo\x.txt"),
            ("7-Zip Help", r"C:\7-Zip\7-zip.chm"),
            ("", "x"),
        ] {
            assert!(is_junk(name, id), "{name} {id}");
        }
        for (name, id) in [
            (
                "Calculator",
                "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            ),
            ("Get Help", "Microsoft.GetHelp_8wekyb3d8bbwe!App.Main"),
            ("HelpDesk Pro", r"C:\hd\hd.exe"),
        ] {
            assert!(!is_junk(name, id), "{name}");
        }
    }
}
