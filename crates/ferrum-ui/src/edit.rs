//! What the sidebar and its dialogs ask of the daemon besides sessions (`docs/09` §2–3): project
//! edits, a new project's draft, folder picks and directory checks. Plain values carried by
//! [`Action`](crate::Action)s that `ferrum-app` turns into protocol messages. Paths stay
//! `PathBuf`s as the OS gave them (`docs/11` §4: never lossy strings) up to the protocol, which
//! takes only UTF-8: the app refuses the others there.

use std::path::PathBuf;

use ferrum_proto::{ProjectId, SessionId};
use ferrum_render::Rgb;

/// A change to one project, from its header's menu, the color/icon picker or a rename.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProjectEdit {
    /// New name (`FR-UI-002`).
    Rename(String),
    /// New color.
    Recolor(Rgb),
    /// New icon glyph, or none.
    SetIcon(Option<String>),
    /// New root directories (*Add directory*).
    SetRoots(Vec<PathBuf>),
    /// A new session in root `n` (*Open directories in new session*, `FR-PROJ-003`).
    NewSessionIn(u16),
    /// *Duplicate layout*, the copy named so.
    DuplicateLayout(String),
    /// *Close all sessions*.
    CloseAllSessions,
    /// *Remove project*.
    Remove,
    /// Show it in the window (opening it when it has no session, `FR-PROJ-007`).
    Show,
}

/// How a draft's recipe sessions are arranged (the presets of `docs/09` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DraftArrangement {
    /// The first session shown ("One terminal").
    #[default]
    Single,
    /// Side by side ("Front + back").
    SideBySide,
}

/// One session of a draft's startup recipe (`docs/09` §3: name, profile, cwd root, command).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DraftSession {
    /// Name.
    pub name: String,
    /// Profile; empty: the default.
    pub profile: String,
    /// Index of the root it starts in.
    pub root: u16,
    /// Startup command; empty: none.
    pub command: String,
}

/// A project to create, as the new-project dialog filled it (`docs/09` §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectDraft {
    /// Name.
    pub name: String,
    /// Absolute root directories, at least one.
    pub roots: Vec<PathBuf>,
    /// Color.
    pub color: Rgb,
    /// Icon glyph, or none.
    pub icon: Option<String>,
    /// Startup recipe sessions (none: no recipe).
    pub recipe: Vec<DraftSession>,
    /// Their arrangement.
    pub arrangement: DraftArrangement,
}

/// What picked folders are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PickPurpose {
    /// The new-project dialog's directories.
    NewProject,
    /// Another directory of a project (*Add directory*).
    AddDirectory(ProjectId),
}

/// What a path names, as the IPC thread found it (`FR-PROJ-004`: the branch is read on demand).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DirInfo {
    /// Not checked yet.
    Unknown,
    /// Not a directory (missing, a file, unreadable).
    NotADirectory,
    /// A directory, with its git branch when it is in a repository.
    Directory(Option<String>),
    /// A path the daemon cannot store: not UTF-8, or longer than `ferrum-project`'s cap.
    NotUsable,
}

/// A session or project the quick switch chose (`FR-PROJ-006`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SwitchTarget {
    /// A project.
    Project(ProjectId),
    /// A session.
    Session(SessionId),
}
