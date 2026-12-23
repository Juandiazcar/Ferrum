//! What the thread waits for: one `epoll` set with the connection and the pipes in use.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::Arc;

use rustix::event::epoll::{self, EventFlags};

/// The set; its own descriptor is ready when one of its members is.
pub(super) struct Waiting(Arc<OwnedFd>);

impl Waiting {
    /// A set with `connection`, which stays in it.
    pub(super) fn new(connection: impl AsFd) -> io::Result<Self> {
        let set = epoll::create(epoll::CreateFlags::CLOEXEC)?;
        add(&set, connection, EventFlags::IN)?;
        Ok(Self(Arc::new(set)))
    }

    /// Makes `pipe` not block, and waits for `events` of it until it is dropped.
    pub(super) fn pipe(&self, pipe: OwnedFd, events: EventFlags) -> io::Result<Pipe> {
        rustix::io::ioctl_fionbio(&pipe, true)?;
        // A regular file cannot be waited for (`EPERM`), and never makes a write wait.
        match add(&self.0, &pipe, events) {
            Err(error) if error.kind() != io::ErrorKind::PermissionDenied => return Err(error),
            _ => {}
        }
        Ok(Pipe { file: File::from(pipe), set: Arc::clone(&self.0) })
    }
}

impl AsFd for Waiting {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

fn add(set: &OwnedFd, source: impl AsFd, events: EventFlags) -> io::Result<()> {
    epoll::add(set, source, epoll::EventData::new_u64(0), events)?;
    Ok(())
}

/// Ferrum's end of a pipe, in the set until it is dropped.
pub(super) struct Pipe {
    file: File,
    set: Arc<OwnedFd>,
}

impl Drop for Pipe {
    fn drop(&mut self) {
        // Closing is not enough: while another program has a copy of this end, the set would keep
        // it, always ready. A regular file was never in the set: that error is expected.
        let _removed = epoll::delete(&self.set, &self.file);
    }
}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.file.read(buffer)
    }
}

impl Write for Pipe {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.file.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(test)]
#[path = "waiting_tests.rs"]
mod tests;
