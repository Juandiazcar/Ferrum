//! The session chips of the sidebar (`docs/09` §2: "git branch (if different from project
//! default), running-command hint, exit code if exited"), from what the daemon already sends:
//! the cwd (OSC 7) whose branch the IPC thread reads (`FR-PROJ-004`: on demand, when a session's
//! directory is first seen and again when the window gets focus), the title a running program
//! sets (OSC 0/2) and the exit code.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use ferrum_ui::model::SessionChips;

use super::{ClientState, Naming, ProgramTitle, Project, Session};

/// The branches read so far and the directories asked about.
#[derive(Debug, Default)]
pub(super) struct Branches {
    read: HashMap<PathBuf, Option<String>>,
    asked: HashSet<PathBuf>,
}

impl ClientState {
    /// The directories whose branch is not known nor asked yet: each session's (its cwd, else
    /// its project's first root) and each project's first root (the project's default branch).
    /// They are marked asked.
    pub(crate) fn branch_dirs_to_read(&mut self) -> Vec<PathBuf> {
        let sessions = self.sessions.values().filter_map(|s| self.session_dir(s));
        let roots = self.projects.iter().filter_map(|p| p.roots.first().map(Path::new));
        let mut wanted: Vec<PathBuf> = Vec::new();
        for dir in sessions.chain(roots).filter(|dir| dir.is_absolute()) {
            if !self.branches.asked.contains(dir) && !wanted.iter().any(|known| known == dir) {
                wanted.push(dir.to_path_buf());
            }
        }
        self.branches.asked.extend(wanted.iter().cloned());
        wanted
    }

    /// Branches the IPC thread read.
    pub(crate) fn set_branches(&mut self, read: Vec<(PathBuf, Option<String>)>) {
        self.branches.read.extend(read);
    }

    /// Forgets the branches (the window got focus: they may have changed, `FR-PROJ-004`).
    pub(crate) fn forget_branches(&mut self) {
        self.branches = Branches::default();
    }

    /// The directory a session's branch comes from.
    fn session_dir<'a>(&'a self, session: &'a Session) -> Option<&'a Path> {
        session.cwd.as_deref().map(Path::new).or_else(|| {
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
        }
    }
}

/// What a session runs, from the title its program set, unless the title already names it.
fn hint(session: &Session, naming: &Naming) -> Option<String> {
    let names_it = session.name.is_none() && naming.program_title == ProgramTitle::Use;
    let running = session.exit_code.is_none() && !session.title.is_empty();
    (running && !names_it).then(|| session.title.clone())
}
