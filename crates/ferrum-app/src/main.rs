//! `ferrum` (crate `ferrum-app`): the composition root of the UI binary (`docs/02` §1): the
//! `winit` event loop, the window surface, the daemon connection and the wiring of
//! `ferrum-ui`, `ferrum-render`, `ferrum-config` and `ferrum-platform`.
//!
//! Threads (`docs/02` §5): the main thread runs the event loop, input and painting, and queues
//! the frames to the daemon; the `ipc` thread connects (starting `ferrumd` on demand), makes the
//! blocking reads, decodes frames and forwards them through the `EventLoopProxy`, and does every
//! blocking call the main thread must not make (`docs/05` §5), woken out of its read on demand:
//! writing the frames, `.git/HEAD`, the system font scan, a test script's files; the live memory
//! when it is awake anyway.
//!
//! Options: `--native-titlebar` (`docs/09` §1.1: the platform's titlebar); `--pick-folder`,
//! `--pick-archive`, `--pick-theme`, `--pick-shortcuts`, `--transfer` and `--list-installed`,
//! each with a token that names the request, run a helper instead of the UI (ADR 0025; the UI
//! starts them, `ipc::HelperPicker`). The `FERRUM_*_DIR` variables move the per-user directories
//! (`docs/11` §1).

#![forbid(unsafe_code)]
// No console opens beside the window on Windows. The helpers write to the pipes they are given.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod app;
mod installed;
mod ipc;
mod keys;
mod logging;
#[cfg(target_os = "macos")]
mod menu;
mod paint;
mod pick;
mod script;
mod state;
mod transfer;
mod window;

use std::process::ExitCode;

/// Allocator per ADR 0016: `mimalloc` on macOS, the system allocator elsewhere.
#[cfg(all(target_os = "macos", not(test)))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The unit tests count allocations with `dhat` (it forwards to the system allocator while no
/// profiler runs).
#[cfg(test)]
#[global_allocator]
static GLOBAL: dhat::Alloc = dhat::Alloc;

/// Command-line options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Options {
    /// `--native-titlebar`.
    pub(crate) native_titlebar: bool,
    /// Run as a helper of the UI instead.
    pub(crate) helper: Option<Helper>,
}

/// A helper process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Helper {
    /// `--pick-folder <token>`, `--pick-archive <token>`, `--pick-theme <token>`,
    /// `--pick-shortcuts <token>`.
    Pick(pick::Dialog),
    /// `--transfer <token>`.
    Transfer,
    /// `--list-installed <token>`.
    Installed,
}

/// The helper that the option `--<name>` runs.
fn helper(name: &str) -> Option<Helper> {
    match format!("--{name}").as_str() {
        ipc::PICK_FOLDER_OPTION => Some(Helper::Pick(pick::Dialog::Folders)),
        ipc::PICK_ARCHIVE_OPTION => Some(Helper::Pick(pick::Dialog::Archive)),
        ipc::PICK_THEME_OPTION => Some(Helper::Pick(pick::Dialog::Theme)),
        ipc::PICK_KEYS_OPTION => Some(Helper::Pick(pick::Dialog::Keys)),
        ipc::TRANSFER_OPTION => Some(Helper::Transfer),
        ipc::INSTALLED_OPTION => Some(Helper::Installed),
        _ => None,
    }
}

fn parse_options() -> anyhow::Result<Options> {
    use lexopt::ValueExt as _;
    let mut options = Options::default();
    let mut parser = lexopt::Parser::from_env();
    while let Some(arg) = parser.next()? {
        match arg {
            lexopt::Arg::Long("native-titlebar") => options.native_titlebar = true,
            lexopt::Arg::Long(name) if helper(name).is_some() => {
                options.helper = helper(name);
                let _token: u64 = parser.value()?.parse()?;
            }
            other => return Err(other.unexpected().into()),
        }
    }
    Ok(options)
}

fn main() -> ExitCode {
    let result = parse_options().and_then(|options| match options.helper {
        Some(Helper::Pick(dialog)) => pick::run(dialog),
        Some(Helper::Transfer) => transfer::run(),
        Some(Helper::Installed) => installed::run(),
        None => app::run(options),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // `Display` of the outermost context only: a fixed text, never a path.
            tracing::error!(%error, "ferrum stopped");
            ExitCode::FAILURE
        }
    }
}
