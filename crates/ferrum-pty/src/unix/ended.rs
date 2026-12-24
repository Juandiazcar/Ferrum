//! The children this process ended, until each is dead and reaped: one not waited for keeps its
//! entry in the process table as long as the daemon runs.
//!
//! Nobody waits for them where they are ended: a process stuck in the kernel would hold the
//! caller. The [exit watcher](crate::ExitWatch) wakes its owner when one of them dies, watched or
//! not, and reaps them: on Linux it watches the set of [`deaths`], on macOS the signal every
//! death sends the parent.

#[cfg(target_os = "linux")]
use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex};

#[cfg(target_os = "linux")]
use rustix::event::epoll;

use super::{SharedProcess, lock};

struct Ended {
    process: SharedProcess,
    /// In the set of [`deaths`] while this is open.
    #[cfg(target_os = "linux")]
    _death: Option<OwnedFd>,
}

static ENDED: Mutex<Vec<Ended>> = Mutex::new(Vec::new());

/// Has `process` reaped once it is dead. Called before it is ended, so no death is missed.
pub(super) fn expect(process: &SharedProcess) {
    let mut ended = lock(&ENDED);
    ended.push(Ended {
        process: Arc::clone(process),
        #[cfg(target_os = "linux")]
        _death: watch_death(process),
    });
}

/// Reaps those that have died by now.
pub(crate) fn reap() {
    lock(&ENDED).retain(|ended| matches!(lock(&ended.process).child.try_wait(), Ok(None)));
}

/// The set of `pidfd`s that is readable while a dead child waits to be reaped.
#[cfg(target_os = "linux")]
pub(crate) fn deaths() -> rustix::io::Result<&'static OwnedFd> {
    static SET: std::sync::OnceLock<rustix::io::Result<OwnedFd>> = std::sync::OnceLock::new();
    SET.get_or_init(|| epoll::create(epoll::CreateFlags::CLOEXEC)).as_ref().map_err(|errno| *errno)
}

/// Adds the child to the set of [`deaths`]. One that cannot be, without descriptors left, is
/// reaped when another child dies or is ended.
#[cfg(target_os = "linux")]
fn watch_death(process: &SharedProcess) -> Option<OwnedFd> {
    use rustix::process::{Pid, PidfdFlags, pidfd_open};
    let mut process = lock(process);
    // Not reaped, so the process id is still its own.
    let is_there = matches!(process.child.try_wait(), Ok(None));
    let pid =
        i32::try_from(process.child.id()).ok().filter(|_| is_there).and_then(Pid::from_raw)?;
    let death = pidfd_open(pid, PidfdFlags::empty()).ok()?;
    let nothing = epoll::EventData::new_u64(0); // the set only wakes: every child is asked
    epoll::add(deaths().ok()?, &death, nothing, epoll::EventFlags::IN).ok()?;
    Some(death)
}
