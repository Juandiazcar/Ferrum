//! Messages from the UI to the daemon (`docs/02` §4).
//!
//! Variants are appended, never reordered or removed, within a major protocol version: `postcard`
//! encodes a variant by its position (the golden vectors in `fixtures/proto/` pin it). `Hello`
//! stays variant 0 in every major (see the handshake module). User content is [`Text`] or
//! [`Bytes`], whose `Debug` prints only sizes.

use serde::{Deserialize, Serialize};

use crate::handshake::Hello;
use crate::list::List;
use crate::recipe::StoredRecipe;
use crate::redact::{Bytes, Text};
use crate::transfer::{ImportMode, StageScope};
use crate::types::{
    Layout, Point, ProjectId, Rgb, SearchOptions, SelectionKind, SessionId, SessionKind,
    StablePoint, Viewport,
};

/// A message from the UI to the daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ClientMessage {
    /// The first frame of every connection. Variant 0 in every major version.
    Hello(Hello),
    /// Show a session; the daemon replies with a `Snapshot` and then sends `Damage`.
    Attach {
        /// The session.
        session_id: SessionId,
        /// The size the UI shows it at.
        viewport: Viewport,
        /// History rows wanted above the screen (the daemon sends at most what it has).
        want_scrollback_rows: u16,
    },
    /// Stop showing a session (it keeps running and keeps sending `SessionEvent`s).
    Detach {
        /// The session.
        session_id: SessionId,
    },
    /// Bytes for the session's PTY, already encoded per the session's modes.
    Input {
        /// The session.
        session_id: SessionId,
        /// The bytes.
        bytes: Bytes,
    },
    /// The session's pane changed size.
    Resize {
        /// The session.
        session_id: SessionId,
        /// The new size.
        viewport: Viewport,
    },
    /// Show the screen `offset` lines up into the scrollback (0 is the live screen).
    Scroll {
        /// The session.
        session_id: SessionId,
        /// Lines above the live screen.
        offset: u32,
    },
    /// Change the selection by the rows of the screen. No daemon acts on it: `SelectStable` does.
    Select {
        /// The session.
        session_id: SessionId,
        /// What to do.
        action: ScreenSelectAction,
    },
    /// Search the session's scrollback; the search runs in the daemon (`FR-TERM-015`).
    Search {
        /// The session.
        session_id: SessionId,
        /// The text or regular expression.
        query: Text,
        /// Options.
        options: SearchOptions,
    },
    /// Start a session in a project.
    CreateSession {
        /// The project.
        project_id: ProjectId,
        /// What runs in it.
        kind: SessionKind,
        /// Index of the project root it starts in (`FR-PROJ-003`).
        root: u16,
    },
    /// Close a session and end its process.
    CloseSession {
        /// The session.
        session_id: SessionId,
    },
    /// Start an exited session again (`FR-SESS-006`).
    Restart {
        /// The session.
        session_id: SessionId,
    },
    /// Create a project from its root directories (`FR-PROJ-002`).
    CreateProject {
        /// Name.
        name: Text,
        /// Root directories.
        roots: List<Text>,
    },
    /// Change a project.
    UpdateProject {
        /// The project.
        project_id: ProjectId,
        /// The change.
        change: ProjectChange,
    },
    /// Rename a session (`FR-UI-002`).
    RenameSession {
        /// The session.
        session_id: SessionId,
        /// The new name.
        name: Text,
    },
    /// Move a session to `index` in a project's session list, possibly another project.
    MoveSession {
        /// The session.
        session_id: SessionId,
        /// The destination project.
        project_id: ProjectId,
        /// Position in that project's sessions.
        index: u32,
    },
    /// Move a project to `index` in the sidebar.
    ReorderProject {
        /// The project.
        project_id: ProjectId,
        /// New position.
        index: u32,
    },
    /// Store a project's layout.
    SaveLayout {
        /// The project.
        project_id: ProjectId,
        /// The layout.
        layout: Layout,
    },
    /// Reserved for Phase 2 agent messages (`docs/02` §9); a v1 peer never sends it.
    ReservedAgent(Bytes),
    /// Reserved for Phase 2 usage messages.
    ReservedUsage(Bytes),
    /// Reserved for Phase 2 vault messages.
    ReservedVault(Bytes),
    /// Create a project with every field the creation dialog sets, and open it: its startup
    /// recipe starts (protocol 1.3, `FR-PROJ-002`, `FR-PROJ-007`, `docs/09` §3). Answered with
    /// `Answered`.
    NewProject(NewProject),
    /// Remove a project: its sessions are closed and its file is deleted (protocol 1.3,
    /// `docs/09` §2 *Remove project*).
    RemoveProject {
        /// The project.
        project_id: ProjectId,
    },
    /// The window opens a project: when it has no session, its startup recipe starts, or one
    /// session in its first root when it has none (protocol 1.3, `FR-PROJ-007`). Answered with
    /// `Answered`.
    OpenProject {
        /// The project.
        project_id: ProjectId,
        /// The client's number for this request, echoed in `Answered`.
        request: u64,
    },
    /// Start a quick terminal in the synthetic project that holds them, which is created named
    /// `name` over `root` when there is none (protocol 1.3, `docs/09` §2 empty states). Answered
    /// with `Answered`.
    QuickTerminal {
        /// Name of the synthetic project if it must be created.
        name: Text,
        /// Its root directory if it must be created.
        root: Text,
        /// The client's number for this request, echoed in `Answered`.
        request: u64,
    },
    /// Create a project named `name` with the roots, color, icon and recipe of `project_id`,
    /// whose layout has the same shape with a new session in each pane, started where the
    /// session it copies started (protocol 1.3, `docs/09` §2 *Duplicate layout*). Answered with
    /// `Answered`.
    DuplicateLayout {
        /// The project copied.
        project_id: ProjectId,
        /// The new project's name.
        name: Text,
        /// The client's number for this request, echoed in `Answered`.
        request: u64,
    },
    /// Send the text of the session's selection (set with `SelectStable`) to copy it (protocol 1.4,
    /// `FR-UI-009`). Answered with `SelectionText`.
    CopySelection {
        /// The session.
        session_id: SessionId,
        /// The client's number for this request, echoed in `SelectionText`.
        request: u64,
    },
    /// The clipboard text a program asked for with OSC 52 and the user allowed it to read
    /// (protocol 1.4, `docs/10` §3 item 4). Ignored unless `request` is a pending read of the
    /// session (the latest one of each clipboard), so an approval never answers another read than the one the user saw.
    ClipboardReply {
        /// The session.
        session_id: SessionId,
        /// The number of the `ClipboardRequest::Load` approved.
        request: u64,
        /// The clipboard text.
        text: Text,
    },
    /// Change the selection by stable lines (protocol 1.4, `FR-TERM-014`).
    SelectStable {
        /// The session.
        session_id: SessionId,
        /// What to do.
        action: SelectAction,
    },
    /// Search the session's history and screen (protocol 1.5, `FR-TERM-015`); a newer search of
    /// the session ends an older one, which is then not answered. Answered with `Matches`. An empty
    /// query only ends the client's search and has no answer.
    Find {
        /// The session.
        session_id: SessionId,
        /// The client's number for this request, echoed in `Matches`.
        request: u64,
        /// The text or regular expression.
        query: Text,
        /// Options.
        options: SearchOptions,
    },
    /// List the prompts (`OSC 133;A`) in the session's history and screen, and the ones around
    /// `line` (protocol 1.5, `docs/09` §5). Answered with `Prompts`.
    ListPrompts {
        /// The session.
        session_id: SessionId,
        /// The client's number for this request, echoed in `Prompts`.
        request: u64,
        /// The stable line whose previous and next prompt are wanted.
        line: u64,
    },
    /// The session got the keyboard focus: the daemon reads the working directory of its
    /// foreground process where the system tells it and the shell never reported one (protocol
    /// 1.5, `docs/11` §2). A new directory comes as `SessionEvent::CwdChanged`.
    RefreshCwd {
        /// The session.
        session_id: SessionId,
    },
    /// Copy the projects into the staging directory of `transfer`, for an export (protocol 1.5,
    /// `FR-DATA-002`). Answered with `Transferred`.
    StageProjects {
        /// The client's number for this request, echoed in `Transferred`.
        request: u64,
        /// The transfer, which names its staging directory.
        transfer: u64,
        /// What to copy.
        scope: StageScope,
    },
    /// Import the projects of the staging directory of `transfer`, all or nothing (protocol 1.5,
    /// `FR-DATA-003`). Answered with `Transferred` once the files are in place and the projects
    /// announced; their sessions start after that.
    ImportProjects {
        /// The client's number for this request, echoed in `Transferred`.
        request: u64,
        /// The transfer, which names its staging directory and its backup.
        transfer: u64,
        /// Merge or replace.
        mode: ImportMode,
    },
    /// This client shows images, and its cells measure this many pixels (protocol 1.6): programs
    /// ask for it to size their images.
    CellSize {
        /// Width.
        width: u16,
        /// Height.
        height: u16,
    },
    /// Send pixels of an image from byte `offset` on (protocol 1.6). Answered with `ImageData`.
    GetImage {
        /// The session.
        session_id: SessionId,
        /// The image (`ImagePlacement::image`).
        image: u32,
        /// Bytes the client already has.
        offset: u32,
    },
    /// The user's settings file changed: read it again (protocol 1.7). The file is the daemon's
    /// own; nothing of it is in the message, and nothing answers it.
    ReloadSettings,
    /// Send the startup recipe of a project (protocol 1.7). Answered with `Recipe`.
    GetRecipe {
        /// The project.
        project_id: ProjectId,
    },
    /// Replace the startup recipe of a project if it still is `was` (protocol 1.7). Answered with
    /// `Recipe`: the new one, or the one there when it was another one or this one is not valid.
    SetRecipe {
        /// The project.
        project_id: ProjectId,
        /// The recipe the change was made to.
        was: Option<StoredRecipe>,
        /// The recipe now; none: the project opens with one session.
        recipe: Option<StoredRecipe>,
    },
    /// End every session, as `CloseSession` of each, and those that what this client asked for
    /// before still starts (protocol 1.9, `docs/09` §8 *Keep sessions running when the window
    /// closes*). An import under way starts none; its sessions stay listed and start when a client
    /// connects or opens a project. Answered with `Answered` once all that is done, after the last
    /// `Closed`; of two requests of a client that are not answered yet only the later one is.
    EndSessions {
        /// The client's number for this request, echoed in `Answered`.
        request: u64,
    },
}

impl ClientMessage {
    /// The session the message is about, if it is about one.
    pub fn session_id(&self) -> Option<SessionId> {
        match self {
            Self::Attach { session_id, .. }
            | Self::Detach { session_id }
            | Self::Input { session_id, .. }
            | Self::Resize { session_id, .. }
            | Self::Scroll { session_id, .. }
            | Self::Select { session_id, .. }
            | Self::Search { session_id, .. }
            | Self::Find { session_id, .. }
            | Self::ListPrompts { session_id, .. }
            | Self::RefreshCwd { session_id }
            | Self::GetImage { session_id, .. }
            | Self::SelectStable { session_id, .. }
            | Self::CopySelection { session_id, .. }
            | Self::ClipboardReply { session_id, .. }
            | Self::CloseSession { session_id }
            | Self::Restart { session_id }
            | Self::RenameSession { session_id, .. }
            | Self::MoveSession { session_id, .. } => Some(*session_id),
            _ => None,
        }
    }
}

/// A project to create (protocol 1.3, `docs/09` §3). Answered with `Answered`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewProject {
    /// The client's number for this request, echoed in `Answered`.
    pub request: u64,
    /// Name; empty: named after the first root (`FR-PROJ-002`).
    pub name: Text,
    /// Root directories.
    pub roots: List<Text>,
    /// Color.
    pub color: Rgb,
    /// Icon glyph, or none.
    pub icon: Option<Text>,
    /// Startup recipe, or none.
    pub recipe: Option<RecipeSpec>,
}

/// A startup recipe (`FR-PROJ-007`, `docs/09` §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeSpec {
    /// The sessions, in sidebar order.
    pub sessions: List<RecipeEntry>,
    /// How they are arranged.
    pub arrangement: Arrangement,
}

/// One session of a recipe: name, profile, root and startup command (`docs/09` §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecipeEntry {
    /// Session name.
    pub name: Text,
    /// Shell profile name; none: the default profile.
    pub profile: Option<Text>,
    /// Index of the project root it starts in.
    pub root: u16,
    /// Command typed into the shell once it starts.
    pub command: Option<Text>,
}

/// How a recipe's sessions are arranged (the presets of `docs/09` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum Arrangement {
    /// The first session is shown ("One terminal").
    Single,
    /// All side by side ("Front + back").
    SideBySide,
}

/// A selection change of `Select` (protocol 1.0), by the rows of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ScreenSelectAction {
    /// Start a selection at a point.
    Start {
        /// Where.
        point: Point,
        /// How it grows.
        kind: SelectionKind,
    },
    /// Move the selection's end to a point.
    Extend(Point),
    /// Remove the selection.
    Clear,
}

/// A selection change of `SelectStable` (protocol 1.4, `FR-TERM-014`), by stable lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SelectAction {
    /// Start a selection at a point.
    Start {
        /// Where.
        point: StablePoint,
        /// How it grows.
        kind: SelectionKind,
    },
    /// Move the selection's end to a point.
    Extend(StablePoint),
    /// Remove the selection.
    Clear,
}

/// A change to a project (`FR-PROJ-001`, `FR-UI-002`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ProjectChange {
    /// New name.
    Rename(Text),
    /// New color.
    Recolor(Rgb),
    /// New icon glyph, or none.
    SetIcon(Option<Text>),
    /// New root directories, 1 or more (protocol 1.3, `docs/09` §2 *Add directory*).
    SetRoots(List<Text>),
}
