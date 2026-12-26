//! The session chips of the sidebar (`docs/09` §2: "git branch (if different from project
//! default), running-command hint, exit code if exited"), from what the daemon already sends:
//! the cwd (OSC 7) whose branch the IPC thread reads (`FR-PROJ-004`: on demand, when a session's
//! directory is first seen and again when the window gets focus), the title a running program
//! sets (OSC 0/2) and the exit code. Only the directories of live sessions and of projects'
//! first roots are kept: a closed session's or a left directory's entry goes with the next
//! message, and at most [`MAX_BRANCH_DIRS`] are asked about (`docs/03`: no unbounded growth).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use ferrum_proto::{DaemonMessage, SessionEvent};
use ferrum_ui::model::SessionChips;

use super::{ClientState, Naming, ProgramTitle, Project, Session};

/// Directories whose branch is kept. Reason: far more working directories than one window
/// shows sessions for at once; past it, further sessions show no branch chip.
pub(crate) const MAX_BRANCH_DIRS: usize = 512;

/// The branches read so far and the directories asked about.
#[derive(Debug, Default)]
pub(super) struct Branches {
    read: HashMap<PathBuf, Option<String>>,
    asked: HashSet<PathBuf>,
}

/// Whether `message` can change the directories the chips' branches are read from (a session
/// opened, closed or moved, a cwd, a project's roots): only then is the live set recomputed, so
/// rows, damage and the other per-frame messages allocate nothing here (`docs/03` §3 rule 8).
pub(crate) fn changes_dirs(message: &DaemonMessage) -> bool {
    match message {
        DaemonMessage::Synced | DaemonMessage::ProjectEvent(_) => true,
        DaemonMessage::SessionEvent { event, .. } => matches!(
            event,
            SessionEvent::Created(_) | SessionEvent::Closed | SessionEvent::CwdChanged(_)
        ),
        _ => false,
    }
}

impl ClientState {
    /// The directories sessions work in now (each session's cwd, else its project's first root)
    /// and each project's first root (the project's default branch), at most
    /// [`MAX_BRANCH_DIRS`].
    fn live_dirs(&self) -> HashSet<PathBuf> {
        let sessions = self.sessions.values().filter_map(|s| self.session_dir(s));
        let roots = self.projects.iter().filter_map(|p| p.roots.first().map(Path::new));
        let mut live = HashSet::new();
        for dir in sessions.chain(roots).filter(|dir| dir.is_absolute()) {
            if live.len() >= MAX_BRANCH_DIRS {
                break;
            }
            live.insert(dir.to_path_buf());
        }
        live
    }

    /// The live directories whose branch is not known nor asked yet; they are marked asked.
    /// Entries of directories no longer live are dropped first.
    pub(crate) fn branch_dirs_to_read(&mut self) -> Vec<PathBuf> {
        let live = self.live_dirs();
        self.branches.read.retain(|dir, _| live.contains(dir));
        self.branches.asked.retain(|dir| live.contains(dir));
        let wanted: Vec<PathBuf> =
            live.into_iter().filter(|dir| !self.branches.asked.contains(dir)).collect();
        self.branches.asked.extend(wanted.iter().cloned());
        wanted
    }

    /// Branches the IPC thread read (those of directories still asked about).
    pub(crate) fn set_branches(&mut self, read: Vec<(PathBuf, Option<String>)>) {
        let asked = &self.branches.asked;
        let kept: Vec<_> = read.into_iter().filter(|(dir, _)| asked.contains(dir)).collect();
        self.branches.read.extend(kept);
    }

    /// Forgets the branches (the window got focus: they may have changed, `FR-PROJ-004`).
    pub(crate) fn forget_branches(&mut self) {
        self.branches = Branches::default();
    }

    /// How many directories are kept (read or asked), for the bound's test.
    #[cfg(test)]
    pub(crate) fn branch_entries(&self) -> usize {
        self.branches.read.len().max(self.branches.asked.len())
    }

    /// The directory a session's branch comes from.
    fn session_dir<'a>(&'a self, session: &'a Session) -> Option<&'a Path> {
        session.cwd.as_deref().or_else(|| {
            let project = self.projects.iter().find(|p| p.id == session.project)?;
            project.roots.first().map(Path::new)
        })
    }

    fn branch_of(&self, dir: Option<&Path>) -> Option<&str> {
        self.branches.read.get(dir?)?.as_deref()
    }

    /// The chips of `session` in `project`.
    pub(super) fn chips(&self, project: &Project, session: &Session) -> SessionChips {
        let default = self.branch_of(project.roots.first().map(Path::new));
        let branch = self.branch_of(self.session_dir(session)).filter(|b| Some(*b) != default);
        SessionChips {
            branch: branch.map(str::to_owned),
            hint: hint(session, &self.naming),
            exit_code: session.exit_code,
            is_busy: session.is_busy,
            progress: session.progress,
        }
    }
}

/// What a session runs, from the title its program set, unless the title already names it.
fn hint(session: &Session, naming: &Naming) -> Option<String> {
    let names_it = session.name.is_none() && naming.program_title == ProgramTitle::Use;
    let running = session.exit_code.is_none() && !session.title.is_empty();
    (running && !names_it).then(|| session.title.clone())
}
