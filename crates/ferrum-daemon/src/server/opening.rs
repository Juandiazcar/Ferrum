//! Opening projects (`FR-PROJ-002`, `FR-PROJ-007`, `docs/09` §2–3): a new project with its
//! color, icon and startup recipe; a project opened with no session (its recipe runs, or one
//! session starts in its first root); quick terminals in the synthetic *Scratch* project; and
//! *Duplicate layout*, a new project whose layout has a new session in each pane.

use std::path::PathBuf;

use ferrum_project::{
    Arrangement, Layout, Project, ProjectId as ProjectKey, ProjectKind, ProjectParts, Recipe,
    RecipeSession, SessionEntry, SessionKey,
};
use ferrum_proto::{
    ClientMessage, DaemonMessage, NewProject, ProjectEvent, ProjectId, RecipeSpec, SessionEvent,
    SessionId, Text,
};

use super::Daemon;
use super::lifecycle::Start;
use super::state::project_info;
use crate::session::SessionKind;
use crate::worker::Job;

/// What a startup command is followed by: Enter, a carriage return (`FR-PROJ-007`: the command
/// is typed into the shell once it starts).
const ENTER: &str = "\r";

fn key(id: ProjectId) -> ProjectKey {
    ProjectKey(id.0)
}

impl Daemon {
    /// Handles the requests of protocol 1.3 that open projects, and answers `client` with the
    /// session to show (`Answered`); other messages are ignored.
    pub(super) fn handle_opening(&mut self, client: u64, message: ClientMessage) {
        let (request, session) = match message {
            ClientMessage::NewProject(spec) => (spec.request, self.new_project(spec)),
            ClientMessage::OpenProject { project_id, request } => {
                (request, self.open_project(project_id))
            }
            ClientMessage::QuickTerminal { name, root, request } => {
                (request, self.quick_terminal(&name, &root))
            }
            ClientMessage::DuplicateLayout { project_id, name, request } => {
                (request, self.duplicate_layout(project_id, &name))
            }
            _ => return,
        };
        self.answer(client, request, session);
    }

    /// Tells `client` its request `request` is done, after every event it caused (`Answered`).
    pub(super) fn answer(&mut self, client: u64, request: u64, session: Option<SessionId>) {
        let message = Box::new(DaemonMessage::Answered { request, session });
        self.submit(Job::Reply { client, message });
    }

    /// Adds a project at the end of the sidebar and announces it.
    pub(super) fn add_project(&mut self, project: Project) -> ProjectId {
        let id = ProjectId(project.id().0);
        let info = project_info(&project);
        for write in self.projects.insert(project) {
            self.submit(Job::Write(write));
        }
        self.announce(DaemonMessage::ProjectEvent(ProjectEvent::Created(info)));
        id
    }

    /// Checks parts against the model and the user's limits and adds the project.
    fn add_parts(&mut self, parts: ProjectParts) -> Option<ProjectId> {
        let checked = Project::try_from(parts).and_then(|project| {
            project.check_limits(&self.config.settings.projects.limits)?;
            Ok(project)
        });
        match checked {
            Ok(project) => Some(self.add_project(project)),
            Err(error) => {
                tracing::warn!(%error, "a project was not created");
                None
            }
        }
    }

    fn new_project(&mut self, spec: NewProject) -> Option<SessionId> {
        let roots = spec.roots.as_slice().iter().map(|root| PathBuf::from(root.as_str())).collect();
        let Ok(project) = Project::new(ProjectKey::new_random(), roots) else {
            tracing::warn!("a project with unusable directories was not created");
            return None;
        };
        let mut parts = project.into_parts();
        if !spec.name.as_str().trim().is_empty() {
            spec.name.as_str().clone_into(&mut parts.name);
        }
        parts.color = ferrum_config::Rgb { r: spec.color.r, g: spec.color.g, b: spec.color.b };
        parts.icon = spec.icon.map(Text::into_string);
        parts.recipe = spec.recipe.map(recipe_of);
        let id = self.add_parts(parts)?;
        self.open_project(id)
    }

    /// Starts a project that has no session: its recipe, or one session in its first root.
    /// The first session it started, none when the project has sessions already.
    fn open_project(&mut self, id: ProjectId) -> Option<SessionId> {
        let project = self.projects.get(key(id))?;
        if !project.sessions().is_empty() {
            return None;
        }
        match project.recipe().cloned() {
            Some(recipe) if !recipe.sessions.is_empty() => self.run_recipe(id, &recipe),
            _ => self.create_session(id, SessionKind::Terminal, 0),
        }
    }

    fn run_recipe(&mut self, id: ProjectId, recipe: &Recipe) -> Option<SessionId> {
        let project = self.projects.get(key(id))?;
        let launches = match recipe.launches(project.roots()) {
            Ok(launches) => launches,
            Err(error) => {
                tracing::warn!(%error, "a startup recipe could not run");
                return None;
            }
        };
        let first = self.next_session;
        let keys: Vec<SessionKey> = (first..).take(launches.len()).map(SessionKey).collect();
        let entries = keys.iter().zip(&recipe.sessions).zip(&launches).map(|((&k, s), l)| {
            let mut entry = SessionEntry::new(k, s.root);
            (entry.name, entry.profile) = (Some(l.name.clone()), l.profile.clone());
            entry.cwd = Some(l.cwd.clone());
            entry
        });
        let entries: Vec<SessionEntry> = entries.collect();
        let added = self.change_project(id, |parts| {
            parts.sessions.extend(entries);
            parts.layout = recipe.layout(&keys);
            Ok(())
        });
        if !added {
            return None;
        }
        self.next_session = keys.last().map_or(first, |last| last.0.saturating_add(1));
        for (session, launch) in keys.iter().zip(launches) {
            let (profile, cwd) = (launch.profile, launch.cwd);
            let start = Start {
                id: SessionId(session.0),
                project: id,
                kind: SessionKind::Terminal,
                profile,
                cwd,
            };
            self.launch(&start, launch.command.as_deref());
        }
        self.broadcast_layout(id);
        keys.first().map(|key| SessionId(key.0))
    }

    /// Starts a session already listed in its project, announces it and types its startup
    /// command.
    pub(super) fn launch(&mut self, start: &Start, command: Option<&str>) {
        let session = self.start_session(start);
        self.sessions.insert(start.id, session);
        if let Some(info) = self.session_info(start.id) {
            let event = SessionEvent::Created(info);
            self.announce(DaemonMessage::SessionEvent { session_id: start.id, event });
        }
        if let Some(command) = command {
            self.input(start.id, format!("{command}{ENTER}").as_bytes());
        }
    }

    fn quick_terminal(&mut self, name: &Text, root: &Text) -> Option<SessionId> {
        let project = match self.projects.scratch() {
            Some(id) => ProjectId(id.0),
            None => self.add_scratch(name, root)?,
        };
        self.create_session(project, SessionKind::Terminal, 0)
    }

    fn add_scratch(&mut self, name: &Text, root: &Text) -> Option<ProjectId> {
        let roots = vec![PathBuf::from(root.as_str())];
        let Ok(project) = Project::new(ProjectKey::new_random(), roots) else {
            tracing::warn!("the scratch project's directory is unusable");
            return None;
        };
        let mut parts = project.into_parts();
        name.as_str().clone_into(&mut parts.name);
        parts.kind = ProjectKind::Scratch;
        self.add_parts(parts)
    }

    fn duplicate_layout(&mut self, id: ProjectId, name: &Text) -> Option<SessionId> {
        let project = self.projects.get(key(id))?;
        let mut parts = project.clone().into_parts();
        let layout = parts.layout.take();
        let old = std::mem::take(&mut parts.sessions);
        let first = self.next_session;
        let panes = layout.as_ref().map(Layout::sessions).unwrap_or_default();
        let pairs: Vec<(SessionKey, SessionKey)> =
            panes.iter().zip(first..).map(|(&from, to)| (from, SessionKey(to))).collect();
        for &(from, to) in &pairs {
            let Some(entry) = old.iter().find(|entry| entry.key == from) else { continue };
            let mut copy = entry.clone();
            copy.key = to;
            parts.sessions.push(copy);
        }
        parts.layout = layout.map(|tree| remap(tree, &pairs));
        (parts.id, parts.kind) = (ProjectKey::new_random(), ProjectKind::Regular);
        name.as_str().clone_into(&mut parts.name);
        let copy = self.add_parts(parts)?;
        self.next_session = pairs.last().map_or(first, |(_, to)| to.0.saturating_add(1));
        self.start_listed(copy);
        self.broadcast_layout(copy);
        pairs.first().map(|(_, to)| SessionId(to.0))
    }

    /// Starts every session a project lists, each in its remembered directory or its root.
    fn start_listed(&mut self, id: ProjectId) {
        let Some(project) = self.projects.get(key(id)) else { return };
        let starts: Vec<Start> = project
            .sessions()
            .iter()
            .map(|entry| {
                let root = project.roots().get(usize::from(entry.root)).cloned();
                let cwd = entry.cwd.clone().filter(|cwd| cwd.is_dir()).or(root);
                let cwd = cwd.unwrap_or_else(|| project.default_root().to_path_buf());
                let profile = entry.profile.clone();
                Start {
                    id: SessionId(entry.key.0),
                    project: id,
                    kind: SessionKind::Terminal,
                    profile,
                    cwd,
                }
            })
            .collect();
        for start in starts {
            self.launch(&start, None);
        }
    }
}

/// The recipe of the protocol's form; checked with its project.
fn recipe_of(spec: RecipeSpec) -> Recipe {
    let session = |entry: ferrum_proto::RecipeEntry| {
        let mut session = RecipeSession::new(entry.name.into_string(), entry.root);
        session.profile = entry.profile.map(Text::into_string);
        session.command = entry.command.map(Text::into_string);
        session
    };
    let arrangement = match spec.arrangement {
        ferrum_proto::Arrangement::SideBySide => Arrangement::SideBySide,
        _ => Arrangement::Single,
    };
    Recipe::new(spec.sessions.into_vec().into_iter().map(session).collect(), arrangement)
}

/// `layout` with each pane's session replaced by its pair in `pairs`. Recursion is bounded: the
/// layout is a validated project layout, at most `MAX_LAYOUT_DEPTH` deep.
fn remap(layout: Layout, pairs: &[(SessionKey, SessionKey)]) -> Layout {
    match layout {
        Layout::Pane { session } => {
            let to = pairs.iter().find(|(from, _)| *from == session).map_or(session, |p| p.1);
            Layout::Pane { session: to }
        }
        Layout::Split { axis, ratio, first, second } => Layout::Split {
            axis,
            ratio,
            first: Box::new(remap(*first, pairs)),
            second: Box::new(remap(*second, pairs)),
        },
    }
}
