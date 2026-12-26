//! `ferrum-update` (crate `ferrum-app`): the updater (`FR-DIST-002`, ADR 0030), started by
//! `ferrum` and gone when it is done, so its HTTPS code costs `ferrum` neither size nor memory.
//!
//! - `--check <token> <channel> <state directory>` looks for an update, stages it and prints
//!   what it found (`ferrum_app::update::Answer`).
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
    APPLY_OPTION, Answer, Applied, CHECK_OPTION, HALF_UPDATED_OPTION, Installation,
    NOT_UPDATED_OPTION, Outcome, UPDATE_WAITS_OPTION, UPDATED_OPTION, UpdateError, Updater,
    VERSION_OPTION, Version, apply, keys, next_check,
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
    let state = PathBuf::from(args.next().context("no state directory")?);
    let channel = if channel == "beta" { Channel::Beta } else { Channel::Stable };
    let now = SystemTime::now();
    let answer = look(&state, channel, now).unwrap_or_else(|error| Answer {
        outcome: Outcome::from(&error),
        next: next_check(&state, now),
    });
    let mut out = std::io::stdout().lock();
    write!(out, "{answer}").context("the outcome could not be printed")?;
    out.flush().context("the outcome could not be printed")
}

fn look(state: &Path, channel: Channel, now: SystemTime) -> Result<Answer, UpdateError> {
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
    updater.check(channel, now)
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
    let mut command = Command::new(program);
    command.arg(option_after(&apply(&state))).args(args);
    Err(ferrum_platform::launch::become_program(command)).context("ferrum did not start")
}

/// The option `ferrum` starts with after `applied`.
fn option_after(applied: &Result<Applied, UpdateError>) -> &'static str {
    match applied {
        Ok(Applied::Done) => UPDATED_OPTION,
        Ok(Applied::Nothing | Applied::Waits) => UPDATE_WAITS_OPTION,
        Err(UpdateError::Halfway) => HALF_UPDATED_OPTION,
        Err(_) => NOT_UPDATED_OPTION,
    }
}

#[cfg(test)]
mod tests {
    use ferrum_testkit::temp::TempDir;

    use super::*;

    /// A program that prints `text` and ends with `status`.
    fn program(dir: &TempDir, (text, status): (&str, u8)) -> PathBuf {
        let (name, script) = if cfg!(windows) {
            ("ferrum.cmd", format!("@echo {text}\r\n@exit /b {status}\r\n"))
        } else {
            ("ferrum", format!("#!/bin/sh\necho {text}\nexit {status}\n"))
        };
        let path = dir.join(name);
        std::fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    #[test]
    fn a_start_learns_how_the_update_went() {
        assert_eq!(option_after(&Ok(Applied::Waits)), UPDATE_WAITS_OPTION);
        assert_eq!(option_after(&Err(UpdateError::Halfway)), HALF_UPDATED_OPTION);
        assert_eq!(option_after(&Err(UpdateError::InUse)), NOT_UPDATED_OPTION);
    }

    #[test]
    fn a_new_version_must_run_and_say_its_version() {
        let version = "1.2.3".parse().unwrap();
        for (answer, expected) in [
            (("ferrum 1.2.3", 0), true),
            (("ferrum 1.2.4", 0), false),
            (("ferrum 1.2.3-rc.1", 0), false),
            (("other 1.2.3", 0), false),
            (("ferrum 1.2.3", 1), false),
        ] {
            let dir = TempDir::new("probe").unwrap();
            assert_eq!(says_its_version(&program(&dir, answer), version), expected, "{answer:?}");
        }
        let dir = TempDir::new("probe").unwrap();
        assert!(!says_its_version(&dir.join("missing"), version));
    }
}
