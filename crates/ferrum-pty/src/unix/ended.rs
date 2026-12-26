//! The children this process ended, until each is dead and reaped: one not waited for keeps its
//! entry in the process table as long as the daemon runs.
//!
//! Nobody waits for them where they are ended: a process stuck in the kernel would hold the
//! caller. The [exit watcher](crate::ExitWatch) wakes its owner when one of them dies, watched or
//! not, and reaps them: on Linux it watches the set of [`deaths`], on macOS the signal every
//! death sends the parent.
//!
//! On macOS the terminal's slave stays open here until then, which keeps its number taken. A session
//! leader that dies there waits until its output is read or the master is closed, and only then hangs
//! up the terminal, by its number: if that were free by now, it would hang up the terminal another
//! program just opened, whose output would end before its first byte.

use std::os::fd::OwnedFd;
use std::sync::{Arc, Mutex};

#[cfg(target_os = "linux")]
use rustix::event::epoll;

use super::{SharedProcess, lock};

struct Ended {
    process: SharedProcess,
    /// Keeps the number of its terminal taken.
    #[cfg(target_os = "macos")]
    _slave: Option<Arc<OwnedFd>>,
    /// In the set of [`deaths`] while this is open.
    #[cfg(target_os = "linux")]
    _death: Option<OwnedFd>,
}

static ENDED: Mutex<Vec<Ended>> = Mutex::new(Vec::new());

/// Has `process` reaped once it is dead, and on macOS its terminal kept until then. Called before it is
/// ended, so no death is missed.
pub(super) fn expect(process: &SharedProcess, slave: Option<Arc<OwnedFd>>) {
    #[cfg(target_os = "linux")]
    drop(slave); // the terminal is hung up itself there, not whatever has its number
    let mut ended = lock(&ENDED);
    ended.push(Ended {
        process: Arc::clone(process),
        #[cfg(target_os = "macos")]
        _slave: slave,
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
