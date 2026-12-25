//! `ferrum-config`: settings model, `TOML` persistence, schema versions, migrations and the
//! export/import archive (`docs/02` §8).
//!
//! # Model
//!
//! - [`Settings`] is the typed model of `settings.toml`; every field has a default and range
//!   checks run while deserializing. [`Keybindings`] (`keybindings.toml`) and [`Theme`]
//!   (`themes/*.toml`) are the other config files, each with its own schema.
//! - [`Schema`] versions a file kind. Files carry a top-level `schema_version`; old files are
//!   migrated in memory by pure [`Migration`] steps over the `TOML` table before the typed value is
//!   built ([`SETTINGS_SCHEMA`] goes from the synthetic version 0 to version 1).
//! - [`store`] loads (capped at [`store::MAX_FILE_BYTES`], unknown keys ignored, corrupt files
//!   set aside as `*.bad-<timestamp>`) and saves atomically (temporary file, `fsync`, rename).
//! - [`patch_settings`] and [`patch_keybindings`] change single keys of a file; [`Values`] reads
//!   the settings by key, for the settings pages.
//!
//! - [`archive`] exports the config and data directories (and optionally scrollback) as one
//!   `.ferrum` file (`tar` + `zstd`) and imports such a file into a staging directory with path,
//!   entry-type and size checks; [`incoming_settings`] merges an imported file with the one here, and
//!   [`swap`] puts the imported files in place, all or nothing, keeping a backup.
//!
//! Paths are always arguments: the per-user directories come from `ferrum-platform` and are
//! wired by the composition roots.
//!
//! Allowed internal dependencies: none (foundation).
//! Must never depend on: any other ferrum crate, OS-specific code.

#![forbid(unsafe_code)]

pub mod archive;
mod contrast;
mod decode;
mod edit;
mod encode;
mod error;
mod fields;
mod incoming;
mod keybindings;
mod schema;
mod settings;
pub mod store;
pub mod swap;
mod theme;
mod value;
mod window_state;

pub use contrast::{contrast, readable};
pub use edit::{
    CONFIG_PART, CONFIG_WAIT, Change, Rebind, SettingValue, Values, lock_config, patch_keybindings,
    patch_settings, replace_keybindings,
};
pub use error::{ArchiveError, ConfigError};
pub use incoming::{incoming_keybindings, incoming_settings};
pub use keybindings::{
    ActionName, Binding, Chord, KEYBINDINGS_FILE, KEYBINDINGS_SCHEMA, Keybindings,
};
pub use schema::{Migrated, Migration, Schema, VERSION_KEY};
pub use settings::*;
pub use store::{Loaded, Source};
pub use theme::{
    ANSI_COLORS, MAX_THEME_BYTES, MAX_THEMES_PER_FILE, MAX_USER_THEMES, THEME_EXTENSIONS,
    THEME_SCHEMA, THEMES_DIR, TerminalColors, Theme, ThemeFonts, ThemeImportError, ThemeMeta,
    UiColors, Variant, add_user_theme, import_themes, user_themes,
};
pub use value::Rgb;
pub use window_state::{
    WINDOW_STATE_FILE, WINDOW_STATE_SCHEMA, WindowHeight, WindowState, WindowWidth,
};
