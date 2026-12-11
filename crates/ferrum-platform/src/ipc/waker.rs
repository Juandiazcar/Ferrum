//! The UI's read of its daemon connection, woken on demand (`docs/02` §5: the IPC thread blocks
//! reading the daemon; `docs/05` §5: the main thread hands it the blocking work). The read waits
//! for the connection and a [`Waker`] together, so a request is served at once, with no timer
//! (`NFR-PERF-06`):
//!
//! - Unix: `poll(2)` on the socket and one end of a socket pair, the other end gets a byte.
//! - Windows: an overlapped `ReadFile` on the pipe (the client pipe is opened overlapped) and an
//!   auto-reset event, waited for together; a wake cancels the read (`CancelIoEx`).
//!
//! The read can also watch one more source ([`Watch`]): a child process the IPC thread waits for
//! (WP-09: the folder-picker helper of ADR 0025, whose answer it collects). Unix watches the
//! child's output pipe (readable or closed), Windows the event of the overlapped read of that
//! output ([`crate::child_output`]).

use std::io;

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
    /// The [`Watch`] is ready; nothing was read.
    Watched,
}

/// A source [`read_or_wake`] watches besides the connection: the output pipe of a child (Unix).
#[cfg(unix)]
pub type Watch<'a> = std::os::fd::BorrowedFd<'a>;

/// A source [`read_or_wake`] watches besides the connection: an event handle (Windows).
#[cfg(windows)]
pub type Watch<'a> = std::os::windows::io::BorrowedHandle<'a>;

/// Makes the [`read_or_wake`] of one reader return [`Readout::Woken`]. A wake while no read is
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

/// Reads the connected client socket `stream` (blocking), or returns when `waker` is woken or
/// `watch` is ready.
///
/// # Errors
/// The OS error of the wait or the read.
#[cfg(unix)]
pub fn read_or_wake(
    stream: std::os::fd::BorrowedFd<'_>,
    (waker, watch): (&Waker, Option<Watch<'_>>),
    buffer: &mut [u8],
) -> io::Result<Readout> {
    unix::read_or_wake(stream, (&waker.0, watch), buffer)
}

/// Reads the connected client pipe `pipe`, which must be opened for overlapped I/O (blocking),
/// or returns when `waker` is woken or `watch` is signaled. Only one thread reads with a given
/// `waker`.
///
/// # Errors
/// The OS error of the wait or the read.
#[cfg(windows)]
pub fn read_or_wake(
    pipe: std::os::windows::io::BorrowedHandle<'_>,
    (waker, watch): (&Waker, Option<Watch<'_>>),
    buffer: &mut [u8],
) -> io::Result<Readout> {
    imp::read_or_wake(&pipe, (&waker.0, watch), buffer)
}

#[cfg(unix)]
mod unix {
    use std::io::{self, Read as _, Write as _};
    use std::os::fd::BorrowedFd;
    use std::os::unix::net::UnixStream;

    use rustix::event::{PollFd, PollFlags};
    use rustix::io::Errno;

    use super::Readout;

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

    pub(super) fn read_or_wake(
        stream: BorrowedFd<'_>,
        (waker, watch): (&Waker, Option<BorrowedFd<'_>>),
        buffer: &mut [u8],
    ) -> io::Result<Readout> {
        loop {
            // Without a watch the connection is polled in its place (no third descriptor).
            let watched = watch.unwrap_or(stream);
            let mut fds = [
                PollFd::new(&stream, PollFlags::IN),
                PollFd::new(&waker.wait, PollFlags::IN),
                PollFd::new(&watched, PollFlags::IN),
            ];
            let count = if watch.is_some() { fds.len() } else { fds.len() - 1 };
            match rustix::event::poll(fds.get_mut(..count).unwrap_or_default(), None) {
                Err(Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
                Ok(_) => {}
            }
            let [socket, wake, child] = fds.map(|fd| fd.revents());
            if !wake.is_empty() {
                waker.drain()?;
                return Ok(Readout::Woken);
            }
            if watch.is_some() && !child.is_empty() {
                return Ok(Readout::Watched);
            }
            if socket.is_empty() {
                continue;
            }
            match rustix::io::read(stream, &mut *buffer) {
                Err(Errno::INTR) => {}
                result => return Ok(Readout::Bytes(result?)),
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
        let first = read_or_wake(ours.as_fd(), (&waker, None), &mut buffer).unwrap();
        assert_eq!(first, Readout::Woken);
        peer.write_all(b"hi").unwrap();
        let second = read_or_wake(ours.as_fd(), (&waker, None), &mut buffer).unwrap();
        assert_eq!(second, Readout::Bytes(2), "both wakes were taken by the first read");
        drop(peer);
        let end = read_or_wake(ours.as_fd(), (&waker, None), &mut buffer).unwrap();
        assert_eq!(end, Readout::Bytes(0), "end of the connection");
    }

    #[test]
    fn a_blocked_read_returns_when_woken_from_another_thread() {
        let (ours, _peer) = UnixStream::pair().unwrap();
        let waker = std::sync::Arc::new(Waker::new().unwrap());
        let reader = std::sync::Arc::clone(&waker);
        let thread = std::thread::spawn(move || {
            read_or_wake(ours.as_fd(), (&reader, None), &mut [0; 8]).unwrap()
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
        let read = read_or_wake(ours.as_fd(), (&waker, Some(watched.as_fd())), &mut [0; 8]);
        assert_eq!(read.unwrap(), Readout::Watched);
    }
}
