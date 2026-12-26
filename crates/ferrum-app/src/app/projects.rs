//! Projects in the window (WP-09, `docs/09` §2–3): which project is shown and which session is
//! focused, opening a project (`FR-PROJ-007`: on an explicit show, and at startup when no session
//! was ever started; never because the user closed its sessions), and the session a request
//! shows. A protocol 1.3 request carries an id and the daemon answers it (`Answered`) after the
//! events it caused, naming the session to show; a daemon older than 1.3 gets the 1.0 messages
//! (`actions.rs`) and the window follows the one session or project they create.

use std::path::Path;
use std::time::Instant;

use ferrum_config::NewSessionRoot;
use ferrum_proto::{
    ClientMessage, DaemonMessage, PROJECTS_MINOR, ProjectChange, ProjectEvent, ProjectId, Rgb,
    SessionEvent, SessionId, SessionKind, Text,
};
use ferrum_ui::Wake;
use ferrum_ui::edit::PickPurpose;

use super::App;
use limits::Starts;

mod actions;
mod limits;
#[cfg(test)]
mod tests;

/// What the window waits for from the daemon to show a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Awaiting {
    /// A 1.3 request: its `Answered` names the session.
    Request(u64),
    /// A 1.0 `CreateSession` in this project: its next `Created` there.
    SessionIn(ProjectId),
    /// A 1.0 `CreateProject` of this name: its `Created` is shown (and opened), and gets the
    /// color and icon the older daemon could not take with it.
    Project { name: String, color: Option<Rgb>, icon: Option<String> },
    /// A split's `CreateSession` in this project: its next `Created` there goes beside the pane
    /// of `beside` (`panes.rs`).
    Split { project: ProjectId, beside: SessionId, axis: ferrum_project::Axis },
    /// A dropped session's `MoveSession` into the shown project: once it moved it is placed on
    /// the pane of `target` (`panes.rs`).
    Place { session: SessionId, target: SessionId, placement: ferrum_ui::Placement },
}

/// What the window waits for from the daemon and the IPC thread.
#[derive(Debug, Default)]
pub(crate) struct Pending {
    /// The one request whose session is shown when it arrives (a newer one replaces it).
    pub(super) awaiting: Option<Awaiting>,
    /// The last request that starts something.
    starts: Option<(u64, Starts)>,
    /// [`App::choices`] when it was asked for, and at the last choice this window was part of.
    asked_at: u64,
    chosen_at: u64,
    /// The folder picker running and what it picks for (one at a time, `MAX_PICKERS`).
    pub(super) pick: Option<(u64, PickPurpose)>,
    /// The startup's opening is done (`FR-PROJ-007`: only when no session was ever started).
    opened_at_startup: bool,
    /// The window is empty and waits for the user's choice, also once it is the only one.
    is_choosing: bool,
    /// When the sidebar tooltip's delay ends (`Action::StartTimer`).
    pub(crate) tooltip_at: Option<Instant>,
    /// When the window's animation (the refused-split shake) takes its next step
    /// (`Action::Animate`; one wake-up a step, none once it ends).
    pub(crate) animation_at: Option<Instant>,
    /// When a selection drag's next auto-scroll step is due (`Action::AutoScroll`; only while
    /// the drag is past a pane's edge).
    pub(crate) auto_scroll_at: Option<Instant>,
    /// When an open search looks again (`Action::Wake`; only after new output).
    pub(crate) search_at: Option<Instant>,
    /// When the scrollbars shown for a scroll go (`Action::Wake`).
    pub(crate) scrollbar_at: Option<Instant>,
    /// When the scrollbars ask for their marks again.
    pub(crate) marks_at: Option<Instant>,
    /// When the dots of sessions that run a command take their next step.
    pub(crate) spinner_at: Option<Instant>,
    /// When the visual bell ends.
    pub(crate) bell_at: Option<Instant>,
    /// When a bell last rang.
    pub(crate) rang_at: Option<Instant>,
}

impl Pending {
    /// Of a window opened by the user: what the startup opens is done.
    pub(super) fn of_new_window() -> Self {
        Self { opened_at_startup: true, ..Self::default() }
    }

    /// The connection ended: nothing awaited stays, but a running folder picker keeps its owner
    /// (the IPC thread ends it and reports it), and the window's animation and auto-scroll keep
    /// their next step.
    pub(crate) fn reset(&mut self) {
        *self = Self {
            pick: self.pick,
            is_choosing: self.is_choosing,
            // The window's shake is the window's, not the connection's: it ends by its steps.
            animation_at: self.animation_at,
            // So is the selection drag: the view waits for the step it asked for.
            auto_scroll_at: self.auto_scroll_at,
            // And the search's refresh and the scrollbar.
            search_at: self.search_at,
            scrollbar_at: self.scrollbar_at,
            marks_at: self.marks_at,
            bell_at: self.bell_at,
            spinner_at: self.spinner_at,
            ..Self::default()
        };
    }

    /// The deadline of `wake`; `None` for a kind this app does not know.
    pub(crate) fn wake_at(&mut self, wake: Wake) -> Option<&mut Option<Instant>> {
        match wake {
            Wake::Search => Some(&mut self.search_at),
            Wake::Scrollbar => Some(&mut self.scrollbar_at),
            Wake::Marks => Some(&mut self.marks_at),
            Wake::Bell => Some(&mut self.bell_at),
            Wake::Spinner => Some(&mut self.spinner_at),
            _ => None,
        }
    }
}

impl App {
    /// Whether the daemon speaks protocol 1.3 (`PROJECTS_MINOR`).
    fn is_projects_daemon(&self) -> bool {
        self.protocol_minor.is_some_and(|minor| minor >= PROJECTS_MINOR)
    }

    /// An id no other request, copy, clipboard read or helper of this process has: its answer
    /// finds the window that asked.
    pub(super) fn next_id(&mut self) -> u64 {
        self.last_id = self.last_id.wrapping_add(1);
        self.last_id
    }

    /// A new request id; its answer is the one awaited.
    fn request(&mut self) -> u64 {
        let request = self.next_id();
        self.wait_for(Awaiting::Request(request));
        request
    }

    /// The window asked for `awaiting` and shows it when it arrives, unless the user chooses
    /// something else before ([`Self::user_chose`]).
    pub(super) fn wait_for(&mut self, awaiting: Awaiting) {
        self.pending.awaiting = Some(awaiting);
        self.pending.asked_at = self.choices;
    }

    /// The user chose a session or a project to show, the one that is shown included: what was
    /// asked for before must not take the keyboard from it.
    pub(super) fn user_chose(&mut self) {
        self.choices += 1;
        self.pending.chosen_at = self.choices;
    }

    /// Whether the user chose something after asking for what arrives now, in `project`: it takes
    /// no focus then. For this window the choices it was part of count. Another window would come
    /// to the front with it, so for that one every choice does.
    fn is_outdated(&self, project: Option<ProjectId>) -> bool {
        let is_here = project.is_none_or(|project| self.opens_here(project));
        let chosen_at = if is_here { self.pending.chosen_at } else { self.choices };
        chosen_at > self.pending.asked_at
    }

    /// The session a split or a drop waited for is in its pane: it gets the focus, unless the
    /// user chose another one, which then needs a pane too (that of `beside`, if it has none).
    pub(super) fn focus_arrived(&mut self, session: SessionId, beside: SessionId) {
        if !self.is_outdated(None) {
            self.focus(session);
        } else if let Some(chosen) = self.focused {
            self.show_in_pane(chosen, Some(beside));
        }
    }

    /// Follows the daemon's messages about projects: the awaited session or project, and what
    /// ends the wait.
    pub(super) fn project_message(&mut self, message: &DaemonMessage) {
        match message {
            DaemonMessage::Answered { request, session } => self.answered(*request, *session),
            DaemonMessage::Synced => self.pending.awaiting = None,
            DaemonMessage::SessionEvent { session_id, event: SessionEvent::Created(info) }
                if self.pending.awaiting == Some(Awaiting::SessionIn(info.project_id)) =>
            {
                self.pending.awaiting = None;
                if !self.is_outdated(Some(info.project_id)) {
                    self.go_to_session(*session_id);
                }
            }
            DaemonMessage::ProjectEvent(ProjectEvent::Created(info)) => {
                let awaited = matches!(&self.pending.awaiting,
                    Some(Awaiting::Project { name, .. }) if name == info.name.as_str());
                if awaited
                    && let Some(Awaiting::Project { color, icon, .. }) =
                        self.pending.awaiting.take()
                {
                    self.finish_older_project(info.project_id, color, icon);
                }
            }
            DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id })
                if self.pending.awaiting == Some(Awaiting::SessionIn(*project_id)) =>
            {
                self.pending.awaiting = None;
            }
            _ => {}
        }
    }

    fn answered(&mut self, request: u64, session: Option<SessionId>) {
        self.tell_nothing_started(request, session);
        if self.pending.awaiting != Some(Awaiting::Request(request)) {
            return; // an older request, or another window's
        }
        self.pending.awaiting = None;
        let is_shown = |s: &SessionId| {
            self.state.has_session(*s) && !self.is_outdated(self.state.project_of(*s))
        };
        if let Some(session) = session.filter(is_shown) {
            self.go_to_session(session);
        }
    }

    /// An older daemon created the project a 1.0 `CreateProject` asked for: it gets its color
    /// and icon, then it is shown and opened.
    fn finish_older_project(
        &mut self,
        project_id: ProjectId,
        color: Option<Rgb>,
        icon: Option<String>,
    ) {
        let change = |change| ClientMessage::UpdateProject { project_id, change };
        if let Some(color) = color {
            self.send(&change(ProjectChange::Recolor(color)));
        }
        if let Some(icon) = icon {
            self.send(&change(ProjectChange::SetIcon(Some(Text::new(icon)))));
        }
        // One the user went away from opens when it is chosen: opening it here would show it.
        if !self.is_outdated(Some(project_id)) {
            self.go_to(project_id, |app| app.show_project(project_id));
        }
    }

    /// Keeps a shown project and a focused session that exist: a session that went away gives
    /// way to another of the project, else the project stays shown with none (the user closed
    /// them: nothing starts, `docs/09` §2 *Close all sessions*). So does one that moved to another
    /// project: the window keeps showing its own. With no project, the empty state. At startup with
    /// no session at all, the first project opens (`FR-PROJ-007`).
    pub(super) fn ensure_session(&mut self) {
        let is_here = |session| {
            self.state.project_of(session).is_some_and(|project| match self.shown {
                Some(shown) => shown == project,
                None => self.parked_with(project).is_none(),
            })
        };
        if self.focused.is_some_and(is_here) {
            self.pending.opened_at_startup = true;
            return;
        }
        self.focused = None;
        let shown = self.shown.filter(|project| self.state.has_project(*project));
        // One of several windows that is empty on purpose waits for the user's choice.
        let is_choosing =
            self.shown.is_none() && (self.pending.is_choosing || !self.others.is_empty());
        self.pending.is_choosing = is_choosing;
        let is_free = |project: &ProjectId| !is_choosing && self.parked_with(*project).is_none();
        let Some(project) = shown.or_else(|| self.state.project_ids().find(is_free)) else {
            // No project at startup: the empty state; a project made later opens by its own
            // request, not as the startup's.
            self.shown = None;
            self.pending.opened_at_startup = true;
            return;
        };
        self.shown = Some(project);
        if let Some(session) = self.first_shown(project) {
            self.focus(session);
        } else if !self.has_opened_at_startup() && !self.state.has_any_session() {
            self.open_project(project);
        }
        self.pending.opened_at_startup = true;
    }

    /// Of several windows one opens its project, the first that gets to it.
    fn has_opened_at_startup(&self) -> bool {
        let others = self.others.iter().map(|other| &other.pending);
        others.chain([&self.pending]).any(|pending| pending.opened_at_startup)
    }

    /// Shows `project` (the user chose it): its first session, or it opens.
    pub(super) fn show_project(&mut self, project: ProjectId) {
        self.shown = Some(project);
        if let Some(session) = self.first_shown(project) {
            self.focus(session);
            return;
        }
        self.focused = None;
        self.open_project(project);
    }

    /// Opens `project_id`: its recipe or one session (`OpenProject`), or on an older daemon one
    /// session in its first root.
    fn open_project(&mut self, project_id: ProjectId) {
        if self.is_projects_daemon() {
            let request = self.starting(Starts::In(project_id));
            self.send(&ClientMessage::OpenProject { project_id, request });
        } else {
            self.create_session(project_id, 0);
        }
    }

    /// A session in root `root` of `project_id` (1.0), shown when it is created.
    pub(super) fn create_session(&mut self, project_id: ProjectId, root: u16) {
        if self.refuse_session(project_id) {
            return;
        }
        self.wait_for(Awaiting::SessionIn(project_id));
        self.send(&ClientMessage::CreateSession { project_id, kind: SessionKind::Terminal, root });
    }

    /// The root a new session of `project` starts in (`FR-PROJ-003`, `projects.new_session_root`):
    /// the first, or the one the focused session works in.
    pub(super) fn new_session_root(&self, project: ProjectId) -> u16 {
        if self.settings.projects.new_session_root != NewSessionRoot::FocusedSessionRoot {
            return 0;
        }
        let cwd = self.focused.and_then(|session| self.state.cwd_of(session));
        cwd.and_then(|cwd| root_index(self.state.roots_of(project), cwd)).unwrap_or(0)
    }

    /// Next or previous project (`docs/09` §7) that no other window shows, wrapping around.
    pub(super) fn cycle_project(&mut self, forward: Direction) {
        self.user_chose();
        let is_free = |project: &ProjectId| self.parked_with(*project).is_none();
        let ids: Vec<ProjectId> = self.state.project_ids().filter(is_free).collect();
        let count = ids.len().max(1);
        let current = self.shown.and_then(|id| ids.iter().position(|p| *p == id)).unwrap_or(0);
        let next = match forward {
            Direction::Forward => (current + 1) % count,
            Direction::Backward => (current + count - 1) % count,
        };
        if let Some(&project) = ids.get(next) {
            self.show_project(project);
        }
    }

    /// Asks the IPC thread for the branches the sidebar's chips still need.
    pub(super) fn read_branches(&mut self) {
        let dirs = self.state.branch_dirs_to_read();
        if !dirs.is_empty() {
            self.ipc.read_branches(dirs);
        }
    }
}

/// The index of the root that holds `cwd` (the deepest one when roots nest).
fn root_index(roots: &[String], cwd: &Path) -> Option<u16> {
    let holds = roots.iter().enumerate().filter(|(_, root)| cwd.starts_with(root));
    let deepest = holds.max_by_key(|(_, root)| root.len())?;
    u16::try_from(deepest.0).ok()
}

/// Which way to cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    Forward,
    Backward,
}
