//! Mutations of sessions and projects (`docs/02` §4: authoritative in the daemon, persisted, and
//! echoed to every client as events). A change the project model refuses (limits, a bad layout)
//! changes nothing and is logged.

use std::collections::HashSet;
use std::path::PathBuf;

use ferrum_project::{
    Project, ProjectError, ProjectId as ProjectKey, ProjectParts, SessionEntry, SessionKey,
};
use ferrum_proto::{
    ClientMessage, DaemonMessage, Layout, ProjectChange, ProjectEvent, ProjectId, SessionEvent,
    SessionId, SessionStatus, Text,
};

use ferrum_vt::Size;

use super::Daemon;
use super::lend::FAILED_IN_RESTART;
use super::lifecycle::Start;
use crate::layout;
use crate::projects::{Arrival, Arrivals};
use crate::session::restart::Continued;
use crate::session::{SessionKind, guarded};
use crate::worker::Job;

fn key(id: ProjectId) -> ProjectKey {
    ProjectKey(id.0)
}

impl Daemon {
    /// Handles a mutation request.
    pub(super) fn handle_mutation(&mut self, client: u64, message: ClientMessage) {
        match message {
            ClientMessage::CreateSession { project_id, kind, root } => {
                match SessionKind::from_proto(kind) {
                    Some(kind) => {
                        let _session = self.create_session(project_id, kind, root);
                    }
                    None => {
                        tracing::warn!("a session of a kind this daemon cannot run was refused");
                    }
                }
            }
            ClientMessage::CloseSession { session_id } => self.close_session(session_id),
            ClientMessage::Restart { session_id } => self.restart_session(session_id),
            ClientMessage::CreateProject { name, roots } => {
                let roots =
                    roots.into_vec().into_iter().map(|root| PathBuf::from(root.into_string()));
                self.create_project(&name, roots.collect());
            }
            ClientMessage::UpdateProject { project_id, change } => {
                self.update_project(project_id, change);
            }
            ClientMessage::RenameSession { session_id, name } => {
                self.rename_session(session_id, name);
            }
            ClientMessage::MoveSession { session_id, project_id, index } => {
                self.move_session(session_id, project_id, index);
            }
            ClientMessage::ReorderProject { project_id, index } => {
                self.reorder_project(project_id, index);
            }
            ClientMessage::SaveLayout { project_id, layout } => {
                self.save_layout(client, project_id, &layout);
            }
            ClientMessage::RemoveProject { project_id } => self.remove_project(project_id),
            message @ ClientMessage::SetRecipe { .. } => self.set_recipe(client, message),
            message @ (ClientMessage::NewProject(_)
            | ClientMessage::OpenProject { .. }
            | ClientMessage::QuickTerminal { .. }
            | ClientMessage::DuplicateLayout { .. }) => self.handle_opening(client, message),
            // Reserved for Phase 2 (`docs/02` §9); a v1 client never sends them.
            _ => tracing::warn!("a client sent a message this daemon does not handle"),
        }
    }

    fn reorder_project(&mut self, project_id: ProjectId, index: u32) {
        let at = usize::try_from(index).unwrap_or(usize::MAX);
        if let Some(write) = self.projects.reorder(key(project_id), at) {
            self.submit(Job::Write(write));
            let event = ProjectEvent::Reordered { project_id, index };
            self.announce(DaemonMessage::ProjectEvent(event));
        }
    }

    /// Applies `change` to a project and persists it; false when refused: by the model, or by the
    /// user's limits where it adds.
    pub(super) fn change_project(
        &mut self,
        project: ProjectId,
        change: impl FnOnce(&mut ProjectParts) -> Result<(), ProjectError>,
    ) -> bool {
        let Some(before) = self.projects.get(key(project)) else { return false };
        let mut parts = before.clone().into_parts();
        let changed = change(&mut parts).map(|()| parts);
        self.keep_change(key(project), changed)
    }

    /// What every change shares, once in the program and not once for each of them.
    fn keep_change(&mut self, id: ProjectKey, to: Result<ProjectParts, ProjectError>) -> bool {
        let limits = self.config.settings.projects.limits;
        let Some(before) = self.projects.get(id) else { return false };
        let checked = to.and_then(Project::try_from).and_then(|project| {
            project.check_growth(before, &limits)?;
            Ok(project)
        });
        match checked {
            Ok(project) => {
                self.projects.put(Some(project));
                let write = self.projects.stored_file(id);
                write.map(|write| self.submit(Job::Write(write))).is_some()
            }
            Err(error) => {
                tracing::warn!(%error, "a project change was refused");
                false
            }
        }
    }

    /// Starts a session in root `root` of a project; the session, none when it was refused.
    pub(super) fn create_session(
        &mut self,
        project_id: ProjectId,
        kind: SessionKind,
        root: u16,
    ) -> Option<SessionId> {
        let project = self.projects.get(key(project_id))?;
        let cwd = project.roots().get(usize::from(root)).cloned()?;
        let id = SessionId(self.next_session);
        let added = self.change_project(project_id, |parts| {
            parts.sessions.push(SessionEntry::new(SessionKey(id.0), root));
            Ok(())
        });
        if !added {
            return None;
        }
        self.next_session = self.next_session.saturating_add(1);
        let size = Size::default();
        let start = Start { id, project: project_id, kind, profile: None, cwd, size };
        self.launch(&start, None);
        Some(id)
    }

    pub(super) fn close_session(&mut self, id: SessionId) {
        self.end_pty(id); // what panicked in it is logged, and the session goes anyway
        let Some(session) = self.sessions.remove(&id) else { return };
        for client in self.clients.values_mut() {
            client.views.remove(&id);
            client.listings.forget(id);
        }
        let project = session.project;
        let _dropped = guarded(|| drop(session)); // the terminal and its spill file go now
        self.release.session_closed();
        self.cancel_move(id);
        self.forget_session(project, id);
        self.announce(DaemonMessage::SessionEvent { session_id: id, event: SessionEvent::Closed });
    }

    /// Removes a session from its project's list and layout.
    fn forget_session(&mut self, project: ProjectId, id: SessionId) {
        let removed = self.change_project(project, |parts| {
            parts.sessions.retain(|entry| entry.key.0 != id.0);
            parts.layout = parts.layout.take().and_then(|tree| tree.without(SessionKey(id.0)));
            Ok(())
        });
        if removed {
            self.broadcast_layout(project);
        }
    }

    pub(super) fn broadcast_layout(&mut self, project_id: ProjectId) {
        let Some(project) = self.projects.get(key(project_id)) else { return };
        let layout = layout::to_proto(project.layout());
        self.announce(DaemonMessage::LayoutEvent { project_id, layout });
    }

    /// How session `id`, whose program ended, starts again.
    fn next_start(&self, id: SessionId) -> Option<Start> {
        let session = self.sessions.get(&id).filter(|s| s.status != SessionStatus::Running)?;
        let project = self.projects.get(key(session.project))?;
        let entry = project.sessions().iter().find(|entry| entry.key.0 == id.0)?;
        let root = project.roots().get(usize::from(entry.root)).cloned();
        let cwd = entry
            .cwd
            .clone()
            .filter(|cwd| cwd.is_dir())
            .or(root)
            .unwrap_or_else(|| project.default_root().to_path_buf());
        let (project, kind) = (session.project, session.kind);
        let size = session.size;
        Some(Start { id, project, kind, profile: entry.profile.clone(), cwd, size })
    }

    fn restart_session(&mut self, id: SessionId) {
        let Some(start) = self.next_start(id) else { return };
        self.end_pty(id); // what panicked in it is logged, and the program is replaced anyway
        let fresh = self.start_session(&start);
        let Some(mut old) = self.sessions.insert(id, fresh) else { return };
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let continued = session.continue_from(&mut old);
        let _dropped = guarded(|| drop(old)); // the terminal that did not stay
        self.release.work_ended();
        if continued == Continued::Blank {
            self.renumbered(id);
        }
        if self.sessions.get_mut(&id).is_some_and(|session| !session.begin_program()) {
            self.fail_session(id, FAILED_IN_RESTART);
        }
        self.sync_images(id);
        self.schedule_frame(id);
        self.start_search(id);
        if let Some(info) = self.session_info(id) {
            self.announce(DaemonMessage::SessionEvent {
                session_id: id,
                event: SessionEvent::Created(info),
            });
        }
    }

    fn create_project(&mut self, name: &Text, roots: Vec<PathBuf>) {
        let built = Project::new(ProjectKey::new_random(), roots).and_then(|project| {
            let mut parts = project.into_parts();
            if !name.as_str().is_empty() {
                name.as_str().clone_into(&mut parts.name);
            }
            let project = Project::try_from(parts)?;
            project.check_limits(&self.config.settings.projects.limits)?;
            Ok(project)
        });
        match built {
            Ok(project) => {
                let _id = self.add_project(project); // the client learns it from `Created`
            }
            Err(error) => tracing::warn!(%error, "a project was not created"),
        }
    }

    /// Closes a project's sessions, forgets it and deletes its file (`docs/09` §2 *Remove
    /// project*).
    fn remove_project(&mut self, project_id: ProjectId) {
        let Some(project) = self.projects.get(key(project_id)) else { return };
        let sessions: Vec<SessionId> =
            project.sessions().iter().map(|entry| SessionId(entry.key.0)).collect();
        for session in sessions {
            // One that was already told to move goes on in its new project.
            if let Some(arrival) = self.projects.depart(|_, a| a.session.0 == session.0) {
                self.end_move(&arrival, true);
            }
            if self.sessions.get(&session).is_none_or(|known| known.project == project_id) {
                self.close_session(session);
            }
        }
        let Some(removal) = self.projects.remove(key(project_id)) else { return };
        self.submit(Job::Write(removal.order));
        self.submit(Job::Remove(removal.file));
        self.announce(DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id }));
    }

    fn update_project(&mut self, project_id: ProjectId, change: ProjectChange) {
        let applied = self.change_project(project_id, |parts| {
            match &change {
                ProjectChange::Rename(name) => name.as_str().clone_into(&mut parts.name),
                ProjectChange::Recolor(rgb) => {
                    parts.color = ferrum_config::Rgb { r: rgb.r, g: rgb.g, b: rgb.b }
                }
                ProjectChange::SetIcon(icon) => {
                    parts.icon = icon.as_ref().map(|icon| icon.as_str().to_owned());
                }
                ProjectChange::SetRoots(roots) => {
                    parts.roots =
                        roots.as_slice().iter().map(|root| PathBuf::from(root.as_str())).collect();
                }
                _ => {}
            }
            Ok(())
        });
        if applied {
            self.announce(DaemonMessage::ProjectEvent(ProjectEvent::Updated {
                project_id,
                change,
            }));
        }
    }

    fn rename_session(&mut self, id: SessionId, name: Text) {
        let Some(project) = self.sessions.get(&id).map(|session| session.project) else { return };
        let new_name = (!name.as_str().is_empty()).then(|| name.as_str().to_owned());
        let applied = self.change_project(project, |parts| {
            if let Some(entry) = parts.sessions.iter_mut().find(|entry| entry.key.0 == id.0) {
                entry.name = new_name;
            }
            Ok(())
        });
        if applied {
            self.announce(DaemonMessage::SessionEvent {
                session_id: id,
                event: SessionEvent::Renamed(name),
            });
        }
    }

    /// Moves a session. To another project in two files, so that a full disk loses nothing: that of
    /// the other one is stored with it first ([`Self::moves_stored`]), and until then it stays here.
    fn move_session(&mut self, id: SessionId, to: ProjectId, index: u32) {
        let Some(from) = self.sessions.get(&id).map(|session| session.project) else { return };
        let at = usize::try_from(index).unwrap_or(usize::MAX);
        if from != to {
            return self.start_move(Arrival { session: SessionKey(id.0), to: key(to), index: at });
        }
        self.cancel_move(id);
        let moved = self.change_project(to, |parts| {
            if let Some(was) = parts.sessions.iter().position(|entry| entry.key.0 == id.0) {
                let entry = parts.sessions.remove(was);
                parts.sessions.insert(at.min(parts.sessions.len()), entry);
            }
            Ok(())
        });
        if moved {
            self.announce_move(id, to, index);
        }
    }

    fn start_move(&mut self, arrival: Arrival) {
        if self.joined(&arrival).is_some() {
            self.cancel_move(SessionId(arrival.session.0));
            if let Some(write) = self.projects.arrive(arrival) {
                self.submit(Job::Write(write));
            }
        }
    }

    /// The project a session moves to, with it; none when it may not have it.
    fn joined(&self, arrival: &Arrival) -> Option<Project> {
        let before = self.projects.get(arrival.to)?;
        let joined = self.projects.joined(before, arrival)?;
        let checked = joined.check_growth(before, &self.config.settings.projects.limits);
        checked.inspect_err(|error| tracing::warn!(%error, "a move was refused")).ok()?;
        Some(joined)
    }

    /// The file of a project `is_stored` with the sessions that arrive, or could not be. From here on
    /// every version of it has them, so that of their own project can go without them.
    pub(super) fn moves_stored(&mut self, (to, last): Arrivals, is_stored: bool) {
        while let Some(arrival) = self.projects.depart(|n, a| a.to == to && n <= last) {
            self.end_move(&arrival, is_stored);
        }
    }

    /// Makes the move of `arrival`, unless its project could not be stored; then nothing moved.
    fn end_move(&mut self, arrival: &Arrival, is_stored: bool) {
        let to = arrival.to;
        let joined = if is_stored { self.joined(arrival) } else { None };
        let is_moved = joined.is_some();
        self.projects.put(joined);
        self.write_project(to);
        let (id, project) = (SessionId(arrival.session.0), ProjectId(to.0));
        let Some(session) = self.sessions.get_mut(&id).filter(|_| is_moved) else { return };
        let from = std::mem::replace(&mut session.project, project);
        self.forget_session(from, id);
        self.announce_move(id, project, u32::try_from(arrival.index).unwrap_or(u32::MAX));
    }

    /// Session `id` stays where it is.
    fn cancel_move(&mut self, id: SessionId) {
        if let Some(arrival) = self.projects.depart(|_, a| a.session.0 == id.0) {
            self.write_project(arrival.to);
        }
    }

    fn write_project(&mut self, project: ProjectKey) {
        if let Some(write) = self.projects.stored_file(project) {
            self.submit(Job::Write(write));
        }
    }

    fn announce_move(&mut self, session_id: SessionId, project_id: ProjectId, index: u32) {
        let moved = ProjectEvent::SessionMoved { session_id, project_id, index };
        self.announce(DaemonMessage::ProjectEvent(moved));
    }

    /// Stores a project's layout and announces it; a refused layout is answered to its sender
    /// with the stored one, so every `SaveLayout` gets a `LayoutEvent` back and the window
    /// can follow the authoritative layout (`docs/02` §4).
    fn save_layout(&mut self, client: u64, project_id: ProjectId, wire: &Layout) {
        let Some(project) = self.projects.get(key(project_id)) else { return };
        let known: HashSet<SessionKey> = project.sessions().iter().map(|entry| entry.key).collect();
        let Ok(tree) = layout::from_proto(wire, &known) else {
            tracing::warn!("a layout that is not a valid tree was refused");
            return self.layout_reply(client, project_id);
        };
        if self.change_project(project_id, |parts| {
            parts.layout = tree;
            Ok(())
        }) {
            self.announce(DaemonMessage::LayoutEvent { project_id, layout: wire.clone() });
        } else {
            self.layout_reply(client, project_id);
        }
    }

    /// Sends `client` the stored layout of `project_id` (a save of it was refused or dropped).
    pub(super) fn layout_reply(&mut self, client: u64, project_id: ProjectId) {
        let Some(project) = self.projects.get(key(project_id)) else { return };
        let layout = layout::to_proto(project.layout());
        // It repeats what was announced or will be, so it needs no place in the job queue.
        self.replies.push((client, DaemonMessage::LayoutEvent { project_id, layout }));
    }
}
