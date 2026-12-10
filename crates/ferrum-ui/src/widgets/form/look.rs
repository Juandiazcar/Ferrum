//! How a button looks: what it is (plain, primary, selected, disabled) and where the pointer is
//! (`docs/09` §10: "Hover/pressed/focus states on every interactive element").

use ferrum_render::Rgb;

use crate::theme::blend;
use crate::tokens;

/// What a button is, before the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ButtonLook {
    /// A plain button.
    Plain,
    /// The dialog's main action (`docs/09` §9: weight 800 for primary buttons).
    Primary,
    /// Selected among options (a recipe preset).
    Selected,
    /// Not available now (no pointer look).
    Disabled,
}

/// Where the pointer is for a button (`docs/09` §10: hover and pressed states).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Pointer {
    /// Elsewhere.
    #[default]
    Away,
    /// Over it.
    Over,
    /// Holding it down.
    Down,
}

/// How a button looks now: what it is and where the pointer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Look {
    /// What it is.
    pub base: ButtonLook,
    /// The pointer.
    pub pointer: Pointer,
}

impl From<ButtonLook> for Look {
    fn from(base: ButtonLook) -> Self {
        Self { base, pointer: Pointer::Away }
    }
}

/// Times the hover tint a held button gets: deeper than hovered, so pressed reads apart.
const PRESSED_TINTS: u8 = 2;

/// A button's fill, text color and weight for `look`: the base's, then the text color tinted
/// over the fill by `appearance.chrome.hover_tint` when the pointer is over it and twice that
/// while it is held (a disabled button keeps its look).
pub fn button_colors(
    chrome: &crate::theme::ChromeColors,
    metrics: &ferrum_config::Chrome,
    look: Look,
) -> (Rgb, Rgb, u16) {
    let (fill, color, weight) = match look.base {
        ButtonLook::Plain => (chrome.chrome_bg, chrome.text, tokens::WEIGHT_LABEL),
        ButtonLook::Primary => (chrome.accent, chrome.chrome_bg, tokens::WEIGHT_EMPHASIS),
        ButtonLook::Selected => {
            let tint = metrics.selected_tint.get();
            (blend(chrome.accent, chrome.chrome_bg, tint), chrome.text, tokens::WEIGHT_LABEL)
        }
        ButtonLook::Disabled => return (chrome.chrome_bg, chrome.tertiary, tokens::WEIGHT_LABEL),
    };
    let hover = metrics.hover_tint.get();
    let fill = match look.pointer {
        Pointer::Away => fill,
        Pointer::Over => blend(chrome.text, fill, hover),
        Pointer::Down => blend(chrome.text, fill, hover.saturating_mul(PRESSED_TINTS)),
    };
    (fill, color, weight)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    #[test]
    fn every_button_shows_hover_and_pressed_apart() {
        let theme = Theme::ferrum_dark().unwrap();
        let metrics = ferrum_config::Chrome::default();
        let fill = |base, pointer| button_colors(&theme.chrome, &metrics, Look { base, pointer }).0;
        for base in [ButtonLook::Plain, ButtonLook::Primary, ButtonLook::Selected] {
            let looks = [Pointer::Away, Pointer::Over, Pointer::Down].map(|p| fill(base, p));
            assert!(
                looks[0] != looks[1] && looks[1] != looks[2] && looks[0] != looks[2],
                "{base:?}"
            );
        }
        assert_ne!(
            fill(ButtonLook::Selected, Pointer::Away),
            fill(ButtonLook::Plain, Pointer::Down)
        );
        let disabled =
            [Pointer::Away, Pointer::Over, Pointer::Down].map(|p| fill(ButtonLook::Disabled, p));
        assert!(disabled.iter().all(|f| *f == disabled[0]), "a disabled button does not react");
    }
}
