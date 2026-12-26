//! The bodies of the fuzz targets `load` and `theme`, shared with `tests/fuzz_seeds.rs`: a corrupt
//! or hostile file gives an error, never a panic, and what loads saves and loads back unchanged.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    dead_code,
    reason = "test support: a failure is a finding; each fuzz target uses one body"
)]

use ferrum_config::{
    SETTINGS_SCHEMA, Settings, THEME_EXTENSIONS, THEME_SCHEMA, Theme, import_themes, store,
};

/// Arbitrary bytes as `settings.toml` (`docs/08` §2: `config::load`): parsing, migration and
/// validation.
pub(crate) fn load(input: &[u8]) {
    let Ok(text) = std::str::from_utf8(input) else { return };
    let Ok((settings, _from)) = store::parse::<Settings>(text, &SETTINGS_SCHEMA) else { return };
    let saved = store::to_toml_string(&settings, &SETTINGS_SCHEMA).unwrap();
    let (reloaded, from) = store::parse::<Settings>(&saved, &SETTINGS_SCHEMA).unwrap();
    assert_eq!(from, SETTINGS_SCHEMA.current);
    assert_eq!(reloaded, settings);
}

/// The theme importers (`FR-UI-008`): the first byte picks the format, the rest is the file.
pub(crate) fn theme(input: &[u8]) {
    let Some((format, file)) = input.split_first() else { return };
    let extension = THEME_EXTENSIONS[usize::from(*format) % THEME_EXTENSIONS.len()];
    let Ok(themes) = import_themes(&format!("fuzz.{extension}"), file) else { return };
    for theme in themes {
        let saved = store::to_toml_string(&theme, &THEME_SCHEMA).unwrap();
        assert_eq!(store::parse::<Theme>(&saved, &THEME_SCHEMA).unwrap().0, theme);
    }
}
