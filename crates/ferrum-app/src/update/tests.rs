//! Checks and updates from end to end: a release signed by a key of the test, on a server that is
//! a table, against an installation in a temporary folder.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ferrum_config::Channel;
use ferrum_testkit::temp::TempDir;
use sha2::{Digest as _, Sha256};

use super::apply::{Renames, put_in_place};
use super::fakes::{Entry, Server, Signer, archive};
use super::stage::Stage;
use super::*;

const LATEST: &str = "https://github.com/Juandiazcar/ferrum/releases/latest/download/update.toml";
const BETA: &str =
    "https://github.com/Juandiazcar/ferrum/releases/download/channel-beta/update.toml";
const OLD: &str = "0.1.0";
/// The files of an installation, by their names without extension.
const PROGRAMS: [&str; 3] = ["ferrum", "ferrumd", "ferrum-update"];

struct World {
    dir: TempDir,
    server: Server,
    signer: Signer,
    now: SystemTime,
    runs_here: bool,
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

impl World {
    /// An installation of the old version with a file of the user in its folder.
    fn new() -> Self {
        let dir = TempDir::new("update").unwrap();
        std::fs::create_dir(dir.join("app")).unwrap();
        for name in PROGRAMS {
            std::fs::write(dir.join("app").join(exe(name)), format!("{name} old")).unwrap();
        }
        std::fs::write(dir.join("app").join("mine.txt"), "mine").unwrap();
        let (server, signer) = (Server::default(), Signer::new());
        Self { dir, server, signer, now: SystemTime::now(), runs_here: true }
    }

    fn state(&self) -> PathBuf {
        self.dir.join("state")
    }

    fn installation(&self) -> Installation {
        Installation { package: Package::Zip, root: self.dir.join("app") }
    }

    /// Releases `version`, its manifest at `url`.
    fn release(&mut self, version: &str, url: &str) {
        let names = PROGRAMS.map(|name| format!("ferrum-{version}/{}", exe(name)));
        let data = PROGRAMS.map(|name| format!("{name} {version}"));
        let mut entries: Vec<Entry<'_>> =
            names.iter().zip(&data).map(|(n, d)| Entry::program(n, d.as_bytes())).collect();
        entries.push(Entry::file("ferrum/share/new.txt", b"new"));
        self.release_with(version, url, &archive(&entries));
    }

    fn release_with(&mut self, version: &str, url: &str, payload: &[u8]) {
        let mut sha256 = String::new();
        for byte in Sha256::digest(payload) {
            write!(sha256, "{byte:02x}").unwrap();
        }
        let manifest = format!(
            "schema_version = 1\nversion = \"{version}\"\n[[files]]\nplatform = \"{PLATFORM}\"\n\
             package = \"zip\"\nname = \"f.tar.gz\"\nsize = {}\nsha256 = \"{sha256}\"\n",
            payload.len()
        );
        let signature = self.signer.sign(manifest.as_bytes());
        self.server.file(url, manifest.as_bytes());
        self.server.file(&format!("{url}.minisig"), signature.as_bytes());
        let file =
            format!("https://github.com/Juandiazcar/ferrum/releases/download/v{version}/f.tar.gz");
        self.server.file(&file, payload);
    }

    fn check_as(&self, channel: Channel, when: When, ours: Option<Installation>) -> Outcome {
        let public = self.signer.public();
        let updater = Updater {
            transport: &self.server,
            keys: &[&public],
            state: &self.state(),
            installation: ours,
            version: OLD.parse().unwrap(),
            probe: &|program, _| program.is_file() && self.runs_here,
        };
        updater.check(channel, when, self.now).unwrap_or_else(|error| Outcome::from(&error))
    }

    fn check(&self) -> Outcome {
        self.check_as(Channel::Stable, When::Now, Some(self.installation()))
    }

    fn installed(&self) -> BTreeMap<String, String> {
        let mut files = BTreeMap::new();
        for entry in std::fs::read_dir(self.dir.join("app")).unwrap().map(Result::unwrap) {
            if entry.path().is_file() {
                let text = std::fs::read_to_string(entry.path()).unwrap();
                files.insert(entry.file_name().into_string().unwrap(), text);
            }
        }
        files
    }
}

fn all(version: &str) -> BTreeMap<String, String> {
    let mut files: BTreeMap<_, _> =
        PROGRAMS.map(|name| (exe(name), format!("{name} {version}"))).into();
    files.insert("mine.txt".into(), "mine".into());
    files
}

fn version(text: &str) -> Version {
    text.parse().unwrap()
}

#[test]
fn a_newer_version_is_staged_and_the_next_start_uses_it() {
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    assert_eq!(world.check(), Outcome::Ready(version("0.2.0")));
    assert_eq!(world.installed(), all("old"), "nothing changes while Ferrum runs");
    let find = || Some(world.installation());
    let helper = waiting(&world.state(), find, version(OLD)).unwrap();
    assert_eq!(std::fs::read(helper).unwrap(), b"ferrum-update 0.2.0", "the new version's own");
    let asked = world.server.asked().len();
    assert_eq!(world.check(), Outcome::Ready(version("0.2.0")));
    assert_eq!(world.server.asked().len(), asked + 2, "it is not downloaded twice");
    assert_eq!(apply(&world.state()).unwrap(), Applied::Done);
    assert_eq!(world.installed(), all("0.2.0"), "and what is not Ferrum's stays");
    let app = world.dir.join("app");
    assert_eq!(std::fs::read(app.join("share").join("new.txt")).unwrap(), b"new");
    let previous = world.state().join("update").join("previous").join(exe("ferrum"));
    assert_eq!(std::fs::read(previous).unwrap(), b"ferrum old", "the copy to go back to");
    assert_eq!(waiting(&world.state(), find, version("0.2.0")), None);
    assert_eq!(apply(&world.state()).unwrap(), Applied::Nothing);
}

#[test]
fn one_automatic_check_a_day_also_when_it_fails() {
    let mut world = World::new();
    let due =
        |world: &World| world.check_as(Channel::Stable, When::Due, Some(world.installation()));
    assert_eq!(due(&world), Outcome::Failed(Problem::Network), "no release yet");
    let asked = world.server.asked().len();
    world.now += Duration::from_hours(23);
    assert_eq!(due(&world), Outcome::NotDue);
    assert_eq!(world.server.asked().len(), asked, "no request");
    world.release("0.1.0", LATEST);
    world.now += Duration::from_hours(1);
    assert_eq!(due(&world), Outcome::Current);
}

#[test]
fn there_is_no_way_back_to_an_older_version() {
    let mut world = World::new();
    for old in ["0.0.9", "0.1.0", "0.1.0-rc.1"] {
        world.release(old, LATEST);
        assert_eq!(world.check(), Outcome::Current, "{old}");
    }
    assert_eq!(world.installed(), all("old"));
}

#[test]
fn a_withdrawn_update_is_dropped() {
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    assert_eq!(world.check(), Outcome::Ready(version("0.2.0")));
    world.release("0.1.0", LATEST);
    assert_eq!(world.check(), Outcome::Current);
    assert_eq!(apply(&world.state()).unwrap(), Applied::Nothing);
}

#[test]
fn a_pre_release_is_for_the_beta_channel() {
    let mut world = World::new();
    world.release("0.2.0-rc.1", BETA);
    let beta = |world: &World| world.check_as(Channel::Beta, When::Now, Some(world.installation()));
    assert_eq!(beta(&world), Outcome::Ready(version("0.2.0-rc.1")));
    world.release("0.2.0-rc.1", LATEST); // marked as the latest by mistake
    assert_eq!(world.check(), Outcome::Current);
}

#[test]
fn what_a_package_manager_installed_is_only_told() {
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    let told = world.check_as(Channel::Stable, When::Now, None);
    assert_eq!(told, Outcome::Available(version("0.2.0")));
    assert_eq!(world.server.asked().len(), 2, "the manifest and its signature only");
    let elsewhere = Installation { package: Package::Dmg, root: world.dir.join("app") };
    let told = world.check_as(Channel::Stable, When::Now, Some(elsewhere));
    assert_eq!(told, Outcome::Available(version("0.2.0")), "not writable there, or no file for it");
}

#[test]
fn nothing_unsigned_or_changed_is_staged() {
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    let right = std::mem::replace(&mut world.signer, Signer::new());
    assert_eq!(world.check(), Outcome::Failed(Problem::Untrusted), "another key");
    world.signer = right;
    let file = "https://github.com/Juandiazcar/ferrum/releases/download/v0.2.0/f.tar.gz";
    world.server.file(file, b"something else");
    assert_eq!(world.check(), Outcome::Failed(Problem::Untrusted), "another file");
    world.release_with("0.2.0", LATEST, &archive(&[Entry::file("top/readme", b"x")]));
    assert_eq!(world.check(), Outcome::Failed(Problem::Untrusted), "without the programs");
    assert_eq!(apply(&world.state()).unwrap(), Applied::Nothing);
    assert_eq!(world.installed(), all("old"));
}

/// The state of a repository whose maintainer has not made a key yet: no request at all.
#[test]
fn without_a_key_there_is_no_update_and_no_request() {
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    let updater = Updater {
        transport: &world.server,
        keys: &[],
        state: &world.state(),
        installation: Some(world.installation()),
        version: version(OLD),
        probe: &|_, _| true,
    };
    let result = updater.check(Channel::Stable, When::Now, world.now);
    assert!(matches!(result, Err(UpdateError::NoKey)));
    assert_eq!(world.server.asked(), [""; 0]);
}

#[test]
fn a_version_that_does_not_run_here_is_not_staged() {
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    world.runs_here = false;
    assert_eq!(world.check(), Outcome::Failed(Problem::DoesNotRun));
    assert_eq!(apply(&world.state()).unwrap(), Applied::Nothing);
}

/// Renames that work until `left` runs out; then every one fails, as if the process had been
/// ended there, or only the one that is due.
struct Failing {
    left: Cell<usize>,
    fails: Fails,
}

#[derive(Clone, Copy, PartialEq)]
enum Fails {
    Once,
    ForGood,
}

impl Renames for Failing {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        match self.left.get() {
            0 => {
                if self.fails == Fails::Once {
                    self.left.set(usize::MAX);
                }
                Err(io::ErrorKind::StorageFull.into())
            }
            left => {
                self.left.set(left - 1);
                std::fs::rename(from, to)
            }
        }
    }
}

/// Puts the staged update in place with renames that fail after `left`.
fn apply_failing(world: &World, (left, fails): (usize, Fails)) -> Result<(), UpdateError> {
    let stage = Stage::open(&world.state()).unwrap();
    let ready = stage.ready().unwrap();
    let os = Failing { left: Cell::new(left), fails };
    put_in_place(&stage, &world.installation(), (&ready, &os))
}

/// After any number of replaced files every program is whole, old or new, and the next start
/// finishes the update.
#[test]
fn an_update_stopped_halfway_is_finished_by_the_next_start() {
    let files = PROGRAMS.len() + 1;
    for left in 0..files {
        let mut world = World::new();
        world.release("0.2.0", LATEST);
        assert_eq!(world.check(), Outcome::Ready(version("0.2.0")));
        assert!(apply_failing(&world, (left, Fails::ForGood)).is_err());
        let (old, new) = (all("old"), all("0.2.0"));
        let halfway = world.installed();
        for name in PROGRAMS.map(exe) {
            let text = halfway.get(&name);
            assert!(text == old.get(&name) || text == new.get(&name), "{left}: {name} {text:?}");
        }
        for running in [OLD, "0.2.0"] {
            let find = || Some(world.installation());
            assert!(waiting(&world.state(), find, version(running)).is_some(), "{left}");
        }
        assert_eq!(apply(&world.state()).unwrap(), Applied::Done);
        assert_eq!(world.installed(), new, "{left}: nothing else is left in the folder");
        let previous = world.state().join("update").join("previous").join(exe("ferrum"));
        assert_eq!(std::fs::read(previous).unwrap(), b"ferrum old", "{left}: not the new one");
    }
}

#[test]
fn a_file_that_cannot_be_replaced_takes_the_others_back() {
    for left in 0..=PROGRAMS.len() {
        let mut world = World::new();
        world.release("0.2.0", LATEST);
        assert_eq!(world.check(), Outcome::Ready(version("0.2.0")));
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
    }
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    assert_eq!(world.check(), Outcome::Ready(version("0.2.0")));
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
