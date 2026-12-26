//! The window's model built from the client state (`docs/02` §4: plain values `ferrum-ui`
//! shows) and the `docs/09` §2 name resolution.

use std::path::Path;

use ferrum_proto::{ProjectId, SessionId};
use ferrum_ui::model::{Model, ProjectEntry, SessionDetails, SessionEntry, StatusLine};
use ferrum_ui::strings;

use super::{ClientState, Extras, Naming, ProgramTitle, Project, Session, shown_path};

impl ClientState {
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
        let cwd = focused
            .and_then(|id| self.sessions.get(&id))
            .and_then(|s| shown_path(s.cwd.as_deref()));
        Model {
            projects,
            shown,
            focused,
            layout: None,
            status: StatusLine {
                project: project.map(|p| p.name.clone()).unwrap_or_default(),
                branch,
                cwd,
                session_count: project.map_or(0, |p| p.sessions.len()),
                memory_bytes,
            },
            is_connected: self.is_synced,
            refused,
            set_aside: Vec::new(), // the app knows
            unspilled: Vec::new(), // and these
        }
    }

    /// The name of session `id`, as the sidebar shows it.
    pub(crate) fn session_name(&self, id: SessionId) -> Option<String> {
        let project = self.projects.iter().find(|project| project.sessions.contains(&id))?;
        Some(name_of(project, self.sessions.get(&id)?, &self.naming))
    }

    fn entry(&self, project: &Project) -> ProjectEntry {
        let sessions = project
            .sessions
            .iter()
            .filter_map(|id| {
                let session = self.sessions.get(id)?;
                let profile = session.profile.as_ref().unwrap_or(&self.naming.profile);
                let details = SessionDetails {
                    cwd: shown_path(session.cwd.as_deref()),
                    profile: profile.clone(),
                    process: session.process,
                    start_failure: session.start_failure.clone(),
                };
                Some(SessionEntry {
                    id: *id,
                    name: name_of(project, session, &self.naming),
                    state: session.state,
                    details,
                    chips: self.chips(project, session),
                })
            })
            .collect();
        ProjectEntry {
            id: project.id,
            name: project.name.clone(),
            color: project.color,
            icon: project.icon.clone(),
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
        session.cwd.as_deref().or(project.roots.first().map(Path::new)).unwrap_or(Path::new(""));
    let basename = directory
        .file_name()
        .map_or_else(|| directory.display().to_string(), |name| name.display().to_string());
    strings::PROFILE_AND_DIR
        .replace(strings::PROFILE, session.profile.as_ref().unwrap_or(&naming.profile))
        .replace(strings::DIR, &basename)
}
