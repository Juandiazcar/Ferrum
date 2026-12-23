//! The IPC thread's chores of the settings (WP-13, `docs/05` §5: files are read and written off
//! the main thread): storing changes, listing the themes, and importing and exporting themes and
//! shortcuts. The main thread applied a change before it asks to store it; every chore that
//! writes answers with what the files hold then, which is what goes on being in force.

use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use ferrum_config::{
    ActionName, Change, ConfigError, KEYBINDINGS_FILE, KEYBINDINGS_SCHEMA, Keybindings,
    MAX_THEME_BYTES, Rebind, SETTINGS_FILE, SETTINGS_SCHEMA, Settings, THEMES_DIR, Theme, store,
};
use ferrum_ui::edit::settings::{SettingsNews, ThemeChoice};
use ferrum_ui::layout::Platform;
use ferrum_ui::{builtin_theme, builtin_themes, without_conflicts};

/// A chore of the settings.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SettingsChore {
    /// Store changed settings.
    Change(Vec<Change>),
    /// Store changes of these shortcuts.
    Rebind(Keybindings, Vec<(ActionName, Rebind)>),
    /// Store the default of every one of these shortcuts.
    ResetKeys(Keybindings),
    /// List the themes.
    Themes,
    /// Read the settings and shortcuts again (an import replaced the files).
    Reload,
    /// Find the user's theme of this name.
    FindTheme(String),
    /// Import the themes of a file.
    ImportTheme(PathBuf),
    /// Replace these shortcuts by those of a file.
    ImportKeys(Keybindings, PathBuf),
    /// Write these shortcuts into a folder.
    ExportKeys(PathBuf, Keybindings),
}

impl SettingsChore {
    /// Whether it answers with [`SettingsAnswer::Files`].
    pub(crate) fn has_files(&self) -> bool {
        matches!(
            self,
            Self::Change(_)
                | Self::Rebind(..)
                | Self::ResetKeys(_)
                | Self::ImportKeys(..)
                | Self::Reload
        )
    }
}

/// What the files hold; `None` for one that cannot be read, or that the chore left alone.
#[derive(Debug, Default)]
pub(crate) struct Files {
    pub(crate) settings: Option<Settings>,
    pub(crate) keys: Option<Keybindings>,
}

/// What came of a chore.
#[derive(Debug)]
pub(crate) enum SettingsAnswer {
    /// Something to tell the open settings.
    News(SettingsNews),
    /// The files as they are now.
    Files(Box<Files>),
    /// The theme looked for.
    Theme(Box<Theme>),
}

impl From<SettingsNews> for SettingsAnswer {
    fn from(news: SettingsNews) -> Self {
        Self::News(news)
    }
}

/// Does `chore` on the files of the directory `config`.
pub(crate) fn run(config: &Path, chore: SettingsChore) -> Vec<SettingsAnswer> {
    let keys = config.join(KEYBINDINGS_FILE);
    match chore {
        SettingsChore::Change(changes) => {
            let stored = ferrum_config::patch_settings(&config.join(SETTINGS_FILE), &changes);
            answers(config, stored.map(|settings| Files { settings: Some(settings), keys: None }))
        }
        SettingsChore::Rebind(was, changes) => {
            keys_answers(config, ferrum_config::patch_keybindings(&keys, &was, &changes))
        }
        SettingsChore::ResetKeys(was) => {
            let none = Keybindings::default();
            keys_answers(config, ferrum_config::replace_keybindings(&keys, &was, &none))
        }
        SettingsChore::Themes => vec![themes(config).into()],
        SettingsChore::Reload => vec![SettingsAnswer::Files(Box::new(on_disk(config)))],
        SettingsChore::FindTheme(name) => {
            let mut themes = ferrum_config::user_themes(&config.join(THEMES_DIR)).into_iter();
            let theme = themes.find(|theme| theme.meta.name == name);
            theme.map(|theme| SettingsAnswer::Theme(Box::new(theme))).into_iter().collect()
        }
        SettingsChore::ImportTheme(file) => import_theme(config, &file),
        SettingsChore::ImportKeys(was, file) => import_keys(config, &was, &file),
        SettingsChore::ExportKeys(folder, bindings) => {
            vec![export_keys(&folder, &bindings).into()]
        }
    }
}

/// The answers of a chore that wrote: the stored files, or the reason and the files as they are.
fn answers(config: &Path, stored: Result<Files, ConfigError>) -> Vec<SettingsAnswer> {
    let error = match stored {
        Ok(files) => return vec![SettingsAnswer::Files(Box::new(files))],
        Err(error) => error,
    };
    tracing::warn!(kind = error.kind(), "a changed setting could not be stored");
    let news = match error {
        ConfigError::Changed => SettingsNews::ChangedElsewhere,
        _ => SettingsNews::NotSaved,
    };
    vec![SettingsAnswer::Files(Box::new(on_disk(config))), news.into()]
}

fn keys_answers(config: &Path, stored: Result<Keybindings, ConfigError>) -> Vec<SettingsAnswer> {
    answers(config, stored.map(|keys| Files { settings: None, keys: Some(keys) }))
}

/// The files as they are; one that cannot be used is left alone (the next start sets it aside).
fn on_disk(config: &Path) -> Files {
    let settings = store::load(&config.join(SETTINGS_FILE), &SETTINGS_SCHEMA).ok();
    let keys = store::load(&config.join(KEYBINDINGS_FILE), &KEYBINDINGS_SCHEMA).ok();
    Files { settings: settings.map(|file| file.value), keys: keys.map(|file| file.value) }
}

fn themes(config: &Path) -> SettingsNews {
    let builtin = builtin_themes();
    let mut user = ferrum_config::user_themes(&config.join(THEMES_DIR));
    user.retain(|theme| !builtin.contains(&theme.meta.name.as_str()));
    let themes = builtin.into_iter().filter_map(builtin_theme).chain(user);
    SettingsNews::Themes(themes.map(|theme| ThemeChoice::of(&theme)).collect())
}

/// The content of the regular file `path`, at most one byte over `max`: more is refused by who
/// reads it.
fn read_capped(path: &Path, max: usize) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let max = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    let _len = store::open_regular(path)?.take(max).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn import_theme(config: &Path, file: &Path) -> Vec<SettingsAnswer> {
    let Ok(bytes) = read_capped(file, MAX_THEME_BYTES) else {
        return vec![SettingsNews::Unreadable.into()];
    };
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let imported = match ferrum_config::import_themes(&name, &bytes) {
        Ok(themes) => themes,
        Err(error) => return vec![SettingsNews::ThemeRefused(error).into()],
    };
    let dir = config.join(THEMES_DIR);
    let lock = ferrum_config::lock_config(config); // no other writer takes the same name
    let add = |theme| {
        lock.as_ref().ok()?;
        ferrum_config::add_user_theme(&dir, theme, &builtin_themes()).ok()
    };
    let (count, names) = (imported.len(), imported.into_iter().map_while(add).collect::<Vec<_>>());
    let news = if names.len() == count {
        SettingsNews::ThemesImported(names)
    } else {
        tracing::warn!("an imported theme could not be stored");
        SettingsNews::NotWritten
    };
    vec![themes(config).into(), news.into()]
}

/// Puts the shortcuts of `file` in the place of `was`, without those whose keys another action
/// has (`docs/09` §8 "conflict detection").
fn import_keys(config: &Path, was: &Keybindings, file: &Path) -> Vec<SettingsAnswer> {
    let max = usize::try_from(store::MAX_FILE_BYTES).unwrap_or(usize::MAX);
    let unusable =
        |news: SettingsNews| vec![SettingsAnswer::Files(Box::new(on_disk(config))), news.into()];
    let Ok(bytes) = read_capped(file, max) else { return unusable(SettingsNews::Unreadable) };
    let text = String::from_utf8(bytes).ok().filter(|text| text.len() <= max);
    let parsed = text.and_then(|text| store::parse::<Keybindings>(&text, &KEYBINDINGS_SCHEMA).ok());
    let Some((wanted, _)) = parsed else { return unusable(SettingsNews::KeysInvalid) };
    let (keys, left_out) = without_conflicts(Platform::current(), &wanted);
    let path = config.join(KEYBINDINGS_FILE);
    let stored = ferrum_config::replace_keybindings(&path, was, &keys);
    let news = stored.is_ok().then_some(SettingsNews::KeysImported(left_out).into());
    let mut answers = keys_answers(config, stored);
    answers.extend(news);
    answers
}

/// Writes `keybindings.toml` into `folder`, or beside one that is there already: nothing of the
/// user's is replaced.
fn export_keys(folder: &Path, bindings: &Keybindings) -> SettingsNews {
    /// Names tried before giving up: far more than anyone exports into one folder.
    const MAX_EXPORTS: u32 = 100;
    let written = (1..=MAX_EXPORTS).map(|number| match number {
        1 => folder.join(KEYBINDINGS_FILE),
        _ => folder.join(format!("keybindings-{number}.toml")),
    });
    let Some(path) = written.into_iter().find(|path| !path.exists()) else {
        return SettingsNews::NotWritten;
    };
    if !folder.is_dir() || store::save(&path, bindings, &KEYBINDINGS_SCHEMA).is_err() {
        tracing::warn!("the shortcuts could not be exported");
        return SettingsNews::NotWritten;
    }
    SettingsNews::KeysExported
}

#[cfg(test)]
mod tests;
