//! Contrast of the built-in themes (`docs/09` §9: at least 4.5:1 for text).

use ferrum_config::{Rgb, contrast};

use super::*;

/// ANSI black (`docs/14` Q-43): no color is at least 4.5:1 both on the background and under the
/// colors programs paint behind black text (htop's header and key labels). Ferrum's own themes
/// keep black readable as text on colors 1-7; on the default background it is not, and
/// `appearance.minimum_contrast` is there for it.
const ANSI_BLACK: usize = 0;

fn assert_readable(name: &str, what: &str, text: Rgb, on: Rgb) {
    let ratio = contrast(text, on);
    assert!(ratio >= 4.5, "docs/09 §9: {what} of {name} is {ratio:.2}:1");
}

#[test]
fn every_builtin_theme_parses_under_its_name() {
    for name in builtin_themes() {
        assert_eq!(builtin_theme(name).unwrap().meta.name, name);
    }
    assert_eq!(builtin_themes()[0], ferrum_config::DEFAULT_THEME);
    assert!(builtin_theme("Solarized Light").is_none(), "docs/00 §5: dark themes only");
}

#[test]
fn the_text_of_every_builtin_theme_is_readable() {
    let chrome = ferrum_config::Chrome::default();
    for name in builtin_themes() {
        let theme = builtin_theme(name).unwrap();
        let (colors, ui) = (&theme.colors, &theme.ui);
        assert_readable(name, "the text", colors.foreground, colors.background);
        assert_readable(name, "the selection", colors.selection_fg, colors.selection_bg);
        assert_readable(name, "the cursor", colors.cursor_text, colors.cursor);
        assert_readable(name, "the status bar", ui.status_fg, ui.status_bg);
        assert_readable(name, "a status bar error", ui.danger, ui.status_bg);
        let resolved = Theme::from_config(&theme, None).chrome;
        let selected = blend(resolved.accent, resolved.chrome_bg, chrome.selected_tint.get());
        assert_readable(name, "a selected row", ui.sidebar_fg, config(selected));
        let texts = [ui.sidebar_fg, ui.accent, ui.danger, ui.warning, ui.success];
        for color in texts.into_iter().chain(ui.muted).chain(ui.tertiary) {
            assert_readable(name, &format!("chrome text {color}"), color, ui.sidebar_bg);
        }
    }
}

/// The palettes of the other themes are their authors', published as they are.
#[test]
fn every_ansi_color_of_the_ferrum_themes_is_readable() {
    for name in ["Ferrum Dark", "Ferrum Midnight"] {
        let colors = builtin_theme(name).unwrap().colors;
        for (index, color) in colors.ansi.iter().enumerate().skip(ANSI_BLACK + 1) {
            assert_readable(name, &format!("color {index}"), *color, colors.background);
        }
        for index in 1..=7 {
            let black = colors.ansi[ANSI_BLACK];
            assert_readable(name, &format!("black on color {index}"), black, colors.ansi[index]);
        }
    }
}
