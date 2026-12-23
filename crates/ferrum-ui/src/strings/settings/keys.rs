//! Settings → Keybindings, and the texts of the settings pages that belong to no setting.

use super::Kind::{Button, File};
use super::{Group, Section, act};
use crate::edit::settings::Act;

pub(super) const FILES: Group = Group {
    section: Section::Keybindings,
    title: "All shortcuts",
    settings: &[
        act(
            "Import",
            "Replaces your shortcuts with those of a keybindings.toml file.",
            File(Act::ImportKeys, "Import"),
        ),
        act(
            "Export",
            "Writes your shortcuts as keybindings.toml into a folder.",
            File(Act::ExportKeys, "Export"),
        ),
        act("Reset", "Puts every shortcut back to its default.", Button(Act::ResetKeys)),
    ],
};

/// The dialog's title.
pub const SETTINGS_TITLE: &str = "Settings";
/// Hint of the search field.
pub const HINT_SEARCH: &str = "Search settings";
/// Nothing matches the search.
pub const NO_MATCH: &str = "No setting matches.";
/// Footer button.
pub const RESET_SECTION: &str = "Reset section";
/// Footer button.
pub const RESET_ALL: &str = "Reset all";
/// A reset button pressed once.
pub const RESET_SURE: &str = "Press again to reset";
/// An import button pressed once; the import replaces what is there.
pub const IMPORT_SURE: &str = "Press again to import";
/// Footer button.
pub const DONE: &str = "Done";
/// Leaves the page of a profile.
pub const BACK: &str = "Back to profiles";
/// A toggle that is on.
pub const ON: &str = "On";
/// A toggle that is off.
pub const OFF: &str = "Off";
/// Steps a number down.
pub const LESS: &str = "-";
/// Steps a number up.
pub const MORE: &str = "+";
/// Opens the list of fonts.
pub const CHANGE: &str = "Change";
/// The button of an [`Act`].
pub const fn button_of(act: Act) -> &'static str {
    match act {
        Act::OpenLog => "Open log",
        Act::CopyDiagnostics => "Copy diagnostics",
        Act::OpenConfigFolder => "Open config folder",
        Act::CheckUpdates => "Check now",
        Act::OpenNotices => "Open notices",
        Act::Export => "Export...",
        Act::Import => "Import...",
        Act::ResetKeys => "Reset shortcuts",
        Act::ImportTheme | Act::ImportKeys => "Import",
        Act::ExportKeys => "Export",
    }
}

/// Stands for the first value in the texts below.
pub const A: &str = "{a}";
/// Stands for the second value in the texts below.
pub const B: &str = "{b}";
/// A number out of its bounds.
pub const NUMBER_BOUNDS: &str = "Use a number from {a} to {b}.";
/// Not a color.
pub const BAD_COLOR: &str = "Use a color such as #e8590c.";
/// An empty required field.
pub const EMPTY: &str = "This cannot be empty.";
/// A path that is not absolute.
pub const NOT_ABSOLUTE: &str = "Use a full path.";
/// Two profiles of one name.
pub const NAME_TAKEN: &str = "Another profile has this name.";
/// A pair without `=`.
pub const BAD_PAIRS: &str = "Write each variable as NAME=value.";
/// The model refused it for another reason.
pub const NOT_ALLOWED: &str = "This value is not allowed here.";
/// Memory of full scrollback, for one session and for ten.
pub const SCROLLBACK_MEMORY: &str = "About {a} MB per session when full, {b} MB with 10 sessions.";
/// The profile that is the login shell.
pub const LOGIN_SHELL: &str = "Your login shell";
/// A shell found on this computer.
pub const DETECTED: &str = "{a} (found on this computer)";
/// Adds a found shell to the profiles.
pub const ADD_SHELL: &str = "Add {a}";
/// Adds an empty profile.
pub const NEW_PROFILE: &str = "New profile";
/// Opens a profile.
pub const EDIT: &str = "Edit";
/// Removes a profile.
pub const REMOVE: &str = "Remove";
/// Its button pressed once.
pub const REMOVE_SURE: &str = "Press again to remove";

/// Heading of the shortcuts.
pub const SHORTCUTS: &str = "Shortcuts";
/// How to change one.
pub const SHORTCUTS_HELP: &str = "Choose a shortcut, then press the new keys.";
/// An action without a shortcut.
pub const NOT_SET: &str = "Not set";
/// While the new keys are awaited.
pub const PRESS_KEYS: &str = "Press keys...";
/// Below the shortcut being changed.
pub const PRESS_KEYS_HELP: &str = "Esc cancels. Backspace leaves it without a shortcut.";
/// A chord that would swallow typing.
pub const NEEDS_MODIFIER: &str = "Hold Ctrl, Alt or Cmd with the key, or use a function key.";
/// A chord in use: the keys and the action that has them.
pub const CONFLICT: &str = "{a} is used by \"{b}\".";
/// A chord the programs in the terminal use.
pub const CONTROL_KEYS: &str =
    "Programs in the terminal use {a} (Ctrl+C stops one). They would no longer get it.";
/// Takes the chord from the other action.
pub const USE_HERE: &str = "Use it here";
/// Leaves both as they are.
pub const KEEP_OTHER: &str = "Keep it there";
/// Puts one shortcut back.
pub const RESET: &str = "Reset";

/// Settings could not be written.
pub const NOT_SAVED: &str = "The change could not be saved, so it was taken back.";
/// The file holds other settings than those the change was made to.
pub const CHANGED_ELSEWHERE: &str =
    "The settings file changed meanwhile. This change was left out; you see the file as it is now.";
/// Themes were imported.
pub const THEME_IMPORTED: &str = "Imported {a}.";
/// Several themes were imported.
pub const THEMES_IMPORTED: &str = "Imported {a} themes.";
/// A file could not be read.
pub const FILE_UNREADABLE: &str = "The file could not be read.";
/// The file is no theme of a known format.
pub const THEME_UNSUPPORTED: &str = "This is not a theme file Ferrum knows.";
/// The file does not follow its format.
pub const THEME_SYNTAX: &str = "The theme file is damaged or too large.";
/// Colors are missing.
pub const THEME_MISSING: &str = "The theme file lacks some of its colors.";
/// `docs/00` §5.
pub const THEME_LIGHT: &str = "This is a light theme; Ferrum has dark themes only.";
/// Shortcuts were imported.
pub const KEYS_IMPORTED: &str = "Shortcuts imported.";
/// Shortcuts were imported but for `{a}` of them.
pub const KEYS_LEFT_OUT: &str =
    "Shortcuts imported. Left out, because another action has the same keys: {a}.";
/// The file holds no shortcuts.
pub const KEYS_INVALID: &str = "This is not a file of shortcuts.";
/// Shortcuts were exported.
pub const KEYS_EXPORTED: &str = "Shortcuts exported.";
/// The file could not be written.
pub const NOT_WRITTEN: &str = "The file could not be written.";
/// A folder or program did not open.
pub const NOT_OPENED: &str = "It could not be opened.";
/// The diagnostics are on the clipboard.
pub const DIAGNOSTICS_COPIED: &str = "Diagnostics copied.";
/// No answer from the file picker.
pub const TYPE_PATH: &str = "No file dialog opened. Type the path instead.";
/// A section and a group of it, above what a search found.
pub const PLACE: &str = "{a}: {b}";
/// Two sentences.
pub const BOTH: &str = "{a} {b}";
/// A text in the colors of a theme.
pub const SAMPLE: &str = "Abc";
