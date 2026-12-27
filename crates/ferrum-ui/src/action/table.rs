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
/// `docs/09` §6–7). No two defaults of a platform are alike (a test checks it). The window
/// commands have no other default chord: the window menu offers them. `focus_chrome`
/// (`Ctrl+Shift+F6`, `Cmd+F6`) is the maintainer's decision Q-44; on macOS *Next / previous
/// project* is `Ctrl+Cmd+Down / Up`, so *Focus pane* keeps `Cmd+Opt+arrows` (Q-40). `docs/09` §7
/// lists no chord for the keyboard forms of the sidebar's menu and drags or of the pane edits
/// (`FR-UI-014`: every UI action has a shortcut); their defaults are PROVISIONAL
/// (`PROGRESS.md`), chosen by the §7 principle (`Ctrl+Shift+…` on Linux and Windows, never a
/// `Ctrl+Alt` chord, which is `AltGr` there; `Cmd` on macOS): `project_menu` (`Shift+F10`, the
/// platforms' context-menu chord), `move_item_*` and `move_to_*_project` (`Alt+Shift+arrow`,
/// `Cmd+Opt+Shift+arrow`), `resize_pane_left`/`_right` (`Ctrl+Shift+Left/Right`, as
/// `Ctrl+Shift+Up/Down` are prompt navigation `resize_pane_up`/`_down` are
/// `Ctrl+Shift+Home/End`; `Ctrl+Cmd+Shift+arrow` on macOS), `equalize_panes` (`Ctrl+Shift+G`,
/// `Ctrl+Cmd+Shift+E`), `swap_pane_previous`/`_next` (`Ctrl+Shift+PageUp/PageDown`,
/// `Ctrl+Cmd+Left/Right`), `move_pane_*` (`Ctrl+Shift+H/J/K/L`, `Ctrl+Cmd+H/J/K/L`: left,
/// down, up, right), `export_data` (`Ctrl+Shift+X`, `Cmd+Shift+E`) and `import_data`
/// (`Ctrl+Shift+I`, `Cmd+Shift+I`). So are those of the search bar's buttons, which act only while
/// it is open (otherwise the key is the program's): `find_next`/`find_previous`
/// (`Ctrl+Shift+F3`/`F2`, on the key other programs find with; `Cmd+G`/`Cmd+Shift+G`), `find_case`
/// and `find_regex` (`Ctrl+Shift+A`/`R`, `Cmd+Opt+C`/`R`), and that of the *Scroll to bottom* chip,
/// `scroll_to_bottom` (`Ctrl+Shift+M`, `Cmd+End`), which acts only while the view is scrolled back.
/// So is that of `new_window` (`FR-UI-018`): `Cmd+N`, the platform's chord, and `Ctrl+Shift+S`
/// ("show another"), as `Ctrl+Shift+N` is *New project*.
/// So is that of `restart_session` (`Ctrl+Shift+Enter`, `Cmd+Shift+R`), which acts only on a session
/// whose program ended, and that of `edit_profile` (`Ctrl+Shift+F9`, `Cmd+Shift+O`). So are those
/// of `open_backup_folder` and `dismiss_notice` (`Ctrl+Shift+F7`/`F8`, `Cmd+Shift+F7`/`F8`),
/// which act only while files set aside are told. So is that of `hide_pane` (`Ctrl+Shift+F5`, as no
/// letter is left; `Cmd+Shift+H`, beside the `Cmd+H` that hides the app), and that of `session_menu` (`Ctrl+Shift+F10`,
/// `Cmd+Shift+F10`, by the one of `project_menu`).
/// So are `quit` (`Cmd+Q`) and `minimize_window` (`Cmd+M`) on macOS, the platform's chords (`docs/07`
/// §2, `muda`); elsewhere they have none, for the window manager has its own.
/// `Ctrl+Shift+U` is left out: Linux input methods take it for Unicode entry.
pub const COMMANDS: &[CommandInfo] = &[
    info(Command::NewSession, "new_session", strings::NEW_SESSION, ("Ctrl+Shift+T", "Cmd+T")),
    info(Command::NewProject, "new_project", strings::NEW_PROJECT, ("Ctrl+Shift+N", "Cmd+Shift+N")),
    info(Command::NewWindow, "new_window", strings::NEW_WINDOW, ("Ctrl+Shift+S", "Cmd+N")),
    info(Command::CloseSession, "close_session", strings::CLOSE_SESSION, ("Ctrl+Shift+W", "Cmd+W")),
    info(
        Command::RestartSession,
        "restart_session",
        strings::ended::RESTART_SESSION,
        ("Ctrl+Shift+Enter", "Cmd+Shift+R"),
    ),
    info(
        Command::EditProfile,
        "edit_profile",
        strings::ended::EDIT_PROFILE,
        ("Ctrl+Shift+F9", "Cmd+Shift+O"),
    ),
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
        ("Ctrl+Alt+Down", "Ctrl+Cmd+Down"),
    ),
    info(
        Command::PreviousProject,
        "previous_project",
        strings::PREVIOUS_PROJECT,
        ("Ctrl+Alt+Up", "Ctrl+Cmd+Up"),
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
    info(Command::HidePane, "hide_pane", strings::HIDE_PANE, ("Ctrl+Shift+F5", "Cmd+Shift+H")),
    info(
        Command::ResizePane(Direction::Left),
        "resize_pane_left",
        strings::RESIZE_PANE_LEFT,
        ("Ctrl+Shift+Left", "Ctrl+Cmd+Shift+Left"),
    ),
    info(
        Command::ResizePane(Direction::Right),
        "resize_pane_right",
        strings::RESIZE_PANE_RIGHT,
        ("Ctrl+Shift+Right", "Ctrl+Cmd+Shift+Right"),
    ),
    info(
        Command::ResizePane(Direction::Up),
        "resize_pane_up",
        strings::RESIZE_PANE_UP,
        ("Ctrl+Shift+Home", "Ctrl+Cmd+Shift+Up"),
    ),
    info(
        Command::ResizePane(Direction::Down),
        "resize_pane_down",
        strings::RESIZE_PANE_DOWN,
        ("Ctrl+Shift+End", "Ctrl+Cmd+Shift+Down"),
    ),
    info(
        Command::EqualizePanes,
        "equalize_panes",
        strings::EQUALIZE_PANES,
        ("Ctrl+Shift+G", "Ctrl+Cmd+Shift+E"),
    ),
    info(
        Command::SwapPane(Direction::Right),
        "swap_pane_next",
        strings::SWAP_PANE_NEXT,
        ("Ctrl+Shift+PageDown", "Ctrl+Cmd+Right"),
    ),
    info(
        Command::SwapPane(Direction::Left),
        "swap_pane_previous",
        strings::SWAP_PANE_PREVIOUS,
        ("Ctrl+Shift+PageUp", "Ctrl+Cmd+Left"),
    ),
    info(
        Command::MovePane(Direction::Left),
        "move_pane_left",
        strings::MOVE_PANE_LEFT,
        ("Ctrl+Shift+H", "Ctrl+Cmd+H"),
    ),
    info(
        Command::MovePane(Direction::Down),
        "move_pane_down",
        strings::MOVE_PANE_DOWN,
        ("Ctrl+Shift+J", "Ctrl+Cmd+J"),
    ),
    info(
        Command::MovePane(Direction::Up),
        "move_pane_up",
        strings::MOVE_PANE_UP,
        ("Ctrl+Shift+K", "Ctrl+Cmd+K"),
    ),
    info(
        Command::MovePane(Direction::Right),
        "move_pane_right",
        strings::MOVE_PANE_RIGHT,
        ("Ctrl+Shift+L", "Ctrl+Cmd+L"),
    ),
    info(Command::RenameSession, "rename_session", strings::RENAME_SESSION, ("F2", "F2")),
    info(
        Command::CommandPalette,
        "command_palette",
        strings::COMMAND_PALETTE,
        ("Ctrl+Shift+P", "Cmd+Shift+P"),
    ),
    info(Command::QuickSwitch, "quick_switch", strings::QUICK_SWITCH, ("Ctrl+P", "Cmd+P")),
    info(Command::Find, "find", strings::FIND, ("Ctrl+Shift+F", "Cmd+F")),
    info(Command::FindNext, "find_next", strings::FIND_NEXT, ("Ctrl+Shift+F3", "Cmd+G")),
    info(
        Command::FindPrevious,
        "find_previous",
        strings::FIND_PREVIOUS,
        ("Ctrl+Shift+F2", "Cmd+Shift+G"),
    ),
    info(Command::FindCase, "find_case", strings::FIND_CASE, ("Ctrl+Shift+A", "Cmd+Opt+C")),
    info(Command::FindRegex, "find_regex", strings::FIND_REGEX, ("Ctrl+Shift+R", "Cmd+Opt+R")),
    info(Command::Copy, "copy", strings::COPY, ("Ctrl+Shift+C", "Cmd+C")),
    info(Command::Paste, "paste", strings::PASTE, ("Ctrl+Shift+V", "Cmd+V")),
    info(Command::OpenLink, "open_link", strings::OPEN_LINK, ("Ctrl+Shift+Y", "Cmd+Shift+Y")),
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
    info(
        Command::ScrollToBottom,
        "scroll_to_bottom",
        strings::SCROLL_TO_BOTTOM,
        ("Ctrl+Shift+M", "Cmd+End"),
    ),
    info(Command::WindowMenu, "window_menu", strings::WINDOW_MENU, ("Alt+Space", "")),
    info(Command::MinimizeWindow, "minimize_window", strings::MINIMIZE_WINDOW, ("", "Cmd+M")),
    info(Command::MaximizeWindow, "maximize_window", strings::MAXIMIZE_WINDOW, ("", "")),
    info(Command::CloseWindow, "close_window", strings::CLOSE_WINDOW, ("", "")),
    info(Command::Quit, "quit", strings::menu::QUIT, ("", "Cmd+Q")),
    info(Command::FocusChrome, "focus_chrome", strings::FOCUS_CHROME, ("Ctrl+Shift+F6", "Cmd+F6")),
    info(Command::ProjectMenu, "project_menu", strings::PROJECT_MENU, ("Shift+F10", "Shift+F10")),
    info(
        Command::SessionMenu,
        "session_menu",
        strings::SESSION_MENU,
        ("Ctrl+Shift+F10", "Cmd+Shift+F10"),
    ),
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
    info(
        Command::ExportData,
        "export_data",
        strings::transfer::EXPORT_DATA,
        ("Ctrl+Shift+X", "Cmd+Shift+E"),
    ),
    info(
        Command::ImportData,
        "import_data",
        strings::transfer::IMPORT_DATA,
        ("Ctrl+Shift+I", "Cmd+Shift+I"),
    ),
    info(Command::RestartDaemon, "restart_daemon", strings::RESTART_DAEMON, ("", "")),
    info(
        Command::OpenBackupFolder,
        "open_backup_folder",
        strings::OPEN_BACKUP_FOLDER,
        ("Ctrl+Shift+F7", "Cmd+Shift+F7"),
    ),
    info(
        Command::DismissNotice,
        "dismiss_notice",
        strings::DISMISS_NOTICE,
        ("Ctrl+Shift+F8", "Cmd+Shift+F8"),
    ),
];
