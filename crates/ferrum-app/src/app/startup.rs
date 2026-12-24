//! What the UI reads before its event loop runs (settings, keybindings, the window state, the
//! profile name sessions are named after, the test script) and the window state it writes after
//! the loop ends (`docs/02` §8: `state_dir/ferrum/window.toml`).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ferrum_config::{
    ConfigError, KEYBINDINGS_FILE, KEYBINDINGS_SCHEMA, Keybindings, SETTINGS_FILE, Settings,
    THEMES_DIR, Theme, WINDOW_STATE_FILE, WindowState,
    store::{Loaded, Source},
};
use ferrum_platform::Dirs;

use super::set_aside::Backup;
use super::settings::Places;
use crate::Options;
use crate::script::Script;
use crate::state::{Naming, ProgramTitle};

/// Everything read at startup.
pub(super) struct Startup {
    pub(super) options: Options,
    pub(super) settings: Settings,
    pub(super) keybindings: Keybindings,
    pub(super) window_state: WindowState,
    pub(super) naming: Naming,
    pub(super) script: Option<Script>,
    pub(super) desk: Desk,
    /// The theme of the settings; `None` only when the default one is unusable.
    pub(super) theme: Option<Theme>,
    /// The files that could not be used (`set_aside.rs`).
    pub(super) set_aside: Vec<Backup>,
}

/// What the clipboard, drops and links need from the system, read once (WP-11).
pub(super) struct Desk {
    /// Where the settings' files and the pasted images go.
    pub(super) places: Places,
    /// The login shell's program.
    pub(super) default_shell: String,
    /// This machine's host name.
    pub(super) host: String,
    /// When the next automatic check for updates is.
    pub(super) next_check: SystemTime,
}

impl Startup {
    /// Reads the files; an unusable one falls back to the defaults (`docs/02` §10).
    pub(super) fn load(dirs: &Dirs, options: Options) -> Self {
        let mut set_aside = Vec::new();
        let path = dirs.config.join(SETTINGS_FILE);
        let settings = or_default(
            Settings::load(&path, SystemTime::now())
                .map(|loaded| value_of((&path, loaded), &mut set_aside)),
            "the settings could not be read; defaults are used",
        );
        let path = dirs.config.join(KEYBINDINGS_FILE);
        let keybindings = or_default(
            ferrum_config::store::load_or_recover(&path, &KEYBINDINGS_SCHEMA, SystemTime::now())
                .map(|loaded| value_of((&path, loaded), &mut set_aside)),
            "the keybindings could not be read; defaults are used",
        );
        let path = dirs.state.join(WINDOW_STATE_FILE);
        let window_state = or_default(
            WindowState::load(&path, SystemTime::now())
                .map(|loaded| value_of((&path, loaded), &mut set_aside)),
            "the window state could not be read; the reference window is used",
        );
        let shell = ferrum_platform::default_shell().to_string_lossy().into_owned();
        let desk = Desk {
            places: Places::of(dirs),
            default_shell: shell.clone(),
            host: ferrum_platform::launch::host_name().unwrap_or_default(),
            next_check: ferrum_app::update::next_check(&dirs.state, SystemTime::now()),
        };
        let naming = Naming::of(&settings, &shell);
        let theme = theme_of(&settings, &dirs.config.join(THEMES_DIR));
        let script = Script::from_env();
        Self {
            options,
            settings,
            keybindings,
            window_state,
            naming,
            script,
            desk,
            theme,
            set_aside,
        }
    }
}

/// The value loaded from the file at `path`; an unusable one goes to `set_aside`.
fn value_of<T>((path, loaded): (&Path, Loaded<T>), set_aside: &mut Vec<Backup>) -> T {
    if let Source::Recovered { backup, .. } = loaded.source {
        set_aside.push(Backup { path: path.to_path_buf(), backup });
    }
    loaded.value
}

/// `value`, or the default with `what` logged: the kind of failure only, never the file's path
/// or content (`docs/05` §8, `docs/10` §4).
fn or_default<T: Default>(value: Result<T, ConfigError>, what: &'static str) -> T {
    value.unwrap_or_else(|error| {
        let kind = match &error {
            ConfigError::Io { .. } | ConfigError::TooLarge { .. } => "unreadable",
            ConfigError::Syntax(_) => "not TOML",
            _ => "invalid",
        };
        tracing::warn!(kind, "{what}");
        T::default()
    })
}

impl Naming {
    /// What `settings` say of names; `shell` is the login shell.
    pub(super) fn of(settings: &Settings, shell: &str) -> Self {
        let is_titled = settings.terminal.use_program_title;
        let program_title = if is_titled { ProgramTitle::Use } else { ProgramTitle::Ignore };
        Self { profile: profile_name(settings, shell), program_title }
    }
}

/// The theme the settings name: a built-in one, else one of the files in `dir`, else the
/// default.
pub(super) fn theme_of(settings: &Settings, dir: &Path) -> Option<Theme> {
    let name = settings.appearance.theme.as_str();
    let user = || ferrum_config::user_themes(dir).into_iter().find(|t| t.meta.name == name);
    ferrum_ui::builtin_theme(name).or_else(user).or_else(|| {
        tracing::warn!("the configured theme is not there; the default one is used");
        ferrum_ui::builtin_theme(ferrum_config::DEFAULT_THEME)
    })
}

/// The file `name` next to this executable, if it is there.
pub(super) fn beside_program(name: &str) -> Option<PathBuf> {
    let file = ferrum_app::update::own_program()?.parent()?.join(name);
    file.is_file().then_some(file)
}

/// The profile new sessions start with (`docs/09` §2 "profile name"): `shells.default_profile`,
/// else the name of the login shell (`FR-SESS-004`).
fn profile_name(settings: &Settings, shell: &str) -> String {
    settings.shells.default_profile.clone().unwrap_or_else(|| {
        Path::new(shell)
            .file_stem()
            .map_or_else(|| shell.to_owned(), |name| name.to_string_lossy().into_owned())
    })
}

/// Writes the window state to `file` as the event loop ends (nothing then waits for the main
/// thread).
pub(super) fn save_window_state(
    file: &Path,
    state: WindowState,
    (most_recent, is_there): (usize, impl Fn(&str) -> bool),
) {
    if let Err(error) = state.keep(file, most_recent, is_there) {
        let kind = match &error {
            ConfigError::Io { .. } => "unwritable",
            _ => "invalid",
        };
        tracing::warn!(kind, "the window state could not be saved");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `docs/02` §10: each of them, the window's state too.
    #[test]
    fn every_corrupt_file_is_told_with_its_path_and_backup() {
        let dir = ferrum_testkit::temp::TempDir::new("startup").unwrap();
        let part = |name: &str| dir.join(name);
        let (config, state) = (part("config"), part("state"));
        let dirs = Dirs { config, state, data: part("data"), runtime: part("runtime") };
        let paths = [
            dirs.config.join(SETTINGS_FILE),
            dirs.config.join(KEYBINDINGS_FILE),
            dirs.state.join(WINDOW_STATE_FILE),
        ];
        for path in &paths {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "not = [toml").unwrap();
        }
        let startup = Startup::load(&dirs, Options::default());
        let told: Vec<_> = startup.set_aside.iter().map(|file| file.path.clone()).collect();
        assert_eq!(told, paths);
        assert!(startup.set_aside.iter().all(|file| file.backup.is_file()));
        assert_eq!(startup.settings, Settings::default());
    }
}
