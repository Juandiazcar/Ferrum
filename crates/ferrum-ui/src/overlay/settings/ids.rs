//! What the settings page shows, and what of it can be clicked or have the keyboard.

use crate::strings::settings::Section;

/// What the right side shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Section(Section),
}

/// A row of the table: a setting of [`GROUPS`](crate::strings::settings::GROUPS), by group and
/// place in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    Setting(usize, usize),
}

/// What can be clicked or have the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Id {
    Search,
    Section(Section),
    ResetSection,
    ResetAll,
    Done,
    Toggle(Place),
    /// One step less or more.
    Step(Place, i8),
    Field(Place),
    Choice(Place, usize),
    /// Theme or font number `n` of the row's list.
    Pick(Place, usize),
    /// Opens or closes the row's list.
    List(Place),
}
