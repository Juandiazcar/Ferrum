//! What the settings page shows, and what of it can be clicked or have the keyboard.

use ferrum_proto::{Arrangement, ProjectId};

use crate::strings::settings::{self as text, Section};

/// What the right side shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Section(Section),
    /// One shell profile.
    Profile(usize),
    /// The startup recipe of a project.
    Recipe(ProjectId),
}

/// A row of the table: a setting of [`text::GROUPS`] (group and place in it), or one of
/// [`text::PROFILE`] for the profile shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Setting(usize, usize),
    Profile(usize),
    /// Row of [`text::START`] for a session of the recipe shown.
    Start(usize, usize),
}

impl Place {
    /// The row of the list of profiles.
    pub(super) const PROFILES: Self = Self::Setting(text::PROFILES_GROUP, 0);
}

/// What can be clicked or have the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Id {
    Search,
    Section(Section),
    ResetSection,
    ResetAll,
    Done,
    Back,
    Toggle(Place),
    /// One step less or more.
    Step(Place, i8),
    Field(Place),
    Choice(Place, usize),
    /// Theme, font or profile number `n` of the row's list.
    Pick(Place, usize),
    /// Opens or closes the row's list.
    List(Place),
    /// The file picker of the row.
    Browse(Place),
    Button(Place),
    EditProfile(usize),
    RemoveProfile(usize),
    AddProfile,
    AddShell(usize),
    Shortcut(usize),
    ResetShortcut(usize),
    UseHere,
    KeepOther,
    /// Shows a project opened before.
    Recent(ProjectId),
    EditRecipe(ProjectId),
    Arrange(Arrangement),
    /// Another folder for a session of the recipe.
    NextRoot(usize),
    RemoveStart(usize),
    AddStart,
}
