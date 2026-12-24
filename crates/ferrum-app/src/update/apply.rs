//! Putting a staged update in place.
//!
//! Every new file is first copied next to the one it replaces and flushed to the disk; only then
//! are they renamed over the old ones, the program first. A rename is atomic, so at any moment
//! each file is whole and either old or new. The mark of the staged update goes last: when
//! anything stops the update halfway, `ferrum` finds the mark at its next start and all of it is
//! done again, which gives the same result. When it fails instead, every file goes back to the
//! version before, also those an earlier try replaced; if even that fails the mark stays, and the
//! next start tries again.
//!
//! shortcut: a file the new version no longer has stays; remove it here once a release drops one.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::error::UpdateError;
use super::install::Installation;
use super::running::alone;
use super::stage::{Ready, Stage};

/// Added to the name of a file that waits next to the one it replaces.
const NEW: &str = "ferrum-new";
/// Added to the name of a program that runs and was moved out of the way.
const OLD: &str = "ferrum-old";
/// Says that the files the update replaces were all copied: until then none is replaced.
const KEPT: &str = ".previous-kept";
/// How often and how long apart the program is tried while it is still in use: on Windows it is
/// until the `ferrum` that started the update has ended.
const TRIES: usize = 50;
const TRY_EVERY: Duration = Duration::from_millis(100);

/// How [`apply`] ended when nothing failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The new version is in place.
    Done,
    /// Nothing is staged.
    Nothing,
    /// The update waits for a later start: a `ferrum` runs, or another process has the update.
    Waits,
}

/// Renames files; a test makes it fail.
pub(super) trait Renames {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
}

struct Os;

impl Renames for Os {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
}

/// Puts the update staged in the state directory `state` in place, while no `ferrum` runs and
/// none can start ([`super::running`]).
///
/// # Errors
/// [`UpdateError`], with the installation as it was and the staged update dropped; when a file
/// could not be put back the update stays, for the next start.
pub fn apply(state: &Path) -> Result<Applied, UpdateError> {
    let staged = match Stage::open(state) {
        Err(UpdateError::Busy) => return Ok(Applied::Waits),
        staged => staged?,
    };
    let Some(ready) = staged.ready() else { return Ok(Applied::Nothing) };
    let Some(installation) = ready.installation() else { return Ok(Applied::Nothing) };
    // Held until every file is in place.
    let Some(_alone) = alone(state)? else { return Ok(Applied::Waits) };
    match put_in_place(&staged, &installation, (&ready, &Os)) {
        Ok(()) => staged.finish().map(|()| Applied::Done),
        Err(UpdateError::InUse) => Ok(Applied::Waits),
        Err(error) => Err(error),
    }
}

/// One file of the update.
struct Item {
    staged: PathBuf,
    new: PathBuf,
    target: PathBuf,
    /// The copy of the file it replaces; there is none when it replaces nothing.
    previous: PathBuf,
}

/// Replaces the files. After a failure they are those of the version before, and nothing is
/// staged any more; the update stays when the program is in use or a file could not be put back.
pub(super) fn put_in_place(
    stage: &Stage,
    installation: &Installation,
    (ready, os): (&Ready, &dyn Renames),
) -> Result<(), UpdateError> {
    let program = installation.entry("ferrum");
    let mut entries: Vec<&PathBuf> = ready.files.iter().collect();
    // The program first: when it is in use nothing else has changed yet.
    entries.sort_by_key(|entry| **entry != program);
    let item = |entry: &PathBuf| {
        let target = installation.target(entry);
        let (staged, new) = (stage.files().join(entry), beside(&target, NEW));
        Item { staged, new, target, previous: stage.previous().join(entry) }
    };
    let items: Vec<Item> = entries.into_iter().map(item).collect();
    let result = keep_previous(stage, &items)
        .and_then(|()| items.iter().try_for_each(copy))
        .and_then(|()| replace_all(&items, os));
    let Err(error) = result else { return Ok(()) };
    for item in &items {
        // Best effort: a copy that stays is overwritten by the next update.
        let _removed = fs::remove_file(&item.new);
    }
    if matches!(error, UpdateError::InUse) {
        return Err(error);
    }
    match put_back(stage, &items, os) {
        Ok(()) => stage.clear()?,
        Err(error) => tracing::warn!(%error, "the previous version could not be put back"),
    }
    Err(error)
}

/// Copies the files that will be replaced, once: when an interrupted update is done again, some of
/// them are new already.
fn keep_previous(stage: &Stage, items: &[Item]) -> Result<(), UpdateError> {
    let done = stage.files().join(KEPT);
    if done.exists() {
        return Ok(());
    }
    match fs::remove_dir_all(stage.previous()) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    for item in items.iter().filter(|item| item.target.exists()) {
        if let Some(parent) = item.previous.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&item.target, &item.previous)?;
        fs::File::options().write(true).open(&item.previous)?.sync_all()?;
    }
    Ok(fs::File::create(&done)?.sync_all()?)
}

/// Copies the new file next to the one it replaces, and flushes it.
fn copy(item: &Item) -> Result<(), UpdateError> {
    if let Some(parent) = item.new.parent() {
        fs::create_dir_all(parent)?;
        remove_old(&item.target);
    }
    fs::copy(&item.staged, &item.new)?;
    Ok(fs::File::options().write(true).open(&item.new)?.sync_all()?)
}

fn replace_all(items: &[Item], os: &dyn Renames) -> Result<(), UpdateError> {
    for (at, item) in items.iter().enumerate() {
        if at == 0 { replace_program(item, os)? } else { replace(item, os)? }
    }
    for dir in items.iter().filter_map(|item| item.target.parent()) {
        // Where a folder can be flushed (Unix), so that the renames are on the disk before the
        // mark is removed.
        let _flushed = fs::File::open(dir).and_then(|dir| dir.sync_all());
    }
    Ok(())
}

/// Replaces the program, waiting until it is not in use. It is never moved out of the way:
/// without it no start could finish an update that stops there.
fn replace_program(item: &Item, os: &dyn Renames) -> Result<(), UpdateError> {
    for _ in 1..TRIES {
        match os.rename(&item.new, &item.target) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                std::thread::sleep(TRY_EVERY);
            }
            result => return Ok(result?),
        }
    }
    os.rename(&item.new, &item.target).map_err(|_| UpdateError::InUse)
}

/// Replaces a file. On Windows a program that runs (`ferrumd` keeps the sessions) cannot be
/// replaced but can be moved; an update that stops in between is finished by `ferrum`.
fn replace(item: &Item, os: &dyn Renames) -> Result<(), UpdateError> {
    let Err(first) = os.rename(&item.new, &item.target) else { return Ok(()) };
    if first.kind() != io::ErrorKind::PermissionDenied {
        return Err(first.into());
    }
    let old = beside(&item.target, &format!("{OLD}-{}", std::process::id()));
    os.rename(&item.target, &old)?;
    if let Err(error) = os.rename(&item.new, &item.target) {
        // The file that was there goes back; the caller reports the error.
        let _back = os.rename(&old, &item.target);
        return Err(error.into());
    }
    Ok(())
}

/// Puts back every file that is not the one of before, whichever try replaced it.
fn put_back(stage: &Stage, items: &[Item], os: &dyn Renames) -> Result<(), UpdateError> {
    if !stage.files().join(KEPT).exists() {
        return Ok(()); // none was replaced
    }
    // Without the copies there is nothing to go back to, and nothing may be removed.
    if !items.first().is_some_and(|program| program.previous.exists()) {
        return Err(UpdateError::Io(io::ErrorKind::NotFound.into()));
    }
    for item in items {
        if !item.previous.exists() {
            match fs::remove_file(&item.target) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
                _ => continue,
            }
        }
        if fs::read(&item.previous)? != fs::read(&item.target).unwrap_or_default() {
            fs::copy(&item.previous, &item.new)?;
            fs::File::options().write(true).open(&item.new)?.sync_all()?;
            replace(item, os)?;
        }
    }
    Ok(())
}

/// The hidden file next to `target` with `what` added to its name.
fn beside(target: &Path, what: &str) -> PathBuf {
    let mut name = std::ffi::OsString::from(".");
    name.push(target.file_name().unwrap_or_default());
    name.push(format!(".{what}"));
    target.with_file_name(name)
}

/// Removes what earlier updates moved out of the way of `target`; what still runs stays.
fn remove_old(target: &Path) {
    let prefix = beside(target, OLD);
    let (Some(dir), Some(prefix)) = (target.parent(), prefix.file_name().and_then(|n| n.to_str()))
    else {
        return;
    };
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        if entry.file_name().to_str().is_some_and(|name| name.starts_with(prefix)) {
            let _in_use = fs::remove_file(entry.path());
        }
    }
}
