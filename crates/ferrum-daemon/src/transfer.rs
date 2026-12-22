//! The daemon's files of an export or import (`FR-DATA-002`, `FR-DATA-003`), on the worker. The
//! helper process of the UI creates the owner-only staging directory
//! (`ferrum_project::transfer`); an export copies the projects into it, an import takes the
//! projects it holds, already moved to this computer's directories, and puts them in place all
//! or nothing (`import.rs`, `ferrum_config::swap`). Staged files come from an untrusted archive, so they are
//! checked here again: file sizes, counts, the project model and unique sessions.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ferrum_config::swap::{self, Swap};
use ferrum_platform::private_fs::create_private_dir;
use ferrum_project::PROJECTS_DIR;
use ferrum_project::transfer::{DATA_PART, HISTORY_DIR, history_file};
use ferrum_proto::TransferResult;

use crate::projects::{ORDER_FILE, Projects, Write};

mod import;

pub(crate) use import::{Import, ImportJob, Imported};

/// Prefix of a history in place (`session-<id>.vt`), so it never has the name of a staged one.
const HISTORY_PREFIX: &str = "session-";

/// How long the start waits for a UI that is ending an import (it removes the staged files
/// meanwhile). Reason: longer than any removal takes, and no start hangs.
const LOCK_WAIT: Duration = Duration::from_secs(5);

/// Why nothing was imported.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ImportError {
    /// The staged files are missing, not valid, too many or over the user's limits.
    #[error("the staged projects are not usable")]
    Refused,
    /// Someone is ending an earlier import.
    #[error("another import is being ended")]
    Busy,
    /// The client that asked is gone.
    #[error("the import was cancelled")]
    Cancelled,
    /// A file could not be written or moved.
    #[error("the imported projects could not be put in place")]
    Io(#[source] io::Error),
}

impl ImportError {
    pub(crate) fn result(&self) -> TransferResult {
        match self {
            Self::Refused => TransferResult::Refused,
            Self::Busy => TransferResult::Busy,
            Self::Cancelled | Self::Io(_) => TransferResult::Failed,
        }
    }
}

impl From<io::Error> for ImportError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Where the history of session `id` waits to be read back.
pub(crate) fn history_path(data_dir: &Path, id: u64) -> PathBuf {
    data_dir.join(HISTORY_DIR).join(format!("{HISTORY_PREFIX}{}", history_file(id)))
}

/// The sessions whose history waits below `data_dir`.
pub(crate) fn waiting_histories(data_dir: &Path) -> HashSet<u64> {
    let Ok(entries) = fs::read_dir(data_dir.join(HISTORY_DIR)) else { return HashSet::new() };
    let id = |name: std::ffi::OsString| {
        let name = Path::new(&name).to_str()?.strip_prefix(HISTORY_PREFIX)?.to_owned();
        ferrum_project::transfer::history_key(Path::new(&name))
    };
    entries.filter_map(|entry| id(entry.ok()?.file_name())).collect()
}

/// Removes a history that was read back, and its directory with the last one.
pub(crate) fn remove_history(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::error!(kind = ?error.kind(), "an imported history could not be deleted");
    }
    if let Some(dir) = path.parent() {
        let _kept = fs::remove_dir(dir); // fails while other histories wait in it
    }
}

/// Ends the imports a crash left half done, before the projects are read.
pub(crate) fn recover(data_dir: &Path) {
    let recovered = Swap::pending(data_dir, DATA_PART).and_then(|pending| {
        if pending.is_empty() {
            return Ok(());
        }
        let lock = swap::lock(data_dir, DATA_PART, LOCK_WAIT)?;
        let _lock = lock.ok_or(io::ErrorKind::WouldBlock)?;
        pending.iter().try_for_each(Swap::roll_back)
    });
    if let Err(error) = recovered {
        // The next start tries again; the files here stay usable meanwhile.
        tracing::error!(kind = ?error.kind(), "an interrupted import could not be undone");
    }
}

/// Copies the project files `files` below `dir`, whose parent is the staging directory: it is not
/// made again when its helper was cancelled. The files are not flushed to disk one by one: the
/// archive made of them is.
///
/// # Errors
/// The I/O error; the helper removes what was copied.
pub(crate) fn stage(files: &[Write], dir: &Path) -> io::Result<()> {
    for dir in [dir, &dir.join(PROJECTS_DIR)] {
        create_private_dir(dir)?;
    }
    files.iter().try_for_each(|file| fs::write(dir.join(&file.path), &file.text))
}

impl Projects {
    /// The files an export takes: every project and the order, relative to the data directory.
    pub(crate) fn files(&self) -> Vec<Write> {
        let mut files: Vec<Write> =
            self.ordered().filter_map(|project| self.file_of(project.id())).collect();
        files.push(self.order_file());
        for file in &mut files {
            let name = file.path.file_name().map(PathBuf::from).unwrap_or_default();
            let is_order = name == Path::new(ORDER_FILE);
            file.path = if is_order { name } else { Path::new(PROJECTS_DIR).join(name) };
        }
        files
    }
}

#[cfg(test)]
mod tests;
