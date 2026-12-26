//! Registration of the PTY crate's readiness sources with the `mio` loop.
//!
//! `ferrum-pty` reports a pollable descriptor on Unix ([`Readiness::Fd`], which only exists
//! there) and a notification on Windows ([`Readiness::Notify`]); this is the one place that turns
//! either into a wake-up of the loop, so the rest of the daemon is the same on every OS
//! (NFR-PORT-01). The same for the timer and the signals of `ferrum-platform`.

use std::io;
use std::time::SystemTime;

use ferrum_platform::end_signal::EndSignals;
use ferrum_platform::wake_timer::WakeTimer;
use ferrum_pty::{ExitWatch, Notify, Readiness};
use mio::{Interest, Registry, Token};

/// Where a source reports: its token and what it waits for (a descriptor only).
#[derive(Debug, Clone, Copy)]
#[cfg_attr(windows, allow(dead_code, reason = "nothing to register there"))]
pub(crate) struct Slot {
    pub(crate) token: Token,
    pub(crate) interest: Interest,
}

/// Registers the source that reports `readiness` at `slot`. A notifying source gets nothing
/// registered: `notify` is given back, for the caller to hand to the source.
///
/// # Errors
/// [`io::ErrorKind::Unsupported`] for a source that can only block ([`Readiness::Blocking`]), or
/// the registry's error.
#[cfg_attr(windows, allow(unused_variables, reason = "nothing to register there"))]
pub(crate) fn register(
    registry: &Registry,
    readiness: Readiness,
    slot: Slot,
    notify: Notify,
) -> io::Result<Option<Notify>> {
    match readiness {
        Readiness::Notify => Ok(Some(notify)),
        #[cfg(unix)]
        Readiness::Fd(fd) => registry
            .register(&mut mio::unix::SourceFd(&fd), slot.token, slot.interest)
            .map(|()| None),
        _ => Err(io::Error::new(io::ErrorKind::Unsupported, "a blocking source cannot be polled")),
    }
}

/// Changes what a registered descriptor waits for (a notifying source needs nothing).
#[cfg_attr(windows, allow(unused_variables, reason = "nothing to register there"))]
pub(crate) fn reregister(registry: &Registry, readiness: Readiness, slot: Slot) {
    #[cfg(unix)]
    if let Readiness::Fd(fd) = readiness
        && let Err(error) =
            registry.reregister(&mut mio::unix::SourceFd(&fd), slot.token, slot.interest)
    {
        tracing::warn!(%error, "a session's descriptor could not be re-registered");
    }
}

/// Removes a source registered with [`register`] (a notifying source needs nothing).
#[cfg_attr(windows, allow(unused_variables, reason = "nothing to register there"))]
pub(crate) fn deregister(registry: &Registry, readiness: Readiness) {
    #[cfg(unix)]
    if let Readiness::Fd(fd) = readiness {
        // The descriptor is still open: it is closed after this, with its reader.
        let _gone = registry.deregister(&mut mio::unix::SourceFd(&fd));
    }
}

/// Registers `timer` at `token`. On Windows nothing is: [`set_timer`] has it waited for.
#[cfg_attr(
    windows,
    allow(unused_variables, clippy::unnecessary_wraps, reason = "nothing to register there")
)]
pub(crate) fn register_timer(
    registry: &Registry,
    timer: &dyn WakeTimer,
    token: Token,
) -> io::Result<()> {
    #[cfg(unix)]
    registry.register(&mut mio::unix::SourceFd(&timer.source()), token, Interest::READABLE)?;
    Ok(())
}

/// Registers `signals` at `token`. There are none on Windows.
#[cfg_attr(
    windows,
    allow(unused_variables, clippy::unnecessary_wraps, reason = "nothing to register there")
)]
pub(crate) fn register_signals(
    registry: &Registry,
    signals: &EndSignals,
    token: Token,
) -> io::Result<()> {
    #[cfg(unix)]
    registry.register(&mut mio::unix::SourceFd(&signals.source()), token, Interest::READABLE)?;
    Ok(())
}

/// Sets `timer` to `at`. On Windows it is waited for on the exit watcher's thread (Q-33: no
/// thread pool), under a key no session has; the watcher's notification ends the poll's wait.
#[cfg_attr(not(windows), allow(unused_variables, reason = "a registered descriptor is enough"))]
pub(crate) fn set_timer(
    timer: &mut dyn WakeTimer,
    exits: &mut dyn ExitWatch,
    at: SystemTime,
) -> io::Result<()> {
    timer.set(at)?;
    #[cfg(windows)]
    exits
        .watch(u64::MAX, ferrum_pty::ExitSource::Handle(timer.source()))
        .map_err(io::Error::other)?;
    Ok(())
}
