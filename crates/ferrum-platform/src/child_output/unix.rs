//! Unix: the stdout pipe, non-blocking.

use std::io::{self, Read as _};
use std::os::fd::AsFd as _;
use std::process::{Child, ChildStdout, Command, Stdio};

use super::{Drained, with_stdout};
use crate::ipc::Watch;

/// Bytes read per call.
const CHUNK: usize = 4_096;

#[derive(Debug)]
pub(super) struct Output(ChildStdout);

pub(super) fn spawn(command: Command) -> io::Result<(Child, Output)> {
    let mut child = with_stdout(command, Stdio::piped()).spawn()?;
    let stdout = child.stdout.take().ok_or_else(|| io::Error::other("no stdout pipe"))?;
    rustix::io::ioctl_fionbio(stdout.as_fd(), true)?;
    Ok((child, Output(stdout)))
}

impl Output {
    pub(super) fn watch(&self) -> Watch<'_> {
        self.0.as_fd()
    }

    pub(super) fn drain(&mut self, into: &mut Vec<u8>) -> io::Result<Drained> {
        let mut chunk = [0; CHUNK];
        loop {
            match self.0.read(&mut chunk) {
                Ok(0) => return Ok(Drained::Ended),
                Ok(read) => into.extend_from_slice(chunk.get(..read).unwrap_or_default()),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(Drained::More);
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }
}

pub(super) fn wait(watch: Watch<'_>) -> io::Result<()> {
    use rustix::event::{PollFd, PollFlags, poll};
    loop {
        let mut fds = [PollFd::new(&watch, PollFlags::IN)];
        match poll(&mut fds, None) {
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
            Ok(_) => return Ok(()),
        }
    }
}
