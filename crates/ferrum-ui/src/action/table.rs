//! The command table (`docs/09` §7, `FR-UI-014`): every command's name, title and default
//! chords.

use super::{Command, CommandInfo, Direction};
use crate::strings;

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
/// (`Ctrl+Shift+F6`, `Cmd+F6`) is PROVISIONAL, an open question in `docs/14`. Nor for the
/// keyboard forms of the sidebar's menu and drags (`FR-UI-014`: every UI action has a
/// shortcut): `project_menu` (`Shift+F10`, the platforms' context-menu chord), `move_item_*` and
/// `move_to_*_project` (`Alt+Shift+arrow`, `Cmd+Opt+Shift+arrow`) are PROVISIONAL too
/// (`PROGRESS.md`).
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
    info(Command::ProjectMenu, "project_menu", strings::PROJECT_MENU, ("Shift+F10", "Shift+F10")),
    info(
        Command::MoveItem(Direction::Up),
        "move_item_up",
        strings::MOVE_ITEM_UP,
        ("Alt+Shift+Up", "Cmd+Opt+Shift+Up"),
    ),
    info(
        Command::MoveItem(Direction::Down),
        "move_item_down",
        strings::MOVE_ITEM_DOWN,
        ("Alt+Shift+Down", "Cmd+Opt+Shift+Down"),
    ),
    info(
        Command::MoveToProject(Direction::Left),
        "move_to_previous_project",
        strings::MOVE_TO_PREVIOUS_PROJECT,
        ("Alt+Shift+Left", "Cmd+Opt+Shift+Left"),
    ),
    info(
        Command::MoveToProject(Direction::Right),
        "move_to_next_project",
        strings::MOVE_TO_NEXT_PROJECT,
        ("Alt+Shift+Right", "Cmd+Opt+Shift+Right"),
    ),
    info(Command::RestartDaemon, "restart_daemon", strings::RESTART_DAEMON, ("", "")),
];
