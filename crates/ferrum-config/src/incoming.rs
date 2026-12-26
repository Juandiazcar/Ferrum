//! The configuration files of an import (`FR-DATA-003`, `FR-DATA-004`): each is migrated to the
//! current schema and checked before anything is replaced, and merged with the file here.
//!
//! *Merge* adds what is missing here and keeps what both have: a key set here stays, and lists
//! of named items (profiles by `name`, bindings by `action`) gain the items not here. Unknown
//! keys are kept (`docs/02` §8).

use std::collections::HashSet;
use std::path::Path;

use serde::de::DeserializeOwned;
use toml::{Table, Value};

use crate::decode::decode;
use crate::error::ConfigError;
use crate::keybindings::{Binding, KEYBINDINGS_SCHEMA, Keybindings};
use crate::schema::{Schema, VERSION_KEY};
use crate::settings::{SETTINGS_SCHEMA, Settings};

/// Keys that name an item of a list.
const ITEM_KEYS: [&str; 2] = ["name", "action"];

/// The `settings.toml` to store for the archive's file `archive`: itself at the current version,
/// merged into `here` (the file of this computer) when given. A directory that is not an absolute
/// path on this system (`C:\clips` on Linux) is left out: it would name a place below the current
/// directory.
///
/// # Errors
/// The [`ConfigError`] of either file, or of the merged one.
pub fn incoming_settings(archive: &str, here: Option<&str>) -> Result<String, ConfigError> {
    let mut archive = checked::<Settings>(archive, &SETTINGS_SCHEMA)?;
    if let Some(terminal) = archive.get_mut("terminal").and_then(Value::as_table_mut) {
        drop_foreign(terminal, "clips_dir");
    }
    let profiles = archive.get_mut("shells").and_then(|shells| shells.get_mut("profiles"));
    for profile in profiles.and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(profile) = profile.as_table_mut() {
            drop_foreign(profile, "cwd");
        }
    }
    store_text::<Settings>(archive, here, &SETTINGS_SCHEMA)
}

/// [`incoming_settings`] for `keybindings.toml`. A merge adds a binding whose action has none
/// here only when `is_free` allows its chord (`docs/09` §8: two actions on one chord conflict);
/// also returns how many it left out for that.
///
/// # Errors
/// As [`incoming_settings`].
pub fn incoming_keybindings(
    archive: &str,
    here: Option<&str>,
    mut is_free: impl FnMut(&Binding) -> bool,
) -> Result<(String, u32), ConfigError> {
    let mut archive = checked::<Keybindings>(archive, &KEYBINDINGS_SCHEMA)?;
    let mut skipped: u32 = 0;
    if let Some(here) = here {
        let ours = checked::<Keybindings>(here, &KEYBINDINGS_SCHEMA)?;
        let ours: Keybindings = valid(&ours)?;
        let mut known: HashSet<_> = ours.bindings.into_iter().map(|b| b.action).collect();
        if let Some(items) = archive.get_mut("bindings").and_then(Value::as_array_mut) {
            // The last binding of an action counts, in both files.
            items.reverse();
            items.retain(|item| {
                let binding = item.as_table().cloned().map(decode::<Binding>);
                let Some(Ok(binding)) = binding else { return false };
                if !known.insert(binding.action.clone()) {
                    return false; // what is here stays
                }
                let is_added = is_free(&binding);
                skipped = skipped.saturating_add(u32::from(!is_added));
                is_added
            });
            items.reverse();
        }
    }
    let text = store_text::<Keybindings>(archive, here, &KEYBINDINGS_SCHEMA)?;
    Ok((text, skipped))
}

fn drop_foreign(table: &mut Table, key: &str) {
    if table.get(key).and_then(Value::as_str).is_some_and(|dir| !Path::new(dir).is_absolute()) {
        table.remove(key);
    }
}

/// `text` as a table at the current version, valid as a `T`.
fn checked<T: DeserializeOwned>(text: &str, schema: &Schema) -> Result<Table, ConfigError> {
    let table = schema.migrate(text.parse()?)?.table;
    let _value: T = valid(&table)?;
    Ok(table)
}

fn valid<T: DeserializeOwned>(table: &Table) -> Result<T, ConfigError> {
    decode(table.clone())
}

fn store_text<T: DeserializeOwned>(
    archive: Table,
    here: Option<&str>,
    schema: &Schema,
) -> Result<String, ConfigError> {
    let merged = match here {
        Some(here) => {
            let mut merged = checked::<T>(here, schema)?;
            add_missing(&mut merged, archive);
            let _value: T = valid(&merged)?;
            merged
        }
        None => archive,
    };
    debug_assert!(!merged.contains_key(VERSION_KEY), "the migration takes the version out");
    Ok(toml::to_string_pretty(&schema.stamp(merged))?)
}

/// Adds to `here` what only `archive` has. Recursion is bounded by the TOML parser's own
/// nesting limit.
fn add_missing(here: &mut Table, archive: Table) {
    for (key, theirs) in archive {
        match (here.get_mut(&key), theirs) {
            (None, theirs) => {
                here.insert(key, theirs);
            }
            (Some(Value::Table(ours)), Value::Table(theirs)) => add_missing(ours, theirs),
            (Some(Value::Array(ours)), Value::Array(theirs)) => add_items(ours, theirs),
            _ => {}
        }
    }
}

/// Adds the named items of `theirs` that `ours` lacks; a list of plain values stays as it is.
fn add_items(ours: &mut Vec<Value>, theirs: Vec<Value>) {
    for item in theirs {
        let Some((key, name)) = item_name(&item) else { continue };
        if !ours.iter().any(|known| known.get(key).and_then(Value::as_str) == Some(name)) {
            ours.push(item);
        }
    }
}

fn item_name(item: &Value) -> Option<(&'static str, &str)> {
    ITEM_KEYS.into_iter().find_map(|key| Some((key, item.get(key)?.as_str()?)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keybindings::Chord;
    use crate::store::parse;

    const HERE: &str = "schema_version = 1\n[appearance]\nfont_size = 15.0\n\
        [[shells.profiles]]\nname = \"zsh\"\ncommand = \"/bin/zsh\"\n";
    const ARCHIVE: &str = "schema_version = 1\nfuture_key = 1\n\
        [appearance]\nfont_size = 20.0\nui_scale = 150\n\
        [[shells.profiles]]\nname = \"zsh\"\ncommand = \"/other/zsh\"\n\
        [[shells.profiles]]\nname = \"fish\"\ncommand = \"fish\"\n";

    fn settings(text: &str) -> Settings {
        parse(text, &SETTINGS_SCHEMA).unwrap().0
    }

    #[test]
    fn a_merge_adds_what_is_missing_and_keeps_what_is_here() {
        let text = incoming_settings(ARCHIVE, Some(HERE)).unwrap();
        let merged = settings(&text);
        assert!((merged.appearance.font_size.get() - 15.0).abs() < f32::EPSILON, "ours stays");
        let expected = settings(ARCHIVE).appearance.ui_scale;
        assert_eq!(merged.appearance.ui_scale, expected, "theirs is added");
        let commands: Vec<&str> =
            merged.shells.profiles.iter().map(|profile| profile.command.as_str()).collect();
        assert_eq!(commands, ["/bin/zsh", "fish"]);
        assert!(text.contains("future_key"), "unknown keys are kept");
    }

    #[test]
    fn a_replace_takes_the_archives_file_migrated() {
        assert_eq!(settings(&incoming_settings(ARCHIVE, None).unwrap()), settings(ARCHIVE));
        let v0 = include_str!("../../../fixtures/config/v0/settings.toml");
        let migrated = incoming_settings(v0, None).unwrap();
        assert_eq!(settings(&migrated), settings(v0));
        assert!(migrated.contains("schema_version = 1"));
    }

    #[test]
    fn a_directory_of_another_system_is_left_out() {
        let foreign = if cfg!(windows) { "/home/a/clips" } else { r"C:\\clips" };
        let text = format!(
            "schema_version = 1\n[terminal]\nclips_dir = \"{foreign}\"\n\
             [[shells.profiles]]\nname = \"p\"\ncommand = \"c\"\ncwd = \"{foreign}\"\n"
        );
        let read = settings(&incoming_settings(&text, None).unwrap());
        assert_eq!(read.terminal.clips_dir, None);
        assert_eq!(read.shells.profiles[0].cwd, None);
    }

    #[test]
    fn a_file_that_is_newer_or_broken_is_refused() {
        let newer = incoming_settings("schema_version = 99", None);
        assert!(matches!(newer, Err(ConfigError::TooNew { .. })));
        assert!(incoming_settings("[appearance]\nfont_size = \"big\"", None).is_err());
        assert!(incoming_settings(ARCHIVE, Some("not toml =")).is_err());
    }

    #[test]
    fn a_file_that_would_not_load_is_refused() {
        // A structure written as an array of its fields: `toml` itself takes it.
        let list = "schema_version = 1\nupdates = []\n";
        assert!(parse::<Settings>(list, &SETTINGS_SCHEMA).is_err());
        assert!(incoming_settings(list, None).is_err());
        let ours = "schema_version = 1\n[[bindings]]\naction = \"copy\"\nkeys = \"Ctrl+C\"\n";
        let list = "schema_version = 1\nbindings = [[\"new_tab\", \"Ctrl+T\"]]\n";
        assert!(parse::<Keybindings>(list, &KEYBINDINGS_SCHEMA).is_err());
        assert!(incoming_keybindings(list, None, |_| true).is_err());
        assert!(incoming_keybindings(list, Some(ours), |_| true).is_err());
    }

    #[test]
    fn bindings_merge_by_action() {
        let ours = "schema_version = 1\n[[bindings]]\naction = \"copy\"\nkeys = \"Ctrl+C\"\n";
        let theirs = "schema_version = 1\n[[bindings]]\naction = \"copy\"\nkeys = \"Alt+C\"\n\
            [[bindings]]\naction = \"paste\"\nkeys = \"Alt+V\"\n";
        let (text, skipped) = incoming_keybindings(theirs, Some(ours), |_| true).unwrap();
        assert_eq!(skipped, 0);
        let merged: Keybindings = parse(&text, &KEYBINDINGS_SCHEMA).unwrap().0;
        let keys: Vec<String> = merged
            .bindings
            .iter()
            .filter_map(|b| b.keys.as_ref().map(ToString::to_string))
            .collect();
        assert_eq!(keys, ["Ctrl+C", "Alt+V"]);
    }

    #[test]
    fn a_binding_whose_chord_is_taken_is_left_out_of_a_merge_only() {
        let ours = "schema_version = 1\n[[bindings]]\naction = \"copy\"\nkeys = \"Ctrl+C\"\n";
        let theirs = "schema_version = 1\n[[bindings]]\naction = \"copy\"\nkeys = \"Alt+C\"\n\
            [[bindings]]\naction = \"cut\"\nkeys = \"Ctrl+C\"\n\
            [[bindings]]\naction = \"paste\"\nkeys = \"Alt+P\"\n\
            [[bindings]]\naction = \"paste\"\nkeys = \"Alt+V\"\n";
        let taken = Chord::parse("Ctrl+C");
        let is_free = |binding: &Binding| binding.keys != taken;
        let read = |text: &str| parse::<Keybindings>(text, &KEYBINDINGS_SCHEMA).unwrap().0.bindings;
        let (text, skipped) = incoming_keybindings(theirs, Some(ours), is_free).unwrap();
        let merged: Vec<String> = read(&text)
            .iter()
            .map(|b| format!("{} {}", b.action.as_str(), b.keys.as_ref().unwrap()))
            .collect();
        assert_eq!((merged, skipped), (vec!["copy Ctrl+C".to_owned(), "paste Alt+V".into()], 1));
        let (text, skipped) = incoming_keybindings(theirs, None, is_free).unwrap();
        assert_eq!((read(&text), skipped), (read(theirs), 0), "a replace takes the file as it is");
    }
}
