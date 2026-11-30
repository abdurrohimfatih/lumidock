//! Reads the user's pin list from MyDockFinder's `ico.ini`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use common::dock_file::{AppPin, Pin};

pub fn mydockfinder_ico_ini() -> Option<PathBuf> {
    let program_files = std::env::var_os("ProgramFiles(x86)")?;
    let path = PathBuf::from(program_files).join(r"Steam\steamapps\common\MyDockFinder\ico.ini");
    path.is_file().then_some(path)
}

/// The file is UTF-16 with a byte order mark; tolerate UTF-8 as well.
pub fn decode(bytes: &[u8]) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => {
            let units: Vec<u16> = rest
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Sections are `[ico1]`, `[ico2]`, ... in dock order. MyDockFinder's own
/// Launchpad entry has no program behind it and is skipped.
pub fn parse(text: &str) -> Vec<Pin> {
    let mut sections: BTreeMap<u32, BTreeMap<String, String>> = BTreeMap::new();
    let mut current = None;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = name.strip_prefix("ico").and_then(|n| n.parse::<u32>().ok());
        } else if let (Some(index), Some((key, value))) = (current, line.split_once('=')) {
            sections
                .entry(index)
                .or_default()
                .insert(key.to_ascii_lowercase(), value.to_string());
        }
    }
    sections.values().filter_map(pin_from).collect()
}

fn pin_from(section: &BTreeMap<String, String>) -> Option<Pin> {
    let value = |key: &str| section.get(key).map(String::as_str).unwrap_or_default();
    let file = value("filepath");
    if file.is_empty() || value("appname").starts_with("launchpad") {
        return None;
    }
    let store_app = value("uwp") == "1";
    let target = if store_app {
        format!(r"shell:AppsFolder\{file}")
    } else {
        file.to_string()
    };
    let mut ids: Vec<String> = value("virtualpath")
        .split('|')
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .collect();
    if store_app && !ids.iter().any(|id| id == file) {
        ids.push(file.to_string());
    }
    Some(Pin::App(AppPin {
        name: value("tag").to_string(),
        target,
        args: value("runline").to_string(),
        exe: value("realpath").to_string(),
        ids,
        icon: value("icopath").to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
[ico2]
tag=Terminal
appname=windowsterminal.exe
filepath=microsoft.windowsterminal_8wekyb3d8bbwe!app
realpath=c:\\program files\\windowsapps\\wt\\windowsterminal.exe
virtualpath=microsoft.windowsterminal_8wekyb3d8bbwe!app
UWP=1
[ico1]
tag=Launchpad
appname=launchpad|
[ico10]
tag=Web
appname=chrome_proxy.exe
filepath=c:\\brave\\chrome_proxy.exe
realpath=c:\\brave\\chrome_proxy.exe
virtualpath=brave._crx_abc.userdata.profile2|brave.other
runline=--profile-directory=\"Profile 2\" --app-id=abc
";

    fn app(pin: &Pin) -> &AppPin {
        match pin {
            Pin::App(app) => app,
            other => panic!("not an app: {other:?}"),
        }
    }

    #[test]
    fn keeps_numeric_order_and_skips_launchpad() {
        let pins = parse(SAMPLE);
        let names: Vec<&str> = pins.iter().map(|p| app(p).name.as_str()).collect();
        assert_eq!(names, ["Terminal", "Web"]);
    }

    #[test]
    fn store_apps_launch_through_the_apps_folder() {
        let pins = parse(SAMPLE);
        let terminal = app(&pins[0]);
        assert_eq!(
            terminal.target,
            r"shell:AppsFolder\microsoft.windowsterminal_8wekyb3d8bbwe!app"
        );
        assert_eq!(
            terminal.ids,
            ["microsoft.windowsterminal_8wekyb3d8bbwe!app"]
        );
    }

    #[test]
    fn keeps_arguments_and_every_id() {
        let pins = parse(SAMPLE);
        let web = app(&pins[1]);
        assert_eq!(web.args, "--profile-directory=\"Profile 2\" --app-id=abc");
        assert_eq!(web.ids.len(), 2);
    }

    #[test]
    fn decodes_utf16_with_bom() {
        let bytes: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("[ico1]".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode(&bytes), "[ico1]");
        assert_eq!(decode(b"plain"), "plain");
    }
}
