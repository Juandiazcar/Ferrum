//! Who runs while files are replaced: a lock that every `ferrum` with windows shares, and that the
//! updater holds alone ([`alone`]) while it works.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::Duration;

use super::error::UpdateError;
use super::install::Installation;
use super::stage::{DIR, forget_installed, is_behind};
use super::version::Version;

const RUNNING: &str = "running";
/// How often a start looks whether the update is done: for 15 s. Reason: the
/// updater itself waits up to 10 s for a program in use, and copies about 12 MB.
const LOOKS: usize = 150;
/// How long a start waits between two looks.
pub const LOOK_EVERY: Duration = Duration::from_millis(100);

/// What a start does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// It goes on.
    GoOn,
    /// The files changed since it started: it starts over as the version in place now.
    StartOver,
    /// An update is being put in place and does not end: it goes on and tells the user.
    TellStuck,
}

/// Declares that a `ferrum` runs until the file is dropped: nobody replaces its files meanwhile, as
/// it still starts its helpers from them. While an update is put in place this waits for its end,
/// with `pause` between two looks. `ours` is what runs and its version. Without a file nothing
/// could be declared, which only means that an update may be put in place.
pub fn running(
    state: &Path,
    ours: Option<&(Installation, Version)>,
    pause: &mut dyn FnMut(),
) -> (Option<File>, Next) {
    let Ok(file) = running_file(state) else { return (None, Next::GoOn) };
    for look in 0..LOOKS {
        match file.try_lock_shared() {
            // The update that ended meanwhile may have gone back too, so its version says nothing.
            Ok(()) if look > 0 => return (Some(file), Next::StartOver),
            Ok(()) => {
                let is_behind = ours.is_some_and(|ours| is_behind(state, ours));
                return (Some(file), if is_behind { Next::StartOver } else { Next::GoOn });
            }
            Err(TryLockError::WouldBlock) => pause(),
            Err(TryLockError::Error(_)) => return (None, Next::GoOn),
        }
    }
    (None, Next::TellStuck)
}

/// [`running`] of a `ferrum` that started over: it goes on whatever it finds, so that no start
/// goes round in circles. One that is still older than the update was put back by the user.
pub fn running_again(
    state: &Path,
    ours: Option<&(Installation, Version)>,
    pause: &mut dyn FnMut(),
) -> (Option<File>, Next) {
    let (file, next) = running(state, ours, pause);
    if next != Next::StartOver {
        return (file, next);
    }
    if ours.is_some_and(|ours| is_behind(state, ours)) {
        forget_installed(state);
    }
    (file, Next::GoOn)
}

/// Keeps every `ferrum` from running until the file is dropped; `None` when one runs.
pub(super) fn alone(state: &Path) -> Result<Option<File>, UpdateError> {
    let file = running_file(state)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn running_file(state: &Path) -> Result<File, UpdateError> {
    let dir = state.join(DIR);
    ferrum_platform::prepare_private_dir(&dir)?;
    Ok(File::options().create(true).truncate(false).write(true).open(dir.join(RUNNING))?)
}

#[cfg(test)]
mod tests {
    use ferrum_testkit::temp::TempDir;

    use super::super::install::Package;
    use super::super::stage::{Ready, Stage};
    use super::*;

    fn never() {
        panic!("it waits");
    }

    /// All windows are of one process, which goes on with the files it started with.
    #[test]
    fn a_running_ferrum_is_seen_until_the_last_one_ends() {
        let dir = TempDir::new("running").unwrap();
        let state = dir.join("");
        assert!(alone(&state).unwrap().is_some());
        let first = running(&state, None, &mut never);
        let second = running(&state, None, &mut never);
        assert_eq!((first.1, second.1), (Next::GoOn, Next::GoOn));
        assert!(alone(&state).unwrap().is_none());
        drop(first);
        assert!(alone(&state).unwrap().is_none());
        drop(second);
        assert!(alone(&state).unwrap().is_some());
    }

    #[test]
    fn a_start_waits_while_files_are_replaced_and_then_starts_over() {
        let dir = TempDir::new("running").unwrap();
        let state = dir.join("");
        let mut held = alone(&state).unwrap();
        let mut looks = 0;
        let (file, next) = running(&state, None, &mut || {
            looks += 1;
            if looks == 3 {
                held = None;
            }
        });
        assert!(file.is_some());
        assert_eq!((looks, next), (3, Next::StartOver));
        let mut held = alone(&state).unwrap();
        assert!(held.is_none(), "the first one runs");
        drop(file);
        held = alone(&state).unwrap().or(held);
        let (_file, next) = running_again(&state, None, &mut || held = None);
        assert_eq!(next, Next::GoOn, "once only");
    }

    #[test]
    fn a_start_does_not_wait_without_end() {
        let dir = TempDir::new("running").unwrap();
        let state = dir.join("");
        let _held = alone(&state).unwrap().unwrap();
        for run in [running, running_again] {
            let mut looks = 0;
            let (file, next) = run(&state, None, &mut || {
                looks += 1;
                assert!(looks <= 10_000, "it waits without end");
            });
            assert!(file.is_none());
            assert_eq!((looks, next), (LOOKS, Next::TellStuck));
        }
    }

    /// It was started before its file was replaced, and looks after the update has ended.
    #[test]
    fn a_start_of_the_version_before_an_update_starts_over_once() {
        let dir = TempDir::new("running").unwrap();
        let state = dir.join("");
        let ours = |version: &str| {
            let here = Installation { package: Package::Zip, root: dir.join("app") };
            (here, version.parse::<Version>().unwrap())
        };
        let update = Stage::open(&state).unwrap();
        let (version, package) = ("0.2.0".into(), "zip".into());
        update
            .set_ready(&Ready { version, package, root: dir.join("app"), files: Vec::new() })
            .unwrap();
        let next = |version| running(&state, Some(&ours(version)), &mut never).1;
        assert_eq!(next("0.1.0"), Next::GoOn, "only staged");
        update.finish().unwrap();
        assert_eq!(next("0.1.0"), Next::StartOver);
        assert_eq!(next("0.2.0"), Next::GoOn);
        let other = (Installation { root: dir.join("other"), ..ours("0.1.0").0 }, ours("0.1.0").1);
        assert_eq!(running(&state, Some(&other), &mut never).1, Next::GoOn, "another one");
        // The user copied the files of the version before back.
        assert_eq!(running_again(&state, Some(&ours("0.1.0")), &mut never).1, Next::GoOn);
        assert_eq!(next("0.1.0"), Next::GoOn, "not at every start");
    }
}
