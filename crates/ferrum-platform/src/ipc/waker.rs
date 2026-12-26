//! The UI's read of its daemon connection, woken on demand (`docs/02` §5: the IPC thread blocks
//! reading the daemon; `docs/05` §5: the main thread hands it the blocking work). The read waits
//! for the connection and a [`Waker`] together, so a request is served at once, with no timer
//! (`NFR-PERF-06`):
//!
//! - Unix: `poll(2)` on the socket and one end of a socket pair, the other end gets a byte.
//! - Windows: an overlapped `ReadFile` on the pipe (the client pipe is opened overlapped) and an
//!   auto-reset event, waited for together; a wake cancels the read (`CancelIoEx`).
//!
//! The read also ends for what else the IPC thread serves ([`Until`]): the sources it watches
//! ([`Watch`]: the folder-picker helper of ADR 0025 and the updater of ADR 0030, whose answers it
//! collects ([`crate::child_output`]); on Linux the clipboard's connection, [`crate::clipboard`]) and a
//! deadline (a clipboard transfer's), if there is one. The connection's bytes come first, so a
//! busy source never holds the daemon's frames back. [`wait`] is the same wait while there is no
//! connection.

use std::io;
use std::time::Instant;

#[cfg(windows)]
use super::windows::client as imp;
#[cfg(unix)]
use unix as imp;

/// What [`read_or_wake`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readout {
    /// Bytes read into the buffer; 0 at the end of the connection.
    Bytes(usize),
    /// [`Waker::wake`] was called; nothing was read.
    Woken,
    /// A [`Watch`] is ready or the deadline passed; nothing was read.
    Watched,
}

/// A source [`read_or_wake`] watches besides the connection: a descriptor, ready when it is
/// readable or closed (Unix).
#[cfg(unix)]
pub type Watch<'a> = std::os::fd::BorrowedFd<'a>;

/// A source [`read_or_wake`] watches besides the connection: an event handle (Windows).
#[cfg(windows)]
pub type Watch<'a> = std::os::windows::io::BorrowedHandle<'a>;

/// What ends a wait besides a wake (and the connection's bytes).
#[derive(Debug, Clone, Copy, Default)]
pub struct Until<'a> {
    /// The sources watched.
    pub watches: [Option<Watch<'a>>; 3],
    /// When the wait ends by itself (`None`: never, no timer).
    pub deadline: Option<Instant>,
}

/// Makes the [`read_or_wake`] or [`wait`] of one reader return [`Readout::Woken`]. A wake while no read is
/// in progress is kept for the next one.
#[derive(Debug)]
pub struct Waker(imp::Waker);

impl Waker {
    /// A new waker with no wake pending.
    ///
    /// # Errors
    /// The OS error of creating the socket pair or the events.
    pub fn new() -> io::Result<Self> {
        imp::Waker::new().map(Self)
    }

    /// Wakes the reader, from any thread.
    ///
    /// # Errors
    /// The OS error.
    pub fn wake(&self) -> io::Result<()> {
        self.0.wake()
    }
}

/// Waits until `waker` is woken ([`Readout::Woken`]) or `until` ends the wait
/// ([`Readout::Watched`]).
///
/// # Errors
/// The OS error of the wait.
pub fn wait(waker: &Waker, until: Until<'_>) -> io::Result<Readout> {
    imp::wait(&waker.0, until)
}

/// Reads the connected client socket `stream` (blocking), or returns when `waker` is woken or
/// `until` ends the wait.
///
/// # Errors
/// The OS error of the wait or the read.
#[cfg(unix)]
pub fn read_or_wake(
    stream: std::os::fd::BorrowedFd<'_>,
    (waker, until): (&Waker, Until<'_>),
    buffer: &mut [u8],
) -> io::Result<Readout> {
    unix::read_or_wake(stream, (&waker.0, until), buffer)
}

/// Reads the connected client pipe `pipe`, which must be opened for overlapped I/O (blocking),
/// or returns when `waker` is woken or `until` ends the wait. Only one thread reads with a given
/// `waker`.
///
/// # Errors
/// The OS error of the wait or the read.
#[cfg(windows)]
pub fn read_or_wake(
    pipe: std::os::windows::io::BorrowedHandle<'_>,
    (waker, until): (&Waker, Until<'_>),
    buffer: &mut [u8],
) -> io::Result<Readout> {
    imp::read_or_wake(&pipe, (&waker.0, until), buffer)
}

#[cfg(unix)]
mod unix {
    use std::io::{self, Read as _, Write as _};
    use std::os::fd::{AsFd as _, BorrowedFd};
    use std::os::unix::net::UnixStream;
    use std::time::Instant;

    use rustix::event::{PollFd, PollFlags, Timespec};
    use rustix::io::Errno;

    use super::{Readout, Until};

    /// Bytes taken from the wake socket at once (each wake is one byte).
    const DRAIN_CHUNK: usize = 64;

    /// A socket pair: a wake writes a byte to `signal`, the reader polls `wait`.
    #[derive(Debug)]
    pub(super) struct Waker {
        signal: UnixStream,
        wait: UnixStream,
    }

    impl Waker {
        pub(super) fn new() -> io::Result<Self> {
            let (signal, wait) = UnixStream::pair()?;
            signal.set_nonblocking(true)?;
            wait.set_nonblocking(true)?;
            Ok(Self { signal, wait })
        }

        pub(super) fn wake(&self) -> io::Result<()> {
            match (&self.signal).write(&[1]) {
                // A full socket holds wakes not taken yet: the reader wakes anyway.
                Err(error) if error.kind() != io::ErrorKind::WouldBlock => Err(error),
                _ => Ok(()),
            }
        }

        /// Takes every pending wake.
        fn drain(&self) -> io::Result<()> {
            let mut sink = [0; DRAIN_CHUNK];
            loop {
                match (&self.wait).read(&mut sink) {
                    Ok(0) => return Ok(()),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                    Err(error) if error.kind() != io::ErrorKind::Interrupted => return Err(error),
                    _ => {}
                }
            }
        }
    }

    /// What a wait found ready.
    #[derive(Debug, Clone, Copy)]
    struct Ready {
        stream: bool,
        wake: bool,
        /// A watch, or the deadline.
        until: bool,
    }

    /// Waits once for `stream` (if any), a wake or `until`; nothing is ready after a signal.
    fn poll(stream: Option<BorrowedFd<'_>>, waker: &Waker, until: Until<'_>) -> io::Result<Ready> {
        // Only the sources there are: a descriptor listed twice is reported once on macOS.
        let wake = waker.wait.as_fd();
        let mut sources = [wake; 5];
        let mut count = 0;
        let present = [Some(wake), stream].into_iter().chain(until.watches).flatten();
        for (slot, source) in sources.iter_mut().zip(present) {
            *slot = source;
            count += 1;
        }
        let mut fds = sources.each_ref().map(|fd| PollFd::new(fd, PollFlags::IN));
        let polled = fds.get_mut(..count).unwrap_or_default();
        let left = until.deadline.map(|at| at.saturating_duration_since(Instant::now()));
        let timeout = left.and_then(|left| Timespec::try_from(left).ok());
        match rustix::event::poll(polled, timeout.as_ref()) {
            Err(Errno::INTR) => return Ok(Ready { stream: false, wake: false, until: false }),
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
        let mut ready = polled.iter().map(|fd| !fd.revents().is_empty());
        let is_woken = ready.next().unwrap_or(false);
        let is_read = stream.is_some() && ready.next().unwrap_or(false);
        let is_watched = ready.any(|is_ready| is_ready);
        let is_due = until.deadline.is_some_and(|at| at <= Instant::now());
        Ok(Ready { stream: is_read, wake: is_woken, until: is_watched || is_due })
    }

    pub(super) fn wait(waker: &Waker, until: Until<'_>) -> io::Result<Readout> {
        loop {
            let ready = poll(None, waker, until)?;
            if ready.wake {
                waker.drain()?;
                return Ok(Readout::Woken);
            }
            if ready.until {
                return Ok(Readout::Watched);
            }
        }
    }

    pub(super) fn read_or_wake(
        stream: BorrowedFd<'_>,
        (waker, until): (&Waker, Until<'_>),
        buffer: &mut [u8],
    ) -> io::Result<Readout> {
        loop {
            let ready = poll(Some(stream), waker, until)?;
            if ready.wake {
                waker.drain()?;
                return Ok(Readout::Woken);
            }
            if ready.stream {
                match rustix::io::read(stream, &mut *buffer) {
                    Err(Errno::INTR) => continue,
                    result => return Ok(Readout::Bytes(result?)),
                }
            }
            if ready.until {
                return Ok(Readout::Watched);
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write as _;
    use std::os::fd::AsFd as _;
    use std::os::unix::net::UnixStream;

    use super::*;

    #[test]
    fn a_wake_before_the_read_is_kept_and_taken_once() {
        let (ours, mut peer) = UnixStream::pair().unwrap();
        let waker = Waker::new().unwrap();
        waker.wake().unwrap();
        waker.wake().unwrap();
        let mut buffer = [0; 8];
        let first = read_or_wake(ours.as_fd(), (&waker, Until::default()), &mut buffer).unwrap();
        assert_eq!(first, Readout::Woken);
        peer.write_all(b"hi").unwrap();
        let second = read_or_wake(ours.as_fd(), (&waker, Until::default()), &mut buffer).unwrap();
        assert_eq!(second, Readout::Bytes(2), "both wakes were taken by the first read");
        drop(peer);
        let end = read_or_wake(ours.as_fd(), (&waker, Until::default()), &mut buffer).unwrap();
        assert_eq!(end, Readout::Bytes(0), "end of the connection");
    }

    #[test]
    fn a_blocked_read_returns_when_woken_from_another_thread() {
        let (ours, _peer) = UnixStream::pair().unwrap();
        let waker = std::sync::Arc::new(Waker::new().unwrap());
        let reader = std::sync::Arc::clone(&waker);
        let thread = std::thread::spawn(move || {
            read_or_wake(ours.as_fd(), (&reader, Until::default()), &mut [0; 8]).unwrap()
        });
        waker.wake().unwrap();
        assert_eq!(thread.join().unwrap(), Readout::Woken);
    }

    #[test]
    fn a_watched_pipe_ends_the_read_when_it_closes() {
        let (ours, _peer) = UnixStream::pair().unwrap();
        let (watched, writer) = UnixStream::pair().unwrap();
        let waker = Waker::new().unwrap();
        drop(writer); // the child exited: its pipe reads end of file
        let until = Until { watches: [None, None, Some(watched.as_fd())], deadline: None };
        let read = read_or_wake(ours.as_fd(), (&waker, until), &mut [0; 8]);
        assert_eq!(read.unwrap(), Readout::Watched);
        assert_eq!(wait(&waker, until).unwrap(), Readout::Watched, "without a connection too");
    }

    /// A source that is always ready does not hold back the daemon's bytes.
    #[test]
    fn the_connection_comes_before_a_watch_that_is_ready() {
        let (ours, mut peer) = UnixStream::pair().unwrap();
        let (watched, writer) = UnixStream::pair().unwrap();
        drop(writer);
        peer.write_all(b"frame").unwrap();
        let waker = Waker::new().unwrap();
        let until = Until { watches: [Some(watched.as_fd()), None, None], deadline: None };
        let read = read_or_wake(ours.as_fd(), (&waker, until), &mut [0; 8]);
        assert_eq!(read.unwrap(), Readout::Bytes(5));
    }
}

#[cfg(test)]
mod wait_tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_wait_ends_at_its_deadline_and_a_kept_wake_ends_the_next_one() {
        let waker = Waker::new().unwrap();
        for _ in 0..20 {
            let deadline = Instant::now() + Duration::from_millis(5);
            let until = Until { deadline: Some(deadline), ..Until::default() };
            assert_eq!(wait(&waker, until).unwrap(), Readout::Watched);
            assert!(Instant::now() >= deadline, "not before it");
        }
        waker.wake().unwrap();
        assert_eq!(wait(&waker, Until::default()).unwrap(), Readout::Woken);
    }
}
