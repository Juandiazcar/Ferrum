//! Messages from the daemon to the UI (`docs/02` §4).
//!
//! Variants are appended, never reordered or removed, within a major protocol version (the golden
//! vectors in `fixtures/proto/` pin their positions). `Welcome` and `Refused` stay variants 0 and
//! 1 in every major (see the handshake module). User content is [`Text`] or a [`RowBlock`], whose
//! `Debug` prints only sizes.
//!
//! # Sequences
//!
//! - **Connect** (`FR-SESS-002`): after `Welcome` the daemon sends its whole state, one message
//!   per item so that no message nests lists inside lists: a `ProjectEvent::Created` for every
//!   project in sidebar order (each with all of its fields, its ordered sessions and its layout),
//!   then a `SessionEvent` with `SessionEvent::Created` for every session, then `Synced`.
//! - **Attach**: a `Snapshot`, the full screen for the viewport (`docs/02` §4): the metadata and
//!   the screen rows that fit its block. Screen rows that did not fit (`has_more`) and up to
//!   `want_scrollback_rows` history rows (`history_rows`) follow in `Rows` messages.
//! - **Damage**: one `Damage` per frame interval; when its rows do not fit one frame
//!   ([`RowBlock::push_row`] returns `BlockFull`), the daemon sends several, all but the last
//!   with `has_more` set and only the first with a `scroll_delta`; the UI paints after the last.

use serde::{Deserialize, Serialize};

use crate::block::RowBlock;
use crate::client::ProjectChange;
use crate::handshake::Refusal;
use crate::image::ImagePlacement;
use crate::list::List;
use crate::recipe::StoredRecipe;
use crate::redact::{Bytes, Text};
use crate::search::{FindOutcome, SearchMatch, StableMatch};
use crate::transfer::TransferResult;
use crate::types::{
    ClipboardRequest, Cursor, Layout, Percent, ProgressState, ProjectId, Rgb, RowRegion,
    SelectionSpan, SessionId, SessionKind, SessionStatus, TerminalModes, Viewport,
};
use crate::version::ProtocolVersion;

/// A message from the daemon to the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DaemonMessage {
    /// The `Hello` was accepted; both sides use `protocol_version` from now on. Variant 0 in every
    /// major version.
    Welcome {
        /// The negotiated version.
        protocol_version: ProtocolVersion,
    },
    /// The `Hello` was refused; the daemon closes the connection. Variant 1 in every major
    /// version.
    Refused(Refusal),
    /// The daemon has sent its whole state after `Welcome` (see the module docs).
    Synced,
    /// The full screen of a session for a viewport, the answer to `Attach`.
    Snapshot(Snapshot),
    /// Rows of a snapshot that did not fit the `Snapshot`, and its history rows.
    Rows {
        /// The session.
        session_id: SessionId,
        /// Screen or history rows.
        region: RowRegion,
        /// The rows.
        rows: RowBlock,
    },
    /// What changed on a visible session since the last frame, coalesced.
    Damage(Damage),
    /// Something happened to a session; sent for every session, visible or not.
    SessionEvent {
        /// The session.
        session_id: SessionId,
        /// What happened.
        event: SessionEvent,
    },
    /// A project changed.
    ProjectEvent(ProjectEvent),
    /// A project's layout changed.
    LayoutEvent {
        /// The project.
        project_id: ProjectId,
        /// The new layout.
        layout: Layout,
    },
    /// Reserved for Phase 2 agent messages (`docs/02` §9); a v1 peer never sends it.
    ReservedAgent(Bytes),
    /// Reserved for Phase 2 usage messages.
    ReservedUsage(Bytes),
    /// Reserved for Phase 2 vault messages.
    ReservedVault(Bytes),
    /// The matches of a `Search` (protocol 1.1, `FR-TERM-015`), in order from the oldest line;
    /// a match spans soft-wrapped rows when the text does.
    SearchResults {
        /// The session.
        session_id: SessionId,
        /// The matches, at most [`MAX_LIST_ITEMS`](crate::MAX_LIST_ITEMS).
        matches: List<SearchMatch>,
        /// More matches exist than the list holds.
        is_truncated: bool,
    },
    /// A configuration or project file could not be used and was set aside; defaults or the
    /// remaining projects were loaded (protocol 1.1, `docs/02` §8 and §10: the UI notifies with
    /// the path).
    FileSetAside {
        /// The file that could not be used.
        path: Text,
        /// Where it was moved.
        backup: Text,
    },
    /// The history rows of a scroll position (protocol 1.2, the answer to `Scroll`): rows
    /// `start ..` of the history, row `y` of `rows` being history row `start + y` (history row 0
    /// is the line just above the screen), and the history's length then. Sent even when the
    /// window lies past the end of the history (no rows), so the UI always learns where it ends;
    /// a window that does not fit one frame goes out as several, all but the last with
    /// `has_more`. Clients that negotiated 1.1 get `Rows` of `RowRegion::History` instead.
    HistoryWindow {
        /// The session.
        session_id: SessionId,
        /// History index of row `y = 0` of `rows`.
        start: u32,
        /// History rows the session holds.
        total: u32,
        /// The rows, `y` relative to `start`.
        rows: RowBlock,
        /// More rows of the same window follow.
        has_more: bool,
    },
    /// The client's request `request` (`NewProject`, `OpenProject`, `QuickTerminal`,
    /// `DuplicateLayout`) was handled (protocol 1.3). Sent to that client only, after every
    /// event the request caused, so the window shows `session`: the first session it started,
    /// none when it was refused or started none.
    Answered {
        /// The client's number for the request.
        request: u64,
        /// The session to show.
        session: Option<SessionId>,
    },
    /// The session's selection as this client shows it (protocol 1.4, `FR-TERM-014`), in the
    /// line coordinates of the frame sent just before it; `None`: no selection. Sent when it
    /// changes: after a `Select`, and after a frame whose scroll moved it.
    Selection {
        /// The session.
        session_id: SessionId,
        /// The cells selected.
        span: Option<SelectionSpan>,
    },
    /// The text of a session's selection, answering `CopySelection` (protocol 1.4). At most
    /// [`MAX_SELECTION_TEXT_BYTES`]; a longer selection is cut there and `is_truncated` set.
    SelectionText {
        /// The client's number of the `CopySelection`.
        request: u64,
        /// The text.
        text: Text,
        /// The selection held more than [`MAX_SELECTION_TEXT_BYTES`].
        is_truncated: bool,
    },
    /// A program asked to write or read the clipboard with OSC 52 (protocol 1.4, `docs/10` §3
    /// item 4); the UI's policy decides. A read is answered with `ClipboardReply`.
    Clipboard {
        /// The session.
        session_id: SessionId,
        /// What the program asked.
        request: ClipboardRequest,
    },
    /// The stable line of the top screen row in the frame that follows (the next `Snapshot` or
    /// `Damage` of the session; protocol 1.4). Sent when it changed. The client adds its rows to
    /// it to say where it selects ([`StablePoint`](crate::StablePoint)), so a click lands on the
    /// text the user saw however much was written since.
    ScreenTop {
        /// The session.
        session_id: SessionId,
        /// Which numbering `line` belongs to: a resize or a restart numbers the lines anew.
        numbering: u32,
        /// The line number.
        line: u64,
    },
    /// The matches of a `Find` (protocol 1.5, `FR-TERM-015`), in order from the oldest line, by
    /// stable lines ([`StablePoint`](crate::StablePoint)): they name the same text however much
    /// is written since.
    Matches {
        /// The session.
        session_id: SessionId,
        /// The client's number of the `Find`.
        request: u64,
        /// The numbering of the lines (`ScreenTop`).
        numbering: u32,
        /// How the search ended.
        outcome: FindOutcome,
        /// The matches: the newest ones, at most [`MAX_LIST_ITEMS`](crate::MAX_LIST_ITEMS).
        matches: List<StableMatch>,
    },
    /// The prompts of a session, answering `ListPrompts` (protocol 1.5), by stable lines.
    Prompts {
        /// The session.
        session_id: SessionId,
        /// The client's number of the `ListPrompts`.
        request: u64,
        /// The numbering of the lines (`ScreenTop`).
        numbering: u32,
        /// The oldest line the session holds.
        first_line: u64,
        /// The last prompt above the line asked for.
        previous: Option<u64>,
        /// The first prompt below the line asked for.
        next: Option<u64>,
        /// The prompts, oldest first; when there are more than
        /// [`MAX_LIST_ITEMS`](crate::MAX_LIST_ITEMS), an even sample of them.
        lines: List<u64>,
    },
    /// The end of the client's `StageProjects` or `ImportProjects` (protocol 1.5). Sent to that
    /// client only.
    Transferred {
        /// The client's number for the request.
        request: u64,
        /// How it ended.
        result: TransferResult,
    },
    /// The images of a session, in drawing order (protocol 1.6): all of them, whenever one
    /// changes. Sent before the rows they are drawn with (a `Snapshot` or `Damage`, though it may
    /// hold no row); never for a session that had none.
    Images {
        /// The session.
        session_id: SessionId,
        /// The numbering of the lines (`ScreenTop`).
        numbering: u32,
        /// Where the images are.
        placements: List<ImagePlacement>,
    },
    /// Pixels of an image, answering `GetImage` (protocol 1.6): premultiplied RGBA, row by row.
    ImageData {
        /// The session.
        session_id: SessionId,
        /// The image.
        image: u32,
        /// Width and height of its pixels; 0 when the daemon does not hold it any more.
        size: (u32, u32),
        /// Its width and height as the program sent it: `ImagePlacement::source` refers to it.
        original: (u32, u32),
        /// Position of the first of `bytes`.
        offset: u32,
        /// At most [`MAX_IMAGE_PIECE_BYTES`](crate::MAX_IMAGE_PIECE_BYTES).
        bytes: Bytes,
    },
    /// The startup recipe stored for a project, answering `GetRecipe` and `SetRecipe` (protocol
    /// 1.7). Sent to that client only, one for each request.
    Recipe {
        /// The project.
        project_id: ProjectId,
        /// Its recipe; none when it has none, or is gone.
        recipe: Option<StoredRecipe>,
    },
}

/// The most text a [`DaemonMessage::SelectionText`] carries: 1 MB, so the whole message stays
/// below the daemon's output limit for one client (1 MiB, `ferrum-daemon` `client.rs`) with room
/// for its header, and a copy never costs the client its connection (`docs/02` §4).
pub const MAX_SELECTION_TEXT_BYTES: usize = 1_000_000;

/// The full screen of a session for a viewport: its metadata and the screen rows that fit one
/// block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// The session.
    pub session_id: SessionId,
    /// The size the rows are laid out at.
    pub viewport: Viewport,
    /// The cursor.
    pub cursor: Cursor,
    /// The modes.
    pub modes: TerminalModes,
    /// The window title.
    pub title: Text,
    /// Screen rows; `y` is the screen row. The rows that do not fit this block follow in `Rows`
    /// messages with `RowRegion::Screen`.
    pub rows: RowBlock,
    /// Screen rows follow in `Rows` messages because they did not fit `rows`.
    pub has_more: bool,
    /// History rows that follow in `Rows` messages with `RowRegion::History` (at most
    /// `want_scrollback_rows`).
    pub history_rows: u16,
}

/// What changed on a visible session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Damage {
    /// The session.
    pub session_id: SessionId,
    /// The changed screen rows; `y` is the screen row.
    pub rows: RowBlock,
    /// The cursor.
    pub cursor: Cursor,
    /// Lines the screen scrolled up (positive) or down (negative) before `rows` apply.
    pub scroll_delta: i32,
    /// The modes, when they changed.
    pub modes: Option<TerminalModes>,
    /// More `Damage` of the same frame follows.
    pub has_more: bool,
}

/// A session as the UI lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    /// The project it belongs to.
    pub project_id: ProjectId,
    /// What runs in it.
    pub kind: SessionKind,
    /// The name the user gave it, if any (`FR-UI-002`).
    pub name: Option<Text>,
    /// The window title.
    pub title: Text,
    /// Running, exited or killed (`FR-SESS-006`).
    pub status: SessionStatus,
}

/// Something that happened to a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SessionEvent {
    /// The session exists: created now, or listed after `Welcome`.
    Created(SessionInfo),
    /// The session was closed.
    Closed,
    /// The user renamed the session.
    Renamed(Text),
    /// New title.
    Title(Text),
    /// BEL.
    Bell,
    /// New working directory (`OSC 7`), as the URI the shell sent.
    CwdChanged(Text),
    /// The process exited by itself, with its exit code when the OS reported one.
    Exited {
        /// Exit code.
        code: Option<i32>,
    },
    /// The process was killed (`FR-SESS-006`).
    Killed,
    /// Output arrived while the session was not visible.
    Activity,
    /// Progress (`OSC 9;4`).
    Progress {
        /// State.
        state: ProgressState,
        /// Percentage.
        value: Percent,
    },
    /// The daemon stopped the session after an internal error in its terminal state (protocol
    /// 1.1, `docs/02` §10: the failure is isolated to this session; the process was ended).
    Failed {
        /// What failed, in words fixed by the daemon (never terminal content).
        error: Text,
    },
    /// Spilling history to disk stopped for this session (disk full or cap): the oldest lines
    /// are dropped from now on (protocol 1.1, `docs/02` §10: "user notified once").
    SpillDisabled,
    /// The session's process started (protocol 1.3, `docs/09` §2 tooltip: profile, PID and
    /// uptime). A client that connects later is told it too, also of a process that is over.
    Started {
        /// Its process id.
        pid: u32,
        /// When it started, in seconds since the Unix epoch.
        started_at: u64,
        /// The name of the shell profile it started with, or of the login shell. An older daemon
        /// leaves out that of the default profile.
        profile: Option<Text>,
    },
    /// The session's process could not be started (protocol 1.8, `docs/09` §12): it stays listed as
    /// exited, to start again with `Restart`.
    StartFailed {
        /// Why, in words of the daemon or the system.
        reason: Text,
        /// The command that did not start.
        command: Text,
        /// As in `Started`.
        profile: Option<Text>,
    },
    /// The session's shell began to run a command, or is back at its prompt (protocol 1.8, from
    /// the marks of `OSC 133`; `FR-UI-015`). Sent when it changes.
    Command {
        /// Whether one runs.
        is_running: bool,
    },
    /// The file name of the program the session was started with (protocol 1.10), after `Created`:
    /// paths are quoted for this shell (`FR-UI-010`), whatever its profile says or is called since.
    Program(Text),
}

/// A project with every field of `FR-PROJ-001`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    /// The project.
    pub project_id: ProjectId,
    /// Name.
    pub name: Text,
    /// Color.
    pub color: Rgb,
    /// Icon glyph.
    pub icon: Option<Text>,
    /// Root directories, 1 or more.
    pub roots: List<Text>,
    /// Its sessions, in order.
    pub sessions: List<SessionId>,
    /// Its layout.
    pub layout: Layout,
}

/// A change to a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ProjectEvent {
    /// The project exists: created now, or listed after `Welcome`.
    Created(ProjectInfo),
    /// A project was changed.
    Updated {
        /// The project.
        project_id: ProjectId,
        /// The change.
        change: ProjectChange,
    },
    /// A project moved in the sidebar.
    Reordered {
        /// The project.
        project_id: ProjectId,
        /// New position.
        index: u32,
    },
    /// A session moved, possibly to another project.
    SessionMoved {
        /// The session.
        session_id: SessionId,
        /// The destination project.
        project_id: ProjectId,
        /// Position in that project's sessions.
        index: u32,
    },
    /// A project was removed, with its sessions (protocol 1.3).
    Removed {
        /// The project.
        project_id: ProjectId,
    },
}
