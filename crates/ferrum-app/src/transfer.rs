//! The transfer helper (`FR-DATA-002`, `FR-DATA-003`): `ferrum --transfer <token>`, started by
//! the UI's IPC thread as the folder picker is, does one [`TransferJob`] and exits, so packing
//! and unpacking neither stall the window or the daemon's frames nor stay in the UI's memory.
//! The job arrives as TOML on its standard input and the [`TransferOutcome`] leaves the same way.
//!
//! Who owns what (`docs/02` §8): the settings, keybindings and themes are the UI side's, so this
//! process reads and replaces them; the projects and histories are the daemon's, which copies
//! them to, or takes them from, the staging directory `data_dir/.transfer-<id>`
//! (`ferrum_project::transfer`, protocol 1.5). An import swaps both parts all or nothing
//! (`import.rs`); one cut short is ended at the next start or import ([`recover`]).

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::Path;

use anyhow::Context as _;
use ferrum_config::archive::{ArchiveLimits, StagingFs};
use ferrum_config::store::{parse, to_toml_string};
use ferrum_config::{ArchiveError, ConfigError, SETTINGS_FILE, SETTINGS_SCHEMA, Schema, Settings};
use ferrum_platform::Dirs;
use ferrum_platform::private_fs::{create_private_dir, create_private_file};
use ferrum_project::transfer::{TransferFailure, TransferJob, TransferOutcome, staging_dir};

mod concerns;
mod contents;
mod export;
mod import;
mod link;
mod recovery;
#[cfg(test)]
mod tests;

pub(crate) use recovery::{Presence, recover};

/// How a job or an outcome travels: a table with one key, since TOML has no other top level.
const PIPE_SCHEMA: Schema = Schema { name: "transfer", current: 1, migrations: &[] };
/// The one key of that table.
const PIPE_KEY: &str = "body";

/// Directories and files of an archive are created readable by their owner only.
const PRIVATE_FS: StagingFs =
    StagingFs { create_dir: create_private_dir, create_file: create_private_file };

/// What a step of a transfer gives, or why the transfer does not happen.
type Step<T> = Result<T, TransferFailure>;

/// Runs the helper: one job from the standard input, its outcome to the standard output.
///
/// # Errors
/// The job could not be read or the outcome not written; the UI then reports a failure.
pub(crate) fn run() -> anyhow::Result<()> {
    let dirs = Dirs::resolve().context("the per-user directories are unknown")?;
    let mut text = String::new();
    io::stdin().read_to_string(&mut text).context("the job could not be read")?;
    let job = decode_job(&text).context("the job is not valid")?;
    let outcome = encode_outcome(&perform(&dirs, job)).context("the outcome is not valid")?;
    let mut out = io::stdout().lock();
    out.write_all(outcome.as_bytes()).context("the outcome could not be written")?;
    out.flush().context("the outcome could not be written")
}

/// Does `job` with the files of `dirs`.
fn perform(dirs: &Dirs, job: TransferJob) -> TransferOutcome {
    let _present = match recovery::join(&dirs.data) {
        Ok(present) => present,
        Err(error) => return TransferOutcome::Failed(io_failure(&error)),
    };
    let done = match job {
        TransferJob::Export { id, path, parts } => export::export(dirs, id, (&path, &parts)),
        TransferJob::Open { id, path } => import::open(dirs, id, &path),
        TransferJob::Import { id, mode, roots } => import::import(dirs, id, (mode, &roots)),
        TransferJob::Discard { id, path } => {
            if let Some(path) = path {
                let _none = fs::remove_file(recovery::partial(&path, id)); // it may never have begun
            }
            remove_dir(&staging_dir(&dirs.data, id)).map(|()| TransferOutcome::Discarded)
        }
    };
    done.unwrap_or_else(TransferOutcome::Failed)
}

/// `job` for the helper's standard input.
///
/// # Errors
/// [`ConfigError`] when a path is not UTF-8 (the dialogs let none through).
pub(crate) fn encode_job(job: &TransferJob) -> Result<String, ConfigError> {
    to_toml_string(&BTreeMap::from([(PIPE_KEY, job)]), &PIPE_SCHEMA)
}

fn decode_job(text: &str) -> Result<TransferJob, ConfigError> {
    body(parse::<BTreeMap<String, TransferJob>>(text, &PIPE_SCHEMA)?.0)
}

fn encode_outcome(outcome: &TransferOutcome) -> Result<String, ConfigError> {
    to_toml_string(&BTreeMap::from([(PIPE_KEY, outcome)]), &PIPE_SCHEMA)
}

/// The outcome a helper printed.
///
/// # Errors
/// [`ConfigError`] when it is not one.
pub(crate) fn decode_outcome(text: &str) -> Result<TransferOutcome, ConfigError> {
    body(parse::<BTreeMap<String, TransferOutcome>>(text, &PIPE_SCHEMA)?.0)
}

fn body<T>(mut table: BTreeMap<String, T>) -> Result<T, ConfigError> {
    table.remove(PIPE_KEY).ok_or_else(|| ConfigError::Invalid("no body".into()))
}

/// The settings in `dir`; the defaults when they cannot be read.
fn settings_in(dir: &Path) -> Settings {
    let settings = ferrum_config::store::load(&dir.join(SETTINGS_FILE), &SETTINGS_SCHEMA);
    settings.map_or_else(|_| Settings::default(), |loaded| loaded.value)
}

/// The archive limits of the user's settings.
fn limits(dirs: &Dirs) -> ArchiveLimits {
    ArchiveLimits::from_settings(&settings_in(&dirs.config))
}

/// Removes a directory with everything in it, if it is there.
fn remove_dir(dir: &Path) -> Step<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(io_failure(&error)),
        _ => Ok(()),
    }
}

fn io_failure(error: &io::Error) -> TransferFailure {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => TransferFailure::DiskFull,
        _ => TransferFailure::Failed,
    }
}

fn archive_failure(error: &ArchiveError) -> TransferFailure {
    match error {
        ArchiveError::Io { source, .. } | ArchiveError::Write(source) => io_failure(source),
        ArchiveError::TooLarge(_) => TransferFailure::TooLarge,
        ArchiveError::StagingExists(_) => TransferFailure::Failed,
        _ => TransferFailure::BadArchive,
    }
}

fn config_failure(error: &ConfigError) -> TransferFailure {
    match error {
        ConfigError::Io { source, .. } => io_failure(source),
        ConfigError::TooLarge { .. } => TransferFailure::TooLarge,
        ConfigError::TooNew { .. } => TransferFailure::TooNew,
        _ => TransferFailure::BadArchive,
    }
}
