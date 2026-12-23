//! What transfers that were cut short leave, ended by the next start or the next import: the swap
//! of the settings follows the projects, so both are the archive's or both are as they were; and
//! staging directories and half-written archives, which can hold terminal history (`docs/10` §4),
//! are removed.
//!
//! Two locks say what may be touched. The daemon holds the lock of its swaps while it imports
//! (`ferrum_config::swap::lock`): with that lock and without the staging directory the import has
//! ended or can never start, and the daemon's backup tells which. Every window and helper shares
//! [`PRESENCE_FILE`]: who gets it alone knows that every leftover is nobody's.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ferrum_config::store::{read_capped, write_atomic};
use ferrum_config::swap::{self, Swap};
use ferrum_platform::Dirs;
use ferrum_project::transfer::{DATA_PART, STAGING_PREFIX, staging_dir};

/// Name of the swap of the config directory's files (`ferrum_config::swap`).
pub(super) const CONFIG_PART: &str = "config";
/// Held together by every window and helper of the data directory.
const PRESENCE_FILE: &str = ".transfer.lock";
/// In the staging directory of an export: the path of the file the archive is written to.
const PARTIAL_FILE: &str = "partial";
/// How long to wait for a daemon that is importing. Reason: its client is gone, so it stops at
/// its next slice (16 ms) or is at the renames that end it; a start must not hang on it.
const LOCK_WAIT: Duration = Duration::from_secs(5);
/// How long to wait for a process that has [`PRESENCE_FILE`] alone. Reason: only a start that
/// removes leftovers takes it so, for a moment; without it, the worst is that another start
/// removes the files of an open dialog, whose archive has to be opened again.
const PRESENCE_WAIT: Duration = Duration::from_secs(1);
/// Logged when the wait for a daemon that is importing begins.
pub(super) const WAITING: &str = "waiting for a daemon that is importing";
/// A staging directory this old is a leftover even while other windows are open. Reason: no dialog
/// stays open for a day, and one that did only has to open its archive again.
const STALE_STAGING: Duration = Duration::from_hours(24);

/// Keeps the staging directories of this process and of its dialogs from being taken for
/// leftovers, until it is dropped.
#[derive(Debug)]
pub(crate) struct Presence(#[expect(dead_code, reason = "held for its lock")] File);

/// Joins the windows and helpers of `data_dir`; `None` when another process keeps the lock for
/// itself: a transfer goes on without it.
///
/// # Errors
/// The I/O error of the lock file.
pub(super) fn join(data_dir: &Path) -> io::Result<Option<Presence>> {
    share(presence_file(data_dir)?)
}

fn share(file: File) -> io::Result<Option<Presence>> {
    let is_shared = swap::wait_for(PRESENCE_WAIT, || file.try_lock_shared())?;
    if !is_shared {
        tracing::warn!("another process keeps the lock of the transfers");
    }
    Ok(is_shared.then_some(Presence(file)))
}

fn presence_file(data_dir: &Path) -> io::Result<File> {
    fs::create_dir_all(data_dir)?;
    swap::lock_file(&data_dir.join(PRESENCE_FILE))
}

/// Ends what a crash left half done, before the settings are read. The result is kept for as long
/// as this window runs.
pub(crate) fn recover(dirs: &Dirs) -> Option<Presence> {
    let ended = end_imports(dirs);
    if let Err(error) = &ended {
        // The next start or import tries again; the files stay usable meanwhile.
        tracing::error!(kind = ?error.kind(), "an interrupted import could not be ended");
    }
    let present = presence_file(&dirs.data).and_then(|file| {
        let is_alone = file.try_lock().is_ok();
        // A daemon may still be reading the staged files of an import that did not end.
        if ended.is_ok() {
            sweep(&dirs.data, if is_alone { Duration::ZERO } else { STALE_STAGING });
        }
        if is_alone {
            file.unlock()?;
        }
        share(file)
    });
    present.unwrap_or_else(|error| {
        tracing::warn!(kind = ?error.kind(), "leftovers may stay a day");
        None
    })
}

fn end_imports(dirs: &Dirs) -> io::Result<()> {
    if Swap::pending(&dirs.config, CONFIG_PART)?.is_empty() {
        return Ok(());
    }
    match swap::lock(&dirs.config, CONFIG_PART, Duration::ZERO)? {
        Some(_lock) => settle(dirs),
        None => Ok(()), // an import is running: it ends its own
    }
}

/// Ends every swap of the settings that is applied but not committed; the caller holds the lock
/// of [`CONFIG_PART`].
///
/// # Errors
/// The I/O error that stopped it, [`io::ErrorKind::WouldBlock`] when the daemon is at one still.
pub(super) fn settle(dirs: &Dirs) -> io::Result<()> {
    for swap in Swap::pending(&dirs.config, CONFIG_PART)? {
        fs::create_dir_all(&dirs.data)?;
        let mut lock = swap::lock(&dirs.data, DATA_PART, Duration::ZERO)?;
        if lock.is_none() {
            tracing::info!("{WAITING}");
            lock = swap::lock(&dirs.data, DATA_PART, LOCK_WAIT)?;
        }
        let _lock = lock.ok_or(io::ErrorKind::WouldBlock)?;
        // The daemon has done its part, or it finds nothing to import when it gets to it.
        match fs::remove_dir_all(staging_dir(&dirs.data, swap.id())) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        if Swap::new(&dirs.data, DATA_PART, swap.id()).is_committed() {
            swap.commit()?;
        } else {
            swap.roll_back()?;
        }
    }
    Ok(())
}

/// The hidden file the archive for `path` is written to, on the same file system.
pub(super) fn partial(path: &Path, id: u64) -> PathBuf {
    path.with_file_name(partial_name(id))
}

fn partial_name(id: u64) -> String {
    format!(".ferrum-export-{id}.tmp")
}

/// Notes in `staging` that `partial` is about to be written.
///
/// # Errors
/// The I/O error of writing the note.
pub(super) fn note_partial(staging: &Path, partial: &Path) -> io::Result<()> {
    let path = partial.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    write_atomic(&staging.join(PARTIAL_FILE), path.as_bytes()).map_err(io::Error::other)
}

/// Removes the staging directories older than `age`, with the archives they were for.
pub(super) fn sweep(data_dir: &Path, age: Duration) {
    let Ok(entries) = fs::read_dir(data_dir) else { return };
    let now = SystemTime::now();
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let id = name.to_str().and_then(|name| name.strip_prefix(STAGING_PREFIX)?.parse().ok());
        let Some(id) = id else { continue };
        let modified = entry.metadata().and_then(|meta| meta.modified());
        let modified = modified.ok().and_then(|at| now.duration_since(at).ok());
        if modified.unwrap_or_default() >= age {
            remove_partial(&entry.path(), id);
            let _kept = fs::remove_dir_all(entry.path()); // the next sweep tries again
        }
    }
}

/// [`sweep`] of what no window or helper can still use.
pub(super) fn sweep_stale(data_dir: &Path) {
    sweep(data_dir, STALE_STAGING);
}

/// Removes the archive that `staging` notes, if it is one of transfer `id`: nothing else is ever
/// deleted, whatever the note says.
fn remove_partial(staging: &Path, id: u64) {
    let Ok(Some(path)) = read_capped(&staging.join(PARTIAL_FILE)) else { return };
    let path = Path::new(&path);
    if path.is_absolute() && path.file_name().is_some_and(|name| *name == *partial_name(id)) {
        let _gone = fs::remove_file(path); // it may be done, or on a disk that is away
    }
}
