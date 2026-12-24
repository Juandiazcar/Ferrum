//! `ferrum-update` (crate `ferrum-app`): the updater (`FR-DIST-002`, ADR 0030), started by
//! `ferrum` and gone when it is done, so its HTTPS code costs `ferrum` neither size nor memory.
//!
//! - `--check <token> <channel> <when> <state directory>` looks for an update, stages it and
//!   prints what it found (`ferrum_app::update::Outcome`).
//! - `--apply <state directory> <program> [arguments...]` puts the staged update in place, then
//!   goes on as `program`.

#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")] // no console window flashes up

mod https;

use std::ffi::OsString;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Context as _;
use ferrum_app::update::{
    APPLY_OPTION, Applied, CHECK_OPTION, Installation, NOT_UPDATED_OPTION, Outcome,
    UPDATE_WAITS_OPTION, UPDATED_OPTION, UpdateError, Updater, VERSION_OPTION, Version, When,
    apply, keys,
};
use ferrum_config::Channel;

/// How long the new version has to say its version. Reason: macOS and virus scanners look at a
/// program before its first run, which takes seconds.
const PROBE_TIME: Duration = Duration::from_secs(60);
/// How often the end of that program is looked for.
const PROBE_EVERY: Duration = Duration::from_millis(20);
/// Most bytes of its answer.
const PROBE_BYTES: u64 = 256;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let result = match args.next() {
        Some(option) if option == CHECK_OPTION => check(args),
        Some(option) if option == APPLY_OPTION => apply_and_start(args),
        _ => Err(anyhow::anyhow!("no such option")),
    };
    if result.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn check(mut args: impl Iterator<Item = OsString>) -> anyhow::Result<()> {
    let _token = args.next().context("no token")?;
    let channel = args.next().context("no channel")?;
    let when = args.next().context("no occasion")?;
    let state = PathBuf::from(args.next().context("no state directory")?);
    let channel = if channel == "beta" { Channel::Beta } else { Channel::Stable };
    let when = if when == "now" { When::Now } else { When::Due };
    let outcome = look(&state, channel, when).unwrap_or_else(|error| Outcome::from(&error));
    let mut out = std::io::stdout().lock();
    write!(out, "{outcome}").context("the outcome could not be printed")?;
    out.flush().context("the outcome could not be printed")
}

fn look(state: &Path, channel: Channel, when: When) -> Result<Outcome, UpdateError> {
    let version = Version::current().ok_or(UpdateError::Manifest)?;
    let transport = https::Https::new(version);
    let updater = Updater {
        transport: &transport,
        keys: &keys(),
        state,
        installation: Installation::find(),
        version,
        probe: &says_its_version,
    };
    updater.check(channel, when, SystemTime::now())
}

/// Whether `program` runs on this computer and says that it is `version`.
fn says_its_version(program: &Path, version: Version) -> bool {
    let mut command = Command::new(program);
    command.arg(VERSION_OPTION).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else { return false };
    let is_done = ends_well(&mut child);
    let mut text = String::new();
    let read = child.stdout.take().map(|out| out.take(PROBE_BYTES).read_to_string(&mut text));
    is_done && matches!(read, Some(Ok(_))) && text.trim() == format!("ferrum {version}")
}

/// Waits for `child`, and ends it when it takes too long.
fn ends_well(child: &mut Child) -> bool {
    let end = Instant::now() + PROBE_TIME;
    while Instant::now() < end {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => std::thread::sleep(PROBE_EVERY),
            Err(_) => break,
        }
    }
    let _killed = child.kill();
    let _reaped = child.wait();
    false
}

fn apply_and_start(mut args: impl Iterator<Item = OsString>) -> anyhow::Result<()> {
    let state = PathBuf::from(args.next().context("no state directory")?);
    let program = PathBuf::from(args.next().context("no program")?);
    // Whatever happens, Ferrum starts; the option also tells it not to come back here.
    let option = match apply(&state) {
        Ok(Applied::Done) => UPDATED_OPTION,
        Ok(Applied::Nothing | Applied::Waits) => UPDATE_WAITS_OPTION,
        Err(_) => NOT_UPDATED_OPTION,
    };
    let mut command = Command::new(program);
    command.arg(option).args(args);
    Err(ferrum_platform::launch::become_program(command)).context("ferrum did not start")
}
