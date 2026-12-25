//! Alacritty: `[colors.primary]`, `[colors.normal]`, … in `TOML` (0.13 and later) or the same
//! names in `YAML` (before 0.13).

use toml::{Table, Value};

use super::yaml::Yaml;
use super::{Named, ThemeImportError, color};
use crate::value::Rgb;

/// The 8 color names, in ANSI order.
const NAMES: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];

pub(super) fn from_toml(text: &str) -> Result<Named, ThemeImportError> {
    let table: Table = text.parse().map_err(|_| ThemeImportError::Syntax)?;
    let colors = table.get("colors").and_then(Value::as_table);
    Ok(named(|group, name| colors?.get(group)?.get(name)?.as_str().and_then(color)))
}

pub(super) fn from_yaml(yaml: &Yaml<'_>) -> Named {
    named(|group, name| yaml.get(&["colors", group, name]).and_then(color))
}

/// A value such as `CellBackground` is no color: the cursor and the selection then follow the
/// cell, which is what a theme without them gets.
fn named(get: impl Fn(&str, &str) -> Option<Rgb>) -> Named {
    let mut out = Named::default();
    let found = &mut out.found;
    found.foreground = get("primary", "foreground");
    found.background = get("primary", "background");
    found.bright_foreground = get("primary", "bright_foreground");
    found.cursor = get("cursor", "cursor");
    found.cursor_text = get("cursor", "text");
    found.selection_bg = get("selection", "background");
    found.selection_fg = get("selection", "text");
    let groups = ["normal", "bright"].into_iter().flat_map(|g| NAMES.map(|name| (g, name)));
    for (slot, (group, name)) in found.ansi.iter_mut().zip(groups) {
        *slot = get(group, name);
    }
    out
}
