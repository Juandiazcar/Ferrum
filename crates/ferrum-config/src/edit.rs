//! Changing one setting or shortcut at a time (`FR-UI-007`, `docs/09` §8 "changes apply live").
//!
//! A setting is named by its place in the file (`"appearance.font_size"`), a shell profile by
//! what it was. A [`Change`] is checked by the model itself, in memory ([`Settings::changed`])
//! and again when the file is patched ([`patch_settings`]). The patch touches only the keys it
//! names, so unknown keys (`docs/02` §8) and what another process wrote meanwhile stay. A change
//! made to a value that is another one in the file by now is refused
//! ([`ConfigError::Changed`]), never applied to whatever is there. Reading, comparing and writing
//! are one step for every writer: they hold [`lock_config`], as an import does.

use std::fs::File;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde::de::DeserializeOwned;
use toml::{Table, Value};

use crate::decode::decode;
use crate::encode::encode;
use crate::error::ConfigError;
use crate::keybindings::{ActionName, Binding, Chord, KEYBINDINGS_SCHEMA, Keybindings};
use crate::schema::Schema;
use crate::settings::{Profile, SETTINGS_SCHEMA, Settings};
use crate::{store, swap};

mod path;

/// The part of an import ([`swap::Swap`]) that is the configuration directory's.
pub const CONFIG_PART: &str = "config";
/// How long a writer goes on trying while another one has the files, which takes milliseconds:
/// past it the user is told that the change was not stored.
pub const CONFIG_WAIT: Duration = Duration::from_millis(500);

/// The list of `keybindings.toml`.
const BINDINGS: &str = "bindings";

/// The value of one setting, whatever its type in the model.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingValue {
    /// On or off.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A number with decimals.
    Float(f64),
    /// A text, or the name of a choice.
    Text(String),
    /// A list of texts.
    List(Vec<String>),
    /// Named texts (environment variables).
    Map(Vec<(String, String)>),
}

/// A change of the settings. Keys have dots between their names; a value of `None` takes the
/// setting out of the file: back to its default.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// `key` becomes `value`, whatever it was.
    Set {
        /// The setting.
        key: String,
        /// What it becomes.
        value: Option<SettingValue>,
    },
    /// `key` becomes `value` if it still is `was`: for lists, of which others may have changed
    /// another part.
    Replace {
        /// The setting.
        key: String,
        /// What it was.
        was: Option<SettingValue>,
        /// What it becomes.
        value: Option<SettingValue>,
    },
    /// A new shell profile after the others, if no other has its name.
    AddProfile(Box<Profile>),
    /// The setting `key` of the profile that is `was` becomes `value`.
    EditProfile {
        /// The whole profile as it was.
        was: Box<Profile>,
        /// The setting inside the profile.
        key: String,
        /// What it becomes.
        value: Option<SettingValue>,
    },
    /// The profile that is this one goes.
    RemoveProfile(Box<Profile>),
}

impl Change {
    /// Sets `key` to `value`.
    pub fn set(key: impl Into<String>, value: SettingValue) -> Self {
        Self::Set { key: key.into(), value: Some(value) }
    }

    /// Takes `key` out.
    pub fn reset(key: impl Into<String>) -> Self {
        Self::Set { key: key.into(), value: None }
    }
}

/// What a shortcut becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rebind {
    /// The default of `docs/09` §7.
    Default,
    /// No shortcut.
    Unbound,
    /// This chord.
    To(Chord),
}

/// The settings as named values, for a page that shows them.
#[derive(Debug, Clone, PartialEq)]
pub struct Values(Table);

impl Values {
    /// The values of `settings`.
    ///
    /// # Errors
    /// [`ConfigError::Serialize`]; never for a model this crate built.
    pub fn of(settings: &Settings) -> Result<Self, ConfigError> {
        Ok(Self(encode(settings)?))
    }

    /// The value at `key`; `None` for an optional setting that is not set and for a section.
    pub fn get(&self, key: &str) -> Option<SettingValue> {
        path::get(&self.0, key).and_then(value_of)
    }
}

impl Settings {
    /// These settings with `changes` applied.
    ///
    /// # Errors
    /// [`ConfigError::Invalid`] when a value is out of its bounds or a key names nothing,
    /// [`ConfigError::Changed`] when what it changes is another value here.
    pub fn changed(&self, changes: &[Change]) -> Result<Self, ConfigError> {
        let mut table = encode(self)?;
        apply(&mut table, changes)?;
        typed(&table)
    }
}

impl Keybindings {
    /// These shortcuts with `changes` applied, in order.
    ///
    /// # Errors
    /// [`ConfigError::Serialize`]; never for a model this crate built.
    pub fn changed(&self, changes: &[(ActionName, Rebind)]) -> Result<Self, ConfigError> {
        let mut table = encode(self)?;
        rebind(&mut table, changes)?;
        typed(&table)
    }
}

/// Takes the lock of whoever changes the files of the directory `config`, which is made if it is
/// missing: another Ferrum, or an import. Dropping the file releases it.
///
/// # Errors
/// [`ConfigError::Io`]: of the lock file, or `WouldBlock` ([`ConfigError::is_busy`]) at once when
/// it is held: who may wait tries again, up to [`CONFIG_WAIT`].
pub fn lock_config(config: &Path) -> Result<File, ConfigError> {
    let failed = |error| ConfigError::io(config, error);
    std::fs::create_dir_all(config).map_err(failed)?;
    let lock = swap::lock(config, CONFIG_PART, Duration::ZERO).map_err(failed)?;
    lock.ok_or_else(|| failed(io::ErrorKind::WouldBlock.into()))
}

/// Applies `changes` to the settings file `path` and returns the settings it now holds. The file
/// is replaced only when the result is valid.
///
/// # Errors
/// Those of [`store::parse`] for the file as it is (a file that does not parse is left alone),
/// [`ConfigError::Invalid`] for a change the model refuses, [`ConfigError::Changed`] when the
/// file holds another value than the one changed, or the write's.
pub fn patch_settings(path: &Path, changes: &[Change]) -> Result<Settings, ConfigError> {
    patch(path, &SETTINGS_SCHEMA, |table| apply(table, changes))
}

/// [`patch_settings`] for a `keybindings.toml` that holds `was`: which keys are free depends on
/// all of them.
///
/// # Errors
/// As [`patch_settings`].
pub fn patch_keybindings(
    path: &Path,
    was: &Keybindings,
    changes: &[(ActionName, Rebind)],
) -> Result<Keybindings, ConfigError> {
    patch(path, &KEYBINDINGS_SCHEMA, |table| {
        expect_keybindings(table, was)?;
        rebind(table, changes)
    })
}

/// Puts `new` in the place of the shortcuts `was` of the file `path`; the rest of the file stays.
///
/// # Errors
/// As [`patch_settings`].
pub fn replace_keybindings(
    path: &Path,
    was: &Keybindings,
    new: &Keybindings,
) -> Result<Keybindings, ConfigError> {
    patch(path, &KEYBINDINGS_SCHEMA, |table| {
        expect_keybindings(table, was)?;
        let bindings = new.bindings.iter().map(|binding| encode(binding).map(Value::Table));
        table.insert(BINDINGS.to_owned(), Value::Array(bindings.collect::<Result<_, _>>()?));
        Ok(())
    })
}

fn expect_keybindings(table: &Table, was: &Keybindings) -> Result<(), ConfigError> {
    let now: Keybindings = typed(table)?;
    if now == *was { Ok(()) } else { Err(ConfigError::Changed) }
}

fn patch<T: DeserializeOwned>(
    path: &Path,
    schema: &Schema,
    change: impl FnOnce(&mut Table) -> Result<(), ConfigError>,
) -> Result<T, ConfigError> {
    let _lock = lock_config(path.parent().unwrap_or(Path::new("")))?;
    let table = store::read_capped(path)?.map_or_else(|| Ok(Table::new()), |text| text.parse())?;
    let is_new = table.is_empty();
    // A new file is at the current version, not at the synthetic version 0.
    let mut table = if is_new { table } else { schema.migrate(table)?.table };
    change(&mut table)?;
    let value = typed(&table)?;
    let text = toml::to_string_pretty(&schema.stamp(table))?;
    store::write_atomic(path, text.as_bytes())?;
    Ok(value)
}

fn typed<T: DeserializeOwned>(table: &Table) -> Result<T, ConfigError> {
    decode(table.clone())
}

fn apply(table: &mut Table, changes: &[Change]) -> Result<(), ConfigError> {
    for change in changes {
        match change {
            Change::Set { key, value } => put(table, key, value.as_ref())?,
            Change::Replace { key, was, value } => {
                if Values::of(&typed(table)?)?.get(key) != *was {
                    return Err(ConfigError::Changed);
                }
                put(table, key, value.as_ref())?;
            }
            Change::AddProfile(new) => {
                let now: Settings = typed(table)?;
                if now.shells.profiles.iter().any(|profile| profile.name == new.name) {
                    return Err(ConfigError::Changed);
                }
                profiles(table)?.push(Value::Table(encode(new)?));
            }
            Change::EditProfile { was, key, value } => {
                let index = profile_at(table, was)?;
                let profile = profiles(table)?.get_mut(index).and_then(Value::as_table_mut);
                put(profile.ok_or(ConfigError::Changed)?, key, value.as_ref())?;
            }
            Change::RemoveProfile(was) => {
                let index = profile_at(table, was)?;
                profiles(table)?.remove(index); // INVARIANT: `profile_at` found it there
            }
        }
    }
    Ok(())
}

fn put(table: &mut Table, key: &str, value: Option<&SettingValue>) -> Result<(), ConfigError> {
    let done = match value {
        Some(value) => path::set(table, key, toml_of(value)),
        None => path::remove(table, key),
    };
    done.ok_or_else(|| ConfigError::Invalid(format!("{key} is not a setting")))
}

/// The list of the shell profiles, made when it is missing.
fn profiles(table: &mut Table) -> Result<&mut Vec<Value>, ConfigError> {
    let shells = table.entry("shells").or_insert_with(|| Value::Table(Table::new()));
    let shells = shells.as_table_mut();
    let list = shells
        .map(|shells| shells.entry("profiles").or_insert_with(|| Value::Array(Vec::new())))
        .and_then(Value::as_array_mut);
    list.ok_or_else(|| ConfigError::Invalid("shells.profiles is not a list".to_owned()))
}

/// Where the profile `was` is now.
fn profile_at(table: &Table, was: &Profile) -> Result<usize, ConfigError> {
    let now: Settings = typed(table)?;
    now.shells.profiles.iter().position(|profile| profile == was).ok_or(ConfigError::Changed)
}

/// Replaces every entry of each action (the last one counted anyway).
fn rebind(table: &mut Table, changes: &[(ActionName, Rebind)]) -> Result<(), ConfigError> {
    let list = table.entry(BINDINGS).or_insert_with(|| Value::Array(Vec::new()));
    let not_a_list = || ConfigError::Invalid("bindings is not a list".to_owned());
    let list = list.as_array_mut().ok_or_else(not_a_list)?;
    for (action, to) in changes {
        list.retain(|item| item.get("action").and_then(Value::as_str) != Some(action.as_str()));
        let keys = match to {
            Rebind::Default => continue,
            Rebind::Unbound => None,
            Rebind::To(chord) => Some(chord.clone()),
        };
        list.push(Value::Table(encode(&Binding::new(action.clone(), keys))?));
    }
    Ok(())
}

fn toml_of(value: &SettingValue) -> Value {
    match value {
        SettingValue::Bool(value) => Value::Boolean(*value),
        SettingValue::Int(value) => Value::Integer(*value),
        SettingValue::Float(value) => Value::Float(*value),
        SettingValue::Text(value) => Value::String(value.clone()),
        SettingValue::List(items) => {
            Value::Array(items.iter().cloned().map(Value::String).collect())
        }
        SettingValue::Map(items) => {
            let mut table = Table::new(); // not collected, which compiles a sort for the entries
            table.extend(items.iter().map(|(name, text)| (name.clone(), text.clone().into())));
            Value::Table(table)
        }
    }
}

fn value_of(value: &Value) -> Option<SettingValue> {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    Some(match value {
        Value::Boolean(value) => SettingValue::Bool(*value),
        Value::Integer(value) => SettingValue::Int(*value),
        Value::Float(value) => SettingValue::Float(shortest(*value)),
        Value::String(value) => SettingValue::Text(value.clone()),
        Value::Array(items) => SettingValue::List(items.iter().map(text).collect::<Option<_>>()?),
        Value::Table(items) => SettingValue::Map(
            items
                .iter()
                .map(|(name, value)| Some((name.clone(), text(value)?)))
                .collect::<Option<_>>()?,
        ),
        Value::Datetime(_) => return None,
    })
}

/// A 32-bit value widened by the serializer, as the number the user wrote: 1.1, not
/// 1.100000023841858.
#[allow(clippy::cast_possible_truncation, reason = "the model's decimals are all f32")]
fn shortest(value: f64) -> f64 {
    (value as f32).to_string().parse().unwrap_or(value)
}

#[cfg(test)]
mod tests;
