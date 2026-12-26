//! Sessions on their way to another project (`FR-UI-003`): only the file of that project has them,
//! until it is known to be stored; in memory, and in what an export takes, they are in their own.

use std::collections::HashSet;
use std::path::PathBuf;

use ferrum_project::{Project, ProjectError, ProjectId, SessionEntry, SessionKey};

use super::{Projects, Write};

/// A session that moves to place `index` of project `to`.
#[derive(Debug)]
pub(crate) struct Arrival {
    pub(crate) session: SessionKey,
    pub(crate) to: ProjectId,
    pub(crate) index: usize,
}

/// Makes `entry`, whose folder was `root`, one of a project with `roots`: it belongs to the same
/// folder there, else to the first (`FR-PROJ-003`: the default), and starts again where it was.
fn settle(entry: &mut SessionEntry, root: Option<PathBuf>, roots: &[PathBuf]) {
    let same = roots.iter().position(|known| Some(known) == root.as_ref());
    entry.root = same.and_then(|at| u16::try_from(at).ok()).unwrap_or_default();
    entry.cwd = entry.cwd.take().or(root);
}

/// The sessions that arrive in a project up to this number: what its file, once stored, has.
pub(crate) type Arrivals = (ProjectId, u64);

impl Write {
    /// Puts a newer one of the same file in its place.
    pub(crate) fn replace(&mut self, newer: Self) {
        let arrivals = newer.arrivals.or(self.arrivals);
        *self = Self { arrivals, ..newer };
    }
}

impl Projects {
    /// Adds `arrival` to what the file of its project has; that file, which tells when it is stored.
    pub(crate) fn arrive(&mut self, arrival: Arrival) -> Option<Write> {
        self.last_arrival += 1;
        let (to, number) = (arrival.to, self.last_arrival);
        self.arriving.push((number, arrival));
        Some(Write { arrivals: Some((to, number)), ..self.stored_file(to)? })
    }

    /// Takes the first arrival that `is` it off the list.
    pub(crate) fn depart(&mut self, is: impl Fn(u64, &Arrival) -> bool) -> Option<Arrival> {
        let at = self.arriving.iter().position(|(number, arrival)| is(*number, arrival))?;
        Some(self.arriving.remove(at).1)
    }

    /// `project` with the session of `arrival`, as its own project has it now.
    pub(crate) fn joined(&self, project: &Project, arrival: &Arrival) -> Option<Project> {
        let from = self.get(self.owner_of(arrival.session.0)?)?;
        let mut entry = from.sessions().iter().find(|e| e.key == arrival.session)?.clone();
        let root = from.roots().get(usize::from(entry.root)).cloned();
        settle(&mut entry, root, project.roots());
        let mut parts = project.clone().into_parts();
        parts.sessions.insert(arrival.index.min(parts.sessions.len()), entry);
        let joined = Project::try_from(parts);
        joined.inspect_err(|error| tracing::warn!(%error, "a session cannot move")).ok()
    }

    /// The file of a project with the sessions that arrive; one that cannot stays where it is.
    pub(crate) fn stored_file(&mut self, id: ProjectId) -> Option<Write> {
        let mut project = self.items.get(&id)?.clone();
        let mut arriving = std::mem::take(&mut self.arriving);
        arriving.retain(|(_, arrival)| {
            arrival.to != id
                || self.joined(&project, arrival).map(|joined| project = joined).is_some()
        });
        self.arriving = arriving;
        self.write_of(&project)
    }

    /// Replaces a project by `changed`, if it is.
    pub(crate) fn put(&mut self, changed: Option<Project>) {
        self.items.extend(changed.map(|project| (project.id(), project)));
    }

    /// A session in two projects stays in the first: the daemon ended between the two files of a
    /// move, or the second could not be written.
    pub(super) fn keep_one_of_each(&mut self) {
        let mut seen = HashSet::new();
        for id in self.order.clone() {
            let keys = self.items.get(&id).into_iter().flat_map(Project::sessions).map(|e| e.key);
            let twice: Vec<SessionKey> = keys.filter(|key| !seen.insert(*key)).collect();
            if twice.is_empty() {
                continue;
            }
            tracing::warn!("a session was in two projects; it stays in the first");
            let kept = self.update::<ProjectError>(id, |parts| {
                parts.sessions.retain(|entry| !twice.contains(&entry.key));
                for &key in &twice {
                    parts.layout = parts.layout.take().and_then(|tree| tree.without(key));
                }
                Ok(())
            });
            if let Ok(Some(write)) = kept {
                let _logged = crate::worker::save(&write);
            }
        }
    }
}
