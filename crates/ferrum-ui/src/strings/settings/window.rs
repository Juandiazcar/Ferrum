//! Settings → Projects and Window.

use super::Kind::{Choice, Toggle};
use super::{Group, Kind, Section, set, whole};

pub(super) const PROJECTS: Group = Group {
    section: Section::Projects,
    title: "Projects",
    settings: &[
        set(
            "projects.restore_last_layout",
            "Restore last layout on launch",
            "Opens a project with the panes it had.",
            Toggle,
        ),
        set(
            "projects.new_session_root",
            "New sessions start in",
            "The folder of a new session in a project with several.",
            Choice(&[
                ("first_root", "First folder"),
                ("focused_session_root", "Folder of the active session"),
            ]),
        ),
        set(
            "projects.recent_projects",
            "Recent projects",
            "How many of the projects opened last are listed below.",
            whole!(RecentProjects, 1),
        ),
    ],
};

pub(super) const LIMITS: Group = Group {
    section: Section::Projects,
    title: "Limits",
    settings: &[
        set(
            "projects.limits.max_recipe_sessions",
            "Startup recipe sessions",
            "Most sessions a startup recipe opens.",
            whole!(MaxRecipeSessions, 1),
        ),
        set(
            "projects.limits.max_roots",
            "Folders",
            "Most folders of one project.",
            whole!(MaxRoots, 1),
        ),
        set(
            "projects.limits.max_sessions",
            "Sessions",
            "Most sessions of one project.",
            whole!(MaxSessions, 8),
        ),
        set(
            "projects.limits.max_name_chars",
            "Name length",
            "Most characters of a project or session name.",
            whole!(MaxNameChars, 8),
        ),
    ],
};

pub(super) const WINDOW: Group = Group {
    section: Section::Window,
    title: "Window",
    settings: &[
        set(
            "window.titlebar",
            "Titlebar",
            "Ferrum's own, or your system's. On X11 a tiling window manager always gets the system's: Custom has no effect there.",
            Choice(&[("custom", "Custom"), ("native", "Native")]),
        ),
        set(
            "window.sidebar",
            "Sidebar on launch",
            "How the sidebar opens.",
            Choice(&[("expanded", "Expanded"), ("collapsed", "Collapsed")]),
        ),
        set(
            "window.open_project_in",
            "Open projects in",
            "Where a project opens when this window shows another one. A window that shows it already comes to the front.",
            Choice(&[("current_window", "This window"), ("new_window", "New window")]),
        ),
        set(
            "window.keep_sessions_on_close",
            "Keep sessions on close",
            "Whether sessions keep running after the last window closes. Ask does so while any runs.",
            Choice(&[("ask", "Ask"), ("always", "Always"), ("never", "Never")]),
        ),
    ],
};

pub(super) const STATUS_BAR: Group = Group {
    section: Section::Window,
    title: "Status bar",
    settings: &[
        set("window.status_bar.project", "Project", "The project's name.", Toggle),
        set(
            "window.status_bar.branch",
            "Git branch",
            "The branch of the active session's folder.",
            Toggle,
        ),
        set("window.status_bar.cwd", "Folder", "The active session's folder.", Toggle),
        set("window.status_bar.session_count", "Session count", "How many sessions run.", Toggle),
    ],
};

pub(super) const POINTER: Group = Group {
    section: Section::Window,
    title: "Pointer and panes",
    settings: &[
        set(
            "window.double_click_ms",
            "Double-click time",
            "Milliseconds between the two clicks.",
            whole!(DoubleClickMs, 50),
        ),
        set(
            "window.tooltip_delay_ms",
            "Tooltip delay",
            "Milliseconds the pointer rests on a session before its details show.",
            whole!(TooltipDelayMs, 100),
        ),
        set(
            "window.drag_threshold",
            "Drag distance",
            "Pixels a pressed pointer moves before it drags.",
            whole!(DragThreshold, 1),
        ),
        set(
            "window.pane_resize_cells",
            "Pane resize step",
            "Cells a pane's edge moves per press of a resize shortcut.",
            whole!(PaneResizeCells, 1),
        ),
        set(
            "window.drop_edge_percent",
            "Split zone",
            "Percent of a pane, from each edge, where a dropped session splits it.",
            whole!(DropEdgePercent, 5),
        ),
    ],
};
