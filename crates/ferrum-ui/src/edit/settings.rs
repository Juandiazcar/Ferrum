//! What the settings pages ask of `ferrum-app`, and what it answers (`docs/09` §8).

use std::path::PathBuf;

use ferrum_config::{ActionName, Change, Rebind, ThemeImportError};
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
    /// Opens the page of the released versions.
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
    /// Read what the pages list ([`SettingsNews::Catalog`] answers).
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
    /// Open the log, the config folder, the releases or the notices, or copy the diagnostics.
    Open(Act),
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

/// What the pages list, read when they open.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalog {
    /// The themes: the built-in ones, then the user's.
    pub themes: Vec<ThemeChoice>,
    /// The monospaced fonts of the system.
    pub fonts: Vec<String>,
    /// The shells of the system.
    pub shells: Vec<ShellChoice>,
}

/// What came of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SettingsNews {
    /// What the pages list.
    Catalog(Catalog),
    /// A change is in force but not on disk.
    NotSaved,
    /// The names of the imported themes.
    ThemesImported(Vec<String>),
    /// A theme file could not be used.
    ThemeRefused(ThemeImportError),
    /// A file could not be read.
    Unreadable,
    /// The shortcuts of a file are in force.
    KeysImported,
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
}
