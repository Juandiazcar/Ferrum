//! The strings of the export and import dialogs (`docs/09` §8 *Import / Export*).

use ferrum_project::transfer::{Part, TransferFailure};

/// Command and dialog title.
pub const EXPORT_DATA: &str = "Export to a file";
/// Command and dialog title.
pub const IMPORT_DATA: &str = "Import from a file";
/// Name of the archive the export dialog suggests.
pub const ARCHIVE_NAME: &str = "ferrum-export.ferrum";

/// Export dialog: over the path of the archive.
pub const EXPORT_TO: &str = "Save the archive as (.ferrum)";
/// Opens the folder or file picker.
pub const BROWSE: &str = "Browse...";
/// Over the choice of contents.
pub const CONTENTS: &str = "What it holds";
/// A chosen content; [`super::NAME`] stands for it.
pub const CHOSEN: &str = "[x] {name}";
/// A content that is not chosen.
pub const NOT_CHOSEN: &str = "[ ] {name}";
/// A content the running daemon is too old for.
pub const CONTENT_NEEDS_DAEMON: &str = "[ ] {name} (needs a newer daemon)";
/// A content.
pub const SETTINGS_AND_KEYS: &str = "Settings and keybindings";
/// A content.
pub const THEMES: &str = "Themes";
/// A content.
pub const PROJECTS_AND_LAYOUTS: &str = "Projects and layouts";
/// A content.
pub const TERMINAL_HISTORY: &str = "Terminal history (scrollback)";
/// `docs/10` §4: the dialog says so.
pub const HISTORY_LEFT_OUT: &str = "The archive will hold no terminal history.";
/// The history was chosen.
pub const HISTORY_INCLUDED: &str = "The archive will hold what your terminals show and showed, \
    which can include passwords and other secrets.";
/// The main button.
pub const EXPORT: &str = "Export";
/// While the archive is written.
pub const EXPORTING: &str = "Exporting...";
/// Status bar: done; [`super::COUNT`] stands for the files in the archive.
pub const EXPORTED: &str = "Exported {n} files.";

/// Import dialog: over the path of the archive.
pub const IMPORT_FROM: &str = "The archive to import (.ferrum)";
/// The hint of the path field.
pub const OPEN_HINT: &str = "Nothing changes until you have seen what it holds.";
/// The main button of the first step.
pub const OPEN: &str = "Open";
/// While the archive is unpacked and checked.
pub const OPENING: &str = "Opening the archive...";
/// Over what the archive holds.
pub const ARCHIVE_HOLDS: &str = "The archive holds";
/// Its themes; [`super::COUNT`] stands for how many.
pub const THEME_COUNT: &str = "Themes: {n}";
/// Its projects; [`super::NAME`] stands for their names.
pub const PROJECT_NAMES: &str = "Projects: {name}";
/// Its sessions; [`super::COUNT`] stands for how many.
pub const SESSIONS_START: &str = "Sessions, which start once imported: {n}";
/// Import mode.
pub const MERGE: &str = "Merge";
/// Import mode and the button that confirms it.
pub const REPLACE: &str = "Replace";
/// What [`MERGE`] does.
pub const MERGE_WHAT: &str = "Adds what is missing here. What both have stays as it is.";
/// What [`REPLACE`] does.
pub const REPLACE_WHAT: &str = "Takes the archive's version of all it holds instead of yours.";
/// Over what an import would bring that runs something or loosens a protection (`docs/10` §1);
/// [`super::COUNT`] stands for how many.
pub const CONCERNS: &str = "This can run programs or loosen a protection. Look at each ({n}):";
/// Below them when not all are listed; [`super::COUNT`] stands for how many are not.
pub const MORE_CONCERNS: &str = "Not listed: {n} more.";
/// A profile's command line; [`super::NAME`] stands for the profile.
pub const PROFILE_RUNS: &str = "Profile {name} runs";
/// A profile's environment.
pub const PROFILE_SETS: &str = "Profile {name} sets";
/// A profile's start directory.
pub const PROFILE_STARTS: &str = "Profile {name} starts in";
/// The profile of new sessions.
pub const DEFAULT_PROFILE: &str = "New sessions use the profile";
/// The editor command.
pub const FILES_OPEN_WITH: &str = "Files open with";
/// The question before a paste of several lines.
pub const PASTE_ASKS: &str = "Asking before several lines are pasted and run";
/// Bracketed paste.
pub const PASTE_MARKED: &str = "Telling programs what is pasted and not typed (bracketed paste)";
/// The OSC 52 policy.
pub const CLIPBOARD_POLICY: &str = "Programs and the clipboard (OSC 52)";
/// The URL schemes.
pub const LINKS_THAT_OPEN: &str = "Links that open";
/// The directory of pasted images.
pub const IMAGES_SAVED_IN: &str = "Pasted images are saved in";
/// The check for new versions.
pub const UPDATES_CHECKED: &str = "Looking for new versions of Ferrum on the network";
/// The channel of new versions.
pub const UPDATES_FROM: &str = "New versions come from the channel";
/// After a value that is not shown whole; [`super::COUNT`] stands for the characters missing.
pub const CUT: &str = "(cut: {n} more characters are not shown)";
/// A startup command; [`super::NAME`] stands for the project and the session.
pub const RECIPE_TYPES: &str = "Opening {name} types";
/// Over the directories to say.
pub const ROOTS_MISSING: &str = "Folders not on this computer. Say where each one is:";
/// Below a directory that is missing here too; it can be made later.
pub const ROOT_NOT_HERE: &str = "This folder does not exist yet.";
/// Below a directory that is not a whole path of this system.
pub const ROOT_NOT_ABSOLUTE: &str = "Type or choose the whole path of a folder.";
/// The main button.
pub const IMPORT: &str = "Import";
/// The projects of the archive cannot be imported.
pub const IMPORT_NEEDS_DAEMON: &str = "The running daemon is too old to import projects. Close \
    every session, quit Ferrum and start it again.";

/// The confirmation of a replace: its title.
pub const REPLACE_TITLE: &str = "Replace what is here?";
/// What it does.
pub const REPLACE_WHY: &str = "The archive's version takes the place of this. A backup is kept.";
/// Lost: settings.
pub const LOSE_SETTINGS: &str = "Your settings and keybindings";
/// Lost: themes.
pub const LOSE_THEMES: &str = "All your themes";
/// Lost: projects; [`super::NAME`] stands for their names.
pub const LOSE_PROJECTS: &str = "Your projects: {name}";
/// Lost: sessions; [`super::COUNT`] stands for how many.
pub const LOSE_SESSIONS: &str = "Open sessions, closed with their programs and history: {n}";

/// While the import runs.
pub const IMPORTING: &str = "Importing...";
/// It is not stopped half-way.
pub const IMPORT_GOES_ON: &str = "It goes on if you close this dialog.";
/// Closes the dialog.
pub const CLOSE: &str = "Close";
/// The import is done.
pub const IMPORTED: &str = "Imported.";
/// When settings apply that came with projects: the daemon has them already.
pub const SETTINGS_WITH_PROJECTS: &str = "New sessions use the imported settings now, the imported \
    ones too. This window uses them when Ferrum starts again.";
/// When settings apply that came alone.
pub const SETTINGS_ALONE: &str = "This window uses the settings when Ferrum starts again. For new \
    sessions to use them, close every session first.";
/// What becomes of themes: this version draws its own only.
pub const THEMES_KEPT: &str = "The themes are stored; this version shows only its own.";
/// Shortcuts a merge left out; [`super::COUNT`] stands for how many.
pub const SHORTCUTS_SKIPPED: &str = "Shortcuts left out, as their keys do something else here: {n}";
/// Over the directories with what was replaced.
pub const BACKUPS: &str = "What was replaced is kept in";

/// That `parts` are imported, and when they apply (dialog and status bar).
pub fn imported(parts: &[Part]) -> String {
    let has = |part| parts.contains(&part);
    let settings = match (has(Part::Settings), has(Part::Projects)) {
        (false, _) => None,
        (true, true) => Some(SETTINGS_WITH_PROJECTS),
        (true, false) => Some(SETTINGS_ALONE),
    };
    let themes = has(Part::Themes).then_some(THEMES_KEPT);
    let sentences: Vec<&str> = [Some(IMPORTED), settings, themes].into_iter().flatten().collect();
    sentences.join(" ")
}

/// The sentence for a failed export or import (dialog and status bar).
pub fn failure(failure: TransferFailure) -> &'static str {
    match failure {
        TransferFailure::Unreadable => "The file cannot be opened.",
        TransferFailure::BadArchive => {
            "This is not a Ferrum archive this version can read, or it is damaged."
        }
        TransferFailure::TooNew => "A newer Ferrum made this archive: update Ferrum first.",
        TransferFailure::TooLarge => "It is over the size limits (settings, import_export).",
        TransferFailure::TooMany => {
            "An archive takes at most 1024 projects, 512 sessions and 1024 project folders."
        }
        TransferFailure::OverLimits => {
            "A project is over the limits of the settings (projects.limits). Nothing was changed."
        }
        TransferFailure::Exists => "A file with this name exists: choose another name.",
        TransferFailure::DiskFull => "The disk is full. Nothing was changed.",
        TransferFailure::BadRoots => {
            "A folder cannot be used, or two folders of a project are the same one."
        }
        TransferFailure::Busy => "Another export or import is running: try again.",
        TransferFailure::OldDaemon => "The running daemon is too old for this.",
        TransferFailure::Interrupted => {
            "The import could not be finished or undone yet: Ferrum does it at its next start. \
             Files you change until then are kept, in a \"changed-...\" folder if it is undone."
        }
        TransferFailure::Kept => {
            "The import was undone. What was changed meanwhile is kept in a \"changed-...\" folder \
             beside Ferrum's own files."
        }
        TransferFailure::Stopped => {
            "It was cut short, as the daemon or a helper went away. Nothing was changed."
        }
        TransferFailure::Failed => "A file could not be read or written. Nothing was changed.",
    }
}
