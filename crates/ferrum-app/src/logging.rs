//! The UI's log (`docs/05` §8): `ferrum.log` in the state directory, 1 MB × 3, level `warn`,
//! never the terminal. Nothing logged carries terminal content, keystrokes, paths or
//! environment values (`docs/10` §4): call sites log fixed texts and error kinds.

use std::path::Path;
use std::sync::Mutex;

use ferrum_daemon::logging::RotatingFile;

/// File name of the UI's log.
pub(crate) const LOG_FILE: &str = "ferrum.log";

/// Sends `tracing` events at `warn` and above to the rotating log in `state_dir`.
pub(crate) fn init(state_dir: &Path) {
    let Ok(file) = RotatingFile::open_named(state_dir, LOG_FILE) else { return };
    let subscriber = tracing_subscriber::fmt()
        .with_writer(Mutex::new(file))
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .finish();
    // Only fails if a subscriber is already set, which nothing else does.
    let _set = tracing::subscriber::set_global_default(subscriber);
    std::panic::set_hook(Box::new(|info| {
        let location = info.location().map(|at| format!("{}:{}", at.file(), at.line()));
        tracing::error!(location, "panic in the UI");
    }));
}
