//! Replacing several files of one directory at once, all or nothing (`FR-DATA-003`): the commit
//! of an import.
//!
//! The new files are prepared under `<root>/.import-<part>-<id>/new`, on the file system they
//! end up in, so putting them in place only renames: a full disk fails while preparing, before
//! anything changed. Each entry (a file or a directory, relative to the root) moves its old
//! version to `old/` and its new one in. A failure moves everything back. The commit is one
//! rename, `old` to `<root>/backup-<id>-<part>`, which is also the backup the user keeps; a
//! crash before it leaves the plan behind and [`Swap::roll_back`] undoes the moves at the next
//! start. A file that was changed or made in a place of the swap meanwhile is never deleted by
//! that: it is kept in `<root>/changed-<id>-<part>`.
//!
//! `part` tells the owners apart: on macOS the config and the data directory are the same one.
//! Whoever makes or ends a swap holds the [`lock`] of its part meanwhile, so nobody ends one that
//! is being made.

use std::collections::BTreeSet;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use crate::{ConfigError, store};

mod plan;
#[cfg(test)]
mod tests;

use plan::Plan;

/// Prefix of the working directory (hidden: exports and project listings skip it).
const WORK_PREFIX: &str = ".import-";
/// Prefix of the backup directory (visible: it is the user's).
const BACKUP_PREFIX: &str = "backup-";
/// Prefix of the directory of what was changed before the swap was undone (visible too).
const CHANGED_PREFIX: &str = "changed-";
/// The plan of a started swap.
const PLAN_FILE: &str = "plan";
/// The plan once every move is undone.
const UNDONE_FILE: &str = "undone";
/// Time between two tries of a lock another process holds: short for a person, and no busy loop.
const LOCK_RETRY: Duration = Duration::from_millis(10);

/// A lock held until this is dropped, or its process ends.
#[derive(Debug)]
pub struct Lock(File);

impl Drop for Lock {
    /// Closing the file is not enough: a child that another thread starts has a copy of it until
    /// its program runs, and the system keeps the lock for as long.
    fn drop(&mut self) {
        let _closing_does_it = self.0.unlock();
    }
}

/// Takes the lock of the swaps of `part` below `root` (which exists), waiting up to `wait` for
/// the process that holds it; `None` when it still does.
///
/// # Errors
/// The I/O error of the lock file.
pub fn lock(root: &Path, part: &str, wait: Duration) -> io::Result<Option<Lock>> {
    let path = root.join(format!("{WORK_PREFIX}{part}.lock"));
    let file = lock_file(&path)?;
    Ok(wait_for(wait, || file.try_lock())?.then(|| Lock(file)))
}

/// Tries `lock` for up to `wait`; whether it was taken.
///
/// # Errors
/// The I/O error of the lock.
pub fn wait_for(wait: Duration, lock: impl Fn() -> Result<(), TryLockError>) -> io::Result<bool> {
    let started = Instant::now();
    loop {
        match lock() {
            Ok(()) => return Ok(true),
            Err(TryLockError::Error(error)) => return Err(error),
            Err(TryLockError::WouldBlock) if started.elapsed() >= wait => return Ok(false),
            Err(TryLockError::WouldBlock) => std::thread::sleep(LOCK_RETRY),
        }
    }
}

/// Opens the lock file `path`, made for its owner only: who can open it can lock it.
///
/// # Errors
/// The I/O error of opening it.
pub fn lock_file(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.create(true).truncate(false).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// One replacement of entries below `root`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Swap {
    root: PathBuf,
    part: &'static str,
    id: u64,
}

impl Swap {
    /// Swap number `id` of the files `part` owns below `root`.
    pub fn new(root: &Path, part: &'static str, id: u64) -> Self {
        Self { root: root.to_path_buf(), part, id }
    }

    /// The swaps of `part` a crash left below `root`; none when `root` is missing.
    ///
    /// # Errors
    /// The I/O error of listing `root`.
    pub fn pending(root: &Path, part: &'static str) -> io::Result<Vec<Self>> {
        let entries = match fs::read_dir(root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let prefix = format!("{WORK_PREFIX}{part}-");
        let mut found = Vec::new();
        for entry in entries {
            let name = entry?.file_name();
            let id = name.to_str().and_then(|name| name.strip_prefix(&prefix)?.parse().ok());
            found.extend(id.map(|id| Self::new(root, part, id)));
        }
        Ok(found)
    }

    /// The number of this swap.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The working directory; the caller creates it (owner-only) with [`Self::new_dir`] in it.
    pub fn work_dir(&self) -> PathBuf {
        self.root.join(format!("{WORK_PREFIX}{}-{}", self.part, self.id))
    }

    /// Where the new version of each entry is prepared.
    pub fn new_dir(&self) -> PathBuf {
        self.work_dir().join("new")
    }

    /// Where the old versions are kept once committed.
    pub fn backup_dir(&self) -> PathBuf {
        self.root.join(format!("{BACKUP_PREFIX}{}-{}", self.id, self.part))
    }

    /// Whether the swap was committed.
    pub fn is_committed(&self) -> bool {
        exists(&self.backup_dir())
    }

    /// Where an undo keeps what was changed or made meanwhile; missing when there is none. (A
    /// second one of the same name goes to a directory with a number after this name.)
    pub fn changed_dir(&self) -> PathBuf {
        self.root.join(format!("{CHANGED_PREFIX}{}-{}", self.id, self.part))
    }

    /// Whether moves may be in place that are neither committed nor undone.
    pub fn is_started(&self) -> bool {
        exists(&self.plan_file()) && !self.is_committed()
    }

    /// Puts the new version of every entry in place; everything is moved back when one fails.
    /// Not final until [`Self::commit`].
    ///
    /// # Errors
    /// The I/O error that stopped it. When moving things back failed too, [`Self::is_started`] and
    /// [`Self::roll_back`] can finish that.
    pub fn apply(&self, entries: &[String]) -> io::Result<()> {
        let applied = self
            .start(entries)
            .and_then(|()| entries.iter().try_for_each(|entry| self.step(entry)))
            .and_then(|()| self.sync(entries));
        if applied.is_err()
            && let Err(error) = self.roll_back()
        {
            tracing::error!(kind = ?error.kind(), "a failed swap could not be undone yet");
        }
        applied
    }

    /// Records the entries, before the first [`Self::step`]: with these two and [`Self::sync`] a
    /// caller does what [`Self::apply`] does a little at a time, and undoes it itself.
    ///
    /// # Errors
    /// The I/O error; no move was made.
    pub fn start(&self, entries: &[String]) -> io::Result<()> {
        if !entries.iter().all(|entry| is_below(entry)) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if self.is_committed() {
            return Err(io::ErrorKind::AlreadyExists.into()); // another swap had this number
        }
        let text = Plan::text(entries, &self.new_dir())?;
        write(&self.plan_file(), &text)?;
        sync_dir(&self.work_dir())
    }

    /// Replaces one entry.
    ///
    /// # Errors
    /// The I/O error; the entry may be half replaced.
    pub fn step(&self, entry: &str) -> io::Result<()> {
        let (live, new, old) = self.places(entry);
        if exists(&live) {
            rename_into(&live, &old)?;
        }
        rename_into(&new, &live)
    }

    /// Puts the moves on disk: the directories that hold the entries.
    ///
    /// # Errors
    /// The I/O error of a directory.
    pub fn sync(&self, entries: &[String]) -> io::Result<()> {
        let mut dirs = BTreeSet::new(); // not collected, which compiles a sort for the paths
        dirs.extend(
            entries
                .iter()
                .flat_map(|entry| <[PathBuf; 3]>::from(self.places(entry)))
                .filter_map(|place| place.parent().map(Path::to_path_buf)),
        );
        dirs.iter().filter(|dir| exists(dir)).try_for_each(|dir| sync_dir(dir))
    }

    /// Makes the swap final and keeps the old versions in [`Self::backup_dir`].
    ///
    /// # Errors
    /// The I/O error of the rename; nothing was committed then.
    pub fn commit(&self) -> io::Result<()> {
        if !self.is_committed() {
            let old = self.old_dir();
            fs::create_dir_all(&old)?; // nothing was replaced: an empty backup marks the commit
            fs::rename(&old, self.backup_dir())?;
        }
        // Committed. What is left is only removed once the rename is on disk: a power cut that
        // takes the rename back must find the plan. Otherwise the next recovery removes it.
        if let Err(error) = sync_dir(&self.root) {
            tracing::warn!(kind = ?error.kind(), "a committed swap is not on disk yet");
            return Ok(());
        }
        // The plan goes first: without the backup (the user's to delete) it would undo the swap.
        if absent(fs::remove_file(self.plan_file())).is_ok() {
            let _removed = fs::remove_dir_all(self.work_dir());
        }
        Ok(())
    }

    /// Moves everything back as it was, unless it is committed: the old versions are the backup
    /// then, and this finishes the commit. Safe to repeat after a crash in the middle of it.
    ///
    /// # Errors
    /// The I/O error that stopped it.
    pub fn roll_back(&self) -> io::Result<()> {
        if self.is_committed() {
            return self.commit();
        }
        let entries = Plan::read(&self.plan_file())?.entries;
        entries.iter().rev().try_for_each(|entry| self.step_back(entry))?;
        self.end_undo(&entries)?;
        self.discard()
    }

    /// Undoes [`Self::step`], as far as it came. Safe to repeat: the new version is where it was
    /// prepared again before the old one is back.
    ///
    /// # Errors
    /// The I/O error; the entry may be half undone.
    pub fn step_back(&self, entry: &str) -> io::Result<()> {
        let (live, new, old) = self.places(entry);
        match (exists(&new), exists(&live)) {
            // Changed or not: `discard` looks at it.
            (false, true) => rename_into(&live, &new)?,
            // Deleted meanwhile. The empty directory says that this entry is undone.
            (false, false) => fs::create_dir_all(&new)?,
            // Made after the old version was moved away.
            (true, true) if exists(&old) => self.keep(&live, entry)?,
            (true, _) => {}
        }
        if exists(&old) { rename_into(&old, &live) } else { Ok(()) }
    }

    /// Ends the undo of `entries` once each is stepped back, and keeps what was changed in
    /// [`Self::changed_dir`]. What is left below [`Self::work_dir`] is nobody's then.
    ///
    /// # Errors
    /// The I/O error; [`Self::roll_back`] can finish it.
    pub fn end_undo(&self, entries: &[String]) -> io::Result<()> {
        self.sync(entries)?;
        // From here on nothing reads as a move to undo, also when the clean-up is cut short.
        if exists(&self.plan_file()) {
            rename_into(&self.plan_file(), &self.undone_file())?;
            sync_dir(&self.work_dir())?;
        }
        self.keep_changed()
    }

    /// Removes what was prepared for a swap that made no move; does nothing once one was made
    /// ([`Self::roll_back`] undoes those). What was changed while it was in place is kept in
    /// [`Self::changed_dir`].
    ///
    /// # Errors
    /// The I/O error of removing it.
    pub fn discard(&self) -> io::Result<()> {
        if exists(&self.plan_file()) {
            return Ok(());
        }
        self.keep_changed()?;
        absent(fs::remove_dir_all(self.work_dir()))
    }

    fn keep_changed(&self) -> io::Result<()> {
        let undone = Plan::read(&self.undone_file())?;
        for entry in &undone.entries {
            if undone.is_changed(&self.new_dir(), entry)? {
                self.keep(&self.new_dir().join(entry), entry)?;
            }
        }
        Ok(())
    }

    /// Moves `path`, a version of `entry` that is the user's, to where it is kept.
    fn keep(&self, path: &Path, entry: &str) -> io::Result<()> {
        let mut dir = self.changed_dir();
        let mut number: u32 = 1;
        while exists(&dir.join(entry)) {
            number = number.saturating_add(1);
            dir = self.changed_dir().with_extension(number.to_string());
        }
        rename_into(path, &dir.join(entry))?;
        tracing::warn!("a file changed during an import that was undone is kept apart");
        sync_dir(&dir)?;
        sync_dir(&self.root)
    }

    fn plan_file(&self) -> PathBuf {
        self.work_dir().join(PLAN_FILE)
    }

    fn undone_file(&self) -> PathBuf {
        self.work_dir().join(UNDONE_FILE)
    }

    fn old_dir(&self) -> PathBuf {
        self.work_dir().join("old")
    }

    /// The entry's live, new and old places.
    fn places(&self, entry: &str) -> (PathBuf, PathBuf, PathBuf) {
        (self.root.join(entry), self.new_dir().join(entry), self.old_dir().join(entry))
    }
}

/// Whether `entry` names something below the root, and fits a line of the plan.
fn is_below(entry: &str) -> bool {
    let mut parts = Path::new(entry).components().peekable();
    parts.peek().is_some()
        && parts.all(|part| matches!(part, Component::Normal(_)))
        && !entry.contains(['\n', '\r', '\t'])
}

/// Whether `path` names anything (a link counts, whatever it points to).
fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// `removed`, with nothing to remove as a success.
fn absent(removed: io::Result<()>) -> io::Result<()> {
    match removed {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn rename_into(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(test)]
    tests::fail_if_told()?;
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::rename(from, to)
}

fn write(path: &Path, text: &str) -> io::Result<()> {
    #[cfg(test)]
    tests::fail_if_told()?;
    store::write_atomic(path, text.as_bytes()).map_err(|error| match error {
        ConfigError::Io { source, .. } => source, // its kind tells a full disk
        other => io::Error::other(other),
    })
}

/// Puts a directory's entries on disk where the system lets a directory be opened for it
/// (Windows does not: its file systems journal renames).
fn sync_dir(dir: &Path) -> io::Result<()> {
    #[cfg(test)]
    tests::fail_if_told()?;
    if cfg!(unix) { File::open(dir)?.sync_all() } else { Ok(()) }
}
