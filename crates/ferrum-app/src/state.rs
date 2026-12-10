//! What the UI knows of the daemon's state (`docs/02` §4: the daemon is authoritative and echoes
//! every mutation): projects, their sessions and each session's name, title, cwd and status,
//! kept from the state sent after `Welcome` and the events that follow. Only names and small
//! values: rows live in the viewport cache of the pane that shows them.

use std::collections::HashMap;
use std::path::Path;

use ferrum_proto::{
    DaemonMessage, ProjectEvent, ProjectId, ProjectInfo, SessionEvent, SessionId, SessionStatus,
};
use ferrum_render::Rgb;
use ferrum_ui::model::{
    Model, ProjectEntry, SessionChips, SessionDetails, SessionEntry, SessionState, StatusLine,
};
use ferrum_ui::strings;

/// A session as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Session {
    project: ProjectId,
    name: Option<String>,
    title: String,
    cwd: Option<String>,
    state: SessionState,
}

/// A project as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Project {
    id: ProjectId,
    name: String,
    color: Rgb,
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
    /// The profile sessions start with: `shells.default_profile`, else the login shell's name.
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
}

impl ClientState {
    /// An empty state whose sessions are named with `naming`.
    pub(crate) fn new(naming: Naming) -> Self {
        Self { naming, ..Self::default() }
    }

    /// Forgets everything (the daemon went away).
    pub(crate) fn clear(&mut self) {
        *self = Self::new(std::mem::take(&mut self.naming));
    }

    /// Applies a daemon message.
    pub(crate) fn apply(&mut self, message: &DaemonMessage) {
        match message {
            DaemonMessage::Synced => self.is_synced = true,
            DaemonMessage::ProjectEvent(event) => self.project_event(event),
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
                if let (Some(project), ferrum_proto::ProjectChange::Rename(name)) =
                    (self.projects.iter_mut().find(|p| p.id == *project_id), change)
                {
                    name.as_str().clone_into(&mut project.name);
                }
                if let (Some(project), ferrum_proto::ProjectChange::Recolor(color)) =
                    (self.projects.iter_mut().find(|p| p.id == *project_id), change)
                {
                    project.color = Rgb::new(color.r, color.g, color.b);
                }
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
            roots: info.roots.as_slice().iter().map(|root| root.as_str().to_owned()).collect(),
            sessions: info.sessions.as_slice().to_vec(),
        });
    }

    fn session_event(&mut self, id: SessionId, event: &SessionEvent) {
        if let SessionEvent::Created(info) = event {
            let session = Session {
                project: info.project_id,
                name: info.name.as_ref().map(|name| name.as_str().to_owned()),
                title: info.title.as_str().to_owned(),
                cwd: None,
                state: state_of(&info.status),
            };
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
            SessionEvent::CwdChanged(uri) => {
                // OSC 7 reports `file://host/path`: the path is shown and read.
                session.cwd = ferrum_daemon::cwd::from_uri(uri.as_str())
                    .map(|path| path.to_string_lossy().into_owned());
            }
            SessionEvent::Exited { .. } | SessionEvent::Killed => {
                session.state = SessionState::Exited;
            }
            SessionEvent::Failed { .. } => session.state = SessionState::Failed,
            SessionEvent::Bell if session.state == SessionState::Running => {
                session.state = SessionState::Bell;
            }
            SessionEvent::Activity if session.state == SessionState::Running => {
                session.state = SessionState::Activity;
            }
            _ => {}
        }
    }

    /// The first project, if any.
    pub(crate) fn first_project(&self) -> Option<ProjectId> {
        self.projects.first().map(|p| p.id)
    }

    /// The sessions of `project`, in order.
    pub(crate) fn sessions_of(&self, project: ProjectId) -> &[SessionId] {
        self.projects.iter().find(|p| p.id == project).map_or(&[], |p| p.sessions.as_slice())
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
    pub(crate) fn branch_dir(&self, session: SessionId) -> Option<&str> {
        let entry = self.sessions.get(&session)?;
        entry.cwd.as_deref().or_else(|| {
            let project = self.projects.iter().find(|p| p.id == entry.project)?;
            project.roots.first().map(String::as_str)
        })
    }

    /// The window's model for `shown` with `focused` in the pane.
    pub(crate) fn model(
        &self,
        view: (Option<ProjectId>, Option<SessionId>),
        extras: Extras,
    ) -> Model {
        let (shown, focused) = view;
        let Extras { branch, memory: memory_bytes, refused } = extras;
        let projects = self.projects.iter().map(|p| self.entry(p)).collect();
        let project = shown.and_then(|id| self.projects.iter().find(|p| p.id == id));
        let cwd = focused.and_then(|id| self.sessions.get(&id)).and_then(|s| s.cwd.clone());
        Model {
            projects,
            shown,
            focused,
            status: StatusLine {
                project: project.map(|p| p.name.clone()).unwrap_or_default(),
                branch,
                cwd,
                session_count: project.map_or(0, |p| p.sessions.len()),
                memory_bytes,
            },
            is_connected: self.is_synced,
            refused,
        }
    }

    fn entry(&self, project: &Project) -> ProjectEntry {
        let sessions = project
            .sessions
            .iter()
            .filter_map(|id| {
                let session = self.sessions.get(id)?;
                let details = SessionDetails {
                    cwd: session.cwd.clone(),
                    profile: self.naming.profile.clone(),
                    process: None,
                };
                Some(SessionEntry {
                    id: *id,
                    name: name_of(project, session, &self.naming),
                    state: session.state,
                    details,
                    chips: SessionChips::default(),
                })
            })
            .collect();
        ProjectEntry {
            id: project.id,
            name: project.name.clone(),
            color: project.color,
            icon: None,
            roots: project.roots.clone(),
            sessions,
        }
    }
}

/// `docs/09` §2 name resolution: the user's name, the program's title (when
/// `terminal.use_program_title` is on), then the profile name with the cwd's (or the project
/// root's) directory name.
fn name_of(project: &Project, session: &Session, naming: &Naming) -> String {
    if let Some(name) = &session.name {
        return name.clone();
    }
    if naming.program_title == ProgramTitle::Use && !session.title.is_empty() {
        return session.title.clone();
    }
    let directory =
        session.cwd.as_deref().or(project.roots.first().map(String::as_str)).unwrap_or_default();
    let basename = Path::new(directory)
        .file_name()
        .map_or_else(|| directory.to_owned(), |name| name.to_string_lossy().into_owned());
    strings::PROFILE_AND_DIR
        .replace(strings::PROFILE, &naming.profile)
        .replace(strings::DIR, &basename)
}

fn state_of(status: &SessionStatus) -> SessionState {
    match status {
        SessionStatus::Running => SessionState::Running,
        SessionStatus::Failed { .. } => SessionState::Failed,
        _ => SessionState::Exited,
    }
}

#[cfg(test)]
mod tests;
