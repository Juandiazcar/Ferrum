//! The IPC thread's chores of the settings (WP-13, `docs/05` §5: files are read and written off
//! the main thread): storing changes and listing the themes. The main thread applied a change before it asks to store it; every chore that
//! writes answers with what the files hold then, which is what goes on being in force.

use std::path::Path;

use ferrum_config::{
    ActionName, Change, ConfigError, KEYBINDINGS_FILE, KEYBINDINGS_SCHEMA, Keybindings, Rebind,
    SETTINGS_FILE, SETTINGS_SCHEMA, Settings, THEMES_DIR, Theme, store,
};
use ferrum_ui::edit::settings::{SettingsNews, ThemeChoice};
use ferrum_ui::{builtin_theme, builtin_themes};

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
}

impl SettingsChore {
    /// Whether it answers with [`SettingsAnswer::Files`].
    pub(crate) fn has_files(&self) -> bool {
        matches!(self, Self::Change(_) | Self::Rebind(..) | Self::ResetKeys(_) | Self::Reload)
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

#[cfg(test)]
mod tests;
