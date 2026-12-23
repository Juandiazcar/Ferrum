//! A client connection in memory for the unit tests: what the daemon wrote is kept, and the
//! socket is full once the room the test gave is used.

use std::io::{self, ErrorKind, Read, Write};
use std::sync::{Arc, Mutex, MutexGuard};

use ferrum_platform::ipc::Connection;

/// Both directions of a connection.
#[derive(Debug, Default)]
pub(crate) struct Pipe {
    /// Bytes for the daemon to read.
    pub(crate) input: Vec<u8>,
    /// Bytes the daemon wrote.
    pub(crate) output: Vec<u8>,
    /// Bytes the socket still takes.
    pub(crate) room: usize,
}

/// One end of the connection; the daemon and the test share it.
#[derive(Debug, Default, Clone)]
pub(crate) struct Wire(Arc<Mutex<Pipe>>);

impl Wire {
    /// A connection with room for `room` bytes.
    pub(crate) fn with_room(room: usize) -> Self {
        let wire = Self::default();
        wire.pipe().room = room;
        wire
    }

    pub(crate) fn pipe(&self) -> MutexGuard<'_, Pipe> {
        self.0.lock().unwrap()
    }
}

/// Registering does nothing: the tests run the daemon's turns themselves.
impl mio::event::Source for Wire {
    fn register(&mut self, _: &mio::Registry, _: mio::Token, _: mio::Interest) -> io::Result<()> {
        Ok(())
    }
    fn reregister(&mut self, _: &mio::Registry, _: mio::Token, _: mio::Interest) -> io::Result<()> {
        Ok(())
    }
    fn deregister(&mut self, _: &mio::Registry) -> io::Result<()> {
        Ok(())
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut pipe = self.pipe();
        let taken = pipe.input.len().min(buf.len());
        if taken == 0 {
            return Err(ErrorKind::WouldBlock.into());
        }
        for (slot, byte) in buf.iter_mut().zip(pipe.input.drain(..taken)) {
            *slot = byte;
        }
        Ok(taken)
    }
}

impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut pipe = self.pipe();
        let taken = bytes.len().min(pipe.room);
        if taken == 0 {
            return Err(ErrorKind::WouldBlock.into());
        }
        pipe.room -= taken;
        pipe.output.extend_from_slice(&bytes[..taken]);
        Ok(taken)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Connection for Wire {
    fn is_peer_owner(&mut self) -> io::Result<bool> {
        Ok(true)
    }
}
