//! A child process's standard output, read without blocking as it arrives: the folder-picker
//! helper's answer (ADR 0025 decision 3), collected by the UI's IPC thread in the wait it already
//! blocks in ([`crate::ipc::read_or_wake`]'s watch), so a long answer never fills the pipe and
//! stops the helper (`docs/02` §5: no other thread).
//!
//! - Unix: the stdout pipe, non-blocking; the watch is its descriptor (readable or closed).
//! - Windows: anonymous pipes cannot be waited on, so stdout is a named pipe whose server end is
//!   read overlapped; the watch is the read's event, signaled when bytes arrived or the child
//!   closed its end.

use std::io;
use std::process::{Child, Command, Stdio};

use crate::ipc::Watch;

#[cfg(unix)]
#[path = "child_output/unix.rs"]
mod imp;
#[cfg(windows)]
#[path = "child_output/windows.rs"]
mod imp;

/// What [`ChildOutput::drain`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drained {
    /// The child may write more: wait on the watch again.
    More,
    /// The child closed its output (it exited, or will).
    Ended,
}

/// The standard output of a spawned child.
#[derive(Debug)]
pub struct ChildOutput(imp::Output);

impl ChildOutput {
    /// Spawns `command` with its standard output piped to the returned reader (standard input
    /// and error are left as `command` sets them).
    ///
    /// # Errors
    /// The spawn's, or creating the pipe's.
    pub fn spawn(command: Command) -> io::Result<(Child, Self)> {
        let (child, output) = imp::spawn(command)?;
        Ok((child, Self(output)))
    }

    /// What a read waits on while the child may write.
    pub fn watch(&self) -> Watch<'_> {
        self.0.watch()
    }

    /// Appends what the child wrote so far to `into`, without blocking.
    ///
    /// # Errors
    /// The read's.
    pub fn drain(&mut self, into: &mut Vec<u8>) -> io::Result<Drained> {
        self.0.drain(into)
    }
}

/// Blocks until `watch` is ready (tests and tools that have nothing else to wait on; the UI waits
/// in [`crate::ipc::read_or_wake`]).
///
/// # Errors
/// The wait's.
pub fn wait(watch: Watch<'_>) -> io::Result<()> {
    imp::wait(watch)
}

/// `command` with its stdout replaced (shared by the platform halves).
fn with_stdout(mut command: Command, stdout: Stdio) -> Command {
    command.stdout(stdout);
    command
}

#[cfg(test)]
#[path = "child_output/tests.rs"]
mod tests;
