//! What the updater keeps in the state directory, in the folder `update`, which only the user can
//! enter: when it last checked, the update that waits for the next start, and the files the last
//! update replaced (`docs/14` R-12: the copy to go back to).

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ferrum_config::store;

use super::error::UpdateError;
use super::install::{Installation, Package, own_program};
use super::version::Version;

/// How long after a check the next automatic one is (`FR-DIST-002`: at most once per 24 h).
pub const CHECK_EVERY: Duration = Duration::from_hours(24);
/// The folder in the state directory.
const DIR: &str = "update";
/// The files in it.
const LOCK: &str = "lock";
const CHECKED: &str = "checked";
const READY: &str = "ready";
const DOWNLOAD: &str = "download";
const FILES: &str = "files";
const PREVIOUS: &str = "previous";

/// The first line of [`READY`]. Its lines are not TOML, and the time of the last check is that of the
/// file [`CHECKED`]: `ferrum` reads both, and the code for two TOML files is 33 KB of its size.
const READY_FORMAT: &str = "ferrum-staged 1";

/// The update that waits: written last, once every file is on the disk, and removed once every
/// file is in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Ready {
    pub(super) version: String,
    /// The installation it was staged for: another one on this computer leaves it alone.
    pub(super) package: String,
    pub(super) root: PathBuf,
    /// Its files, relative to the folder.
    pub(super) files: Vec<PathBuf>,
}

impl Ready {
    /// Its lines: the format, the version, the package, the folder, the files. `None` when a path
    /// is no text or has a line break.
    fn text(&self) -> Option<String> {
        let mut lines = vec![READY_FORMAT, &self.version, &self.package, self.root.to_str()?];
        for file in &self.files {
            lines.push(file.to_str()?);
        }
        lines.iter().all(|line| !line.contains(['\n', '\r'])).then(|| lines.join("\n"))
    }

    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.split('\n');
        lines.next().filter(|format| *format == READY_FORMAT)?;
        let (version, package) = (lines.next()?.to_owned(), lines.next()?.to_owned());
        let root = PathBuf::from(lines.next()?);
        Some(Self { version, package, root, files: lines.map(PathBuf::from).collect() })
    }

    /// The installation it was staged for.
    pub(super) fn installation(&self) -> Option<Installation> {
        Some(Installation { package: Package::named(&self.package)?, root: self.root.clone() })
    }
}

/// The folder, locked: one process at a time changes it.
#[derive(Debug)]
pub(super) struct Stage {
    dir: PathBuf,
    /// Held until the end; the system releases it with the process.
    _lock: File,
}

impl Stage {
    /// Makes the folder in the state directory `state` if it is missing, and locks it.
    ///
    /// # Errors
    /// [`UpdateError::Busy`] when another process has it, or the I/O error.
    pub(super) fn open(state: &Path) -> Result<Self, UpdateError> {
        let dir = state.join(DIR);
        ferrum_platform::prepare_private_dir(&dir)?;
        let lock = File::options().create(true).truncate(false).write(true).open(dir.join(LOCK))?;
        match lock.try_lock() {
            Ok(()) => Ok(Self { dir, _lock: lock }),
            Err(TryLockError::WouldBlock) => Err(UpdateError::Busy),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    /// Notes that a check is made at `now`: before it is made, so that a failed one counts too.
    pub(super) fn note_check(&self, now: SystemTime) -> Result<(), UpdateError> {
        Ok(File::create(self.dir.join(CHECKED))?.set_modified(now)?)
    }

    /// Where the download goes.
    pub(super) fn download(&self) -> PathBuf {
        self.dir.join(DOWNLOAD)
    }

    /// Where the files of the staged update are.
    pub(super) fn files(&self) -> PathBuf {
        self.dir.join(FILES)
    }

    /// Where the files replaced by the last update are.
    pub(super) fn previous(&self) -> PathBuf {
        self.dir.join(PREVIOUS)
    }

    /// The staged update.
    pub(super) fn ready(&self) -> Option<Ready> {
        read_ready(&self.dir)
    }

    /// Declares `ready` staged: every file of it is on the disk.
    pub(super) fn set_ready(&self, ready: &Ready) -> Result<(), UpdateError> {
        let failed = || UpdateError::Io(std::io::ErrorKind::InvalidData.into());
        let text = ready.text().ok_or_else(failed)?;
        store::write_atomic(&self.dir.join(READY), text.as_bytes()).map_err(|_| failed())
    }

    /// Removes the mark of the staged update, which is in place now, and its files where that is
    /// possible: on Windows not those of the program that runs, which the next check removes.
    pub(super) fn finish(&self) -> Result<(), UpdateError> {
        remove(fs::remove_file(self.dir.join(READY)))?;
        let _in_use = self.clear();
        Ok(())
    }

    /// Drops the staged update, whole or not, and an interrupted download. The mark goes first,
    /// so what is left of the files is never taken for an update.
    pub(super) fn clear(&self) -> Result<(), UpdateError> {
        remove(fs::remove_file(self.dir.join(READY)))?;
        remove(fs::remove_dir_all(self.files()))?;
        remove(fs::remove_file(self.download()))
    }
}

/// The result of removing what may not be there.
fn remove(result: std::io::Result<()>) -> Result<(), UpdateError> {
    match result {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn read_ready(dir: &Path) -> Option<Ready> {
    Ready::parse(&fs::read_to_string(dir.join(READY)).ok()?)
}

/// Held by every `ferrum` with windows while it runs ([`running`]).
const RUNNING: &str = "running";

/// Declares that a `ferrum` runs, until the file is dropped: no other start replaces its files
/// meanwhile, as this one still starts its helpers from them. `None` when that cannot be
/// declared, which only means that an update may be put in place.
pub fn running(state: &Path) -> Option<File> {
    let file = running_file(state).ok()?;
    file.try_lock_shared().ok().map(|()| file)
}

/// Whether a `ferrum` runs.
pub fn is_running(state: &Path) -> bool {
    running_file(state).is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
}

fn running_file(state: &Path) -> Result<File, UpdateError> {
    let dir = state.join(DIR);
    ferrum_platform::prepare_private_dir(&dir)?;
    Ok(File::options().create(true).truncate(false).write(true).open(dir.join(RUNNING))?)
}

/// When the next automatic check is, from the last one noted in the state directory `state`; now
/// when there was none. A last check in the future (the clock was changed) does not count.
pub fn next_check(state: &Path, now: SystemTime) -> SystemTime {
    let last = fs::metadata(state.join(DIR).join(CHECKED)).and_then(|file| file.modified()).ok();
    let next = last.filter(|last| *last <= now).and_then(|last| last.checked_add(CHECK_EVERY));
    next.unwrap_or(now).max(now)
}

/// The program that puts the staged update in place, when one waits in the state directory
/// `state` for the installation that `find` gives: of `version` or newer, as an interrupted update
/// of this version is finished too. Without an update this only looks for one file.
pub fn waiting(
    state: &Path,
    find: impl FnOnce() -> Option<Installation>,
    version: Version,
) -> Option<PathBuf> {
    let dir = state.join(DIR);
    let ready = read_ready(&dir)?;
    let staged: Version = ready.version.parse().ok()?;
    let installation = ready.installation().filter(|_| staged >= version)?;
    if find()? != installation {
        return None;
    }
    // The new version's own program, so that no program replaces itself while it runs; an
    // AppImage holds it inside, so there it is the one that runs now.
    let entry = installation.entry("ferrum-update");
    if entry != installation.entry("ferrum") {
        return Some(dir.join(FILES).join(entry));
    }
    let name = format!("ferrum-update{}", std::env::consts::EXE_SUFFIX);
    Some(own_program()?.with_file_name(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrum_testkit::temp::TempDir;

    #[test]
    fn a_day_passes_between_checks() {
        let dir = TempDir::new("stage").unwrap();
        let now = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
        assert_eq!(next_check(&dir.join(""), now), now, "never checked");
        Stage::open(&dir.join("")).unwrap().note_check(now).unwrap();
        assert_eq!(next_check(&dir.join(""), now), now + CHECK_EVERY);
        let before = now - Duration::from_mins(1);
        assert_eq!(next_check(&dir.join(""), before), before, "the clock went back");
    }

    #[test]
    fn a_staged_update_is_read_as_it_was_written_or_not_at_all() {
        let files = vec!["ferrum".into(), "share/a b".into()];
        let root = PathBuf::from("/a folder/app");
        let mut ready = Ready { version: "1.0.0".into(), package: "zip".into(), root, files };
        let text = ready.text().unwrap();
        assert_eq!(Ready::parse(&text), Some(ready.clone()));
        assert_eq!(Ready::parse(""), None);
        assert_eq!(Ready::parse(&text.replace("staged 1", "staged 2")), None);
        assert_eq!(Ready::parse("ferrum-staged 1\n1.0.0\nzip"), None);
        ready.root = "/two\nlines".into();
        assert_eq!(ready.text(), None);
    }

    #[test]
    fn one_process_at_a_time() {
        let dir = TempDir::new("stage").unwrap();
        let held = Stage::open(&dir.join("")).unwrap();
        assert!(matches!(Stage::open(&dir.join("")), Err(UpdateError::Busy)));
        drop(held);
        assert!(Stage::open(&dir.join("")).is_ok());
    }

    /// All windows are of one process, which goes on with the files it started with.
    #[test]
    fn a_running_ferrum_is_seen_until_the_last_one_ends() {
        let dir = TempDir::new("stage").unwrap();
        let state = dir.join("");
        assert!(!is_running(&state));
        let (first, second) = (running(&state).unwrap(), running(&state).unwrap());
        assert!(is_running(&state));
        drop(first);
        assert!(is_running(&state));
        drop(second);
        assert!(!is_running(&state));
    }

    #[test]
    fn a_staged_update_waits_for_its_own_installation_and_never_goes_back() {
        let dir = TempDir::new("stage").unwrap();
        let ours = Installation { package: Package::Zip, root: dir.join("app") };
        let version = |text: &str| text.parse::<Version>().unwrap();
        let waits = |here: &Installation, text| {
            waiting(&dir.join(""), || Some(here.clone()), version(text))
        };
        assert_eq!(waits(&ours, "1.0.0"), None, "nothing staged");
        let stage = Stage::open(&dir.join("")).unwrap();
        let (version, package) = ("1.1.0".into(), "zip".into());
        let ready = Ready { version, package, root: ours.root.clone(), files: Vec::new() };
        stage.set_ready(&ready).unwrap();
        assert!(waits(&ours, "1.0.0").unwrap().starts_with(stage.files()));
        assert!(waits(&ours, "1.1.0").is_some(), "an interrupted one is finished");
        assert_eq!(waits(&ours, "1.1.1"), None, "older than what runs");
        let other = Installation { root: dir.join("other"), ..ours.clone() };
        assert_eq!(waits(&other, "1.0.0"), None);
        stage.clear().unwrap();
        assert_eq!(waits(&ours, "1.0.0"), None);
    }
}
