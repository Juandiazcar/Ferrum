//! Fuzz target for the theme importers (`FR-UI-008`): the first byte picks the format, the rest is
//! the file. A hostile file must give an error or themes that save and load back, never a panic.

#![no_main]

use ferrum_config::{THEME_EXTENSIONS, THEME_SCHEMA, Theme, import_themes, store};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((format, file)) = data.split_first() else { return };
    let extension = THEME_EXTENSIONS[usize::from(*format) % THEME_EXTENSIONS.len()];
    let Ok(themes) = import_themes(&format!("fuzz.{extension}"), file) else { return };
    for theme in themes {
        let saved = store::to_toml_string(&theme, &THEME_SCHEMA).unwrap();
        assert_eq!(store::parse::<Theme>(&saved, &THEME_SCHEMA).unwrap().0, theme);
    }
});
