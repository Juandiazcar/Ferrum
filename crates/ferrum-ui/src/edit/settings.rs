//! What the settings pages ask of `ferrum-app`, and what it answers (`docs/09` §8).

use std::path::PathBuf;
use std::time::Duration;

use ferrum_config::{ActionName, Change, Rebind, ThemeImportError};
use ferrum_proto::{ProjectId, StoredRecipe};
use ferrum_render::Rgb;

/// What a button of the settings does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Act {
    /// Opens the log.
    OpenLog,
    /// Copies the diagnostics.
    CopyDiagnostics,
    /// Opens the config folder.
    OpenConfigFolder,
    /// Looks for an update.
    CheckUpdates,
    /// Opens the third-party notices.
    OpenNotices,
    /// Opens the export dialog.
    Export,
    /// Opens the import dialog.
    Import,
    /// Imports a theme file.
    ImportTheme,
    /// Imports a shortcuts file.
    ImportKeys,
    /// Exports the shortcuts.
    ExportKeys,
    /// Resets every shortcut.
    ResetKeys,
}

/// A request of the settings pages ([`Action::Settings`](crate::Action::Settings)).
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum SettingsRequest {
    /// Find what the pages list ([`SettingsNews::Themes`] and [`SettingsNews::Installed`]
    /// answer).
    Catalog,
    /// Apply and store these settings.
    Change(Vec<Change>),
    /// Apply and store these shortcuts.
    Rebind(Vec<(ActionName, Rebind)>),
    /// Apply and store the default of every shortcut.
    ResetKeys,
    /// Import the themes of a file.
    ImportTheme(PathBuf),
    /// Replace the shortcuts by those of a file.
    ImportKeys(PathBuf),
    /// Write the shortcuts into a folder.
    ExportKeys(PathBuf),
    /// Read the startup recipe of a project ([`SettingsNews::Recipe`] answers).
    ReadRecipe(ProjectId),
    /// Store a startup recipe ([`SettingsNews::Recipe`] answers with the one there then).
    SetRecipe(Box<RecipeEdit>),
    /// Open the log, the config folder or the notices, copy the diagnostics, or look for an
    /// update ([`SettingsNews::Update`] answers).
    Open(Act),
}

/// A change to the startup recipe of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeEdit {
    /// The project.
    pub project: ProjectId,
    /// The recipe the change was made to.
    pub was: Option<StoredRecipe>,
    /// The recipe now.
    pub recipe: Option<StoredRecipe>,
}

/// Colors that stand for a theme in the list: background, text, the accent and the six hues.
pub const THEME_PREVIEW: usize = 9;

/// A theme that can be chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeChoice {
    /// Its name.
    pub name: String,
    /// Its preview.
    pub colors: [Rgb; THEME_PREVIEW],
}

impl ThemeChoice {
    /// The choice of `theme`.
    pub fn of(theme: &ferrum_config::Theme) -> Self {
        let [_, red, green, yellow, blue, magenta, cyan, ..] = theme.colors.ansi;
        let colors = [
            theme.colors.background,
            theme.colors.foreground,
            theme.ui.accent,
            red,
            yellow,
            green,
            cyan,
            blue,
            magenta,
        ];
        Self { name: theme.meta.name.clone(), colors: colors.map(crate::theme::rgb) }
    }
}

/// A shell found on this computer (`FR-SESS-004`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellChoice {
    /// Its name.
    pub name: String,
    /// Its program.
    pub command: String,
    /// The program's arguments.
    pub args: Vec<String>,
}

/// What is installed on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Installed {
    /// The monospaced fonts.
    pub fonts: Vec<String>,
    /// The shells.
    pub shells: Vec<ShellChoice>,
}

/// What a check for updates found (`FR-DIST-002`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum UpdateNews {
    /// It is under way.
    Checking,
    /// Another Ferrum is checking.
    Busy,
    /// The last check was of the other channel.
    OtherChannel,
    /// There is no newer version.
    Current,
    /// This version is downloaded and used from the next start on.
    Ready(String),
    /// This version exists, and something else than Ferrum installs it here.
    Available(String),
    /// This build cannot check updates.
    NoKey,
    /// The updater is missing or does not start.
    NoUpdater,
    /// The server could not be reached.
    Unreachable,
    /// The server answered with an error or something unexpected.
    BadAnswer,
    /// What came is not what the maintainer signed.
    Untrusted,
    /// It is what the maintainer signed, and this version cannot use it.
    Unusable,
    /// The new version does not run on this computer.
    DoesNotRun,
    /// A file could not be written.
    NotStored,
    /// The new version was downloaded, and a start could not put it in place.
    NotPlaced,
    /// The last check was stopped before its end.
    Interrupted,
}

/// What came of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingsNews {
    /// The themes: the built-in ones, then the user's.
    Themes(Vec<ThemeChoice>),
    /// The fonts and shells found.
    Installed(Installed),
    /// The projects opened last, the newest first.
    Recent(Vec<ProjectId>),
    /// The startup recipe a project has now.
    Recipe(ProjectId, Option<StoredRecipe>),
    /// The running daemon knows no recipes.
    DaemonTooOld,
    /// A change could not be stored, so it is not in force either.
    NotSaved,
    /// A change was made to a value that is another one in the file by now: it was left out, and
    /// the file's values are in force.
    ChangedElsewhere,
    /// The names of the imported themes.
    ThemesImported(Vec<String>),
    /// A theme file could not be used.
    ThemeRefused(ThemeImportError),
    /// A file could not be read.
    Unreadable,
    /// The shortcuts of a file are in force, but for this many whose keys another action has.
    KeysImported(usize),
    /// A file holds no shortcuts.
    KeysInvalid,
    /// The shortcuts were written.
    KeysExported,
    /// A file could not be written.
    NotWritten,
    /// A folder, file or page did not open.
    NotOpened,
    /// The diagnostics are on the clipboard.
    DiagnosticsCopied,
    /// A check for updates began or ended; how long until the next one is possible.
    Update(UpdateNews, Option<Duration>),
}
