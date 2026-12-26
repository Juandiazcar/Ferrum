//! Moving a session (`FR-UI-003`). One that goes to another project is in two files: that of the
//! other project is stored first, and only then is the session taken out of its own. When that
//! fails (a full disk) nothing is moved. The clients' other changes wait meanwhile (`waiting.rs`).

use std::path::PathBuf;

use ferrum_project::{Project, SessionEntry};
use ferrum_proto::{DaemonMessage, ProjectEvent, ProjectId, SessionId};

use super::Daemon;
use super::mutations::key;
use crate::projects::Write;
use crate::worker::Job;

/// A move to another project whose file is being stored.
pub(super) struct Move {
    session: SessionId,
    to: ProjectId,
    index: usize,
}

/// Makes `entry`, whose folder was `root`, one of a project with `roots`: it belongs to the same
/// folder there, else to the first (`FR-PROJ-003`: the default), and starts again where it was.
fn settle(entry: &mut SessionEntry, root: Option<PathBuf>, roots: &[PathBuf]) {
    let same = roots.iter().position(|known| Some(known) == root.as_ref());
    entry.root = same.and_then(|at| u16::try_from(at).ok()).unwrap_or_default();
    entry.cwd = entry.cwd.take().or(root);
}

impl Daemon {
    pub(super) fn move_session(&mut self, id: SessionId, to: ProjectId, index: u32) {
        let Some(from) = self.sessions.get(&id).map(|session| session.project) else { return };
        let index = usize::try_from(index).unwrap_or(usize::MAX);
        if from != to {
            let _refused = !self.store_move(Move { session: id, to, index }, None); // logged
            return;
        }
        let moved = self.change_project(to, |parts| {
            let Some(at) = parts.sessions.iter().position(|e| e.key.0 == id.0) else {
                return Ok(());
            };
            let entry = parts.sessions.remove(at);
            parts.sessions.insert(index.min(parts.sessions.len()), entry);
            Ok(())
        });
        if moved {
            self.announce_move(&Move { session: id, to, index });
        }
    }

    /// The file of the other project was `stored`, or could not be.
    pub(super) fn move_stored(&mut self, stored: Option<Write>) {
        let Some(moving) = self.moving.take() else { return }; // an import replaced the projects
        let to = moving.to;
        let is_moving = stored.is_some() && self.store_move(moving, stored);
        if !is_moving && let Some(write) = self.projects.file_of(key(to)) {
            self.submit(Job::Write(write)); // as it is: what a try left there goes
        }
    }

    /// Makes the move if the other project is `stored` with the session, else stores it so: a session
    /// that closed meanwhile has changed it. `false` when it cannot move.
    fn store_move(&mut self, moving: Move, stored: Option<Write>) -> bool {
        let Some(target) = self.with_moved(&moving) else { return false };
        let Some(write) = self.projects.write_of(&target) else { return false };
        if stored.is_none_or(|stored| stored.text != write.text) {
            self.moving = Some(moving);
            self.submit(Job::Store(write));
            return true;
        }
        let Some(session) = self.sessions.get_mut(&moving.session) else { return false };
        let from = std::mem::replace(&mut session.project, moving.to);
        self.projects.put(target);
        self.forget_session(from, moving.session);
        self.announce_move(&moving);
        true
    }

    /// The project a session moves to, with it; none when it is refused, or the session is gone.
    fn with_moved(&self, moving: &Move) -> Option<Project> {
        let from = self.projects.get(key(self.sessions.get(&moving.session)?.project))?;
        let mut entry = from.sessions().iter().find(|e| e.key.0 == moving.session.0)?.clone();
        let root = from.roots().get(usize::from(entry.root)).cloned();
        let before = self.projects.get(key(moving.to))?;
        settle(&mut entry, root, before.roots());
        let mut parts = before.clone().into_parts();
        parts.sessions.insert(moving.index.min(parts.sessions.len()), entry);
        let checked = Project::try_from(parts).and_then(|project| {
            project.check_growth(before, &self.config.settings.projects.limits)?;
            Ok(project)
        });
        checked.inspect_err(|error| tracing::warn!(%error, "a move was refused")).ok()
    }

    fn announce_move(&mut self, moved: &Move) {
        self.announce(DaemonMessage::ProjectEvent(ProjectEvent::SessionMoved {
            session_id: moved.session,
            project_id: moved.to,
            index: u32::try_from(moved.index).unwrap_or(u32::MAX),
        }));
    }
}
