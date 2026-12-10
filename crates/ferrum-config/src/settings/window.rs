//! Settings → Window and Projects (`docs/09` §8, `FR-UI-012`, `FR-UI-018`).
//!
//! Every default and bound below is either fixed by the spec (cited) or chosen and recorded in
//! `docs/14` Q-30 with the reason given here; all of them are editable in the settings UI.

use serde::{Deserialize, Serialize};

use super::project_limits::ProjectLimits;
use crate::value::bounded;

/// Titlebar style (`FR-UI-012`, `docs/09` §1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Titlebar {
    /// Client-drawn titlebar (default, `docs/00` §5).
    #[default]
    Custom,
    /// The platform's titlebar.
    Native,
}

/// Sidebar state when a window opens. Default expanded: projects and sessions are visible on
/// first launch (`docs/09` §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SidebarState {
    /// Full sidebar.
    #[default]
    Expanded,
    /// Icon rail.
    Collapsed,
}

/// Whether daemon sessions are kept when the last window closes (`docs/09` §8: ask / always /
/// never). Default ask: either answer can lose work the user expected, so the user decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum KeepSessions {
    /// Ask every time.
    #[default]
    Ask,
    /// Always keep them running.
    Always,
    /// Close them with the window.
    Never,
}

/// Where a project opens when another one is already shown (multi-window behavior,
/// `FR-UI-018`: a window shows one project at a time). Default current window: one window is the
/// `docs/09` §1 layout and costs no second surface (`docs/03` §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum OpenProjectIn {
    /// Replace the project shown in the focused window.
    #[default]
    CurrentWindow,
    /// Open a new window for it.
    NewWindow,
}

/// Status bar items that can be hidden (`FR-UI-005`; all shown by default, as `docs/09` §1
/// draws them).
#[allow(
    clippy::struct_excessive_bools,
    reason = "each bool is an independent on/off setting shown as a toggle in the UI (docs/09 §8)"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct StatusBar {
    /// Project name.
    pub project: bool,
    /// Git branch.
    pub branch: bool,
    /// Active session cwd.
    pub cwd: bool,
    /// Session count.
    pub session_count: bool,
    /// Ferrum's own live memory.
    pub memory: bool,
}

impl Default for StatusBar {
    fn default() -> Self {
        Self { project: true, branch: true, cwd: true, session_count: true, memory: true }
    }
}

bounded!(
    /// Longest time between two clicks of a double-click in milliseconds (the titlebar's
    /// double-click to maximize, `docs/09` §1.1). Default 500: the Windows default
    /// (`GetDoubleClickTime`), which GNOME and macOS defaults are close to. Bounds: under 100 ms
    /// no person double-clicks; past 2 000 ms two separate clicks become one double-click.
    DoubleClickMs(u16),
    min = 100,
    max = 2_000,
    default = 500
);

bounded!(
    /// How long the pointer rests on a sidebar item before its tooltip shows, in milliseconds
    /// (`docs/09` §2: "Hover tooltip"). Default 500: the Windows default (`TTDT_INITIAL`), close
    /// to the GNOME and macOS defaults. Bounds: 100 ms is about a passing pointer; 5 000 ms is
    /// past the time a person waits for one.
    TooltipDelayMs(u16),
    min = 100,
    max = 5_000,
    default = 500
);
bounded!(
    /// How far the pointer moves, in logical pixels, with the button down before a press on a
    /// sidebar item becomes a drag (`FR-UI-003`). Default 4: the Windows default
    /// (`SM_CXDRAG`) and one spacing step (`docs/09` §9). Bounds: 1 px makes every click a drag
    /// on a trembling hand; past 32 px a drag feels stuck.
    DragThreshold(u16),
    min = 1,
    max = 32,
    default = 4
);

/// Window section.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Window {
    /// Titlebar style.
    pub titlebar: Titlebar,
    /// Sidebar state at window open.
    pub sidebar: SidebarState,
    /// Visible status bar items.
    pub status_bar: StatusBar,
    /// Multi-window behavior.
    pub open_project_in: OpenProjectIn,
    /// Close behavior.
    pub keep_sessions_on_close: KeepSessions,
    /// Double-click time.
    pub double_click_ms: DoubleClickMs,
    /// Tooltip delay.
    pub tooltip_delay_ms: TooltipDelayMs,
    /// Drag threshold.
    pub drag_threshold: DragThreshold,
}

/// Root a new session starts in when none is chosen ("default roots behavior", `docs/09` §8).
/// Default first root: `FR-PROJ-003`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum NewSessionRoot {
    /// The project's first root (`FR-PROJ-003`).
    #[default]
    FirstRoot,
    /// The root of the focused session.
    FocusedSessionRoot,
}

bounded!(
    /// How many recently opened projects the UI remembers (`docs/09` §8 "recent projects").
    /// Default 10: one screen of a menu without scrolling. Bound 50: the quick switch
    /// (`FR-PROJ-006`) covers longer histories.
    RecentProjects(u16),
    min = 0,
    max = 50,
    default = 10
);

/// Projects section.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Projects {
    /// Restore each project's last layout when it opens (`docs/09` §8, `FR-PROJ-005`: layouts
    /// persist; restoring is the point of persisting them, so it is on by default).
    pub restore_last_layout: bool,
    /// Default root of new sessions.
    pub new_session_root: NewSessionRoot,
    /// Recent projects remembered.
    pub recent_projects: RecentProjects,
    /// Limits on a project's size.
    pub limits: ProjectLimits,
}

impl Default for Projects {
    fn default() -> Self {
        Self {
            restore_last_layout: true,
            new_session_root: NewSessionRoot::default(),
            recent_projects: RecentProjects::default(),
            limits: ProjectLimits::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_interaction_settings_have_defaults_and_bounds() {
        let window: Window = toml::from_str("").unwrap();
        assert_eq!((window.tooltip_delay_ms.get(), window.drag_threshold.get()), (500, 4));
        assert!(toml::from_str::<Window>("tooltip_delay_ms = 50").is_err());
        assert!(toml::from_str::<Window>("drag_threshold = 0").is_err());
        assert!(toml::from_str::<Window>("drag_threshold = 33").is_err());
    }
}
