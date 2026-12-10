//! `ferrum` (crate `ferrum-app`): the composition root of the UI binary (`docs/02` §1): the
//! `winit` event loop, the `softbuffer` surface, the daemon connection and the wiring of
//! `ferrum-ui`, `ferrum-render`, `ferrum-config` and `ferrum-platform`.
//!
//! Threads (`docs/02` §5): the main thread runs the event loop, input and painting, and queues
//! the frames to the daemon; the `ipc` thread connects (starting `ferrumd` on demand), makes the
//! blocking reads, decodes frames and forwards them through the `EventLoopProxy`, and does every
//! blocking call the main thread must not make (`docs/05` §5), woken out of its read on demand:
//! writing the frames, `.git/HEAD`, the system font scan, a test script's files; the live memory
//! when it is awake anyway.
//!
//! Options: `--native-titlebar` (`docs/09` §1.1: the platform's titlebar); `--pick-folder
//! <token>` runs the folder-picker helper instead of the UI (ADR 0025, the UI starts it). The
//! `FERRUM_*_DIR` variables move the per-user directories (`docs/11` §1).

#![forbid(unsafe_code)]

mod app;
mod ipc;
mod keys;
mod logging;
mod paint;
mod pick;
mod script;
mod state;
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
    /// `--pick-folder <token>`: run as the folder-picker helper.
    pub(crate) pick_folder: Option<u64>,
}

fn parse_options() -> anyhow::Result<Options> {
    use lexopt::ValueExt as _;
    let mut options = Options::default();
    let mut parser = lexopt::Parser::from_env();
    let pick = ipc::PICK_FOLDER_OPTION.trim_start_matches('-');
    while let Some(arg) = parser.next()? {
        match arg {
            lexopt::Arg::Long("native-titlebar") => options.native_titlebar = true,
            lexopt::Arg::Long(name) if name == pick => {
                options.pick_folder = Some(parser.value()?.parse()?);
            }
            other => return Err(other.unexpected().into()),
        }
    }
    Ok(options)
}

fn main() -> ExitCode {
    let result = parse_options().and_then(|options| match options.pick_folder {
        Some(token) => pick::run(token),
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
