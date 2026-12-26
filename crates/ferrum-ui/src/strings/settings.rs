//! The table of the settings pages (`docs/09` §8): every setting of `ferrum-config`'s model with
//! its label, its one-line description, how it is edited and its bounds, by section. The pages
//! are generated from it; a test fails when a setting of the model is missing.

use crate::edit::settings::Act;

mod about;
mod appearance;
mod keys;
mod performance;
mod projects;
mod shells;
mod terminal;
mod updates;
mod window;

pub use keys::*;
pub use projects::*;
pub use updates::{HALF_UPDATED, NOT_UPDATED, UPDATE_STUCK, UPDATED};
pub(crate) use updates::{next_check, update_text};

/// A page of the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    /// Appearance.
    Appearance,
    /// Terminal.
    Terminal,
    /// Shells & profiles.
    Shells,
    /// Projects.
    Projects,
    /// Keybindings.
    Keybindings,
    /// Window.
    Window,
    /// Performance & memory.
    Performance,
    /// Import / Export.
    Transfer,
    /// Updates.
    Updates,
    /// About.
    About,
}

impl Section {
    /// The sections in the order of `docs/09` §8.
    pub const ALL: [Self; 10] = [
        Self::Appearance,
        Self::Terminal,
        Self::Shells,
        Self::Projects,
        Self::Keybindings,
        Self::Window,
        Self::Performance,
        Self::Transfer,
        Self::Updates,
        Self::About,
    ];

    /// Its name.
    pub fn title(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Terminal => "Terminal",
            Self::Shells => "Shells & profiles",
            Self::Projects => "Projects",
            Self::Keybindings => "Keybindings",
            Self::Window => "Window",
            Self::Performance => "Performance & memory",
            Self::Transfer => "Import / Export",
            Self::Updates => "Updates",
            Self::About => "About",
        }
    }
}

/// How a setting is edited.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// On or off.
    Toggle,
    /// A whole number from the first to the second, by steps of the third.
    Whole(i64, i64, i64),
    /// A number with decimals, likewise.
    Decimal(f64, f64, f64),
    /// One of these: the value stored and its label.
    Choice(&'static [(&'static str, &'static str)]),
    /// A text.
    Text,
    /// A text that can be left empty: not set then.
    OptionalText,
    /// Words, separated by spaces.
    Words,
    /// `NAME=value` pairs, separated by spaces.
    Pairs,
    /// A color, or empty for the theme's.
    Color,
    /// One of the themes.
    Theme,
    /// One of the fonts.
    Font,
    /// On or off for the font in use: whether the list has its name.
    Ligatures,
    /// One of the shell profiles.
    DefaultProfile,
    /// The user's shell profiles.
    Profiles,
    /// The projects opened last.
    Recent,
    /// The startup recipes of the projects.
    Recipes,
    /// A value that cannot be changed, and what it is.
    Fixed(&'static str),
    /// No setting: a button.
    Button(Act),
    /// No setting: a file or folder to choose, and the button's label.
    File(Act, &'static str),
}

/// One setting (or button) of a page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    /// Its key in `settings.toml`; empty for a button.
    pub key: &'static str,
    /// Its name.
    pub label: &'static str,
    /// What it does, in a line.
    pub help: &'static str,
    /// How it is edited.
    pub kind: Kind,
}

/// Settings under one heading.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Group {
    /// The page.
    pub section: Section,
    /// The heading.
    pub title: &'static str,
    /// The settings.
    pub settings: &'static [Setting],
}

const fn set(key: &'static str, label: &'static str, help: &'static str, kind: Kind) -> Setting {
    Setting { key, label, help, kind }
}

const fn act(label: &'static str, help: &'static str, kind: Kind) -> Setting {
    Setting { key: "", label, help, kind }
}

/// Bounds of a whole-number type of the model.
macro_rules! whole {
    ($type:ident, $step:expr) => {
        Kind::Whole(ferrum_config::$type::MIN as i64, ferrum_config::$type::MAX as i64, $step)
    };
}
/// Bounds of a decimal type of the model.
macro_rules! decimal {
    ($type:ident, $step:expr) => {
        Kind::Decimal(ferrum_config::$type::MIN as f64, ferrum_config::$type::MAX as f64, $step)
    };
}
pub(super) use {decimal, whole};

/// Every group of every page.
pub const GROUPS: &[Group] = &[
    appearance::THEME,
    appearance::TEXT,
    appearance::CURSOR,
    appearance::LAYOUT,
    appearance::MOTION,
    appearance::CHROME,
    terminal::SCROLLING,
    terminal::CLIPBOARD,
    terminal::PROGRAMS,
    terminal::LINKS,
    terminal::IMAGES,
    shells::DEFAULT,
    shells::PROFILES,
    window::PROJECTS,
    RECENT,
    RECIPES,
    window::LIMITS,
    FILES,
    window::WINDOW,
    window::STATUS_BAR,
    window::POINTER,
    performance::DRAWING,
    performance::MEMORY,
    performance::DIAGNOSTICS,
    about::TRANSFER,
    about::ARCHIVES,
    about::ADVANCED,
    about::UPDATES,
    about::ABOUT,
];

/// The place of the group with the list of profiles in [`GROUPS`] (a test checks it).
pub const PROFILES_GROUP: usize = 12;

/// The fields of one session of a startup recipe.
pub const START: &[Setting] = projects::START;

/// The settings of one shell profile; the keys are below `shells.profiles.N`.
pub const PROFILE: &[Setting] = shells::PROFILE_SETTINGS;

#[cfg(test)]
mod tests;
