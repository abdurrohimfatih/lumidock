//! Colours derived from the user's appearance settings.

use common::config::{Appearance, ThemeMode, parse_color};
use windows::UI::Color;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::System::Registry::*;
use windows::core::w;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub tint: Color,
    pub text: Color,
    /// Blur added to the system's own, as a standard deviation in pixels; 0 adds none.
    pub blur: f32,
    /// Whether the blurred desktop shows behind the tint at all.
    pub backdrop: bool,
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

/// The blur at the right end of the slider.
const MAX_BLUR: f32 = 24.0;

/// Perceived brightness from 0 to 1 (Rec. 601 weights, on the stored values).
fn luminance(r: u8, g: u8, b: u8) -> f32 {
    (0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)) / 255.0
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
        // Without transparency the glass is solid.
        let alpha = if appearance.transparency_enabled {
            alpha
        } else {
            255
        };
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
        Self {
            dark,
            tint,
            text,
            blur: MAX_BLUR * appearance.blur.clamp(0.0, 1.0),
            backdrop: appearance.blur_enabled,
        }
    }

    /// The same theme with the glass tinted `color` (`#RRGGBB`); an empty or unreadable
    /// one changes nothing. The tint keeps its see-through amount, and the text turns dark
    /// or light to stay readable on the new colour.
    pub fn tinted(self, color: &str) -> Self {
        match parse_color(color) {
            Some(rgb) => self.tinted_rgb(rgb),
            None => self,
        }
    }

    /// The same theme with the glass solid: no see-through, and no backdrop behind it.
    pub fn solid(self) -> Self {
        Self {
            tint: Color {
                A: 255,
                ..self.tint
            },
            backdrop: false,
            ..self
        }
    }

    /// [`Self::tinted`] with the colour already read.
    pub fn tinted_rgb(self, [r, g, b]: [u8; 3]) -> Self {
        let light = luminance(r, g, b) > 0.55;
        let text = if light {
            Color {
                A: 235,
                R: 20,
                G: 20,
                B: 24,
            }
        } else {
            Color {
                A: 242,
                R: 255,
                G: 255,
                B: 255,
            }
        };
        Self {
            tint: Color {
                A: self.tint.A,
                R: r,
                G: g,
                B: b,
            },
            text,
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn appearance(theme: ThemeMode, transparency: f32) -> Appearance {
        Appearance {
            theme,
            transparency,
            ..Appearance::default()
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

    #[test]
    fn the_toggles_make_the_glass_solid_and_unblurred() {
        let with = |transparency_enabled, blur_enabled| {
            let appearance = Appearance {
                transparency_enabled,
                blur_enabled,
                ..appearance(ThemeMode::Dark, 0.5)
            };
            Theme::resolve(&appearance, true)
        };
        let normal = with(true, true);
        assert!(normal.tint.A < 255 && normal.backdrop);
        assert_eq!(with(false, true).tint.A, 255);
        assert!(!with(true, false).backdrop);
        // A colour keeps both.
        assert_eq!(with(false, true).tinted("#1E64E6").tint.A, 255);
    }

    #[test]
    fn blur_grows_along_the_slider() {
        let blur = |b| {
            let appearance = Appearance {
                blur: b,
                ..appearance(ThemeMode::Dark, 0.5)
            };
            Theme::resolve(&appearance, true).blur
        };
        assert_eq!((blur(0.0), blur(1.0)), (0.0, MAX_BLUR));
        assert_eq!(blur(5.0), MAX_BLUR);
        assert!(blur(0.25) < blur(0.75));
    }

    #[test]
    fn a_colour_replaces_the_tint_but_keeps_its_see_through_amount() {
        let plain = Theme::resolve(&appearance(ThemeMode::Dark, 0.5), true);
        let blue = plain.tinted("#1E64E6");
        assert_eq!((blue.tint.R, blue.tint.G, blue.tint.B), (0x1E, 0x64, 0xE6));
        assert_eq!(blue.tint.A, plain.tint.A);
        assert!(blue.dark);
        // Unusable colours leave the theme alone.
        assert_eq!(plain.tinted(""), plain);
        assert_eq!(plain.tinted("blue"), plain);
    }

    #[test]
    fn solid_glass_shows_nothing_of_the_backdrop() {
        let theme = Theme::resolve(&appearance(ThemeMode::Dark, 0.9), true).tinted("#C81E3C");
        assert!(theme.tint.A < 255 && theme.backdrop);
        let solid = theme.solid();
        assert_eq!((solid.tint.A, solid.backdrop), (255, false));
        assert_eq!(
            (solid.tint.R, solid.tint.G, solid.tint.B),
            (0xC8, 0x1E, 0x3C)
        );
        assert_eq!(solid.text, theme.text);
    }

    #[test]
    fn text_stays_readable_on_light_and_dark_colours() {
        let theme = Theme::resolve(&appearance(ThemeMode::Dark, 0.5), true);
        assert_eq!(theme.tinted("#F5E663").text.R, 20);
        assert_eq!(theme.tinted("#1E2A78").text.R, 255);
    }
}
