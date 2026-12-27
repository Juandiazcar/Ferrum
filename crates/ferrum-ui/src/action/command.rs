//! The user-facing actions a shortcut or the palette runs (`docs/09` §7).

use super::{COMMANDS, Direction};
use crate::layout::Platform;

/// A user-facing action with a shortcut (`docs/09` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Command {
    /// New session in the current project.
    NewSession,
    /// New project.
    NewProject,
    /// New window, with a project that no other window shows (`FR-UI-018`).
    NewWindow,
    /// Close the focused session.
    CloseSession,
    /// Start the program of the focused session again, once it ended (`FR-SESS-006`).
    RestartSession,
    /// Open the settings at the profile of the focused session (`docs/09` §12).
    EditProfile,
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
    /// Take the focused pane out of the layout; its session goes on (`docs/09` §4, Q-60).
    HidePane,
    /// Move the focused pane's divider that way (`docs/09` §4 "keyboard resize").
    ResizePane(Direction),
    /// Share the space evenly between the panes (`docs/09` §4, the divider's double-click).
    EqualizePanes,
    /// Trade places with the next (`Right`) or previous (`Left`) pane (`FR-UI-004` "swap/move
    /// panes" by keyboard, `FR-UI-014`).
    SwapPane(Direction),
    /// Move the focused pane to that side of its neighbour that way (the keyboard form of
    /// dropping it on the neighbour's edge zone, `docs/09` §4, `FR-UI-014`).
    MovePane(Direction),
    /// Rename the focused session.
    RenameSession,
    /// Open the command palette.
    CommandPalette,
    /// Open the quick switch.
    QuickSwitch,
    /// Find in scrollback.
    Find,
    /// To the match after the current one, while the search bar is open.
    FindNext,
    /// To the match before the current one, while the search bar is open.
    FindPrevious,
    /// Match case in the open search bar, or not.
    FindCase,
    /// Take the open search bar's text as a regular expression, or not.
    FindRegex,
    /// Copy the selection.
    Copy,
    /// Paste the clipboard.
    Paste,
    /// Pick a link of the focused pane by keyboard, the last one first; `Enter` opens it
    /// (`FR-TERM-016`, maintainer decision Q-54).
    OpenLink,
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
    /// Back to the live screen (`docs/09` §5, the "scroll to bottom" chip).
    ScrollToBottom,
    /// Open the window menu (`docs/09` §1.1: `Alt+Space` on Windows/Linux).
    WindowMenu,
    /// Minimize the window.
    MinimizeWindow,
    /// Maximize or restore the window.
    MaximizeWindow,
    /// Close the window.
    CloseWindow,
    /// Close every window and end the app.
    Quit,
    /// Give the keyboard to the chrome (titlebar controls and sidebar rows, `docs/09` §10).
    FocusChrome,
    /// Open the menu of the focused project, else of the one shown (`docs/09` §2 header menu).
    ProjectMenu,
    /// Open the menu of the focused session (`docs/09` §4, the `…` of its pane).
    SessionMenu,
    /// Move the focused project or session one place up or down (`FR-UI-003` by keyboard,
    /// `FR-UI-014`).
    MoveItem(Direction),
    /// Move the focused session to the end of the previous (`Left`) or next (`Right`) project.
    MoveToProject(Direction),
    /// Export to a `.ferrum` archive (`FR-DATA-002`).
    ExportData,
    /// Import a `.ferrum` archive (`FR-DATA-003`).
    ImportData,
    /// Stop a daemon that refused this UI's protocol version and start a new one (`docs/02` §4).
    RestartDaemon,
    /// Open the folder of a configuration file that was set aside (`docs/09` §12).
    OpenBackupFolder,
    /// Close the notification of files set aside.
    DismissNotice,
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

impl CommandInfo {
    /// Whether the command does something on `platform`: the lists leave out one that does not.
    /// macOS has no window menu (winit's call does nothing there).
    pub(crate) fn is_on(&self, platform: Platform) -> bool {
        self.command != Command::WindowMenu || platform != Platform::Mac
    }
}

impl Command {
    /// The command's table entry.
    pub fn info(self) -> Option<&'static CommandInfo> {
        COMMANDS.iter().find(|info| info.command == self)
    }
}
