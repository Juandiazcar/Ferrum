use proptest::prelude::*;

use super::*;
use crate::contrast;

const FILES: [(&str, &str); 2] = [
    ("fixture.toml", include_str!("../../../../../fixtures/themes/alacritty.toml")),
    ("kitty.conf", include_str!("../../../../../fixtures/themes/kitty.conf")),
];

fn hex(text: &str) -> Rgb {
    Rgb::parse(text).unwrap()
}

fn one(file: &str, text: &str) -> Theme {
    let mut themes = import_themes(file, text.as_bytes()).unwrap();
    assert_eq!(themes.len(), 1, "{file}");
    themes.remove(0)
}

#[test]
fn every_format_gives_the_colors_of_the_fixture() {
    let alacritty = one(FILES[0].0, FILES[0].1).colors;
    assert_eq!(alacritty.foreground, hex("#d0d5db"));
    assert_eq!(alacritty.background, hex("#14181c"));
    assert_eq!((alacritty.ansi[1], alacritty.ansi[15]), (hex("#e0565b"), hex("#eef1f5")));
    assert_eq!((alacritty.cursor, alacritty.selection_bg), (hex("#e0b050"), hex("#2f3b47")));
    for (file, text) in &FILES[1..] {
        let colors = one(file, text).colors;
        assert_eq!(colors.ansi, alacritty.ansi, "{file}");
        assert_eq!(colors.foreground, alacritty.foreground, "{file}");
        assert_eq!(colors.background, alacritty.background, "{file}");
        assert_eq!(colors.cursor, alacritty.cursor, "{file}");
        assert_eq!(colors.selection_bg, alacritty.selection_bg, "{file}");
    }
}

#[test]
fn the_name_is_the_files_own_or_the_file_name() {
    let names = FILES.map(|(file, text)| one(file, text).meta.name);
    assert_eq!(names, ["fixture", "Fixture"]);
    assert_eq!(clean_name(" a\n\tb\u{7} ", "x"), "a b");
    assert_eq!(clean_name("\n", "file"), "file");
    assert_eq!(clean_name(&"é".repeat(99), "x").chars().count(), MAX_THEME_NAME_CHARS);
}

#[test]
fn the_derived_chrome_is_readable() {
    for (file, text) in FILES {
        let theme = one(file, text);
        let ui = &theme.ui;
        let texts = [ui.sidebar_fg, ui.accent, ui.status_fg, ui.danger, ui.warning, ui.success];
        for color in texts.into_iter().chain(ui.muted).chain(ui.tertiary) {
            assert!(contrast(color, ui.sidebar_bg) >= 4.5, "docs/09 §9: {color} in {file}");
        }
    }
}

#[test]
fn a_ferrum_theme_is_taken_as_it_is() {
    let theme = one(FILES[0].0, FILES[0].1);
    let text = store::to_toml_string(&theme, &THEME_SCHEMA).unwrap();
    assert_eq!(one("mine.toml", &text), theme);
}

#[test]
fn unusable_files_say_why() {
    let import = |file: &str, text: &str| import_themes(file, text.as_bytes()).unwrap_err();
    assert_eq!(import("theme.txt", ""), ThemeImportError::Unsupported);
    assert_eq!(import("theme", ""), ThemeImportError::Unsupported);
    assert_eq!(import("a.toml", "[colors"), ThemeImportError::Syntax);
    for (file, text) in [("a.toml", ""), ("a.conf", "foreground #fff")] {
        assert_eq!(import(file, text), ThemeImportError::MissingColors, "{file}");
    }
    let light = FILES[1].1.replace("#14181c", "#ffffff");
    assert_eq!(import("kitty.conf", &light), ThemeImportError::Light);
    let big = " ".repeat(MAX_THEME_BYTES + 1);
    assert_eq!(import("a.toml", &big), ThemeImportError::TooLarge);
}

proptest! {
    #[test]
    fn no_file_panics(file in 0..FILES.len(), cut in any::<prop::sample::Index>(), junk in ".{0,40}") {
        let (name, text) = FILES[file];
        let at = text.floor_char_boundary(cut.index(text.len()));
        let broken = format!("{}{junk}{}", &text[..at], &text[at..]);
        let _any = import_themes(name, broken.as_bytes());
        let _cut = import_themes(name, &text.as_bytes()[..at]);
        let _junk = import_themes(name, junk.as_bytes());
    }
}

/// `docs/00` §5: dark themes only. A theme of Ferrum's own format says so, or shows it.
#[test]
fn a_light_theme_of_the_own_format_is_refused_as_light() {
    let theme = one(FILES[0].0, FILES[0].1);
    let own = store::to_toml_string(&theme, &THEME_SCHEMA).unwrap();
    assert_eq!(one("own.toml", &own), theme);
    let marked = own.replace("\"dark\"", "\"light\"");
    let mut white = theme;
    white.colors.background = hex("#ffffff");
    let white = store::to_toml_string(&white, &THEME_SCHEMA).unwrap();
    for text in [marked, white] {
        let refused = import_themes("own.toml", text.as_bytes());
        assert_eq!(refused, Err(ThemeImportError::Light), "{text}");
    }
}
