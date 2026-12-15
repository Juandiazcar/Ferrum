//! What the window shows besides the terminal: the project, its sessions and the status line,
//! as plain values `ferrum-app` builds from the daemon's events (`docs/02` §4).

use ferrum_proto::{ProjectId, SessionId};
use ferrum_render::Rgb;

/// A session's state for its status dot (`docs/09` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    /// Running.
    Running,
    /// Running, with output since it was last shown.
    Activity,
    /// The bell rang since it was last shown.
    Bell,
    /// The program exited.
    Exited,
    /// The session failed (`docs/02` §10).
    Failed,
}

/// A session in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionEntry {
    /// Its id.
    pub id: SessionId,
    /// The name shown (`docs/09` §2 name resolution, done by the caller).
    pub name: String,
    /// Its state.
    pub state: SessionState,
}

/// A project in the sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProjectEntry {
    /// Its id.
    pub id: ProjectId,
    /// Its name.
    pub name: String,
    /// Its color chip.
    pub color: Rgb,
    /// Its sessions, in order.
    pub sessions: Vec<SessionEntry>,
}

/// The status bar's items (`FR-UI-005`, `docs/09` §1).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct StatusLine {
    /// The project shown.
    pub project: String,
    /// Its git branch, when known.
    pub branch: Option<String>,
    /// The focused session's working directory, when known.
    pub cwd: Option<String>,
    /// Sessions of the project.
    pub session_count: usize,
    /// Ferrum's own memory (UI plus daemon) in bytes, when measured.
    pub memory_bytes: Option<u64>,
}

/// Everything the window shows about the daemon's state.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Model {
    /// The projects in sidebar order (`FR-UI-018`: the window shows one, `shown`).
    pub projects: Vec<ProjectEntry>,
    /// The project the window shows.
    pub shown: Option<ProjectId>,
    /// The session in the focused pane.
    pub focused: Option<SessionId>,
    /// The status line.
    pub status: StatusLine,
    /// Whether the daemon is connected (`docs/09` §12: "Reconnecting…" otherwise).
    pub is_connected: bool,
    /// The running daemon refused this UI's protocol version: its version, shown with the offer
    /// to restart it (`docs/02` §4).
    pub refused: Option<String>,
}

impl Model {
    /// The project shown, if any.
    pub fn shown_project(&self) -> Option<&ProjectEntry> {
        let id = self.shown?;
        self.projects.iter().find(|project| project.id == id)
    }
}
