//! What the UI reads before its event loop runs (settings, keybindings, the window state, the
//! profile name sessions are named after, the test script) and the window state it writes after
//! the loop ends (`docs/02` §8: `state_dir/ferrum/window.toml`).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ferrum_config::{
    ConfigError, KEYBINDINGS_FILE, KEYBINDINGS_SCHEMA, Keybindings, SETTINGS_FILE, Settings,
    WINDOW_STATE_FILE, WindowState,
};
use ferrum_platform::Dirs;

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
}

/// What the clipboard, drops and links need from the system, read once (WP-11).
pub(super) struct Desk {
    /// Where pasted images are saved (`docs/09` §5).
    pub(super) clips_dir: PathBuf,
    /// The login shell's program.
    pub(super) default_shell: String,
    /// This machine's host name.
    pub(super) host: String,
}

impl Startup {
    /// Reads the files; an unusable one falls back to the defaults (`docs/02` §10).
    pub(super) fn load(dirs: &Dirs, options: Options) -> Self {
        let settings = or_default(
            Settings::load(&dirs.config.join(SETTINGS_FILE), SystemTime::now()).map(|l| l.value),
            "the settings could not be read; defaults are used",
        );
        let path = dirs.config.join(KEYBINDINGS_FILE);
        let keybindings = or_default(
            ferrum_config::store::load_or_recover(&path, &KEYBINDINGS_SCHEMA, SystemTime::now())
                .map(|l| l.value),
            "the keybindings could not be read; defaults are used",
        );
        let window_state = or_default(
            WindowState::load(&dirs.state.join(WINDOW_STATE_FILE), SystemTime::now())
                .map(|l| l.value),
            "the window state could not be read; the reference window is used",
        );
        let shell = ferrum_platform::default_shell().to_string_lossy().into_owned();
        let desk = Desk {
            clips_dir: settings
                .terminal
                .clips_dir
                .clone()
                .unwrap_or_else(|| dirs.runtime.join(ferrum_platform::clips::CLIPS_DIR)),
            default_shell: shell.clone(),
            host: ferrum_platform::launch::host_name().unwrap_or_default(),
        };
        let naming = Naming {
            profile: profile_name(&settings, &shell),
            program_title: if settings.terminal.use_program_title {
                ProgramTitle::Use
            } else {
                ProgramTitle::Ignore
            },
        };
        let script = Script::from_env();
        Self { options, settings, keybindings, window_state, naming, script, desk }
    }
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

/// The profile new sessions start with (`docs/09` §2 "profile name"): `shells.default_profile`,
/// else the name of the login shell (`FR-SESS-004`).
fn profile_name(settings: &Settings, shell: &str) -> String {
    settings.shells.default_profile.clone().unwrap_or_else(|| {
        Path::new(shell)
            .file_stem()
            .map_or_else(|| shell.to_owned(), |name| name.to_string_lossy().into_owned())
    })
}

/// Writes the window state after the event loop ended (nothing then waits for the main thread).
pub(super) fn save_window_state(dirs: &Dirs, state: &WindowState) {
    if let Err(error) = state.save(&dirs.state.join(WINDOW_STATE_FILE)) {
        let kind = match &error {
            ConfigError::Io { .. } => "unwritable",
            _ => "invalid",
        };
        tracing::warn!(kind, "the window state could not be saved");
    }
}
