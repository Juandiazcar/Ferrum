//! What the UI knows of the daemon's state (`docs/02` §4: the daemon is authoritative and echoes
//! every mutation): projects, their sessions and each session's name, title, cwd and status,
//! kept from the state sent after `Welcome` and the events that follow. Only names and small
//! values: rows live in the viewport cache of the pane that shows them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ferrum_proto::{
    DaemonMessage, Percent, ProgressState, ProjectChange, ProjectEvent, ProjectId, ProjectInfo,
    SessionEvent, SessionId, SessionInfo, SessionStatus,
};
use ferrum_render::Rgb;
use ferrum_ui::model::{SessionState, StartFailure};

/// A session as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Session {
    project: ProjectId,
    name: Option<String>,
    title: String,
    /// Working directory as OSC 7 reported it, kept as the OS path (`docs/11` §4: never lossy;
    /// shown with `display`).
    cwd: Option<PathBuf>,
    state: SessionState,
    /// Its process id and start (seconds since the Unix epoch) while it runs, and the profile it
    /// started with (protocol 1.3 `Started`); an older daemon leaves out the default one.
    process: Option<(u32, u64)>,
    profile: Option<String>,
    /// The file name of the program it started with (protocol 1.10).
    program: Option<String>,
    /// How its program exited, once it has.
    exit_code: Option<i32>,
    /// Why its program did not start, when it did not (protocol 1.8).
    start_failure: Option<StartFailure>,
    /// Its shell runs a command (protocol 1.8).
    is_busy: bool,
    /// The progress its program reports, in percent (`OSC 9;4`).
    progress: Option<u8>,
}

impl Session {
    /// A session the daemon announced; one started again keeps the directory it is known to
    /// work in, which the daemon does not repeat.
    fn new(info: &SessionInfo, before: Option<Self>) -> Self {
        Self {
            project: info.project_id,
            name: info.name.as_ref().map(|name| name.as_str().to_owned()),
            title: info.title.as_str().to_owned(),
            cwd: before.and_then(|session| session.cwd),
            state: state_of(&info.status),
            process: None,
            profile: None,
            program: None,
            exit_code: match info.status {
                SessionStatus::Exited { code } => code,
                _ => None,
            },
            start_failure: None,
            is_busy: false,
            progress: None,
        }
    }

    /// Its program is over: nothing of it runs or progresses.
    fn end(&mut self, state: SessionState, exit_code: Option<i32>) {
        (self.state, self.exit_code) = (state, exit_code);
        (self.process, self.is_busy, self.progress) = (None, false, None);
    }

    /// OSC 7 reports `file://host/path`: the path is shown and read.
    fn moved_to(&mut self, uri: &str) {
        self.cwd = ferrum_daemon::cwd::from_uri(uri).or_else(|| self.cwd.take());
    }
}

/// A project as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Project {
    id: ProjectId,
    name: String,
    color: Rgb,
    icon: Option<String>,
    roots: Vec<String>,
    sessions: Vec<SessionId>,
}

/// Whether a session's name may come from the title its program sets
/// (`terminal.use_program_title`, `docs/09` §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ProgramTitle {
    /// The program's title (OSC 0/2) names the session.
    #[default]
    Use,
    /// It does not.
    Ignore,
}

/// What session names are made of besides the daemon's state (`docs/09` §2).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Naming {
    /// The name of a session whose profile the daemon did not tell: `shells.default_profile`, else
    /// the login shell's name.
    pub(crate) profile: String,
    /// Whether program titles name sessions.
    pub(crate) program_title: ProgramTitle,
}

/// What the status bar shows besides the daemon's state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Extras {
    /// The focused session's git branch.
    pub(crate) branch: Option<String>,
    /// Ferrum's memory in bytes.
    pub(crate) memory: Option<u64>,
    /// The version of a daemon that refused this UI.
    pub(crate) refused: Option<String>,
}

/// The daemon's state, as far as the UI needs it.
#[derive(Debug, Default)]
pub(crate) struct ClientState {
    projects: Vec<Project>,
    sessions: HashMap<SessionId, Session>,
    naming: Naming,
    /// The daemon sent its whole state (`Synced`).
    pub(crate) is_synced: bool,
    /// The connection ended and the next one has not told its whole state yet.
    pub(crate) is_frozen: bool,
    /// The branches of the directories sessions work in (`chips.rs`).
    branches: chips::Branches,
    /// Each project's layout (`layouts.rs`).
    layouts: HashMap<ProjectId, ferrum_project::Layout>,
    /// The layouts the window saved that the daemon has not answered yet (`layouts.rs`).
    saving: HashMap<ProjectId, std::collections::VecDeque<ferrum_project::Layout>>,
}

impl ClientState {
    /// An empty state whose sessions are named with `naming`.
    pub(crate) fn new(naming: Naming) -> Self {
        Self { naming, ..Self::default() }
    }

    /// The daemon went away: what is known stays, to be shown frozen (`docs/09` §12), until it
    /// or another one welcomes this UI.
    pub(crate) fn freeze(&mut self) {
        (self.is_synced, self.is_frozen) = (false, true);
    }

    /// Forgets everything.
    fn clear(&mut self) {
        let is_frozen = self.is_frozen;
        *self = Self { is_frozen, ..Self::new(std::mem::take(&mut self.naming)) };
    }

    /// Sessions are named with `naming` from now on.
    pub(crate) fn set_naming(&mut self, naming: Naming) {
        self.naming = naming;
    }

    /// How many sessions there are.
    pub(crate) fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Every session.
    pub(crate) fn session_ids(&self) -> Vec<SessionId> {
        self.sessions.keys().copied().collect()
    }

    /// How many sessions have a program running.
    pub(crate) fn running_count(&self) -> usize {
        self.sessions.values().filter(|session| !session.state.is_over()).count()
    }

    /// Applies a daemon message.
    pub(crate) fn apply(&mut self, message: &DaemonMessage) {
        match message {
            // The state of this connection follows: that of the one before is over.
            DaemonMessage::Welcome { .. } => self.clear(),
            DaemonMessage::Synced => (self.is_synced, self.is_frozen) = (true, false),
            DaemonMessage::ProjectEvent(event) => self.project_event(event),
            DaemonMessage::LayoutEvent { project_id, layout } => {
                self.set_wire_layout(*project_id, layout);
            }
            DaemonMessage::SessionEvent { session_id, event } => {
                self.session_event(*session_id, event);
            }
            _ => {}
        }
    }

    fn project_event(&mut self, event: &ProjectEvent) {
        match event {
            ProjectEvent::Created(info) => self.add_project(info),
            ProjectEvent::Updated { project_id, change } => {
                if let Some(project) = self.projects.iter_mut().find(|p| p.id == *project_id) {
                    project.change(change);
                }
            }
            ProjectEvent::Removed { project_id } => {
                self.projects.retain(|p| p.id != *project_id);
                self.layouts.remove(project_id);
                self.saving.remove(project_id);
            }
            ProjectEvent::SessionMoved { session_id, project_id, index } => {
                self.projects.iter_mut().for_each(|p| p.sessions.retain(|id| id != session_id));
                if let Some(project) = self.projects.iter_mut().find(|p| p.id == *project_id) {
                    let at =
                        usize::try_from(*index).unwrap_or(usize::MAX).min(project.sessions.len());
                    project.sessions.insert(at, *session_id);
                }
                if let Some(session) = self.sessions.get_mut(session_id) {
                    session.project = *project_id;
                }
            }
            ProjectEvent::Reordered { project_id, index } => {
                if let Some(from) = self.projects.iter().position(|p| p.id == *project_id) {
                    let project = self.projects.remove(from);
                    let at = usize::try_from(*index).unwrap_or(usize::MAX).min(self.projects.len());
                    self.projects.insert(at, project);
                }
            }
            _ => {}
        }
    }

    fn add_project(&mut self, info: &ProjectInfo) {
        self.projects.retain(|p| p.id != info.project_id);
        self.projects.push(Project {
            id: info.project_id,
            name: info.name.as_str().to_owned(),
            color: Rgb::new(info.color.r, info.color.g, info.color.b),
            icon: info.icon.as_ref().map(|icon| icon.as_str().to_owned()),
            roots: texts(&info.roots),
            sessions: info.sessions.as_slice().to_vec(),
        });
        self.set_wire_layout(info.project_id, &info.layout);
    }

    fn session_event(&mut self, id: SessionId, event: &SessionEvent) {
        if let SessionEvent::Created(info) = event {
            let session = Session::new(info, self.sessions.remove(&id));
            self.sessions.insert(id, session);
            if let Some(project) = self.projects.iter_mut().find(|p| p.id == info.project_id)
                && !project.sessions.contains(&id)
            {
                project.sessions.push(id);
            }
            return;
        }
        if matches!(event, SessionEvent::Closed) {
            self.sessions.remove(&id);
            self.projects.iter_mut().for_each(|p| p.sessions.retain(|s| *s != id));
            return;
        }
        let Some(session) = self.sessions.get_mut(&id) else { return };
        match event {
            SessionEvent::Renamed(name) => session.name = Some(name.as_str().to_owned()),
            SessionEvent::Title(title) => title.as_str().clone_into(&mut session.title),
            SessionEvent::CwdChanged(uri) => session.moved_to(uri.as_str()),
            SessionEvent::Exited { code } => session.end(SessionState::Exited, *code),
            SessionEvent::Killed => session.end(SessionState::Killed, None),
            SessionEvent::Failed { .. } => session.end(SessionState::Failed, None),
            SessionEvent::StartFailed { reason, command, profile } => {
                session.start_failure = Some(StartFailure {
                    reason: reason.as_str().to_owned(),
                    command: command.as_str().to_owned(),
                });
                session.profile = profile.as_ref().map(|profile| profile.as_str().to_owned());
            }
            // An older daemon may tell what a program printed last after its exit.
            SessionEvent::Command { .. } | SessionEvent::Progress { .. }
                if session.state.is_over() => {}
            SessionEvent::Command { is_running } => session.is_busy = *is_running,
            SessionEvent::Progress { state, value } => session.progress = percent(*state, *value),
            SessionEvent::Started { pid, started_at, profile } => {
                session.process = (!session.state.is_over()).then_some((*pid, *started_at));
                session.profile = profile.as_ref().map(|profile| profile.as_str().to_owned());
            }
            SessionEvent::Program(name) => session.program = Some(name.as_str().to_owned()),
            SessionEvent::Bell if session.state == SessionState::Running => {
                session.state = SessionState::Bell;
            }
            SessionEvent::Activity if session.state == SessionState::Running => {
                session.state = SessionState::Activity;
            }
            _ => {}
        }
    }

    /// The projects in sidebar order.
    pub(crate) fn project_ids(&self) -> impl Iterator<Item = ProjectId> + '_ {
        self.projects.iter().map(|p| p.id)
    }

    /// Whether `project` exists.
    pub(crate) fn has_project(&self, project: ProjectId) -> bool {
        self.projects.iter().any(|p| p.id == project)
    }

    /// The root directories of `project`.
    pub(crate) fn roots_of(&self, project: ProjectId) -> &[String] {
        self.projects.iter().find(|p| p.id == project).map_or(&[], |p| p.roots.as_slice())
    }

    /// The profile `session` started with, when the daemon told it.
    pub(crate) fn profile_of(&self, session: SessionId) -> Option<&str> {
        self.sessions.get(&session)?.profile.as_deref()
    }

    /// The file name of the program `session` started with, when the daemon told it.
    pub(crate) fn program_of(&self, session: SessionId) -> Option<&str> {
        self.sessions.get(&session)?.program.as_deref()
    }

    /// The working directory of `session`, when known.
    pub(crate) fn cwd_of(&self, session: SessionId) -> Option<&Path> {
        self.sessions.get(&session)?.cwd.as_deref()
    }

    /// The sessions of `project`, in order.
    pub(crate) fn sessions_of(&self, project: ProjectId) -> &[SessionId] {
        self.projects.iter().find(|p| p.id == project).map_or(&[], |p| p.sessions.as_slice())
    }

    /// The project of `session`.
    pub(crate) fn project_of(&self, session: SessionId) -> Option<ProjectId> {
        self.sessions.get(&session).map(|s| s.project)
    }

    /// Whether any session exists.
    pub(crate) fn has_any_session(&self) -> bool {
        !self.sessions.is_empty()
    }

    /// The first project named `name`.
    pub(crate) fn project_named(&self, name: &str) -> Option<ProjectId> {
        self.projects.iter().find(|p| p.name == name).map(|p| p.id)
    }

    /// Whether `session` exists.
    pub(crate) fn has_session(&self, session: SessionId) -> bool {
        self.sessions.contains_key(&session)
    }

    /// A shown session has no news anymore.
    pub(crate) fn mark_seen(&mut self, session: SessionId) {
        if let Some(entry) = self.sessions.get_mut(&session)
            && matches!(entry.state, SessionState::Activity | SessionState::Bell)
        {
            entry.state = SessionState::Running;
        }
    }

    /// The directory a session's branch is read from: its cwd, else the project's first root.
    pub(crate) fn branch_dir(&self, session: SessionId) -> Option<&Path> {
        let entry = self.sessions.get(&session)?;
        entry.cwd.as_deref().or_else(|| {
            let project = self.projects.iter().find(|p| p.id == entry.project)?;
            project.roots.first().map(Path::new)
        })
    }
}

impl Project {
    /// Applies a change the daemon announced.
    fn change(&mut self, change: &ProjectChange) {
        match change {
            ProjectChange::Rename(name) => name.as_str().clone_into(&mut self.name),
            ProjectChange::Recolor(color) => self.color = Rgb::new(color.r, color.g, color.b),
            ProjectChange::SetIcon(icon) => {
                self.icon = icon.as_ref().map(|icon| icon.as_str().to_owned());
            }
            ProjectChange::SetRoots(roots) => self.roots = texts(roots),
            _ => {}
        }
    }
}

/// A path as text, for display only (lossy where it is not UTF-8; never used as a path again).
fn shown_path(path: Option<&Path>) -> Option<String> {
    path.map(|path| path.display().to_string())
}

fn texts(list: &ferrum_proto::List<ferrum_proto::Text>) -> Vec<String> {
    list.as_slice().iter().map(|text| text.as_str().to_owned()).collect()
}

fn state_of(status: &SessionStatus) -> SessionState {
    match status {
        SessionStatus::Running => SessionState::Running,
        SessionStatus::Failed { .. } => SessionState::Failed,
        SessionStatus::Killed => SessionState::Killed,
        _ => SessionState::Exited,
    }
}

/// The number of a progress report; none once it is removed or while it has no end.
fn percent(state: ProgressState, value: Percent) -> Option<u8> {
    let has_number = !matches!(state, ProgressState::Remove | ProgressState::Indeterminate);
    has_number.then(|| value.get())
}

mod chips;
mod layouts;
mod model;

pub(crate) use chips::changes_dirs;
#[cfg(test)]
mod tests;
