//! Checks and updates from end to end: a release signed by a key of the test, on a server that is
//! a table, against an installation in a temporary folder.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ferrum_config::Channel;
use ferrum_testkit::temp::TempDir;
use sha2::{Digest as _, Sha256};

use super::fakes::{Entry, Server, Signer, archive};
use super::stage::Stage;
use super::*;

mod apply;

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

    /// A check of a day of its own: the one before was a day ago.
    fn check_as(&mut self, channel: Channel, ours: Option<Installation>) -> Outcome {
        self.now += CHECK_EVERY;
        self.ask(channel, ours).outcome
    }

    /// A check now.
    fn ask(&self, channel: Channel, ours: Option<Installation>) -> Answer {
        let public = self.signer.public();
        let updater = Updater {
            transport: &self.server,
            keys: &[&public],
            state: &self.state(),
            installation: ours,
            version: OLD.parse().unwrap(),
            probe: &|program, _| program.is_file() && self.runs_here,
        };
        updater.check(channel, self.now).unwrap()
    }

    fn check(&mut self) -> Outcome {
        self.check_as(Channel::Stable, Some(self.installation()))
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
    let ours = world.installation();
    let find = || Some(ours.clone());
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
fn one_check_a_day_also_when_it_fails_and_the_last_answer_in_between() {
    let mut world = World::new();
    let due = |world: &World| world.ask(Channel::Stable, Some(world.installation()));
    let next = world.now + CHECK_EVERY;
    let failed = Answer { outcome: Outcome::Failed(Problem::Answer), next };
    world.server.file(LATEST, b"");
    assert_eq!(due(&world), failed, "it has no signature");
    world.release("0.2.0", LATEST);
    let asked = world.server.asked().len();
    world.now += Duration::from_hours(23);
    assert_eq!(due(&world), failed);
    assert_eq!(world.server.asked().len(), asked, "no request");
    world.now += Duration::from_hours(1);
    let ready = Answer { outcome: Outcome::Ready(version("0.2.0")), next: next + CHECK_EVERY };
    assert_eq!(due(&world), ready);
    let asked = world.server.asked().len();
    assert_eq!(due(&world), ready);
    Stage::open(&world.state()).unwrap().clear().unwrap();
    assert_eq!(due(&world).outcome, Outcome::Failed(Problem::NotPlaced), "dropped since");
    world.now -= Duration::from_mins(1);
    assert!(due(&world).next > world.now + CHECK_EVERY, "the clock went back");
    assert_eq!(world.server.asked().len(), asked, "no request");
}

/// GitHub has no page then, on either channel.
#[test]
fn without_a_release_there_is_nothing_newer() {
    let mut world = World::new();
    let ours = Some(world.installation());
    for channel in [Channel::Stable, Channel::Beta] {
        assert_eq!(world.check_as(channel, ours.clone()), Outcome::Current, "{channel:?}");
    }
    world.release("0.2.0", LATEST);
    assert_eq!(world.check(), Outcome::Ready(version("0.2.0")));
    world.server = Server::default();
    assert_eq!(world.check(), Outcome::Current);
    assert_eq!(Stage::open(&world.state()).unwrap().ready(), None, "it was withdrawn");
}

/// GitHub redirects to the release first: there is one, so this is not the newest version.
#[test]
fn a_release_without_its_files_is_an_error_of_the_page() {
    let mut world = World::new();
    let file = "https://github.com/Juandiazcar/ferrum/releases/download/v0.2.0/update.toml";
    world.server.redirect(LATEST, file);
    assert_eq!(world.check(), Outcome::Failed(Problem::Answer), "no manifest");
    world.server = Server::default();
    world.server.file(LATEST, b"");
    assert_eq!(world.check(), Outcome::Failed(Problem::Answer), "no signature");
}

#[test]
fn the_last_answer_is_of_the_channel_that_is_asked() {
    let mut world = World::new();
    world.release("0.1.0", LATEST);
    world.release("0.2.0-rc.1", BETA);
    assert_eq!(world.check(), Outcome::Current);
    let asked = world.server.asked().len();
    let ask = |world: &World, channel| world.ask(channel, Some(world.installation())).outcome;
    assert_eq!(ask(&world, Channel::Beta), Outcome::OtherChannel, "it was not looked at");
    assert_eq!(ask(&world, Channel::Stable), Outcome::Current);
    assert_eq!(world.server.asked().len(), asked, "no request");
}

#[test]
fn a_check_that_was_stopped_is_told_as_such() {
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let public = world.signer.public();
        let updater = Updater {
            transport: &world.server,
            keys: &[&public],
            state: &world.state(),
            installation: Some(world.installation()),
            version: version(OLD),
            probe: &|_, _| std::panic::resume_unwind(Box::new(())),
        };
        updater.check(Channel::Stable, world.now)
    }));
    assert!(result.is_err());
    let answer = world.ask(Channel::Stable, Some(world.installation()));
    assert_eq!(answer.outcome, Outcome::Failed(Problem::Interrupted));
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
    let ours = world.installation();
    assert_eq!(world.check_as(Channel::Beta, Some(ours)), Outcome::Ready(version("0.2.0-rc.1")));
    world.release("0.2.0-rc.1", LATEST); // marked as the latest by mistake
    assert_eq!(world.check(), Outcome::Current);
}

#[test]
fn what_a_package_manager_installed_is_only_told() {
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    let told = world.check_as(Channel::Stable, None);
    assert_eq!(told, Outcome::Available(version("0.2.0")));
    assert_eq!(world.server.asked().len(), 2, "the manifest and its signature only");
    let elsewhere = Installation { package: Package::Dmg, root: world.dir.join("app") };
    let told = world.check_as(Channel::Stable, Some(elsewhere));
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
    assert_eq!(world.check(), Outcome::Failed(Problem::Unusable), "without the programs");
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
    let result = updater.check(Channel::Stable, world.now);
    assert!(matches!(result, Err(UpdateError::NoKey)));
    assert_eq!(world.server.asked(), [""; 0]);
}

/// Signed and right in every way but its size.
#[test]
fn a_manifest_that_is_too_large_is_refused() {
    for (padding, expected) in
        [(1_024, Outcome::Current), (65 * 1_024, Outcome::Failed(Problem::Untrusted))]
    {
        let mut world = World::new();
        let manifest =
            format!("schema_version = 1\nversion = \"0.1.0\"\n#{}\n", " ".repeat(padding));
        let signature = world.signer.sign(manifest.as_bytes());
        world.server.file(LATEST, manifest.as_bytes());
        world.server.file(&format!("{LATEST}.minisig"), signature.as_bytes());
        assert_eq!(world.check(), expected, "{padding}");
    }
}

#[test]
fn a_version_that_does_not_run_here_is_not_staged() {
    let mut world = World::new();
    world.release("0.2.0", LATEST);
    world.runs_here = false;
    assert_eq!(world.check(), Outcome::Failed(Problem::DoesNotRun));
    assert_eq!(apply(&world.state()).unwrap(), Applied::Nothing);
}
