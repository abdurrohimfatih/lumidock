//! What the menus next to the application name contain.
//!
//! Windows has no global menu bar, so these are shortcuts typed into the active window.
//! The built-in profiles can be overridden per program in `menus.toml`.

use serde::Deserialize;

pub const BUILT_IN: &str = include_str!("menus.toml");

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDef {
    /// `-` makes a separator.
    pub label: String,
    /// Shortcut to type, e.g. `ctrl+shift+t`.
    #[serde(default)]
    pub keys: String,
    /// Or a window action: `minimize`, `maximize`, `close`.
    #[serde(default)]
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MenuDef {
    pub title: String,
    pub items: Vec<ItemDef>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// Executable names; empty means every other program.
    #[serde(default)]
    pub apps: Vec<String>,
    #[serde(rename = "menu")]
    pub menus: Vec<MenuDef>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profiles {
    #[serde(default, rename = "profile")]
    list: Vec<Profile>,
}

impl Profiles {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
    }

    /// The built-in profiles, with the user's taking precedence.
    pub fn with_user(user: Option<Self>) -> Self {
        let mut built_in = Self::parse(BUILT_IN).unwrap_or_else(|e| {
            log::error!("built-in menus are broken: {e}");
            Self::default()
        });
        let mut list = user.map(|u| u.list).unwrap_or_default();
        list.append(&mut built_in.list);
        Self { list }
    }

    /// The menus for a program, given its executable path.
    pub fn for_program(&self, exe: &str) -> &[MenuDef] {
        let name = exe.rsplit('\\').next().unwrap_or_default();
        let named = self
            .list
            .iter()
            .find(|p| p.apps.iter().any(|a| a.eq_ignore_ascii_case(name)));
        let fallback = || self.list.iter().find(|p| p.apps.is_empty());
        named.or_else(fallback).map_or(&[], |p| &p.menus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(menus: &[MenuDef]) -> Vec<&str> {
        menus.iter().map(|m| m.title.as_str()).collect()
    }

    #[test]
    fn every_built_in_entry_does_something_valid() {
        let profiles = Profiles::parse(BUILT_IN).unwrap();
        assert!(profiles.list.iter().any(|p| p.apps.is_empty()));
        for item in profiles
            .list
            .iter()
            .flat_map(|p| &p.menus)
            .flat_map(|m| &m.items)
        {
            if item.label == "-" {
                continue;
            }
            match (item.keys.is_empty(), item.action.as_str()) {
                (false, "") => assert!(shell::keys::parse(&item.keys).is_some(), "{item:?}"),
                (true, "minimize" | "maximize" | "close") => {}
                _ => panic!("needs exactly one of keys or a known action: {item:?}"),
            }
        }
    }

    #[test]
    fn chooses_by_executable_name() {
        let profiles = Profiles::with_user(None);
        let browser = profiles.for_program(r"C:\Program Files\Brave\BRAVE.exe");
        assert!(titles(browser).contains(&"Tab"));
        let other = profiles.for_program(r"c:\x\unknown.exe");
        assert_eq!(titles(other), ["Berkas", "Edit", "Tampilan", "Jendela"]);
    }

    #[test]
    fn user_profiles_win() {
        let user = Profiles::parse(
            "[[profile]]\napps = [\"brave.exe\"]\n[[profile.menu]]\ntitle = \"Punyaku\"\nitems = []\n",
        )
        .unwrap();
        let profiles = Profiles::with_user(Some(user));
        assert_eq!(titles(profiles.for_program("brave.exe")), ["Punyaku"]);
        assert_ne!(titles(profiles.for_program("chrome.exe")), ["Punyaku"]);
    }
}
