//! Every user-facing string of the UI (`docs/09` §11: one `strings` module, English, ready for
//! localization; no sentence is built by concatenation).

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
/// Command title.
pub const RESTART_DAEMON: &str = "Restart daemon";

/// Command titles (`docs/09` §6: the palette lists every command).
pub const NEW_SESSION: &str = "New session";
/// Command title.
pub const NEW_PROJECT: &str = "New project";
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
pub const RENAME_SESSION: &str = "Rename session";
/// Command title.
pub const COMMAND_PALETTE: &str = "Command palette";
/// Command title.
pub const QUICK_SWITCH: &str = "Quick switch";
/// Command title.
pub const FIND: &str = "Find in scrollback";
/// Command title.
pub const COPY: &str = "Copy";
/// Command title.
pub const PASTE: &str = "Paste";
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_fill_their_count() {
        let mut out = String::from("stale");
        fill(SESSIONS_MANY, 4, &mut out);
        assert_eq!(out, "4 sessions");
        fill(MEMORY, 38, &mut out);
        assert_eq!(out, "ferrum 38 MB");
        fill(SESSIONS_ONE, 1, &mut out);
        assert_eq!(out, "1 session");
    }
}
