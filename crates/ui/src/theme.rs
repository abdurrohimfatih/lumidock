//! Colours derived from the user's appearance settings.

use common::config::{Appearance, ThemeMode};
use windows::UI::Color;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::System::Registry::*;
use windows::core::w;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub tint: Color,
    pub text: Color,
}

pub fn system_prefers_dark() -> bool {
    let mut light: u32 = 1;
    let mut size = size_of::<u32>() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut light).cast()),
            Some(&mut size),
        )
    };
    result.is_ok() && light == 0
}

/// The accent colour chosen in Windows; macOS blue if it cannot be read.
pub fn system_accent() -> Color {
    let read = || UISettings::new()?.GetColorValue(UIColorType::Accent);
    read().unwrap_or(Color {
        A: 255,
        R: 0,
        G: 122,
        B: 255,
    })
}

impl Theme {
    pub fn resolve(appearance: &Appearance, system_dark: bool) -> Self {
        let dark = match appearance.theme {
            ThemeMode::Auto => system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        };
        // 0.0 transparency keeps 85 % of the tint, 1.0 keeps 15 %.
        let alpha = ((0.85 - 0.70 * appearance.transparency.clamp(0.0, 1.0)) * 255.0).round() as u8;
        let (tint, text) = if dark {
            (
                Color {
                    A: alpha,
                    R: 28,
                    G: 28,
                    B: 34,
                },
                Color {
                    A: 242,
                    R: 255,
                    G: 255,
                    B: 255,
                },
            )
        } else {
            (
                Color {
                    A: alpha,
                    R: 246,
                    G: 246,
                    B: 250,
                },
                Color {
                    A: 235,
                    R: 20,
                    G: 20,
                    B: 24,
                },
            )
        };
        Self { dark, tint, text }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn appearance(theme: ThemeMode, transparency: f32) -> Appearance {
        Appearance {
            theme,
            transparency,
        }
    }

    #[test]
    fn auto_follows_the_system_and_explicit_modes_do_not() {
        assert!(Theme::resolve(&appearance(ThemeMode::Auto, 0.5), true).dark);
        assert!(!Theme::resolve(&appearance(ThemeMode::Auto, 0.5), false).dark);
        assert!(!Theme::resolve(&appearance(ThemeMode::Light, 0.5), true).dark);
        assert!(Theme::resolve(&appearance(ThemeMode::Dark, 0.5), false).dark);
    }

    #[test]
    fn more_transparency_means_less_tint() {
        let alpha = |t| Theme::resolve(&appearance(ThemeMode::Dark, t), true).tint.A;
        assert_eq!((alpha(0.0), alpha(1.0)), (217, 38));
        assert!(alpha(0.25) > alpha(0.75));
    }
}
