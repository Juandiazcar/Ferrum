//! Putting a staged update in place: what stops it halfway, what fails, and who else runs.

use std::cell::{Cell, RefCell};
use std::io;
use std::panic::AssertUnwindSafe;

use super::super::apply::{Renames, put_in_place};
use super::*;

impl World {
    /// With version 0.2.0 staged.
    fn staged() -> Self {
        let mut world = Self::new();
        world.release("0.2.0", LATEST);
        assert_eq!(world.check(), Outcome::Ready(version("0.2.0")));
        world
    }

    /// Whether the next start of the version `running` puts an update in place.
    fn waits(&self, running: &str) -> bool {
        waiting(&self.state(), || Some(self.installation()), version(running)).is_some()
    }
}

/// Renames that work until `left` runs out; then the process ends there, or only the rename that
/// is due fails.
struct Failing {
    left: Cell<usize>,
    fails: Fails,
}

#[derive(Clone, Copy, PartialEq)]
enum Fails {
    Once,
    Killed,
}

impl Renames for Failing {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        match self.left.get() {
            0 => {
                if self.fails == Fails::Killed {
                    // Nothing after it runs, as when the process is killed.
                    std::panic::resume_unwind(Box::new(()));
                }
                self.left.set(usize::MAX);
                Err(io::ErrorKind::StorageFull.into())
            }
            left => {
                self.left.set(left - 1);
                std::fs::rename(from, to)
            }
        }
    }

    fn wait(&self) {}
}

/// Puts the staged update in place with renames that fail after `left`.
fn apply_failing(world: &World, (left, fails): (usize, Fails)) -> Result<(), UpdateError> {
    apply_with(world, &Failing { left: Cell::new(left), fails })
}

/// Puts the staged update in place with the renames of `os`.
fn apply_with(world: &World, os: &dyn Renames) -> Result<(), UpdateError> {
    let stage = Stage::open(&world.state()).unwrap();
    let ready = stage.ready().unwrap();
    let ours = world.installation();
    let run = AssertUnwindSafe(|| put_in_place(&stage, &ours, (&ready, os)));
    std::panic::catch_unwind(run).unwrap_or(Err(UpdateError::Network))
}

/// After any number of replaced files every program is whole, old or new, and the next start
/// finishes the update.
#[test]
fn an_update_stopped_halfway_is_finished_by_the_next_start() {
    let files = PROGRAMS.len() + 1;
    for left in 0..files {
        let world = World::staged();
        assert!(apply_failing(&world, (left, Fails::Killed)).is_err());
        let (old, new) = (all("old"), all("0.2.0"));
        let halfway = world.installed();
        for name in PROGRAMS.map(exe) {
            let text = halfway.get(&name);
            assert!(text == old.get(&name) || text == new.get(&name), "{left}: {name} {text:?}");
        }
        assert!(world.waits(OLD) && world.waits("0.2.0"), "{left}");
        assert_eq!(apply(&world.state()).unwrap(), Applied::Done);
        assert_eq!(world.installed(), new, "{left}: nothing else is left in the folder");
        let previous = world.state().join("update").join("previous").join(exe("ferrum"));
        assert_eq!(std::fs::read(previous).unwrap(), b"ferrum old", "{left}: not the new one");
    }
}

#[test]
fn a_file_that_cannot_be_replaced_takes_the_others_back() {
    for left in 0..=PROGRAMS.len() {
        let world = World::staged();
        assert!(apply_failing(&world, (left, Fails::Once)).is_err());
        assert_eq!(world.installed(), all("old"), "{left}");
    }
}

/// Windows refuses to replace a program that runs, and lets it be moved.
#[test]
fn a_program_that_runs_is_moved_out_of_the_way() {
    struct InUse(PathBuf);
    impl Renames for InUse {
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            if to == self.0 && to.exists() {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            std::fs::rename(from, to)
        }

        fn wait(&self) {}
    }
    let world = World::staged();
    let stage = Stage::open(&world.state()).unwrap();
    let os = InUse(world.dir.join("app").join(exe("ferrumd")));
    put_in_place(&stage, &world.installation(), (&stage.ready().unwrap(), &os)).unwrap();
    let mut files = world.installed();
    files.retain(|name, _| !name.contains("ferrum-old"));
    assert_eq!(files, all("0.2.0"));
    drop(stage);
    assert_eq!(apply(&world.state()).unwrap(), Applied::Done);
    assert_eq!(world.installed(), all("0.2.0"), "the next update removes the one moved away");
}

/// The first try ends after some files, the second one cannot copy the rest.
#[test]
fn a_second_try_that_fails_puts_back_what_the_first_one_replaced() {
    for left in 0..=PROGRAMS.len() {
        let world = World::staged();
        assert!(apply_failing(&world, (left, Fails::Killed)).is_err());
        let staged = world.state().join("update").join("files");
        std::fs::remove_file(staged.join(exe("ferrumd"))).unwrap();
        assert!(matches!(apply(&world.state()), Err(UpdateError::Io(_))), "{left}");
        assert_eq!(world.installed(), all("old"), "{left}");
        assert!(!world.dir.join("app").join("share").exists(), "{left}: no folder stays either");
        assert!(!world.waits(OLD), "{left}: nothing is staged any more");
    }
}

/// Then the update stays, and a start that can finish it does.
#[test]
fn an_update_that_cannot_be_put_back_is_tried_again() {
    let world = World::staged();
    assert!(apply_failing(&world, (2, Fails::Killed)).is_err());
    let update = world.state().join("update");
    let (staged, aside) = (update.join("files").join(exe("ferrumd")), update.join("aside"));
    std::fs::rename(&staged, &aside).unwrap();
    std::fs::rename(update.join("previous"), update.join("gone")).unwrap();
    let mut halfway = world.installed();
    halfway.retain(|name, _| !name.contains("ferrum-new"));
    assert!(matches!(apply(&world.state()), Err(UpdateError::Halfway)), "the user is told so");
    assert_eq!(world.installed(), halfway, "nothing is removed without a copy of it");
    assert!(world.waits("0.2.0"));
    std::fs::rename(&aside, &staged).unwrap();
    assert_eq!(apply(&world.state()).unwrap(), Applied::Done);
    assert_eq!(world.installed(), all("0.2.0"));
}

/// Neither is a failure: the next start does it.
#[test]
fn an_update_waits_for_a_running_ferrum_and_for_another_updater() {
    let world = World::staged();
    let running = running(&world.state(), None, &mut || panic!("it waits"));
    assert_eq!(apply(&world.state()).unwrap(), Applied::Waits);
    assert_eq!(world.installed(), all("old"));
    drop(running);
    let other = Stage::open(&world.state()).unwrap();
    assert_eq!(apply(&world.state()).unwrap(), Applied::Waits);
    assert_eq!(world.installed(), all("old"));
    drop(other);
    assert_eq!(apply(&world.state()).unwrap(), Applied::Done);
    assert_eq!(world.installed(), all("0.2.0"));
}

/// The first try is stopped after `first` renames; the second one fails and is stopped after `back`
/// renames of going back; the third one works, or fails too. It is always one version in the end.
#[test]
fn going_back_can_be_stopped_anywhere() {
    let steps = PROGRAMS.len() + 1;
    for case in 0..steps * steps * 2 {
        let (first, back, third_works) = (case / 2 % steps, case / 2 / steps, case % 2 == 0);
        let world = World::staged();
        assert!(apply_failing(&world, (first, Fails::Killed)).is_err());
        let staged = world.state().join("update").join("files").join(exe("ferrumd"));
        let aside = world.dir.join("aside");
        std::fs::rename(&staged, &aside).unwrap();
        assert!(apply_failing(&world, (back, Fails::Killed)).is_err());
        if third_works && world.waits("0.2.0") {
            std::fs::rename(&aside, &staged).unwrap();
            assert_eq!(apply(&world.state()).unwrap(), Applied::Done);
            assert_eq!(world.installed(), all("0.2.0"), "{first} {back}");
        } else {
            assert!(!world.waits("0.2.0") || apply(&world.state()).is_err());
            assert_eq!(world.installed(), all("old"), "{first} {back}");
        }
    }
}

/// Windows: the program is in use when it should be replaced or put back.
struct ProgramInUse<'a>(&'a World);

impl Renames for ProgramInUse<'_> {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let program = self.0.installation().program();
        if to == program {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        std::fs::rename(from, to)?;
        assert!(program.exists(), "a stop here leaves no program to start");
        Ok(())
    }

    fn wait(&self) {}
}

#[test]
fn a_program_in_use_stays_where_it_is() {
    let world = World::staged();
    assert!(matches!(apply_with(&world, &ProgramInUse(&world)), Err(UpdateError::InUse)));
    assert_eq!(world.installed(), all("old"));
    assert!(world.waits(OLD), "a later start does it");
    // Going forward after a try that stopped, and going back.
    assert!(apply_failing(&world, (1, Fails::Killed)).is_err());
    assert!(matches!(apply_with(&world, &ProgramInUse(&world)), Err(UpdateError::Halfway)));
    let staged = world.state().join("update").join("files").join(exe("ferrumd"));
    std::fs::remove_file(staged).unwrap();
    assert!(matches!(apply_with(&world, &ProgramInUse(&world)), Err(UpdateError::Halfway)));
    assert!(world.waits("0.2.0"));
    assert!(apply(&world.state()).is_err());
    assert_eq!(world.installed(), all("old"));
}

/// The folders flushed since the last rename, each only while the update is still marked.
struct Flushes<'a> {
    world: &'a World,
    since: RefCell<Vec<PathBuf>>,
    fails_at: Cell<usize>,
}

impl Renames for Flushes<'_> {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.since.borrow_mut().clear();
        self.fails_at.set(self.fails_at.get().wrapping_sub(1));
        if self.fails_at.get() == 0 {
            return Err(io::ErrorKind::StorageFull.into());
        }
        std::fs::rename(from, to)
    }

    fn flush(&self, dir: &Path) {
        assert!(self.world.waits(OLD), "the mark goes last");
        self.since.borrow_mut().push(dir.to_owned());
    }
}

/// After a power loss the mark must not be gone while a rename is.
#[test]
fn the_folders_are_flushed_before_the_mark_goes() {
    // Forward; then a failure of the last file, which goes back.
    for fails_at in [usize::MAX, PROGRAMS.len() + 1] {
        let world = World::staged();
        let app = world.dir.join("app");
        // So that the folder stays where the update goes back.
        std::fs::create_dir(app.join("share")).unwrap();
        std::fs::write(app.join("share").join("of the user"), "").unwrap();
        let (since, fails_at) = (RefCell::default(), Cell::new(fails_at));
        let os = Flushes { world: &world, since, fails_at };
        let is_forward = apply_with(&world, &os).is_ok();
        assert_eq!(world.installed(), all(if is_forward { "0.2.0" } else { "old" }));
        let flushed = os.since.borrow();
        assert!(flushed.contains(&app) && flushed.contains(&app.join("share")), "{flushed:?}");
    }
}

/// What was flushed before the first rename.
struct Before<'a>(&'a Flushes<'a>, RefCell<Vec<PathBuf>>);

impl Renames for Before<'_> {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        if self.1.borrow().is_empty() {
            self.1.replace(self.0.since.borrow().clone());
        }
        self.0.rename(from, to)
    }

    fn flush(&self, dir: &Path) {
        self.0.flush(dir);
    }
}

/// Else a second try after a power loss takes new files for those of the version before.
#[test]
fn the_copies_are_flushed_before_a_file_is_replaced() {
    let world = World::staged();
    let (since, fails_at) = (RefCell::default(), Cell::new(1));
    let os = Flushes { world: &world, since, fails_at };
    let before = Before(&os, RefCell::default());
    assert!(apply_with(&world, &before).is_err());
    let update = world.state().join("update");
    let flushed = before.1.borrow();
    let at = |name: &str| flushed.iter().position(|dir| *dir == update.join(name));
    assert!(at("previous").is_some() && at("previous") < at("files"), "{flushed:?}");
}
