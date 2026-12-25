//! An import on the worker (`FR-DATA-003`): the staged projects are read, checked, written beside
//! the ones here and swapped in, all or nothing. It works in slices of [`SLICE`], one file or move
//! after the other, so hundreds of files never keep the other sessions' work waiting. The rename
//! that commits is the last step: a failure or a cancel before it undoes everything, in slices
//! too; after it the import is done and nothing cancels it. It holds the lock of the data directory's
//! swaps from its first slice to its end: whoever finds the lock free and the staging directory
//! gone knows how the import ended (`ferrum_config::swap`).

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ferrum_config::swap::{self, Swap};
use ferrum_config::{Settings, store};
use ferrum_platform::private_fs::create_private_dir;
use ferrum_project::transfer::{
    DATA_PART, HISTORY_DIR, MAX_IMPORT_PROJECTS, MAX_IMPORT_SESSIONS, READY_DIR, history_file,
    staging_dir,
};
use ferrum_project::{
    PROJECT_SCHEMA, PROJECTS_DIR, Project, ProjectId, ProjectKind, ProjectParts, SessionKey,
};
use ferrum_proto::ImportMode;

use super::{ImportError, history_path};
use crate::history::SLICE;
use crate::layout;
use crate::projects::{ORDER_FILE, by_name, order_text, project_files, read_order};

/// What an import is asked to do, and what it must know of the daemon.
pub(crate) struct ImportJob {
    pub(crate) data_dir: PathBuf,
    /// The settings file, which the helper has already replaced.
    pub(crate) settings_file: PathBuf,
    /// The settings in force, kept when there is no usable file.
    pub(crate) settings: Settings,
    pub(crate) transfer: u64,
    pub(crate) mode: ImportMode,
    /// The projects here, in sidebar order.
    pub(crate) order: Vec<ProjectId>,
    pub(crate) has_scratch: bool,
    /// The first free session number.
    pub(crate) next_session: u64,
}

/// What an import put in place.
#[derive(Debug)]
pub(crate) struct Imported {
    /// The new projects, in sidebar order; their files are written.
    pub(crate) projects: Vec<Project>,
    /// The sessions that have a history to read back.
    pub(crate) histories: HashSet<u64>,
    /// The settings its sessions start with.
    pub(crate) settings: Settings,
}

/// An import under way.
pub(crate) struct Import {
    job: ImportJob,
    swap: Swap,
    /// Held from the first slice on.
    lock: Option<File>,
    step: Step,
    /// What the swap replaces, from its start on.
    entries: Vec<String>,
    is_cancelled: bool,
}

/// What comes next.
enum Step {
    /// Take the lock and look at what is staged.
    Start,
    /// Read the staged files, the last one first.
    Read { files: Vec<PathBuf>, projects: HashMap<ProjectId, Project> },
    /// Write the new files.
    Write { numbered: Numbered, next: usize },
    /// Move the staged histories under their sessions' new numbers.
    Histories { numbered: Numbered, next: usize, placed: HashSet<u64> },
    /// Put entry after entry in place, then commit.
    Swap { projects: Vec<Project>, histories: HashSet<u64>, next: usize },
    /// Put them back, the last one first.
    Undo { error: ImportError, left: usize },
    /// Remove the files that were prepared, and end with the error.
    Clear { error: ImportError, files: Vec<PathBuf> },
}

/// The projects to add, with their sessions numbered after the ones here, and each session's old
/// and new number.
#[derive(Default)]
struct Numbered {
    projects: Vec<Project>,
    sessions: Vec<(u64, u64)>,
}

impl Import {
    pub(crate) fn new(job: ImportJob) -> Self {
        let swap = Swap::new(&job.data_dir, DATA_PART, job.transfer);
        Self { job, swap, lock: None, step: Step::Start, entries: Vec::new(), is_cancelled: false }
    }

    /// Makes the next slices end it with nothing changed.
    pub(crate) fn cancel(&mut self) {
        self.is_cancelled = true;
    }

    /// Works for one [`SLICE`]; what was imported once it is all in place.
    ///
    /// # Errors
    /// [`ImportError`]; nothing changed, unless [`Swap::is_started`] still: the next import or
    /// start undoes it then.
    pub(crate) fn advance(&mut self) -> Result<Option<Imported>, ImportError> {
        let started = Instant::now();
        loop {
            let is_undoing = matches!(self.step, Step::Undo { .. } | Step::Clear { .. });
            let done = if self.is_cancelled && !is_undoing {
                Err(ImportError::Cancelled)
            } else {
                self.step()
            };
            match done {
                Ok(None) => {}
                Err(error) if !is_undoing && self.lock.is_some() => {
                    self.step = Step::Undo { error, left: self.entries.len() };
                }
                ended => return ended,
            }
            if started.elapsed() >= SLICE {
                return Ok(None);
            }
        }
    }

    /// The next step: about one file or one move.
    pub(super) fn step(&mut self) -> Result<Option<Imported>, ImportError> {
        self.step = match std::mem::replace(&mut self.step, Step::Start) {
            Step::Start => self.start()?,
            Step::Read { files, projects } => self.read(files, projects)?,
            Step::Write { numbered, next } => {
                if let Some(project) = numbered.projects.get(next) {
                    self.write(project)?;
                    Step::Write { numbered, next: next.saturating_add(1) }
                } else {
                    self.write_order(&numbered.projects)?;
                    Step::Histories { numbered, next: 0, placed: HashSet::new() }
                }
            }
            Step::Histories { numbered, next, mut placed } => {
                if let Some(&pair) = numbered.sessions.get(next) {
                    self.place_history(pair, &mut placed)?;
                    Step::Histories { numbered, next: next.saturating_add(1), placed }
                } else {
                    self.start_swap(numbered.projects, placed)?
                }
            }
            Step::Swap { projects, histories, next } => {
                let Some(entry) = self.entries.get(next) else {
                    self.swap.sync(&self.entries)?;
                    self.swap.commit()?;
                    let settings = self.job.settings.clone();
                    return Ok(Some(Imported { projects, histories, settings }));
                };
                self.swap.step(entry)?;
                Step::Swap { projects, histories, next: next.saturating_add(1) }
            }
            Step::Undo { error, left } => self.undo(error, left)?,
            Step::Clear { error, files } => self.clear(error, files)?,
        };
        Ok(None)
    }

    fn read(
        &self,
        mut files: Vec<PathBuf>,
        mut projects: HashMap<ProjectId, Project>,
    ) -> Result<Step, ImportError> {
        let Some(file) = files.pop() else { return self.prepare(projects) };
        let project = read(&file)?;
        if projects.insert(project.id(), project).is_some() {
            return Err(ImportError::Refused);
        }
        Ok(Step::Read { files, projects })
    }

    /// Removes the last of the prepared `files`; `error` once there is none.
    fn clear(&self, error: ImportError, mut files: Vec<PathBuf>) -> Result<Step, ImportError> {
        if let Some(file) = files.pop() {
            let _left = fs::remove_file(file); // `discard` tries again
            return Ok(Step::Clear { error, files });
        }
        let _left = self.swap.discard(); // and so does the next start
        Err(error)
    }

    /// Puts back the last of the `left` entries; `error` when it cannot be.
    fn undo(&self, error: ImportError, left: usize) -> Result<Step, ImportError> {
        let is_started = self.swap.is_started();
        let last = left.checked_sub(1).filter(|_| is_started);
        let undone = match last.and_then(|last| self.entries.get(last)) {
            Some(entry) => self.swap.step_back(entry),
            None if is_started => self.swap.end_undo(&self.entries),
            None => Ok(()),
        };
        if let Err(failed) = undone {
            tracing::error!(kind = ?failed.kind(), "an import could not be undone yet");
            return Err(error);
        }
        let prepared = || [PROJECTS_DIR, HISTORY_DIR].map(|dir| self.swap.new_dir().join(dir));
        Ok(match last {
            Some(left) => Step::Undo { error, left },
            None => Step::Clear { error, files: prepared().iter().flat_map(files_in).collect() },
        })
    }

    fn staging(&self) -> PathBuf {
        staging_dir(&self.job.data_dir, self.job.transfer)
    }

    /// Takes the lock, ends the swaps an earlier import left, so none is undone over this one,
    /// and lists the staged projects.
    fn start(&mut self) -> Result<Step, ImportError> {
        let data_dir = &self.job.data_dir;
        self.lock = swap::lock(data_dir, DATA_PART, Duration::ZERO)?;
        if self.lock.is_none() {
            return Err(ImportError::Busy); // someone ends the import this one belongs to
        }
        // shortcut: at once, not in slices; upgrade when leftovers of a crash are common.
        Swap::pending(data_dir, DATA_PART)?.iter().try_for_each(Swap::roll_back)?;
        if let Some(settings) = crate::worker::read_settings(&self.job.settings_file) {
            self.job.settings = settings;
        }
        let dir = self.staging().join(READY_DIR).join(PROJECTS_DIR);
        let files = project_files(&dir).map_err(|_| ImportError::Refused)?;
        if files.is_empty() || files.len() > MAX_IMPORT_PROJECTS {
            return Err(ImportError::Refused);
        }
        Ok(Step::Read { files, projects: HashMap::new() })
    }

    /// Numbers the projects in their sidebar order and makes the directories of the new files.
    fn prepare(&self, mut projects: HashMap<ProjectId, Project>) -> Result<Step, ImportError> {
        let order = read_order(&self.staging().join(READY_DIR).join(ORDER_FILE))
            .map_err(|_| ImportError::Refused)?;
        let mut sorted: Vec<Project> = order.iter().filter_map(|id| projects.remove(id)).collect();
        // The others by name, then id, each at its place: a sort is 5 KB of code for this list only.
        let ordered = sorted.len();
        for project in projects.into_values() {
            let rest = sorted.get(ordered..).unwrap_or_default();
            let at = rest.partition_point(|other| by_name(other) < by_name(&project));
            sorted.insert(ordered + at, project);
        }
        let numbered = numbered(sorted, &self.job)?;
        fs::create_dir_all(self.swap.new_dir().join(PROJECTS_DIR))?;
        Ok(Step::Write { numbered, next: 0 })
    }

    fn write(&self, project: &Project) -> io::Result<()> {
        let text = store::to_toml_string(project, &PROJECT_SCHEMA).map_err(io::Error::other)?;
        let path = self.swap.new_dir().join(entry_of(project));
        store::write_atomic(&path, text.as_bytes()).map_err(io::Error::other)
    }

    fn write_order(&self, added: &[Project]) -> io::Result<()> {
        let is_merge = self.job.mode == ImportMode::Merge;
        let mut order = if is_merge { self.job.order.clone() } else { Vec::new() };
        order.extend(added.iter().map(Project::id));
        let path = self.swap.new_dir().join(ORDER_FILE);
        store::write_atomic(&path, order_text(order).as_bytes()).map_err(io::Error::other)
    }

    /// Moves the staged history of a session, if it has one, under its new number. The histories
    /// of projects that were here already stay in the staging directory.
    fn place_history(&self, (old, new): (u64, u64), placed: &mut HashSet<u64>) -> io::Result<()> {
        let from = self.staging().join(HISTORY_DIR).join(history_file(old));
        if !from.is_file() {
            return Ok(());
        }
        let new_dir = self.swap.new_dir();
        if placed.is_empty() {
            create_private_dir(&new_dir.join(HISTORY_DIR))?;
        }
        fs::rename(from, history_path(&new_dir, new))?;
        placed.insert(new);
        Ok(())
    }

    fn start_swap(&mut self, projects: Vec<Project>, histories: HashSet<u64>) -> io::Result<Step> {
        self.entries.push(ORDER_FILE.to_owned());
        if self.job.mode == ImportMode::Merge {
            self.entries.extend(projects.iter().map(entry_of));
        } else {
            self.entries.push(PROJECTS_DIR.to_owned());
        }
        if !histories.is_empty() {
            self.entries.push(HISTORY_DIR.to_owned());
        }
        self.swap.start(&self.entries)?;
        Ok(Step::Swap { projects, histories, next: 0 })
    }
}

/// The place of a project's file below the data directory.
fn entry_of(project: &Project) -> String {
    format!("{PROJECTS_DIR}/{}", project.id().file_name())
}

fn files_in(dir: &PathBuf) -> Vec<PathBuf> {
    let entries = fs::read_dir(dir).into_iter().flatten();
    entries.filter_map(|entry| Some(entry.ok()?.path())).collect()
}

/// The staged project of `path`, checked.
fn read(path: &Path) -> Result<Project, ImportError> {
    let text = store::read_capped(path).map_err(|_| ImportError::Refused)?.unwrap_or_default();
    let (project, _) = store::parse(&text, &PROJECT_SCHEMA).map_err(|_| ImportError::Refused)?;
    Ok(project)
}

fn numbered(staged: Vec<Project>, job: &ImportJob) -> Result<Numbered, ImportError> {
    let is_merge = job.mode == ImportMode::Merge;
    let mut has_scratch = is_merge && job.has_scratch;
    let mut next = job.next_session;
    let mut numbered = Numbered::default();
    for mut parts in staged.into_iter().map(Project::into_parts) {
        if is_merge && job.order.contains(&parts.id) {
            continue; // it is here already: what is here stays
        }
        if parts.kind == ProjectKind::Scratch && std::mem::replace(&mut has_scratch, true) {
            parts.kind = ProjectKind::Regular; // there is at most one
        }
        let pairs = renumber(&mut parts, &mut next);
        numbered.sessions.extend(pairs.iter().map(|(old, new)| (old.0, new.0)));
        let project = Project::try_from(parts).map_err(|_| ImportError::Refused)?;
        // As every other project the user makes: one over a limit could not be changed later.
        project.check_limits(&job.settings.projects.limits).map_err(|_| ImportError::Refused)?;
        numbered.projects.push(project);
    }
    if numbered.sessions.len() > MAX_IMPORT_SESSIONS {
        return Err(ImportError::Refused);
    }
    Ok(numbered)
}

/// Numbers the sessions of `parts` from `next` on; their old and new keys.
fn renumber(parts: &mut ProjectParts, next: &mut u64) -> Vec<(SessionKey, SessionKey)> {
    let mut pairs = Vec::with_capacity(parts.sessions.len());
    for session in &mut parts.sessions {
        pairs.push((session.key, SessionKey(*next)));
        session.key = SessionKey(*next);
        *next = next.saturating_add(1);
    }
    parts.layout = parts.layout.take().map(|layout| layout::renumbered(layout, &pairs));
    pairs
}
