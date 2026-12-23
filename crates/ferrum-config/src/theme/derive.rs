//! A whole theme from the colors another terminal's theme has: the chrome colors
//! (`docs/09` §9 `[ui]`) come from its background, foreground and ANSI colors, and every text
//! color among them is at least 4.5:1 on the chrome.

use super::{ANSI_COLORS, TerminalColors, Theme, ThemeMeta, UiColors, Variant};
use crate::contrast::{contrast, readable};
use crate::value::Rgb;

/// Contrast of text on the chrome (`docs/09` §9).
const TEXT_CONTRAST: f32 = 4.5;
/// The chrome is this percent of the background over black: Ferrum Dark's `#0b0d0f` against its
/// `#101214`.
const CHROME_PERCENT: u32 = 70;
/// Secondary and tertiary text and hairlines, percent of the text color over the chrome: Ferrum
/// Dark's `#9aa1ac`, `#7c8591` and `#23272d`.
const MUTED_PERCENT: u32 = 70;
const TERTIARY_PERCENT: u32 = 55;
const BORDER_PERCENT: u32 = 14;
/// The selection of a theme that names none: the text color over the background.
const SELECTION_PERCENT: u32 = 25;
const PERCENT: u32 = 100;
const NORMAL_COLORS: usize = 8;

/// The colors found in a theme of another terminal.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Found {
    pub(super) foreground: Option<Rgb>,
    pub(super) background: Option<Rgb>,
    pub(super) cursor: Option<Rgb>,
    pub(super) cursor_text: Option<Rgb>,
    pub(super) selection_bg: Option<Rgb>,
    pub(super) selection_fg: Option<Rgb>,
    pub(super) bright_foreground: Option<Rgb>,
    pub(super) ansi: [Option<Rgb>; ANSI_COLORS],
}

/// Why colors do not make a theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unusable {
    /// No foreground, background or one of the 8 normal colors.
    Missing,
    /// A light theme (`docs/00` §5: dark themes only in v1.0).
    Light,
}

/// Whether the background is the lighter one of the two.
pub(super) fn is_light(foreground: Rgb, background: Rgb) -> bool {
    let black = Rgb { r: 0, g: 0, b: 0 };
    contrast(background, black) > contrast(foreground, black)
}

impl Found {
    /// The theme `name` with these colors.
    pub(super) fn theme(&self, name: String, author: Option<String>) -> Result<Theme, Unusable> {
        let foreground = self.foreground.ok_or(Unusable::Missing)?;
        let background = self.background.ok_or(Unusable::Missing)?;
        let mut ansi = [foreground; ANSI_COLORS];
        for (index, color) in ansi.iter_mut().enumerate() {
            let normal = self.ansi.get(index % NORMAL_COLORS).copied().flatten();
            // A theme without bright colors shows the normal ones, as its terminal does.
            let own = self.ansi.get(index).copied().flatten();
            *color = own.or(normal).ok_or(Unusable::Missing)?;
        }
        let black = Rgb { r: 0, g: 0, b: 0 };
        if is_light(foreground, background) {
            return Err(Unusable::Light);
        }
        let colors = TerminalColors {
            foreground,
            background,
            cursor: self.cursor.unwrap_or(foreground),
            cursor_text: self.cursor_text.unwrap_or(background),
            selection_bg: self
                .selection_bg
                .unwrap_or_else(|| over(foreground, background, SELECTION_PERCENT)),
            selection_fg: self.selection_fg.unwrap_or(foreground),
            ansi,
            bright_foreground: self.bright_foreground,
        };
        let meta = ThemeMeta { name, author, variant: Variant::Dark };
        let ui = chrome(foreground, over(background, black, CHROME_PERCENT), &ansi);
        Ok(Theme { meta, colors, ui, fonts: None })
    }
}

fn chrome(foreground: Rgb, chrome: Rgb, ansi: &[Rgb; ANSI_COLORS]) -> UiColors {
    let [_, red, green, yellow, blue, ..] = *ansi;
    let text = |color| readable(color, chrome, TEXT_CONTRAST);
    let muted = text(over(foreground, chrome, MUTED_PERCENT));
    UiColors {
        sidebar_bg: chrome,
        sidebar_fg: text(foreground),
        accent: text(blue),
        border: over(foreground, chrome, BORDER_PERCENT),
        status_bg: chrome,
        status_fg: muted,
        danger: text(red),
        warning: text(yellow),
        success: text(green),
        muted: Some(muted),
        tertiary: Some(text(over(foreground, chrome, TERTIARY_PERCENT))),
    }
}

/// `percent` of `top` over `bottom`.
fn over(top: Rgb, bottom: Rgb, percent: u32) -> Rgb {
    let channel = |top: u8, bottom: u8| {
        let sum = u32::from(top) * percent + u32::from(bottom) * PERCENT.saturating_sub(percent);
        // INVARIANT: a weighted mean of two bytes is a byte.
        u8::try_from(sum / PERCENT).unwrap_or(top)
    };
    Rgb { r: channel(top.r, bottom.r), g: channel(top.g, bottom.g), b: channel(top.b, bottom.b) }
}
