//! The theme value passed down to every widget (`docs/02` §7: no globals).
//!
//! A [`Theme`] is built from a `ferrum-config` theme file ([`Theme::from_config`]) plus the
//! appearance settings that change colors. It holds resolved [`Rgb`] values: the 256-color
//! palette of the terminal (the theme's 16 ANSI colors, then the xterm 6×6×6 cube and gray ramp)
//! and the chrome colors. The default is **Ferrum Dark** (`docs/09` §9), compiled in from
//! `assets/themes/ferrum-dark.toml`.

use ferrum_config::{THEME_SCHEMA, store};
use ferrum_render::Rgb;

use crate::error::UiError;

/// The built-in default theme file (`docs/09` §9).
const FERRUM_DARK: &str = include_str!("../../../assets/themes/ferrum-dark.toml");

/// Entries in the terminal palette (`FR-TERM-002`: 256 colors).
pub const PALETTE_LEN: usize = 256;
/// First entry of the xterm 6×6×6 color cube.
const CUBE_FIRST: usize = 16;
/// First entry of the xterm gray ramp.
const GRAY_FIRST: usize = 232;
/// Channel levels of the xterm color cube (xterm `256colres.h`).
const CUBE_LEVELS: [u8; CUBE_SIDE] = [0, 95, 135, 175, 215, 255];
/// The gray ramp starts at 8 and steps by 10 (xterm `256colres.h`).
const GRAY_START: u8 = 8;
const GRAY_STEP: u8 = 10;
/// A theme without its own secondary chrome text (imported from another terminal) gets the
/// foreground at this percent over the chrome: where the brand's secondary `#9AA1AC` sits between
/// `#D7DAE0` and `#0B0D0F` (`docs/spec/docs/design/brand.md`).
const MUTED_FALLBACK_PERCENT: u8 = 70;
/// The same for tertiary text: the brand's `#7C8591`.
const TERTIARY_FALLBACK_PERCENT: u8 = 55;
/// Channels of a color: red, green, blue, each one byte of the pixel.
const CHANNEL_MASK: u32 = 0xFF;
const RED_SHIFT: u32 = 16;
const GREEN_SHIFT: u32 = 8;
/// Levels per channel of the xterm color cube.
const CUBE_SIDE: usize = 6;
/// Percent in a whole.
const PERCENT: u32 = 100;

/// Terminal colors, resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalColors {
    /// Default text.
    pub foreground: Rgb,
    /// Default background.
    pub background: Rgb,
    /// Cursor.
    pub cursor: Rgb,
    /// Text under a block cursor.
    pub cursor_text: Rgb,
    /// Selection background.
    pub selection_bg: Rgb,
    /// Selection text.
    pub selection_fg: Rgb,
    /// Default text when bold is bright.
    pub bright_foreground: Rgb,
    /// The 256-color palette: the theme's 16 colors, the color cube, the gray ramp.
    pub palette: [Rgb; PALETTE_LEN],
}

/// Chrome colors, resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChromeColors {
    /// Titlebar and sidebar background.
    pub chrome_bg: Rgb,
    /// Primary chrome text.
    pub text: Rgb,
    /// Secondary chrome text.
    pub muted: Rgb,
    /// Tertiary chrome text.
    pub tertiary: Rgb,
    /// Accent: focus, selection in lists, primary actions.
    pub accent: Rgb,
    /// Hairlines and borders.
    pub border: Rgb,
    /// Status bar background.
    pub status_bg: Rgb,
    /// Status bar text.
    pub status_fg: Rgb,
    /// Destructive actions (close button hover).
    pub danger: Rgb,
    /// Warnings.
    pub warning: Rgb,
    /// Success states (running sessions).
    pub success: Rgb,
}

/// Everything a widget needs to look right.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// The theme's name.
    pub name: String,
    /// Terminal colors.
    pub terminal: TerminalColors,
    /// Chrome colors.
    pub chrome: ChromeColors,
}

impl Theme {
    /// Ferrum Dark, the default theme.
    ///
    /// # Errors
    /// Never in a correct build (a test parses the file); [`UiError::Theme`] otherwise.
    pub fn ferrum_dark() -> Result<Self, UiError> {
        let (theme, _version) = store::parse::<ferrum_config::Theme>(FERRUM_DARK, &THEME_SCHEMA)
            .map_err(|_| UiError::Theme)?;
        Ok(Self::from_config(&theme, None))
    }

    /// Resolves a theme file; `cursor` overrides the theme's cursor color (the appearance
    /// setting, `docs/09` §8).
    pub fn from_config(theme: &ferrum_config::Theme, cursor: Option<ferrum_config::Rgb>) -> Self {
        let colors = &theme.colors;
        let ansi = colors.ansi.map(rgb);
        let ui = &theme.ui;
        let text = rgb(ui.sidebar_fg);
        let chrome_bg = rgb(ui.sidebar_bg);
        Self {
            name: theme.meta.name.clone(),
            terminal: TerminalColors {
                foreground: rgb(colors.foreground),
                background: rgb(colors.background),
                cursor: rgb(cursor.unwrap_or(colors.cursor)),
                cursor_text: rgb(colors.cursor_text),
                selection_bg: rgb(colors.selection_bg),
                selection_fg: rgb(colors.selection_fg),
                bright_foreground: colors.bright_foreground.map_or(ansi[15], rgb),
                palette: palette(&ansi),
            },
            chrome: ChromeColors {
                chrome_bg,
                text,
                muted: ui.muted.map_or_else(|| blend(text, chrome_bg, MUTED_FALLBACK_PERCENT), rgb),
                tertiary: ui
                    .tertiary
                    .map_or_else(|| blend(text, chrome_bg, TERTIARY_FALLBACK_PERCENT), rgb),
                accent: rgb(ui.accent),
                border: rgb(ui.border),
                status_bg: rgb(ui.status_bg),
                status_fg: rgb(ui.status_fg),
                danger: rgb(ui.danger),
                warning: rgb(ui.warning),
                success: rgb(ui.success),
            },
        }
    }
}

/// A config color as a render color.
pub(crate) fn rgb(color: ferrum_config::Rgb) -> Rgb {
    Rgb::new(color.r, color.g, color.b)
}

/// `from` blended toward `to`: `percent` 100 is `from`, 0 is `to`.
pub(crate) fn blend(from: Rgb, to: Rgb, percent: u8) -> Rgb {
    let channel = |shift: u32| {
        let (a, b) = ((from.pixel() >> shift) & CHANNEL_MASK, (to.pixel() >> shift) & CHANNEL_MASK);
        let weight = u32::from(percent).min(PERCENT);
        let mixed = (a * weight + b * (PERCENT - weight) + PERCENT / 2) / PERCENT;
        // INVARIANT: a weighted mean of two bytes is a byte.
        u8::try_from(mixed).unwrap_or(u8::MAX)
    };
    Rgb::new(channel(RED_SHIFT), channel(GREEN_SHIFT), channel(0))
}

/// The 256-color palette: `ansi`, then the xterm cube and gray ramp.
fn palette(ansi: &[Rgb; 16]) -> [Rgb; PALETTE_LEN] {
    let mut palette = [Rgb::BLACK; PALETTE_LEN];
    for (index, color) in palette.iter_mut().enumerate() {
        *color = if let Some(&ansi) = ansi.get(index) {
            ansi
        } else if index < GRAY_FIRST {
            let cube = index - CUBE_FIRST;
            let level = |step: usize| CUBE_LEVELS.get(step % CUBE_SIDE).copied().unwrap_or(0);
            Rgb::new(level(cube / (CUBE_SIDE * CUBE_SIDE)), level(cube / CUBE_SIDE), level(cube))
        } else {
            let step = u8::try_from(index - GRAY_FIRST).unwrap_or(0);
            let gray = GRAY_START.saturating_add(step.saturating_mul(GRAY_STEP));
            Rgb::new(gray, gray, gray)
        };
    }
    palette
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ferrum_dark_has_the_design_tokens() {
        let theme = Theme::ferrum_dark().unwrap();
        assert_eq!(theme.name, "Ferrum Dark");
        assert_eq!(theme.terminal.background, Rgb::new(0x10, 0x12, 0x14));
        assert_eq!(theme.terminal.foreground, Rgb::new(0xD7, 0xDA, 0xE0));
        assert_eq!(theme.chrome.chrome_bg, Rgb::new(0x0B, 0x0D, 0x0F));
        assert_eq!(theme.chrome.accent, Rgb::new(0xE8, 0x59, 0x0C));
        assert_eq!(theme.chrome.muted, Rgb::new(0x9A, 0xA1, 0xAC), "brand secondary text");
        assert_eq!(theme.chrome.tertiary, Rgb::new(0x7C, 0x85, 0x91), "brand tertiary text");
    }

    #[test]
    fn the_palette_follows_xterm() {
        let theme = Theme::ferrum_dark().unwrap();
        let palette = &theme.terminal.palette;
        assert_eq!(palette[16], Rgb::new(0, 0, 0));
        assert_eq!(palette[21], Rgb::new(0, 0, 255));
        assert_eq!(palette[196], Rgb::new(255, 0, 0));
        assert_eq!(palette[231], Rgb::new(255, 255, 255));
        assert_eq!(palette[232], Rgb::new(8, 8, 8));
        assert_eq!(palette[255], Rgb::new(238, 238, 238));
    }

    #[test]
    fn blend_ends_are_the_inputs() {
        let (a, b) = (Rgb::new(200, 100, 0), Rgb::new(0, 50, 100));
        assert_eq!(blend(a, b, 100), a);
        assert_eq!(blend(a, b, 0), b);
        assert_eq!(blend(a, b, 50), Rgb::new(100, 75, 50));
    }
}

#[cfg(test)]
mod contrast_tests {
    use super::*;

    /// WCAG relative luminance of a color.
    fn luminance(color: Rgb) -> f64 {
        let channel = |shift: u32| {
            let value = f64::from((color.pixel() >> shift) & CHANNEL_MASK) / 255.0;
            if value <= 0.039_28 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(RED_SHIFT) + 0.7152 * channel(GREEN_SHIFT) + 0.0722 * channel(0)
    }

    /// WCAG contrast ratio of two colors (`docs/09` §9: at least 4.5:1 for text).
    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// ANSI black, the PROVISIONAL default of an open question (`docs/14`): no color is at least
    /// 4.5:1 both on the background and under the colors programs paint behind black text
    /// (htop's header and key labels). This default keeps black readable as text on colors 1–7
    /// and is not readable on the default background (1.18:1); the test asserts exactly that.
    const ANSI_BLACK: usize = 0;
    /// The normal colors a program paints behind black text (red to white).
    const NORMAL_COLORS: std::ops::RangeInclusive<usize> = 1..=7;

    #[test]
    fn every_ansi_color_of_ferrum_dark_is_readable() {
        let theme = Theme::ferrum_dark().unwrap();
        let palette = &theme.terminal.palette;
        for (index, color) in palette.iter().enumerate().take(16).skip(ANSI_BLACK + 1) {
            let ratio = contrast(*color, theme.terminal.background);
            assert!(ratio >= 4.5, "docs/09 §9: color {index} is {ratio:.2}:1 on the background");
        }
        for index in NORMAL_COLORS {
            let ratio = contrast(palette[ANSI_BLACK], palette[index]);
            assert!(ratio >= 4.5, "docs/09 §9: black text on color {index} is {ratio:.2}:1");
        }
    }
}
