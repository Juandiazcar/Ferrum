//! The action system (`docs/02` §7, command pattern): widgets never touch the network, files or
//! the socket; they return [`Action`]s that `ferrum-app` interprets.
//!
//! [`Command`]s are the user-facing actions of `docs/09` §7: each has a stable `snake_case`
//! name (the key of `keybindings.toml`), a title for the command palette, and a default chord
//! per platform family ([`COMMANDS`], `FR-UI-014`).

use std::time::Duration;

use ferrum_project::Axis;
use ferrum_proto::{ProjectId, SessionId, Viewport};
use ferrum_render::Rect;

use crate::edit::{PickPurpose, ProjectDraft, ProjectEdit};
use crate::geometry::Point;
use crate::layout::ResizeEdge;

/// A pane direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Left.
    Left,
    /// Right.
    Right,
    /// Up.
    Up,
    /// Down.
    Down,
}

/// A user-facing action with a shortcut (`docs/09` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Command {
    /// New session in the current project.
    NewSession,
    /// New project.
    NewProject,
    /// Close the focused session.
    CloseSession,
    /// Focus the next session.
    NextSession,
    /// Focus the previous session.
    PreviousSession,
    /// Focus session 1 to 9 of the project.
    GoToSession(u8),
    /// Show the next project.
    NextProject,
    /// Show the previous project.
    PreviousProject,
    /// Split the focused pane to the right.
    SplitRight,
    /// Split the focused pane down.
    SplitDown,
    /// Focus the pane in a direction.
    FocusPane(Direction),
    /// Zoom the focused pane.
    ZoomPane,
    /// Rename the focused session.
    RenameSession,
    /// Open the command palette.
    CommandPalette,
    /// Open the quick switch.
    QuickSwitch,
    /// Find in scrollback.
    Find,
    /// Copy the selection.
    Copy,
    /// Paste the clipboard.
    Paste,
    /// Larger font.
    FontBigger,
    /// Smaller font.
    FontSmaller,
    /// Font size from the settings.
    FontReset,
    /// Collapse or expand the sidebar.
    ToggleSidebar,
    /// Open the settings.
    Settings,
    /// Enter or leave fullscreen.
    ToggleFullscreen,
    /// Jump to the previous prompt.
    PromptPrevious,
    /// Jump to the next prompt.
    PromptNext,
    /// Send every key to the terminal (or stop doing so).
    PassThrough,
    /// Scroll the history up one page.
    ScrollPageUp,
    /// Scroll the history down one page.
    ScrollPageDown,
    /// Open the window menu (`docs/09` §1.1: `Alt+Space` on Windows/Linux).
    WindowMenu,
    /// Minimize the window.
    MinimizeWindow,
    /// Maximize or restore the window.
    MaximizeWindow,
    /// Close the window.
    CloseWindow,
    /// Give the keyboard to the chrome (titlebar controls and sidebar rows, `docs/09` §10).
    FocusChrome,
    /// Open the menu of the focused project, else of the one shown (`docs/09` §2 header menu).
    ProjectMenu,
    /// Move the focused project or session one place up or down (`FR-UI-003` by keyboard,
    /// `FR-UI-014`).
    MoveItem(Direction),
    /// Move the focused session to the end of the previous (`Left`) or next (`Right`) project.
    MoveToProject(Direction),
    /// Stop a daemon that refused this UI's protocol version and start a new one (`docs/02` §4).
    RestartDaemon,
}

/// One entry of the command table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandInfo {
    /// The command.
    pub command: Command,
    /// Its `keybindings.toml` name.
    pub name: &'static str,
    /// Its title in the command palette.
    pub title: &'static str,
    /// Default chord on Linux and Windows (`docs/09` §7); empty: none.
    pub chord: &'static str,
    /// Default chord on macOS (`docs/09` §7); empty: none.
    pub chord_mac: &'static str,
}

pub use table::COMMANDS;

impl Command {
    /// The command's table entry.
    pub fn info(self) -> Option<&'static CommandInfo> {
        COMMANDS.iter().find(|info| info.command == self)
    }
}

/// The mouse cursor shape the window should show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CursorIcon {
    /// The arrow.
    Default,
    /// A text beam (over the terminal).
    Text,
    /// A pointing hand (buttons).
    Pointer,
    /// A resize arrow for an edge or corner.
    Resize(ResizeEdge),
}

/// What a widget asks `ferrum-app` to do.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Action {
    /// Run a command.
    Command(Command),
    /// Minimize the window.
    Minimize,
    /// Maximize or restore the window.
    ToggleMaximize,
    /// Close the window.
    CloseWindow,
    /// Start moving the window with the pointer (titlebar drag region).
    DragWindow,
    /// Start resizing the window from an edge or corner.
    ResizeWindow(ResizeEdge),
    /// Open the platform's window menu at a point.
    WindowMenu(Point),
    /// Show this mouse cursor.
    SetCursor(CursorIcon),
    /// Send bytes to a session's program.
    Input {
        /// The session.
        session: SessionId,
        /// Encoded keys, mouse reports or text.
        bytes: Vec<u8>,
    },
    /// Show a session's history at `offset` lines above the live screen.
    Scroll {
        /// The session.
        session: SessionId,
        /// Lines above the live screen (0: live).
        offset: u32,
    },
    /// The pane's grid size changed.
    ResizeSession {
        /// The session.
        session: SessionId,
        /// Its new grid size.
        viewport: Viewport,
    },
    /// Show this session in the focused pane.
    FocusSession(SessionId),
    /// Where the input method should place its candidate window (the cursor cell).
    ImeArea(Rect),
    /// Copy text to the clipboard (text inputs).
    CopyText(String),
    /// The user resized the sidebar to this width in logical pixels (160–420, `docs/09` §1):
    /// remember it in the window state (`docs/02` §8 `window.toml`).
    SidebarResized(u32),
    /// Something changed on screen: request a frame.
    Redraw,
    /// Rename a session (`FR-UI-002`); empty: the default name again.
    RenameSession {
        /// The session.
        session: SessionId,
        /// The name.
        name: String,
    },
    /// Close a session (`docs/09` §2: middle-click).
    CloseSession(SessionId),
    /// Move a session to `index` in `project`'s sessions (`FR-UI-003`).
    MoveSession {
        /// The session.
        session: SessionId,
        /// The destination project.
        project: ProjectId,
        /// Position there.
        index: u32,
    },
    /// Move a project to `index` in the sidebar (`FR-UI-003`).
    ReorderProject {
        /// The project.
        project: ProjectId,
        /// New position.
        index: u32,
    },
    /// Change a project.
    EditProject(ProjectId, ProjectEdit),
    /// Create a project and open it (`FR-PROJ-002`, `docs/09` §3).
    CreateProject(ProjectDraft),
    /// A quick terminal in the synthetic *Scratch* project (`docs/09` §2 empty states).
    QuickTerminal,
    /// Open the native folder picker (ADR 0025: a helper process).
    PickFolders(PickPurpose),
    /// Check what these paths name and read their branches; the answers come back through
    /// [`WindowView::paths_inspected`](crate::WindowView::paths_inspected).
    InspectPaths(Vec<std::path::PathBuf>),
    /// Show a session in a new split (quick switch `Ctrl/Cmd+Enter`, `docs/09` §6).
    OpenInSplit(SessionId),
    /// Wake the window after `Duration` (the sidebar tooltip's delay): call
    /// [`WindowView::timer`](crate::WindowView::timer) then. A newer request replaces it.
    StartTimer(Duration),
    /// Attach a pane to its session at its grid size (the daemon answers with a `Snapshot`).
    AttachSession {
        /// The session.
        session: SessionId,
        /// The pane's grid size.
        viewport: Viewport,
    },
    /// A pane of this session went away: stop sending its frames.
    DetachSession(SessionId),
    /// Split the pane of `session` along `axis` with a new session of the project on its right
    /// or below it (`docs/09` §4 *Split right / down*).
    SplitPane {
        /// The pane split.
        session: SessionId,
        /// Its direction.
        axis: Axis,
    },
    /// Wake the window after `Duration` to step an animation: call
    /// [`WindowView::animate`](crate::WindowView::animate) then. A newer request replaces it.
    Animate(Duration),
}

mod table;
