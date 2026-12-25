//! Opening a terminal, within a limit of time.
//!
//! macOS does this wrong in two ways while terminals of any program are being closed: the open of
//! `/dev/ptmx` fails with an error of its own (-6), or the grant (`TIOCPTYGRANT`) asks to be
//! restarted each time, so that the call never returns and no signal ends it. The next terminal is
//! fine in both cases. The caller serves every session, so the grant runs on a thread of its own;
//! past a limit its descriptor becomes `/dev/null`, for which the call fails and the thread ends.
//! The caller then tries another terminal ([`on_new_terminal`](super::start::on_new_terminal)).

use std::os::fd::OwnedFd;

use super::processes::Tty;
use super::start::Fault;
use super::{io_error, winsize};
use crate::PtySize;

#[cfg(test)]
thread_local! {
    /// Test hook: how many of the next terminals of this thread cannot be taken by a program.
    pub(super) static DEAD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Opens a terminal: an owned master, the parent's slave descriptor and the terminal's identity.
/// All are close-on-exec.
pub(super) fn open_terminal(size: PtySize) -> Result<(OwnedFd, OwnedFd, Tty), Fault> {
    let open = |error| Fault::Terminal(io_error("open the pseudo terminal")(error));
    let (master, slave) = pair(size).map_err(open)?;
    #[cfg(test)]
    let slave = match DEAD.get().checked_sub(1) {
        Some(left) => {
            DEAD.set(left);
            open_device("/dev/null").map_err(open)? // no child can take it as its terminal
        }
        None => slave,
    };
    let tty = Tty::new(&slave).map_err(open)?;
    Ok((master, slave, tty))
}

fn open_device(path: impl rustix::path::Arg) -> std::io::Result<OwnedFd> {
    use rustix::fs::{Mode, OFlags};
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
    Ok(rustix::fs::open(path, flags, Mode::empty())?)
}

#[cfg(target_os = "linux")]
fn pair(size: PtySize) -> std::io::Result<(OwnedFd, OwnedFd)> {
    let size = winsize(size);
    let size = portable_pty::PtySize {
        rows: size.ws_row,
        cols: size.ws_col,
        pixel_width: size.ws_xpixel,
        pixel_height: size.ws_ypixel,
    };
    let pair = portable_pty::native_pty_system()
        .openpty(size)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let master = super::sys::duplicate_master(pair.master.as_ref())?;
    let path = pair.master.tty_name();
    let path = path.ok_or_else(|| std::io::Error::other("the terminal has no name"))?;
    // `portable-pty`'s own descriptors close here; this process keeps its duplicates.
    Ok((master, open_device(path)?))
}

#[cfg(target_os = "macos")]
use guarded::pair;

#[cfg(target_os = "macos")]
mod guarded {
    use std::io;
    use std::os::fd::OwnedFd;
    use std::sync::Arc;
    use std::sync::mpsc::sync_channel;
    use std::time::Duration;

    use super::{PtySize, open_device, winsize};

    /// How long a grant may take, which is microseconds when it works.
    const LIMIT: Duration = Duration::from_millis(250);
    /// The smallest stack of `docs/03` §3 rule 9: the thread makes one system call.
    const STACK_BYTES: usize = 256 * 1_024;

    type Grant = fn(&OwnedFd) -> rustix::io::Result<()>;

    pub(super) fn pair(size: PtySize) -> io::Result<(OwnedFd, OwnedFd)> {
        pair_with(size, |master| rustix::pty::grantpt(master))
    }

    /// What `openpty` does, with the limit on the grant.
    fn pair_with(size: PtySize, grant: Grant) -> io::Result<(OwnedFd, OwnedFd)> {
        let master = granted(open_device("/dev/ptmx")?, grant)?;
        rustix::pty::unlockpt(&master)?;
        let slave = open_device(rustix::pty::ptsname(&master, Vec::new())?)?;
        rustix::termios::tcsetwinsize(&slave, winsize(size))?;
        Ok((master, slave))
    }

    fn granted(master: OwnedFd, grant: Grant) -> io::Result<OwnedFd> {
        let master = Arc::new(master);
        let (done, result) = sync_channel(1);
        let shared = Arc::clone(&master);
        let thread = std::thread::Builder::new().name("pty-grant".into()).stack_size(STACK_BYTES);
        let _ends_by_itself = thread.spawn(move || {
            let result = grant(&shared);
            drop(shared); // first: the caller takes the descriptor back
            let _late = done.send(result); // nobody waits any more past the limit
        })?;
        let Ok(result) = result.recv_timeout(LIMIT) else {
            // The number stays taken until the thread lets go of it, so it is never another file.
            super::super::sys::make_null(&master)?;
            return Err(io::ErrorKind::TimedOut.into());
        };
        result?;
        Arc::into_inner(master).ok_or_else(|| io::ErrorKind::Other.into())
    }

    #[cfg(test)]
    mod tests {
        use std::num::NonZeroU16;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Mutex, PoisonError};
        use std::time::Instant;

        use super::super::super::io_error;
        use super::super::super::start::{Fault, on_new_terminal};
        use super::*;

        const SIZE: PtySize =
            PtySize { cols: NonZeroU16::MIN, rows: NonZeroU16::MIN, cell: (0, 0) };
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static ENDED: AtomicUsize = AtomicUsize::new(0);
        /// The tests count calls and descriptors of the whole process.
        static ALONE: Mutex<()> = Mutex::new(());

        /// Repeats itself as the system's does, for as long as the descriptor is a terminal.
        fn never(master: &OwnedFd) -> rustix::io::Result<()> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            while rustix::pty::unlockpt(master).is_ok() {
                std::thread::yield_now();
            }
            ENDED.fetch_add(1, Ordering::SeqCst);
            Err(rustix::io::Errno::NOTTY)
        }

        fn descriptors() -> usize {
            std::fs::read_dir("/dev/fd").unwrap().count()
        }

        #[test]
        fn a_grant_that_never_returns_ends_at_the_limit_and_leaves_nothing() {
            let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
            let (before, start) = (descriptors(), Instant::now());
            CALLS.store(0, Ordering::SeqCst);
            ENDED.store(0, Ordering::SeqCst);
            assert_eq!(pair_with(SIZE, never).unwrap_err().kind(), io::ErrorKind::TimedOut);
            assert_eq!(CALLS.load(Ordering::SeqCst), 1);
            while ENDED.load(Ordering::SeqCst) < 1 || descriptors() > before {
                assert!(
                    start.elapsed() < Duration::from_secs(30),
                    "a thread or a descriptor is left"
                );
                std::thread::yield_now();
            }
        }

        #[test]
        fn a_terminal_opens_after_one_whose_grant_never_returned() {
            let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
            CALLS.store(0, Ordering::SeqCst);
            let once: Grant = |master| match CALLS.load(Ordering::SeqCst) {
                0 => never(master),
                _ => rustix::pty::grantpt(master),
            };
            let open =
                || pair_with(SIZE, once).map_err(|error| Fault::Terminal(io_error("")(error)));
            let (master, slave) = on_new_terminal(open).unwrap();
            assert_eq!(rustix::io::write(&slave, b"x").unwrap(), 1);
            assert_eq!(rustix::io::read(&master, &mut [0; 8]).unwrap(), 1);
        }
    }
}
