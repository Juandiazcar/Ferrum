//! Settings → Projects: the lists that are no setting, and the page of a startup recipe.

use super::Kind::{OptionalText, Text};
use super::{Group, Kind, Section, Setting, act, set};

pub(super) const RECENT: Group = Group {
    section: Section::Projects,
    title: "Recent projects",
    settings: &[act("Opened last", "Choose one to show it.", Kind::Recent)],
};

pub(super) const RECIPES: Group = Group {
    section: Section::Projects,
    title: "Startup recipes",
    settings: &[act(
        "Your projects",
        "The sessions a project opens with, their folders and their commands.",
        Kind::Recipes,
    )],
};

/// One session of a recipe.
pub(super) const START: &[Setting] = &[
    set("recipe.name", "Name", "Shown in the sidebar.", Text),
    set("recipe.profile", "Profile", "Empty for the default profile.", OptionalText),
    set(
        "recipe.subdir",
        "Folder inside it",
        "Below the project's folder, such as src. Empty to start in that folder.",
        OptionalText,
    ),
    set("recipe.command", "Command", "Typed into the shell when it starts.", OptionalText),
];

/// Leaves the page of a recipe.
pub const BACK_TO_PROJECTS: &str = "Back to projects";
/// The page's heading, for the project `{a}`.
pub const RECIPE_OF: &str = "Startup recipe of {a}";
/// What a recipe does.
pub const RECIPE_HELP: &str = "Used when the project opens without a session. A change here does not touch the sessions that run.";
/// The daemon did not tell the recipe yet.
pub const RECIPE_READING: &str = "Reading the recipe.";
/// A project without a recipe.
pub const RECIPE_NONE: &str = "No recipe: the project opens with one session in its first folder.";
/// How its sessions are arranged.
pub const ARRANGEMENT: &str = "Layout";
/// The same, explained.
pub const ARRANGEMENT_HELP: &str = "What the window shows when the project opens.";
/// Only the first session is shown.
pub const ARRANGED_ONE: &str = "First session";
/// All of them are.
pub const ARRANGED_ALL: &str = "Side by side";
/// The heading of session number `{a}`.
pub const START_NUMBER: &str = "Session {a}";
/// The project folder a session starts in.
pub const START_ROOT: &str = "Project folder";
/// The same, explained.
pub const START_ROOT_HELP: &str = "Press to take the next folder of the project.";
/// Adds a session.
pub const ADD_START: &str = "Add session";
/// Removes a session.
pub const REMOVE_START: &str = "Remove session";
/// The recipe is another one than the page showed, or was refused.
pub const RECIPE_CHANGED: &str = "Not saved: the recipe was changed elsewhere, or a value is not allowed. This is what it is now.";
/// The daemon is of an older Ferrum.
pub const DAEMON_TOO_OLD: &str =
    "The sessions still run in an older version of Ferrum, which cannot change recipes.";
/// A name that is too long; [`A`](super::A) stands for the limit.
pub const NAME_TOO_LONG: &str = "Use at most {a} characters.";
/// A path that is not below a project folder.
pub const NOT_BELOW: &str = "Use a folder inside the project's folder, such as src.";
/// No project was opened, or none is remembered.
pub const NO_RECENT: &str = "No project yet.";
