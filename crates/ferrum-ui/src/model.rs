//! What the window shows besides the terminal: the project, its sessions and the status line,
//! as plain values `ferrum-app` builds from the daemon's events (`docs/02` §4).

use ferrum_project::Layout;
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
    /// A signal ended the program.
    Killed,
    /// The session failed (`docs/02` §10).
    Failed,
}

impl SessionState {
    /// Whether it has no program any more.
    pub fn is_over(self) -> bool {
        matches!(self, Self::Exited | Self::Killed | Self::Failed)
    }
}

/// Why a session's program did not start (`docs/09` §12).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct StartFailure {
    /// The reason, as the daemon told it.
    pub reason: String,
    /// The command that did not start.
    pub command: String,
}

/// What a session item's tooltip shows besides its name (`docs/09` §2: "full name, cwd,
/// profile, PID, uptime").
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct SessionDetails {
    /// Working directory, when known.
    pub cwd: Option<String>,
    /// Shell profile.
    pub profile: String,
    /// The process id and its start in seconds since the Unix epoch, when known.
    pub process: Option<(u32, u64)>,
    /// Set when its program did not start: its pane shows it (`docs/09` §12).
    pub start_failure: Option<StartFailure>,
}

/// The chips after a session item's name (`docs/09` §2: "git branch (if different from
/// project default), running-command hint, exit code if exited").
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct SessionChips {
    /// The branch the session works on, when it differs from the project's (its first root's).
    pub branch: Option<String>,
    /// What runs in it, from its title, while a command runs.
    pub hint: Option<String>,
    /// How its program exited, once it has.
    pub exit_code: Option<i32>,
    /// Its shell runs a command: its dot beats (`FR-UI-015`).
    pub is_busy: bool,
    /// The progress its program reports (`OSC 9;4`), in percent.
    pub progress: Option<u8>,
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
    /// Its tooltip's details.
    pub details: SessionDetails,
    /// Its chips.
    pub chips: SessionChips,
}

impl SessionEntry {
    /// Whether its dot beats: its shell runs a command (`FR-UI-015`).
    pub fn is_beating(&self) -> bool {
        self.chips.is_busy && !self.state.is_over()
    }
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
    /// Its icon glyph, if any.
    pub icon: Option<String>,
    /// Its root directories.
    pub roots: Vec<String>,
    /// Its sessions, in order.
    pub sessions: Vec<SessionEntry>,
}

/// A configuration or project file that could not be used.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SetAsideFile {
    /// Where it was.
    pub path: String,
    /// The name of its backup, in the same folder.
    pub backup: String,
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
    /// The shown project's layout (`FR-PROJ-005`; its keys are session ids); `None`: the
    /// focused session alone fills the terminal area.
    pub layout: Option<Layout>,
    /// The status line.
    pub status: StatusLine,
    /// Whether the daemon is connected (`docs/09` §12: "Reconnecting…" otherwise).
    pub is_connected: bool,
    /// The running daemon refused this UI's protocol version: its version, shown with the offer
    /// to restart it (`docs/02` §4).
    pub refused: Option<String>,
    /// The files that could not be used and were set aside, until the user dismisses them or
    /// opens the folder of their backups (`docs/02` §10, `docs/09` §12).
    pub set_aside: Vec<SetAsideFile>,
    /// The names of the sessions whose history could not be kept on disk, until the user dismisses
    /// them (`docs/02` §10 "user notified once").
    pub unspilled: Vec<String>,
}

impl Model {
    /// The project shown, if any.
    pub fn shown_project(&self) -> Option<&ProjectEntry> {
        let id = self.shown?;
        self.project(id)
    }

    /// The project `id`.
    pub fn project(&self, id: ProjectId) -> Option<&ProjectEntry> {
        self.projects.iter().find(|project| project.id == id)
    }

    /// The session `id` and the index of its project.
    pub fn session(&self, id: SessionId) -> Option<(usize, &SessionEntry)> {
        self.projects.iter().enumerate().find_map(|(index, project)| {
            project.sessions.iter().find(|s| s.id == id).map(|session| (index, session))
        })
    }
}
