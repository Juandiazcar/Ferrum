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
//! (`docs/11` §1). `--version` prints the version; `--updated` and `--not-updated` come from
//! `ferrum-update`, which a start hands over to when an update is staged (ADR 0030). On
//! macOS a start gives itself `--heap-tried` when it starts over for its heap (ADR 0031).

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

use anyhow::Context as _;

/// Allocator per ADR 0016: `mimalloc` on macOS, the system allocator elsewhere.
#[cfg(all(target_os = "macos", not(test)))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// The unit tests count allocations with `dhat` (it forwards to the system allocator while no
/// profiler runs).
#[cfg(test)]
#[global_allocator]
static GLOBAL: dhat::Alloc = dhat::Alloc;

/// This process has started over for its heap (ADR 0031) and does not do it again. For itself alone:
/// a `ferrum` that comes after it must start over too ([`args_to_pass_on`]).
const HEAP_OPTION: &str = "--heap-tried";

/// Command-line options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Options {
    /// `--native-titlebar`.
    pub(crate) native_titlebar: bool,
    /// Run as a helper of the UI instead.
    pub(crate) helper: Option<Helper>,
    /// `--updated`, `--not-updated`, `--half-updated` or `--update-waits`.
    pub(crate) update: Option<Update>,
    /// `--restarted`.
    pub(crate) is_restarted: bool,
    /// [`HEAP_OPTION`].
    pub(crate) is_heap_tried: bool,
}

/// How the update went that this start comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Update {
    Done,
    Failed,
    /// Files of both versions are in place.
    Halfway,
    /// It waits for a later start: another Ferrum runs or is putting it in place.
    Waits,
    /// Another process is putting it in place and does not end.
    Stuck,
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
    /// `--version`.
    Version,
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
            lexopt::Arg::Long("version") => options.helper = Some(Helper::Version),
            lexopt::Arg::Long("updated") => options.update = Some(Update::Done),
            lexopt::Arg::Long("not-updated") => options.update = Some(Update::Failed),
            lexopt::Arg::Long("half-updated") => options.update = Some(Update::Halfway),
            lexopt::Arg::Long("restarted") => options.is_restarted = true,
            lexopt::Arg::Long("update-waits") => options.update = Some(Update::Waits),
            #[cfg(target_os = "macos")] // no other system starts over for its heap
            lexopt::Arg::Long("heap-tried") => options.is_heap_tried = true,
            lexopt::Arg::Long(name) if helper(name).is_some() => {
                options.helper = helper(name);
                let _token: u64 = parser.value()?.parse()?;
            }
            other => return Err(other.unexpected().into()),
        }
    }
    Ok(options)
}

fn print_version() -> anyhow::Result<()> {
    use std::io::Write as _;
    writeln!(std::io::stdout(), "ferrum {}", env!("CARGO_PKG_VERSION"))
        .context("the version could not be printed")
}

/// The arguments of this start for the `ferrum` that comes after it.
fn args_to_pass_on() -> impl Iterator<Item = std::ffi::OsString> {
    std::env::args_os().skip(1).filter(|arg| arg != HEAP_OPTION)
}

/// When an update is staged for this installation, goes on as the program that puts it in place
/// and starts `ferrum` again; returns when there is none, or that program does not start.
fn hand_over() {
    use ferrum_app::update::{APPLY_OPTION, Installation, Version, waiting};
    let Ok(dirs) = ferrum_platform::Dirs::resolve() else { return }; // `app::run` reports it
    let Some(version) = Version::current() else { return };
    let Some(updater) = waiting(&dirs.state, Installation::find, version) else { return };
    let Some(here) = Installation::find() else { return };
    let mut command = std::process::Command::new(updater);
    command.arg(APPLY_OPTION).arg(&dirs.state).arg(here.program());
    command.args(args_to_pass_on());
    let error = ferrum_platform::launch::become_program(command);
    logging::init(&dirs.state);
    tracing::warn!(kind = ?error.kind(), "the staged update could not be put in place");
}

/// Declares that this `ferrum` runs, so that no other start replaces its files, until the result is
/// dropped. When they were replaced since it started, it starts over as the one in place now.
fn declare_running(state: &std::path::Path, options: &mut Options) -> Option<std::fs::File> {
    use ferrum_app::update::{
        Installation, LOOK_EVERY, Next, RESTARTED_OPTION, Version, running, running_again,
    };
    // Before the wait: Linux no longer knows the path of a program that was replaced.
    let ours = Installation::find().zip(Version::current());
    let declare = if options.is_restarted { running_again } else { running };
    let (file, next) = declare(state, ours.as_ref(), &mut || std::thread::sleep(LOOK_EVERY));
    match (next, ours) {
        (Next::StartOver, Some((here, _))) => {
            let mut command = std::process::Command::new(here.program());
            command.arg(RESTARTED_OPTION).args(args_to_pass_on());
            let error = ferrum_platform::launch::become_program(command);
            tracing::warn!(kind = ?error.kind(), "the version in place could not be started");
        }
        (Next::TellStuck, _) => options.update = Some(Update::Stuck),
        _ => {}
    }
    file
}

fn main() -> ExitCode {
    let result = parse_options().and_then(|options| match options.helper {
        Some(Helper::Pick(dialog)) => pick::run(dialog),
        Some(Helper::Transfer) => transfer::run(),
        Some(Helper::Installed) => installed::run(),
        Some(Helper::Version) => print_version(),
        None => {
            #[cfg(target_os = "macos")]
            {
                ferrum_platform::memory::use_compact_system_heap(
                    HEAP_OPTION,
                    options.is_heap_tried,
                );
                ferrum_platform::restoration::turn_off();
            }
            if options.update.is_none() {
                hand_over();
            }
            app::run(options)
        }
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
