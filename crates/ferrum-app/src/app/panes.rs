//! The shown project's split layout (`FR-UI-004`, `FR-PROJ-005`, `docs/09` §2, §4): the window
//! edits it (a divider, a swap, a split, a dropped session) and the daemon stores it
//! (`SaveLayout`; it persists the layout and answers with a `LayoutEvent`). The edit shows at
//! once; the daemon's answer is the authority (`state/layouts.rs`).
//!
//! With `projects.restore_last_layout` off (`docs/09` §8), a project opens in this launch of the
//! app on one pane: its stored layout is not shown (and not touched) until the window edits it.
//! The choice is the process's, not the connection's, so a reconnect changes nothing.
//!
//! A focused session the layout does not show takes the place of the pane that was focused
//! (`docs/09` §2: "Click focuses (shows it in the active pane)"). A split asks the daemon for a
//! session in the project (`CreateSession`, protocol 1.0) and puts it beside the pane once it is
//! created. A session of another project dropped on a pane moves to the shown project first
//! (`MoveSession`) and is placed once it has moved.

use ferrum_project::{Axis, Layout, SessionKey, Side};
use ferrum_proto::{
    ClientMessage, DaemonMessage, ProjectEvent, ProjectId, SessionEvent, SessionId, SessionKind,
};
use ferrum_ui::{Action, Direction, Placement};

use std::collections::HashSet;

use super::App;
use super::projects::Awaiting;

/// Whether stored layouts show (`projects.restore_last_layout`, `docs/09` §8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Restore {
    /// Each project opens on its last layout.
    Last,
    /// Each project opens on one pane; the ones the window edited in this launch show their
    /// new layout.
    Fresh(HashSet<ProjectId>),
}

impl Restore {
    /// The choice of `restore_last_layout`.
    pub(super) fn of(restore_last_layout: bool) -> Self {
        if restore_last_layout { Self::Last } else { Self::Fresh(HashSet::new()) }
    }
}

impl App {
    /// The shown project's layout, for the window.
    pub(super) fn shown_layout(&self) -> Option<Layout> {
        self.layout_of(self.shown?).cloned()
    }

    /// `project`'s layout as this launch shows it.
    pub(super) fn layout_of(&self, project: ProjectId) -> Option<&Layout> {
        match &self.restore {
            Restore::Fresh(edited) if !edited.contains(&project) => None,
            _ => self.state.layout_of(project),
        }
    }

    /// Follows the daemon's messages a split or a drop waits for: the session a split asked
    /// for was created, a dropped session moved into the shown project.
    pub(super) fn pane_message(&mut self, message: &DaemonMessage) {
        match (message, self.pending.awaiting.clone()) {
            (
                DaemonMessage::SessionEvent { session_id, event: SessionEvent::Created(info) },
                Some(Awaiting::Split { project, beside, axis }),
            ) if project == info.project_id => {
                self.pending.awaiting = None;
                self.split_created(*session_id, beside, axis);
            }
            (
                DaemonMessage::ProjectEvent(ProjectEvent::SessionMoved {
                    session_id,
                    project_id,
                    ..
                }),
                Some(Awaiting::Place { session, target, placement }),
            ) if session == *session_id => {
                self.pending.awaiting = None;
                if self.place_now(*project_id, session, (target, placement)) {
                    self.focus_arrived(session, target);
                }
            }
            _ => {}
        }
    }

    /// Runs a pane action of the window; returns the others.
    pub(super) fn pane_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::SaveLayout(layout) => {
                if let Some(project) = self.shown {
                    self.store_layout(project, layout);
                }
            }
            Action::SplitPane { session, axis } => self.split(session, axis),
            Action::PlacePane { session, target, placement } => {
                self.place(session, target, placement);
            }
            Action::OpenInSplit(session) => {
                if let Some(project) = self.state.project_of(session) {
                    self.go_to_chosen(project, |app| app.open_in_split(session));
                }
            }
            other => return Some(other),
        }
        None
    }

    /// Keeps `layout` as `project`'s and asks the daemon to store it.
    fn store_layout(&mut self, project_id: ProjectId, layout: Layout) {
        let wire = ferrum_daemon::layout::to_proto(Some(&layout));
        if let Restore::Fresh(edited) = &mut self.restore {
            edited.insert(project_id);
        }
        self.state.save_layout(project_id, layout);
        self.send(&ClientMessage::SaveLayout { project_id, layout: wire });
    }

    /// A focused session that no pane of its project's layout shows takes the place of the pane
    /// of `previous` (else of the first pane). A project without a layout shows the focused
    /// session alone; nothing is stored for it.
    pub(super) fn show_in_pane(&mut self, session: SessionId, previous: Option<SessionId>) {
        let Some(project) = self.state.project_of(session) else { return };
        let key = SessionKey(session.0);
        let Some(mut layout) = self.layout_of(project).cloned() else { return };
        if layout.contains(key) {
            return;
        }
        let shown = previous.map(|id| SessionKey(id.0)).filter(|k| layout.contains(*k));
        let place = shown.unwrap_or_else(|| layout.first_pane());
        if layout.replace(place, key) {
            self.store_layout(project, layout);
        }
    }

    /// The session a shown project focuses first: its layout's first pane, else its first
    /// session.
    pub(super) fn first_shown(&self, project: ProjectId) -> Option<SessionId> {
        let pane = self.layout_of(project).map(|layout| SessionId(layout.first_pane().0));
        pane.filter(|id| self.state.project_of(*id) == Some(project))
            .or_else(|| self.state.sessions_of(project).first().copied())
    }

    /// Asks for a new session of the shown project to split the pane of `beside` with
    /// (`docs/09` §4 *Split right / down*).
    fn split(&mut self, beside: SessionId, axis: Axis) {
        let Some(project_id) = self.shown else { return };
        if self.refuse_session(project_id) {
            return;
        }
        let root = self.new_session_root(project_id);
        self.wait_for(Awaiting::Split { project: project_id, beside, axis });
        self.send(&ClientMessage::CreateSession { project_id, kind: SessionKind::Terminal, root });
    }

    /// The session a split asked for was created: it goes beside its pane, or beside the focused
    /// one (else the first) when that pane went away meanwhile.
    pub(super) fn split_created(&mut self, session: SessionId, beside: SessionId, axis: Axis) {
        let Some(project) = self.state.project_of(session) else { return };
        let key = SessionKey(beside.0);
        let mut layout = self.layout_of(project).cloned().unwrap_or(Layout::Pane { session: key });
        let focused = self.focused.map(|id| SessionKey(id.0));
        let place = [Some(key), focused].into_iter().flatten().find(|key| layout.contains(*key));
        let place = place.unwrap_or_else(|| layout.first_pane());
        if layout.split(place, SessionKey(session.0), axis, Side::After) {
            self.store_layout(project, layout);
        }
        self.focus_arrived(session, beside);
    }

    /// `session` dropped on the pane of `target` (`docs/09` §2: "left/right/top/bottom/center
    /// swap"); a session of another project moves to the shown one first.
    fn place(&mut self, session: SessionId, target: SessionId, placement: Placement) {
        let Some(project) = self.shown else { return };
        self.user_chose();
        if self.state.project_of(session) == Some(project) {
            if self.place_now(project, session, (target, placement)) {
                self.focus(session);
            }
            return;
        }
        let index = u32::try_from(self.state.sessions_of(project).len()).unwrap_or(u32::MAX);
        self.wait_for(Awaiting::Place { session, target, placement });
        let message =
            ClientMessage::MoveSession { session_id: session, project_id: project, index };
        self.send(&message);
    }

    /// Places `session` of `project` on the pane of `at.0`: beside it in a new split (out of
    /// its own pane first, if it had one), or in its place (the two trade places, or the pane
    /// shows it instead). `false` when it could not.
    fn place_now(
        &mut self,
        project: ProjectId,
        session: SessionId,
        at: (SessionId, Placement),
    ) -> bool {
        let (key, target) = (SessionKey(session.0), SessionKey(at.0.0));
        let alone = Layout::Pane { session: target };
        let mut layout = self.layout_of(project).cloned().unwrap_or(alone);
        if key == target || !layout.contains(target) {
            return false;
        }
        let placed = match at.1 {
            Placement::Swap if layout.contains(key) => layout.swap(key, target),
            Placement::Swap => layout.replace(target, key),
            Placement::Beside(direction) => {
                let Some(mut rest) = layout.clone().without(key) else { return false };
                let (axis, side) = beside(direction);
                let split = rest.split(target, key, axis, side);
                layout = rest;
                split
            }
        };
        if placed {
            self.store_layout(project, layout);
        }
        placed
    }

    /// The quick switch's `Ctrl/Cmd+Enter` (`docs/09` §6: "opens in a split"): a session no
    /// pane shows goes right of its project's focused pane (the window's, when it is that
    /// project's; else the project's first), and that project is shown; a shown one is focused.
    fn open_in_split(&mut self, session: SessionId) {
        let Some(project) = self.state.project_of(session) else { return };
        let key = SessionKey(session.0);
        if self.layout_of(project).is_some_and(|layout| layout.contains(key)) {
            return self.focus(session);
        }
        let focused = self.focused.filter(|f| self.state.project_of(*f) == Some(project));
        match focused.or_else(|| self.first_shown(project)) {
            Some(target) if target != session => {
                self.shown = Some(project);
                let at = (target, Placement::Beside(Direction::Right));
                if self.place_now(project, session, at) {
                    self.focus(session);
                }
            }
            _ => self.focus(session),
        }
    }
}

/// The split a side of a pane makes, and where the new pane goes in it.
const fn beside(direction: Direction) -> (Axis, Side) {
    match direction {
        Direction::Left => (Axis::Horizontal, Side::Before),
        Direction::Right => (Axis::Horizontal, Side::After),
        Direction::Up => (Axis::Vertical, Side::Before),
        Direction::Down => (Axis::Vertical, Side::After),
    }
}
