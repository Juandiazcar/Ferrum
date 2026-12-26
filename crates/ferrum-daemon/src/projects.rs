//! The authoritative project store (`docs/02` §8, FR-PROJ-001/005): every project in sidebar
//! order, each persisted as `data_dir/ferrum/projects/<id>.toml`, and the sidebar order in
//! `data_dir/ferrum/project-order.toml`.
//!
//! Files are read once at start; an unusable one is set aside as `*.bad-<time>` by
//! `ferrum_config::store` and skipped. Every change is written by the worker with an atomic
//! write. A session's key in its project file is its daemon session id, so ids are stable across
//! daemon restarts (FR-SESS-008).

mod legacy;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ferrum_config::store::{self, Loaded, Source};
use ferrum_config::{ConfigError, Schema};
use ferrum_project::{
    PROJECT_SCHEMA, PROJECTS_DIR, Project, ProjectError, ProjectId, ProjectKind, ProjectParts,
    SessionKey,
};
use serde::{Deserialize, Serialize};

pub(crate) use ferrum_project::ORDER_FILE;

/// Extension of project files.
const PROJECT_EXTENSION: &str = "toml";
/// Schema of the order file.
pub(crate) const ORDER_SCHEMA: Schema =
    Schema { name: "project-order", current: 1, migrations: &[] };

/// The order file: project ids, first at the top of the sidebar.
#[derive(Debug, Default, Serialize, Deserialize)]
struct OrderFile {
    #[serde(default)]
    order: Vec<ProjectId>,
}

/// All projects.
#[derive(Debug, Default)]
pub(crate) struct Projects {
    dir: PathBuf,
    order_path: PathBuf,
    order: Vec<ProjectId>,
    items: HashMap<ProjectId, Project>,
    /// Files found unusable at start and set aside: `(file, backup)`, for the UI to show
    /// (`docs/02` §8 and §10).
    pub(crate) set_aside: Vec<(PathBuf, PathBuf)>,
}

/// A file to write.
pub(crate) struct Write {
    pub(crate) path: PathBuf,
    pub(crate) text: String,
}

/// What removing a project does on disk: its file goes, the order file is written again.
pub(crate) struct Removal {
    pub(crate) file: PathBuf,
    pub(crate) order: Write,
}

impl Projects {
    /// Reads the projects under `data_dir`.
    ///
    /// # Errors
    /// [`ConfigError`] when the directory cannot be listed (a missing one is empty).
    pub(crate) fn load(data_dir: &Path) -> Result<Self, ConfigError> {
        let dir = data_dir.join(PROJECTS_DIR);
        // What a killed daemon was writing. Only a daemon writes these files, and this one holds
        // the instance lock and has not started to: no live writer uses them.
        store::remove_unfinished(&dir, |file| ProjectId::from_file_name(file).is_some());
        store::remove_unfinished(data_dir, |file| file == ORDER_FILE);
        legacy::migrate(&dir);
        let order_path = data_dir.join(ORDER_FILE);
        let mut items = HashMap::new();
        let mut set_aside = Vec::new();
        for path in project_files(&dir)? {
            let loaded = store::load_or_recover::<Option<Project>>(
                &path,
                &PROJECT_SCHEMA,
                SystemTime::now(),
            );
            if let Some(project) = used(loaded, &path, &mut set_aside).flatten() {
                items.insert(project.id(), project);
            }
        }
        let saved =
            store::load_or_recover::<OrderFile>(&order_path, &ORDER_SCHEMA, SystemTime::now());
        let saved =
            used(saved, &order_path, &mut set_aside).map(|file| file.order).unwrap_or_default();
        let mut order: Vec<ProjectId> =
            saved.into_iter().filter(|id| items.contains_key(id)).collect();
        // The others by name, then id, each at its place: a sort is 5 KB of code for each type
        // of list.
        let mut rest: Vec<&Project> = Vec::new();
        for project in items.values().filter(|project| !order.contains(&project.id())) {
            let at = rest.partition_point(|other| by_name(other) < by_name(project));
            rest.insert(at, project);
        }
        order.extend(rest.into_iter().map(Project::id));
        let mut projects = Self { dir, order_path, order, items, set_aside };
        projects.keep_one_of_each();
        Ok(projects)
    }

    /// A session in two projects stays in the first: a daemon was killed between the two files of a
    /// move.
    fn keep_one_of_each(&mut self) {
        let mut seen = HashSet::new();
        for id in self.order.clone() {
            let Some(project) = self.items.get(&id) else { continue };
            let is_twice = |key: &SessionKey| !seen.insert(*key);
            let twice: Vec<SessionKey> =
                project.sessions().iter().map(|entry| entry.key).filter(is_twice).collect();
            if twice.is_empty() {
                continue;
            }
            let dropped = self.update(id, |parts| {
                parts.sessions.retain(|entry| !twice.contains(&entry.key));
                for &key in &twice {
                    parts.layout = parts.layout.take().and_then(|tree| tree.without(key));
                }
                Ok::<(), ProjectError>(())
            });
            tracing::warn!("a session was in two projects; it stays in the first");
            let Ok(Some(write)) = dropped else { continue };
            if let Err(error) = store::write_atomic(&write.path, write.text.as_bytes()) {
                tracing::error!(kind = error.kind(), "a project file could not be saved");
            }
        }
    }

    /// The projects in sidebar order.
    pub(crate) fn ordered(&self) -> impl Iterator<Item = &Project> {
        self.order.iter().filter_map(|id| self.items.get(id))
    }

    pub(crate) fn get(&self, id: ProjectId) -> Option<&Project> {
        self.items.get(&id)
    }

    /// The remembered working directory of session `key` in `project`.
    pub(crate) fn session_cwd(&self, project: ProjectId, key: u64) -> Option<&Path> {
        let entry = self.get(project)?.sessions().iter().find(|entry| entry.key.0 == key)?;
        entry.cwd.as_deref()
    }

    /// The project holding the session with key `key`.
    pub(crate) fn owner_of(&self, key: u64) -> Option<ProjectId> {
        self.ordered().find(|p| p.sessions().iter().any(|s| s.key.0 == key)).map(Project::id)
    }

    /// Adds a new project at the end of the sidebar.
    pub(crate) fn insert(&mut self, project: Project) -> Vec<Write> {
        let id = project.id();
        self.items.insert(id, project);
        self.order.push(id);
        [self.file_of(id), Some(self.order_file())].into_iter().flatten().collect()
    }

    /// Applies `change` to a project; nothing changes when it fails.
    ///
    /// # Errors
    /// The error `change` returns, or the validation error of the changed parts.
    pub(crate) fn update<E: From<ProjectError>>(
        &mut self,
        id: ProjectId,
        change: impl FnOnce(&mut ProjectParts) -> Result<(), E>,
    ) -> Result<Option<Write>, E> {
        let Some(project) = self.items.get(&id) else { return Ok(None) };
        let mut parts = project.clone().into_parts();
        change(&mut parts)?;
        let updated = Project::try_from(parts)?;
        self.items.insert(id, updated);
        Ok(self.file_of(id))
    }

    /// Replaces a project by `changed`, whose file is on disk already.
    pub(crate) fn put(&mut self, changed: Project) {
        self.items.insert(changed.id(), changed);
    }

    /// The synthetic project of quick terminals, if there is one (`docs/09` §2).
    pub(crate) fn scratch(&self) -> Option<ProjectId> {
        self.ordered().find(|p| p.kind() == ProjectKind::Scratch).map(Project::id)
    }

    /// The ids of the projects, in sidebar order.
    pub(crate) fn order(&self) -> &[ProjectId] {
        &self.order
    }

    /// Adds a project whose file and place in the order are on disk already (an import).
    pub(crate) fn adopt(&mut self, project: Project) {
        self.order.push(project.id());
        self.items.insert(project.id(), project);
    }

    /// Forgets every project without touching the disk (an import replaced the files).
    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.order.clear();
    }

    /// Forgets a project; `None` when it is unknown.
    pub(crate) fn remove(&mut self, id: ProjectId) -> Option<Removal> {
        self.items.remove(&id)?;
        self.order.retain(|&known| known != id);
        Some(Removal { file: self.path_of(id), order: self.order_file() })
    }

    /// Moves a project to `index` in the sidebar (clamped).
    pub(crate) fn reorder(&mut self, id: ProjectId, index: usize) -> Option<Write> {
        let from = self.order.iter().position(|&known| known == id)?;
        self.order.remove(from);
        self.order.insert(index.min(self.order.len()), id);
        Some(self.order_file())
    }

    pub(crate) fn file_of(&self, id: ProjectId) -> Option<Write> {
        self.write_of(self.items.get(&id)?)
    }

    /// What storing `project` writes.
    pub(crate) fn write_of(&self, project: &Project) -> Option<Write> {
        let path = self.path_of(project.id());
        match store::to_toml_string(project, &PROJECT_SCHEMA) {
            Ok(text) => Some(Write { path, text }),
            Err(error) => {
                tracing::error!(kind = error.kind(), "a project could not be serialized");
                None
            }
        }
    }

    fn path_of(&self, id: ProjectId) -> PathBuf {
        self.dir.join(id.file_name())
    }

    pub(crate) fn order_file(&self) -> Write {
        Write { path: self.order_path.clone(), text: order_text(self.order.clone()) }
    }
}

/// The value read from the file `path`; an unusable one was set aside (recorded in `set_aside`) and
/// gave the default.
fn used<T>(
    loaded: Result<Loaded<T>, ConfigError>,
    path: &Path,
    set_aside: &mut Vec<(PathBuf, PathBuf)>,
) -> Option<T> {
    match loaded {
        Ok(loaded) => {
            if let Source::Recovered { backup, .. } = loaded.source {
                tracing::error!("an unusable project file was set aside");
                set_aside.push((path.to_path_buf(), backup));
            }
            Some(loaded.value)
        }
        Err(error) => {
            tracing::error!(kind = error.kind(), "a project file was skipped");
            None
        }
    }
}

/// What projects without a place in the order file are ordered by.
pub(crate) fn by_name(project: &Project) -> (&str, ProjectId) {
    (project.name(), project.id())
}

/// The text of the order file for `order`.
pub(crate) fn order_text(order: Vec<ProjectId>) -> String {
    // A list of UUIDs always serializes.
    store::to_toml_string(&OrderFile { order }, &ORDER_SCHEMA).unwrap_or_default()
}

/// The order an order file holds; empty when it is missing.
///
/// # Errors
/// [`ConfigError`] when it cannot be used.
pub(crate) fn read_order(path: &Path) -> Result<Vec<ProjectId>, ConfigError> {
    match store::read_capped(path)? {
        Some(text) => Ok(store::parse::<OrderFile>(&text, &ORDER_SCHEMA)?.0.order),
        None => Ok(Vec::new()),
    }
}

/// The project files in `dir` (a missing directory holds none).
pub(crate) fn project_files(dir: &Path) -> Result<Vec<PathBuf>, ConfigError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(ConfigError::Io { path: dir.to_path_buf(), source: error }),
    };
    let paths = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == PROJECT_EXTENSION));
    let mut files: Vec<PathBuf> = Vec::new();
    for path in paths {
        files.insert(files.partition_point(|other| *other <= path), path);
    }
    Ok(files)
}

#[cfg(test)]
mod tests;
