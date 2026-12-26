//! Every user-facing string of the UI (`docs/09` §11: one `strings` module, English, ready for
//! localization; no sentence is built by concatenation).

pub mod close;
pub mod ended;
pub mod menu;
pub mod settings;
pub mod transfer;

/// The brand wordmark (`docs/spec/docs/design/brand.md`: lowercase).
pub const WORDMARK: &str = "ferrum";
/// Separator between the wordmark and the project name in the titlebar.
pub const TITLE_SEPARATOR: &str = "·";
/// The titlebar's palette button (`docs/09` §1; three periods: the embedded font's subset has
/// no U+2026, and a missing glyph would start a system font scan).
pub const SEARCH_OR_RUN: &str = "Search or run a command...";
/// The sidebar header (`docs/09` §1).
pub const PROJECTS: &str = "PROJECTS";
/// The sidebar's new-project button (`docs/09` §1).
pub const NEW_PROJECT_BUTTON: &str = "+ New project";
/// Status bar: the session count when it is one (a whole phrase per plural form).
pub const SESSIONS_ONE: &str = "1 session";
/// Status bar: the session count otherwise; [`COUNT`] stands for the number.
pub const SESSIONS_MANY: &str = "{n} sessions";
/// Status bar: Ferrum's memory (`docs/09` §1: "ferrum 38 MB"); [`COUNT`] stands for the
/// megabytes.
pub const MEMORY: &str = "ferrum {n} MB";
/// A session's name when neither the user nor (allowed) its program named it (`docs/09` §2:
/// "profile name + cwd basename"); [`PROFILE`] and [`DIR`] stand for them.
pub const PROFILE_AND_DIR: &str = "{profile} · {dir}";
/// The profile placeholder of [`PROFILE_AND_DIR`].
pub const PROFILE: &str = "{profile}";
/// The directory placeholder of [`PROFILE_AND_DIR`].
pub const DIR: &str = "{dir}";
/// The placeholder of the templates above.
pub const COUNT: &str = "{n}";
/// The rail's new-project button (`docs/09` §1: the `＋` of the mockup, in the embedded font's
/// subset as `+`).
pub const NEW_PROJECT_RAIL: &str = "+";
/// Shown while the daemon is not connected (`docs/09` §12).
pub const RECONNECTING: &str = "Reconnecting...";
/// Status bar: the running daemon refused this UI's protocol version (`docs/02` §4); [`COUNT`]
/// stands for the daemon's version. Clicking the bar (or the *Restart daemon* command) restarts
/// it.
pub const DAEMON_REFUSED: &str =
    "The running daemon speaks protocol {n}, not this version's. Click here to restart it.";
/// Notification: files were unusable (`docs/02` §10); each one's path and backup follow.
pub const SET_ASIDE: &str = "Files that could not be read were set aside, and Ferrum goes on \
     without them:";
/// Where a file of [`SET_ASIDE`] is now; [`NAME`] stands for the backup's name.
pub const SET_ASIDE_BACKUP: &str = "kept as {name}";
/// Notification: the history of the sessions named next is not kept on disk any more
/// (`docs/02` §10).
pub const UNSPILLED: &str = "The history of these sessions could not be written to disk. Only \
     what fits in memory is kept, and older lines are dropped:";
/// The files of [`SET_ASIDE`] or sessions of [`UNSPILLED`] not named ([`COUNT`]).
pub const SET_ASIDE_MORE: &str = "and {n} more";
/// Button and command title.
pub const OPEN_BACKUP_FOLDER: &str = "Open backup folder";
/// Button that closes a notification.
pub const DISMISS: &str = "Dismiss";
/// Command title of [`DISMISS`].
pub const DISMISS_NOTICE: &str = "Dismiss the notice";
/// Command title.
pub const RESTART_DAEMON: &str = "Restart daemon";

/// Paste confirmation title (`docs/09` §5); [`COUNT`] stands for the lines.
pub const PASTE_LINES: &str = "Paste {n} lines?";
/// Why the paste of [`PASTE_LINES`] asks.
pub const PASTE_LINES_WHY: &str =
    "The program did not ask for bracketed paste: each line runs as it arrives.";
/// Large paste confirmation title (`docs/09` §12); [`COUNT`] stands for the size in MB.
pub const PASTE_LARGE: &str = "Paste {n} MB of text?";
/// Why the paste of [`PASTE_LARGE`] asks.
pub const PASTE_LARGE_WHY: &str = "A paste this large can take the program a while to read.";
/// Status bar: a paste over the limit was not sent; [`COUNT`] stands for its size in MB and
/// [`LIMIT`] for the limit (`terminal.paste_limit_mb`).
pub const PASTE_TOO_LARGE: &str =
    "Paste not sent: {n} MB is over the {limit} MB limit (Settings, Terminal, paste limit).";
/// Stands for the limit in [`PASTE_TOO_LARGE`].
pub const LIMIT: &str = "{limit}";
/// Status bar: a dropped or pasted path is not valid text in this system's encoding, so it
/// cannot be quoted for the shell without changing it (`docs/11` §4: never lossy).
pub const PATH_NOT_TEXT: &str = "Not pasted: a file name is not valid text and cannot be quoted.";
/// Status bar: a session was not moved to a project; [`COUNT`] stands for the limit.
pub const PROJECT_FULL: &str = "Not moved: the session limit is {n} (Settings, Projects).";
/// Status bar: a session was not started in a project; [`COUNT`] stands for the limit.
pub const NO_ROOM_FOR_SESSION: &str = "Not started: the session limit is {n} (Settings, Projects).";
/// Status bar: a project would have too many folders; [`COUNT`] stands for the limit.
pub const TOO_MANY_FOLDERS: &str = "Too many folders: the limit is {n} (Settings, Projects).";
/// Status bar: a new project's recipe is too long; [`COUNT`] stands for the limit.
pub const RECIPE_TOO_LONG: &str = "Too many sessions: the limit is {n} (Settings, Projects).";
/// Status bar: the daemon started no session where one was asked for.
pub const NOTHING_STARTED: &str = "Nothing started: over a limit? (Settings, Projects)";
/// Status bar: the daemon did not tell what shell the session runs (an older one), and a dropped or
/// pasted path has characters that a shell could run (`docs/10` §3 item 5).
pub const SHELL_NOT_KNOWN: &str =
    "Not pasted: this session's shell is not known, so the file name cannot be quoted safely.";
/// Status bar: a paste that asks for a confirmation came while a dialog, a menu, a rename or the
/// picking of a link had the keyboard.
pub const PASTE_BUSY: &str =
    "Not pasted: it needs your confirmation, and you were busy. Paste again.";
/// Status bar: a program wrote the clipboard (OSC 52, `docs/10` §3 item 4); [`COUNT`] stands
/// for the session's name.
pub const CLIPBOARD_SET: &str = "{n} set the clipboard.";
/// OSC 52 read confirmation title (`docs/10` §3 item 4: the `ask` policy).
pub const CLIPBOARD_READ: &str = "Allow a clipboard read?";
/// Why [`CLIPBOARD_READ`] asks; [`COUNT`] stands for the session's name.
pub const CLIPBOARD_READ_WHY: &str = "{n} asks to read the clipboard.";
/// The button that allows it.
pub const ALLOW: &str = "Allow";
/// Status bar: a copy was cut at the limit (`ferrum_proto::MAX_SELECTION_TEXT_BYTES`).
pub const COPY_TRUNCATED: &str = "Copied the first 1 MB of the selection.";
/// Status bar: the user allowed a program to read the clipboard, which holds more than an answer
/// carries (`docs/10` §3 item 4: 1 MB of payload); the program got an empty one.
pub const ANSWER_TOO_LARGE: &str = "The clipboard is too large for the program: it got nothing.";
/// Status bar: a link whose scheme may not open (`docs/10` §3 item 6); [`COUNT`] stands for the
/// scheme.
pub const LINK_REFUSED: &str = "{n} links do not open (Settings, Terminal, URL schemes).";
/// Status bar: a `file:` link names another computer (`docs/10` §3 item 6).
pub const FILE_ELSEWHERE: &str = "Not opened: the link names a file on another computer.";
/// Status bar: a relative path was clicked and the session's directory is not known.
pub const DIRECTORY_UNKNOWN: &str = "Not opened: the session's current directory is not known.";
/// Status bar: the editor command uses `$EDITOR` and it is not set.
pub const EDITOR_UNSET: &str = "Not opened: $EDITOR is not set (Settings, Terminal, editor).";
/// Status bar: the program that opens a link or the editor did not start.
pub const OPEN_FAILED: &str = "Not opened: the program for this link did not start.";
/// Status bar: *Open link* found none in the focused pane.
pub const NO_LINK: &str = "No link in this pane.";
/// Search bar input hint.
pub const HINT_SEARCH: &str = "Find";
/// Search bar toggle: match case.
pub const SEARCH_CASE: &str = "Aa";
/// Search bar toggle: the text is a regular expression.
pub const SEARCH_REGEX: &str = ".*";
/// Search bar: which match is the current one, counted from the newest ([`INDEX`]), of how many
/// ([`COUNT`]).
pub const SEARCH_COUNT: &str = "{i} of {n}";
/// [`SEARCH_COUNT`] when there are older matches than the ones listed.
pub const SEARCH_COUNT_MORE: &str = "{i} of {n}+";
/// Stands for the current match in [`SEARCH_COUNT`].
pub const INDEX: &str = "{i}";
/// Search bar: nothing matches.
pub const SEARCH_NOTHING: &str = "No results";
/// Search bar: the regular expression does not compile.
pub const SEARCH_INVALID: &str = "Invalid expression";
/// Status bar: *Previous / next prompt* in a session whose shell marks no prompts.
pub const NO_PROMPTS: &str = "No prompt marks: shell integration is off in this session.";
/// Status bar: *Previous / next prompt* with a daemon older than this window.
pub const PROMPTS_UNSUPPORTED: &str =
    "Prompt navigation needs a newer daemon: restart it when its sessions can end.";
/// Status bar: *Find* with a daemon older than this window.
pub const SEARCH_UNSUPPORTED: &str =
    "Find needs a newer daemon: restart it when its sessions can end.";
/// Status bar: the clipboard could not be read or written.
pub const CLIPBOARD_FAILED: &str = "The clipboard is not available.";

/// Command titles (`docs/09` §6: the palette lists every command).
pub const NEW_SESSION: &str = "New session";
/// Command title.
pub const NEW_PROJECT: &str = "New project";
/// Command title.
pub const NEW_WINDOW: &str = "New window";
/// Command title.
pub const CLOSE_SESSION: &str = "Close session";
/// Command title.
pub const NEXT_SESSION: &str = "Next session";
/// Command title.
pub const PREVIOUS_SESSION: &str = "Previous session";
/// Command title.
pub const GO_TO_SESSION_1: &str = "Go to session 1";
/// Command title.
pub const GO_TO_SESSION_2: &str = "Go to session 2";
/// Command title.
pub const GO_TO_SESSION_3: &str = "Go to session 3";
/// Command title.
pub const GO_TO_SESSION_4: &str = "Go to session 4";
/// Command title.
pub const GO_TO_SESSION_5: &str = "Go to session 5";
/// Command title.
pub const GO_TO_SESSION_6: &str = "Go to session 6";
/// Command title.
pub const GO_TO_SESSION_7: &str = "Go to session 7";
/// Command title.
pub const GO_TO_SESSION_8: &str = "Go to session 8";
/// Command title.
pub const GO_TO_SESSION_9: &str = "Go to session 9";
/// Command title.
pub const NEXT_PROJECT: &str = "Next project";
/// Command title.
pub const PREVIOUS_PROJECT: &str = "Previous project";
/// Command title.
pub const SPLIT_RIGHT: &str = "Split right";
/// Command title.
pub const SPLIT_DOWN: &str = "Split down";
/// Command title.
pub const FOCUS_PANE_LEFT: &str = "Focus pane left";
/// Command title.
pub const FOCUS_PANE_RIGHT: &str = "Focus pane right";
/// Command title.
pub const FOCUS_PANE_UP: &str = "Focus pane up";
/// Command title.
pub const FOCUS_PANE_DOWN: &str = "Focus pane down";
/// Command title.
pub const ZOOM_PANE: &str = "Zoom pane";
/// Command title.
pub const HIDE_PANE: &str = "Hide pane";
/// A session's menu: *Zoom pane* while it is zoomed.
pub const MENU_SHOW_ALL_PANES: &str = "Show all panes";
/// A session's menu: *Find in scrollback*.
pub const MENU_FIND: &str = "Find";
/// A session's menu, when no pane shows it.
pub const MENU_SHOW_BESIDE: &str = "Show beside the others";
/// Command title.
pub const RESIZE_PANE_LEFT: &str = "Resize pane left";
/// Command title.
pub const RESIZE_PANE_RIGHT: &str = "Resize pane right";
/// Command title.
pub const RESIZE_PANE_UP: &str = "Resize pane up";
/// Command title.
pub const RESIZE_PANE_DOWN: &str = "Resize pane down";
/// Command title.
pub const EQUALIZE_PANES: &str = "Equalize panes";
/// Command title.
pub const SWAP_PANE_NEXT: &str = "Swap with next pane";
/// Command title.
pub const SWAP_PANE_PREVIOUS: &str = "Swap with previous pane";
/// Command title.
pub const MOVE_PANE_LEFT: &str = "Move pane left";
/// Command title.
pub const MOVE_PANE_RIGHT: &str = "Move pane right";
/// Command title.
pub const MOVE_PANE_UP: &str = "Move pane up";
/// Command title.
pub const MOVE_PANE_DOWN: &str = "Move pane down";
/// Command title.
pub const RENAME_SESSION: &str = "Rename session";
/// Command title.
pub const COMMAND_PALETTE: &str = "Command palette";
/// Command title.
pub const QUICK_SWITCH: &str = "Quick switch";
/// Command title.
pub const FIND: &str = "Find in scrollback";
/// Command title.
pub const FIND_NEXT: &str = "Find next";
/// Command title.
pub const FIND_PREVIOUS: &str = "Find previous";
/// Command title.
pub const FIND_CASE: &str = "Find: match case";
/// Command title.
pub const FIND_REGEX: &str = "Find: regular expression";
/// Command title, and the chip over a pane scrolled back while output comes (`docs/09` §5).
pub const SCROLL_TO_BOTTOM: &str = "Scroll to bottom";
/// Command title.
pub const COPY: &str = "Copy";
/// Command title.
pub const PASTE: &str = "Paste";
/// Command title.
pub const OPEN_LINK: &str = "Open link";
/// Command title.
pub const FONT_BIGGER: &str = "Font bigger";
/// Command title.
pub const FONT_SMALLER: &str = "Font smaller";
/// Command title.
pub const FONT_RESET: &str = "Reset font size";
/// Command title.
pub const TOGGLE_SIDEBAR: &str = "Toggle sidebar";
/// Command title.
pub const SETTINGS: &str = "Settings";
/// Command title.
pub const FULLSCREEN: &str = "Fullscreen";
/// Command title.
pub const PROMPT_PREVIOUS: &str = "Previous prompt";
/// Command title.
pub const PROMPT_NEXT: &str = "Next prompt";
/// Status bar, while the mode is on (`docs/09` §7); a click there ends it.
pub const PASS_THROUGH_ON: &str = "Pass-through on · click to end";
/// Command title.
pub const PASS_THROUGH: &str = "Pass keys through to the terminal";
/// Command title.
pub const SCROLL_PAGE_UP: &str = "Scroll up one page";
/// Command title.
pub const SCROLL_PAGE_DOWN: &str = "Scroll down one page";
/// Command title.
pub const WINDOW_MENU: &str = "Window menu";
/// Command title.
pub const MINIMIZE_WINDOW: &str = "Minimize window";
/// Command title.
pub const MAXIMIZE_WINDOW: &str = "Maximize or restore window";
/// Command title.
pub const CLOSE_WINDOW: &str = "Close window";
/// Command title.
pub const FOCUS_CHROME: &str = "Focus the window controls and sidebar";
/// Follows the number of a session's progress chip (`OSC 9;4`).
pub const PERCENT: &str = "%";
/// A session chip: the exit code follows (`docs/09` §2 "exit code if exited").
pub const EXIT_CHIP: &str = "exit ";
/// Command palette title.
pub const PROJECT_MENU: &str = "Open the project menu";
/// Command palette title, and the tooltip of a pane's `…`.
pub const SESSION_MENU: &str = "Open the session menu";
/// Command palette title.
pub const MOVE_ITEM_UP: &str = "Move the focused project or session up";
/// Command palette title.
pub const MOVE_ITEM_DOWN: &str = "Move the focused project or session down";
/// Command palette title.
pub const MOVE_TO_PREVIOUS_PROJECT: &str = "Move the focused session to the previous project";
/// Command palette title.
pub const MOVE_TO_NEXT_PROJECT: &str = "Move the focused session to the next project";

/// Fills [`COUNT`] in `template` with `count`, into `out` (cleared first).
pub fn fill(template: &str, count: impl std::fmt::Display, out: &mut String) {
    use std::fmt::Write as _;
    out.clear();
    let Some((head, tail)) = template.split_once(COUNT) else {
        out.push_str(template);
        return;
    };
    out.push_str(head);
    // Writing to a String never fails.
    let _ = write!(out, "{count}");
    out.push_str(tail);
}

/// Project header menu (`docs/09` §2).
pub const MENU_RENAME: &str = "Rename";
/// Project header menu.
pub const MENU_COLOR_ICON: &str = "Change color/icon";
/// Project header menu.
pub const MENU_ADD_DIRECTORY: &str = "Add directory";
/// Project header menu.
pub const MENU_OPEN_DIRECTORIES: &str = "Open directories in new session";
/// Project header menu.
pub const MENU_DUPLICATE_LAYOUT: &str = "Duplicate layout";
/// Project header menu.
pub const MENU_CLOSE_ALL: &str = "Close all sessions";
/// Project header menu.
pub const MENU_REMOVE: &str = "Remove project";
/// The second step of *Open directories in new session*: one item per root; [`DIR`] stands for
/// the directory.
pub const MENU_OPEN_IN: &str = "New session in {dir}";
/// The confirmation of *Close all sessions*; [`COUNT`] stands for the sessions.
pub const CONFIRM_CLOSE_ALL: &str = "Close {n} sessions";
/// The confirmation of *Remove project*; [`COUNT`] stands for its sessions, which close.
pub const CONFIRM_REMOVE: &str = "Remove the project and close {n} sessions";
/// Cancels a menu's confirmation or a dialog.
pub const CANCEL: &str = "Cancel";
/// The name of a project made by *Duplicate layout*; [`NAME`] stands for the original's.
pub const COPY_OF: &str = "{name} copy";
/// The placeholder of [`COPY_OF`].
pub const NAME: &str = "{name}";
/// The `…` menu button of a hovered project header (three periods: see [`SEARCH_OR_RUN`]).
pub const MORE: &str = "...";

/// Empty state (`docs/09` §2): the card's title.
pub const FIRST_PROJECT: &str = "Create your first project";
/// Empty state and the new-project dialog: opens the folder picker.
pub const CHOOSE_FOLDERS: &str = "Choose folder(s)...";
/// Empty state: a terminal without a project.
pub const QUICK_TERMINAL: &str = "Quick terminal (no project)";
/// The synthetic project that holds quick terminals (`docs/09` §2).
pub const SCRATCH: &str = "Scratch";

/// New-project dialog (`docs/09` §3): the title.
pub const DIALOG_NEW_PROJECT: &str = "New project";
/// The add-directory dialog's title.
pub const DIALOG_ADD_DIRECTORY: &str = "Add directory";
/// Field label.
pub const FIELD_NAME: &str = "Name";
/// Field label.
pub const FIELD_DIRECTORIES: &str = "Directories";
/// Field label.
pub const FIELD_COLOR: &str = "Color";
/// Field label.
pub const FIELD_ICON: &str = "Icon";
/// Field label.
pub const FIELD_RECIPE: &str = "Startup recipe";
/// Adds the typed path.
pub const ADD: &str = "Add";
/// Moves a directory up.
pub const MOVE_UP: &str = "Up";
/// Moves a directory down.
pub const MOVE_DOWN: &str = "Down";
/// Removes a directory or a recipe session.
pub const REMOVE: &str = "Remove";
/// Shown after a path that is not a directory.
pub const NOT_A_FOLDER: &str = "not a folder";
/// Shown after a path the daemon cannot store: not valid Unicode, or longer than the model's
/// cap (`ferrum-project` `MAX_TEXT_BYTES`).
pub const NOT_USABLE: &str = "path not usable (not valid Unicode, or too long)";
/// Shown in the dialogs when the folder picker gave no answer (ADR 0025: the path field is the
/// fallback).
pub const PICK_FAILED: &str = "The folder dialog is not available: type the path below";
/// The same, in the path field itself: it has room for little more.
pub const HINT_PICK_FAILED: &str = "No folder dialog: type the path";
/// Shown after a menu item the running daemon is too old for (protocol 1.3).
pub const NEEDS_NEWER_DAEMON: &str = "(needs a newer daemon)";
/// Recipe preset: no recipe.
pub const PRESET_NONE: &str = "None";
/// Recipe preset (`docs/09` §3).
pub const PRESET_ONE: &str = "One terminal";
/// Recipe preset (`docs/09` §3).
pub const PRESET_FRONT_BACK: &str = "Front + back";
/// Adds a recipe session.
pub const ADD_SESSION: &str = "+ Add session";
/// Recipe session field hints, in column order: name, profile, command.
pub const HINT_SESSION: &str = "session name";
/// Recipe session field hint.
pub const HINT_PROFILE: &str = "default profile";
/// Recipe session field hint.
pub const HINT_COMMAND: &str = "startup command";
/// Path field hint.
pub const HINT_PATH: &str = "/absolute/path";
/// Icon field hint.
pub const HINT_ICON: &str = "one glyph";
/// Color field hint.
pub const HINT_COLOR: &str = "#rrggbb";
/// Creates the project.
pub const CREATE: &str = "Create";

/// Quick switch (`docs/09` §6): a session row; [`NAME`] stands for the session, [`PROJECT`] for
/// its project.
pub const SWITCH_SESSION: &str = "{name}   {project}";
/// The project placeholder of [`SWITCH_SESSION`].
pub const PROJECT: &str = "{project}";
/// Quick switch input hint.
pub const HINT_SWITCH: &str = "Go to a project or session";
/// Command palette input hint.
pub const HINT_PALETTE: &str = "Run a command";
/// Input hint of the palette's second step, *Rename session*.
pub const HINT_SESSION_NAME: &str = "New name of the session";

/// Session tooltip lines (`docs/09` §2): [`DIR`] stands for the working directory.
pub const TOOLTIP_CWD: &str = "cwd: {dir}";
/// Tooltip line; [`PROFILE`] stands for the profile.
pub const TOOLTIP_PROFILE: &str = "profile: {profile}";
/// Tooltip line; [`COUNT`] stands for the process id.
pub const TOOLTIP_PID: &str = "PID: {n}";
/// Tooltip line; [`COUNT`] stands for the uptime ([`UPTIME_HMS`]).
pub const TOOLTIP_UPTIME: &str = "uptime: {n}";
/// The uptime: hours, minutes and seconds as `1h 02m 03s`; [`HOURS`], [`MINUTES`], [`SECONDS`]
/// stand for them.
pub const UPTIME_HMS: &str = "{h}h {m}m {s}s";
/// Placeholder of [`UPTIME_HMS`].
pub const HOURS: &str = "{h}";
/// Placeholder of [`UPTIME_HMS`].
pub const MINUTES: &str = "{m}";
/// Placeholder of [`UPTIME_HMS`].
pub const SECONDS: &str = "{s}";
/// What a tooltip shows for a value not known yet.
pub const UNKNOWN: &str = "-";

#[cfg(test)]
mod tests;
