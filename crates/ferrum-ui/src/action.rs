//! The action system (`docs/02` §7, command pattern): widgets never touch the network, files or
//! the socket; they return [`Action`]s that `ferrum-app` interprets.
//!
//! [`Command`]s are the user-facing actions of `docs/09` §7: each has a stable `snake_case`
//! name (the key of `keybindings.toml`), a title for the command palette, and a default chord
//! per platform family ([`COMMANDS`], `FR-UI-014`).

use ferrum_proto::{SessionId, Viewport};
use ferrum_render::Rect;

use crate::geometry::Point;
use crate::layout::ResizeEdge;
use crate::strings;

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

const fn info(
    command: Command,
    name: &'static str,
    title: &'static str,
    chords: (&'static str, &'static str),
) -> CommandInfo {
    CommandInfo { command, name, title, chord: chords.0, chord_mac: chords.1 }
}

/// Every command with its name, title and default chords (`docs/09` §7; §5 for the page scroll;
/// §1.1 for the window menu; FR-PROJ-006 for the quick switch, `docs/01` taking precedence over
/// `docs/09` §6–7). When two defaults collide, the entry listed first wins (PROVISIONAL, open
/// questions in `docs/14`). The window commands have no default chord of their own: the window
/// menu offers them. `docs/09` §7 lists no chord for `focus_chrome`; its default
/// (`Ctrl+Shift+F6`, `Cmd+F6`) is PROVISIONAL, an open question in `docs/14`.
pub const COMMANDS: &[CommandInfo] = &[
    info(Command::NewSession, "new_session", strings::NEW_SESSION, ("Ctrl+Shift+T", "Cmd+T")),
    info(Command::NewProject, "new_project", strings::NEW_PROJECT, ("Ctrl+Shift+N", "Cmd+Shift+N")),
    info(Command::CloseSession, "close_session", strings::CLOSE_SESSION, ("Ctrl+Shift+W", "Cmd+W")),
    info(Command::NextSession, "next_session", strings::NEXT_SESSION, ("Ctrl+Tab", "Ctrl+Tab")),
    info(
        Command::PreviousSession,
        "previous_session",
        strings::PREVIOUS_SESSION,
        ("Ctrl+Shift+Tab", "Ctrl+Shift+Tab"),
    ),
    info(Command::GoToSession(1), "go_to_session_1", strings::GO_TO_SESSION_1, ("Alt+1", "Cmd+1")),
    info(Command::GoToSession(2), "go_to_session_2", strings::GO_TO_SESSION_2, ("Alt+2", "Cmd+2")),
    info(Command::GoToSession(3), "go_to_session_3", strings::GO_TO_SESSION_3, ("Alt+3", "Cmd+3")),
    info(Command::GoToSession(4), "go_to_session_4", strings::GO_TO_SESSION_4, ("Alt+4", "Cmd+4")),
    info(Command::GoToSession(5), "go_to_session_5", strings::GO_TO_SESSION_5, ("Alt+5", "Cmd+5")),
    info(Command::GoToSession(6), "go_to_session_6", strings::GO_TO_SESSION_6, ("Alt+6", "Cmd+6")),
    info(Command::GoToSession(7), "go_to_session_7", strings::GO_TO_SESSION_7, ("Alt+7", "Cmd+7")),
    info(Command::GoToSession(8), "go_to_session_8", strings::GO_TO_SESSION_8, ("Alt+8", "Cmd+8")),
    info(Command::GoToSession(9), "go_to_session_9", strings::GO_TO_SESSION_9, ("Alt+9", "Cmd+9")),
    info(
        Command::NextProject,
        "next_project",
        strings::NEXT_PROJECT,
        ("Ctrl+Alt+Down", "Cmd+Opt+Down"),
    ),
    info(
        Command::PreviousProject,
        "previous_project",
        strings::PREVIOUS_PROJECT,
        ("Ctrl+Alt+Up", "Cmd+Opt+Up"),
    ),
    info(Command::SplitRight, "split_right", strings::SPLIT_RIGHT, ("Ctrl+Shift+D", "Cmd+D")),
    info(Command::SplitDown, "split_down", strings::SPLIT_DOWN, ("Ctrl+Shift+E", "Cmd+Shift+D")),
    info(
        Command::FocusPane(Direction::Left),
        "focus_pane_left",
        strings::FOCUS_PANE_LEFT,
        ("Alt+Left", "Cmd+Opt+Left"),
    ),
    info(
        Command::FocusPane(Direction::Right),
        "focus_pane_right",
        strings::FOCUS_PANE_RIGHT,
        ("Alt+Right", "Cmd+Opt+Right"),
    ),
    info(
        Command::FocusPane(Direction::Up),
        "focus_pane_up",
        strings::FOCUS_PANE_UP,
        ("Alt+Up", "Cmd+Opt+Up"),
    ),
    info(
        Command::FocusPane(Direction::Down),
        "focus_pane_down",
        strings::FOCUS_PANE_DOWN,
        ("Alt+Down", "Cmd+Opt+Down"),
    ),
    info(Command::ZoomPane, "zoom_pane", strings::ZOOM_PANE, ("Ctrl+Shift+Z", "Cmd+Shift+Enter")),
    info(Command::RenameSession, "rename_session", strings::RENAME_SESSION, ("F2", "F2")),
    info(
        Command::CommandPalette,
        "command_palette",
        strings::COMMAND_PALETTE,
        ("Ctrl+Shift+P", "Cmd+Shift+P"),
    ),
    info(Command::QuickSwitch, "quick_switch", strings::QUICK_SWITCH, ("Ctrl+P", "Cmd+P")),
    info(Command::Find, "find", strings::FIND, ("Ctrl+Shift+F", "Cmd+F")),
    info(Command::Copy, "copy", strings::COPY, ("Ctrl+Shift+C", "Cmd+C")),
    info(Command::Paste, "paste", strings::PASTE, ("Ctrl+Shift+V", "Cmd+V")),
    info(Command::FontBigger, "font_bigger", strings::FONT_BIGGER, ("Ctrl+=", "Cmd+=")),
    info(Command::FontSmaller, "font_smaller", strings::FONT_SMALLER, ("Ctrl+-", "Cmd+-")),
    info(Command::FontReset, "font_reset", strings::FONT_RESET, ("Ctrl+0", "Cmd+0")),
    info(
        Command::ToggleSidebar,
        "toggle_sidebar",
        strings::TOGGLE_SIDEBAR,
        ("Ctrl+Shift+B", "Cmd+B"),
    ),
    info(Command::Settings, "settings", strings::SETTINGS, ("Ctrl+,", "Cmd+,")),
    info(Command::ToggleFullscreen, "fullscreen", strings::FULLSCREEN, ("F11", "Ctrl+Cmd+F")),
    info(
        Command::PromptPrevious,
        "prompt_previous",
        strings::PROMPT_PREVIOUS,
        ("Ctrl+Shift+Up", "Cmd+Up"),
    ),
    info(Command::PromptNext, "prompt_next", strings::PROMPT_NEXT, ("Ctrl+Shift+Down", "Cmd+Down")),
    info(
        Command::PassThrough,
        "pass_through",
        strings::PASS_THROUGH,
        ("Ctrl+Shift+Esc", "Cmd+Opt+Esc"),
    ),
    info(
        Command::ScrollPageUp,
        "scroll_page_up",
        strings::SCROLL_PAGE_UP,
        ("Shift+PageUp", "Shift+PageUp"),
    ),
    info(
        Command::ScrollPageDown,
        "scroll_page_down",
        strings::SCROLL_PAGE_DOWN,
        ("Shift+PageDown", "Shift+PageDown"),
    ),
    info(Command::WindowMenu, "window_menu", strings::WINDOW_MENU, ("Alt+Space", "")),
    info(Command::MinimizeWindow, "minimize_window", strings::MINIMIZE_WINDOW, ("", "")),
    info(Command::MaximizeWindow, "maximize_window", strings::MAXIMIZE_WINDOW, ("", "")),
    info(Command::CloseWindow, "close_window", strings::CLOSE_WINDOW, ("", "")),
    info(Command::FocusChrome, "focus_chrome", strings::FOCUS_CHROME, ("Ctrl+Shift+F6", "Cmd+F6")),
    info(Command::RestartDaemon, "restart_daemon", strings::RESTART_DAEMON, ("", "")),
];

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
}
