//! What the updater keeps in the state directory, in the folder `update`, which only the user can
//! enter: when it last checked and what it found, the update that waits for the next start, the last
//! one put in place, and the files that one replaced (`docs/14` R-12: the copy to go back to).

use std::fs::{self, File, TryLockError};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ferrum_config::{Channel, store};

use super::error::UpdateError;
use super::install::{Installation, Package, own_program};
use super::outcome::{Outcome, Problem};
use super::version::Version;

/// How long after a check the next one is, also one the user asks for (`FR-DIST-002`: at most once per 24 h).
pub const CHECK_EVERY: Duration = Duration::from_hours(24);
/// The folder in the state directory.
pub(super) const DIR: &str = "update";
/// The files in it.
const LOCK: &str = "lock";
const CHECKED: &str = "checked";
const CLOCK: &str = "clock-back";
const READY: &str = "ready";
const INSTALLED: &str = "installed";
const DOWNLOAD: &str = "download";
const FILES: &str = "files";
const PREVIOUS: &str = "previous";

/// The first line of [`READY`]. Its lines are not TOML, and the time of the last check is that of the
/// file [`CHECKED`], whose text is what it found: `ferrum` reads both, and the code for two TOML files is 33 KB of its size.
const READY_FORMAT: &str = "ferrum-staged 1";

/// What is noted of a check until it has ended.
pub(super) const UNFINISHED: Outcome = Outcome::Failed(Problem::Interrupted);

/// The word for `channel`, also of the option [`super::CHECK_OPTION`].
pub fn channel_word(channel: Channel) -> &'static str {
    if channel == Channel::Beta { "beta" } else { "stable" }
}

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

    /// Notes that a check is made at `now`: before it is made, so that one that is
    /// interrupted counts too, and again with its `outcome`.
    pub(super) fn note_check(
        &self,
        now: SystemTime,
        (channel, outcome): (Channel, Outcome),
    ) -> Result<(), UpdateError> {
        let mut file = File::create(self.dir.join(CHECKED))?;
        write!(file, "{} {outcome}", channel_word(channel))?;
        Ok(file.set_modified(now)?)
    }

    /// What the last check found on `channel`.
    pub(super) fn last_outcome(&self, channel: Channel) -> Outcome {
        let text = fs::read_to_string(self.dir.join(CHECKED)).unwrap_or_default();
        match text.split_once(' ') {
            Some((word, _)) if word != channel_word(channel) => Outcome::OtherChannel,
            Some((_, outcome)) => outcome.parse().unwrap_or(UNFINISHED),
            None => UNFINISHED,
        }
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
        read_ready(&self.dir.join(READY))
    }

    /// Declares `ready` staged: every file of it is on the disk.
    pub(super) fn set_ready(&self, ready: &Ready) -> Result<(), UpdateError> {
        let failed = || UpdateError::Io(std::io::ErrorKind::InvalidData.into());
        let text = ready.text().ok_or_else(failed)?;
        store::write_atomic(&self.dir.join(READY), text.as_bytes()).map_err(|_| failed())
    }

    /// The staged update is in place now: its mark says so from here on ([`is_behind`]). Its files are
    /// removed where that is possible: on Windows not those of the program that runs, which the
    /// next check removes.
    pub(super) fn finish(&self) -> Result<(), UpdateError> {
        fs::rename(self.dir.join(READY), self.dir.join(INSTALLED))?;
        self.flush();
        let _in_use = self.clear();
        Ok(())
    }

    /// Drops the staged update, whole or not, and an interrupted download. The mark goes first,
    /// so what is left of the files is never taken for an update.
    pub(super) fn clear(&self) -> Result<(), UpdateError> {
        remove(fs::remove_file(self.dir.join(READY)))?;
        self.flush();
        remove(fs::remove_dir_all(self.files()))?;
        remove(fs::remove_file(self.download()))
    }

    /// Makes what became of the mark last, where a folder can be flushed (Unix), before the files
    /// it speaks of go away.
    fn flush(&self) {
        let _flushed = File::open(&self.dir).and_then(|dir| dir.sync_all());
    }
}

/// The result of removing what may not be there.
fn remove(result: std::io::Result<()>) -> Result<(), UpdateError> {
    match result {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

fn read_ready(path: &Path) -> Option<Ready> {
    Ready::parse(&fs::read_to_string(path).ok()?)
}

/// When the next check is possible, from the last one noted in the state directory `state`; now
/// when there was none. A last check up to a day in the future counts as it is. One further away
/// means that the clock was set back by more: a day is counted from the first start that saw it, in
/// a file of its own, as the time of the check holds again once the clock is right.
///
/// shortcut: a clock set forward looks like time that passed, as nothing else is known after a
/// restart; count the time the system runs if that ever matters.
pub fn next_check(state: &Path, now: SystemTime) -> SystemTime {
    let file = |name| state.join(DIR).join(name);
    let modified = |path: &Path| fs::metadata(path).and_then(|file| file.modified()).ok();
    let after = |time: SystemTime| time.checked_add(CHECK_EVERY).unwrap_or(now).max(now);
    let Some(last) = modified(&file(CHECKED)) else { return now };
    let clock = file(CLOCK);
    if last <= after(now) {
        let _none = fs::remove_file(clock);
        return after(last);
    }
    if let Some(seen) = modified(&clock).filter(|seen| *seen <= now) {
        return after(seen);
    }
    // Best effort: where it cannot be written no check can be noted, so none is made.
    let _noted = File::create(clock).and_then(|file| file.set_modified(now));
    after(now)
}

/// Whether an update put a newer version than `ours` in the place of `ours`.
pub(super) fn is_behind(state: &Path, ours: &(Installation, Version)) -> bool {
    let Some(installed) = read_ready(&state.join(DIR).join(INSTALLED)) else { return false };
    installed.installation().as_ref() == Some(&ours.0)
        && installed.version.parse::<Version>().is_ok_and(|version| version > ours.1)
}

/// The user went back to an older version.
pub(super) fn forget_installed(state: &Path) {
    let _none = fs::remove_file(state.join(DIR).join(INSTALLED));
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
    let ready = read_ready(&dir.join(READY))?;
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

    const CHECK: (Channel, Outcome) = (Channel::Stable, Outcome::Current);

    #[test]
    fn a_day_passes_between_checks() {
        let dir = TempDir::new("stage").unwrap();
        let now = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
        assert_eq!(next_check(&dir.join(""), now), now, "never checked");
        Stage::open(&dir.join("")).unwrap().note_check(now, CHECK).unwrap();
        assert_eq!(next_check(&dir.join(""), now), now + CHECK_EVERY);
        assert_eq!(next_check(&dir.join(""), now + CHECK_EVERY), now + CHECK_EVERY);
    }

    /// By a minute or by years: no second check that day, and an end of the waiting.
    #[test]
    fn a_clock_that_goes_back_neither_allows_a_check_nor_stops_them() {
        let wrong = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
        for (back, wait) in [
            (Duration::from_mins(1), CHECK_EVERY + Duration::from_mins(1)),
            (Duration::from_hours(100_000), CHECK_EVERY),
        ] {
            let dir = TempDir::new("stage").unwrap();
            Stage::open(&dir.join("")).unwrap().note_check(wrong, CHECK).unwrap();
            let now = wrong - back;
            assert_eq!(next_check(&dir.join(""), now), now + wait);
            let later = now + Duration::from_hours(23);
            assert_eq!(next_check(&dir.join(""), later), now + wait, "it does not move");
            assert_eq!(next_check(&dir.join(""), now + wait), now + wait);
        }
    }

    /// However often: the time of the check is never lost.
    #[test]
    fn a_clock_that_goes_back_and_forth_allows_no_second_check() {
        let dir = TempDir::new("stage").unwrap();
        let checked = SystemTime::UNIX_EPOCH + Duration::from_hours(500_000);
        Stage::open(&dir.join("")).unwrap().note_check(checked, CHECK).unwrap();
        for back in [60, 30, 100_000, 25] {
            let wrong = checked - Duration::from_hours(back);
            assert_eq!(next_check(&dir.join(""), wrong), wrong + CHECK_EVERY, "{back}");
            let right = checked + Duration::from_mins(10);
            assert_eq!(next_check(&dir.join(""), right), checked + CHECK_EVERY, "{back}");
        }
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
