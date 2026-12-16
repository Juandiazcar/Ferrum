//! The connection itself, behind traits so the IPC thread is tested without a daemon: the
//! daemon's endpoint through `interprocess` local sockets (maintainer decision Q-32), the nonce,
//! the server's identity (`docs/10` §2), starting `ferrumd`, and the framing of what is read.

use std::io::{self, Write as _};
use std::path::PathBuf;
use std::process::Child;
use std::sync::Arc;

use ferrum_platform::ipc::{self, Endpoint, Readout, Waker, Watch};
use ferrum_proto::{DaemonMessage, NONCE_LEN, decode_message, split_frame};
use interprocess::local_socket::Stream;

/// Bytes read from the socket at once.
const READ_CHUNK: usize = 64 * 1_024;
/// The read buffer keeps at most this capacity once empty: one 4 MiB frame (a snapshot of a
/// huge window) must not stay resident in the UI (`docs/03` §2, viewport caches).
const KEEP_BUFFER: usize = 256 * 1_024;

/// A connected daemon, read and written by the IPC thread only; other threads only wake it.
pub(crate) trait Wire: Send + Sync + std::fmt::Debug {
    /// Blocks until bytes arrive (0 at the end), [`wake`](Self::wake) is called or `watch` is
    /// ready; a wake while no read is in progress ends the next read.
    ///
    /// # Errors
    /// The I/O error.
    fn read(&self, buffer: &mut [u8], watch: Option<Watch<'_>>) -> io::Result<Readout>;

    /// Writes all of `frame`.
    ///
    /// # Errors
    /// The I/O error.
    fn write_all(&self, frame: &[u8]) -> io::Result<()>;

    /// Makes the read return [`Readout::Woken`], from any thread.
    ///
    /// # Errors
    /// The OS error.
    fn wake(&self) -> io::Result<()>;

    /// The daemon's process id (its live memory, `FR-UI-005`; its restart, `docs/02` §4).
    fn daemon_pid(&self) -> u32;
}

/// A new connection and the nonce to greet it with (`docs/10` §2).
pub(crate) type Greeting = (Arc<dyn Wire>, [u8; NONCE_LEN]);

/// Opens connections and starts the daemon.
pub(crate) trait Connector: Send {
    /// Connects; returns the connection and the nonce to greet it with.
    ///
    /// # Errors
    /// The I/O error (nobody listens, no nonce yet, another user's server).
    fn connect(&mut self) -> io::Result<Greeting>;

    /// Starts the daemon unless the one started before still runs.
    fn start_daemon(&mut self);
}

/// The real daemon of a run directory.
pub(crate) struct DaemonConnector {
    /// The run directory (endpoint, nonce).
    pub(crate) runtime: PathBuf,
    /// The `ferrumd` executable.
    pub(crate) daemon: PathBuf,
    /// The daemon this UI started, reaped once it exits.
    pub(crate) started: Option<Child>,
}

impl Connector for DaemonConnector {
    fn connect(&mut self) -> io::Result<Greeting> {
        let nonce = ferrum_platform::instance::read_nonce(&self.runtime)?;
        let stream = open(&ipc::endpoint(&self.runtime)?)?;
        let daemon_pid = server_pid(&stream)?;
        Ok((Arc::new(Socket { stream, waker: Waker::new()?, daemon_pid }), nonce))
    }

    /// Starts `ferrumd` unless the one this UI started is still running (it then is only slow to
    /// listen); a second daemon of the user exits at once (instance lock).
    fn start_daemon(&mut self) {
        if let Some(child) = &mut self.started
            && matches!(child.try_wait(), Ok(None))
        {
            return;
        }
        match ferrum_platform::autostart::spawn_daemon(&self.daemon) {
            Ok(child) => self.started = Some(child),
            Err(error) => tracing::error!(kind = ?error.kind(), "ferrumd could not be started"),
        }
    }
}

/// An `interprocess` stream, read through [`ipc::read_or_wake`] so the main thread can wake
/// the IPC thread out of its read.
#[derive(Debug)]
struct Socket {
    stream: Stream,
    waker: Waker,
    daemon_pid: u32,
}

impl Wire for Socket {
    #[cfg(unix)]
    fn read(&self, buffer: &mut [u8], watch: Option<Watch<'_>>) -> io::Result<Readout> {
        use std::os::fd::AsFd as _;
        match &self.stream {
            Stream::UdSocket(socket) => {
                ipc::read_or_wake(socket.as_fd(), (&self.waker, watch), buffer)
            }
        }
    }

    #[cfg(windows)]
    fn read(&self, buffer: &mut [u8], watch: Option<Watch<'_>>) -> io::Result<Readout> {
        use std::os::windows::io::AsHandle as _;
        match &self.stream {
            Stream::NamedPipe(pipe) => {
                ipc::read_or_wake(pipe.as_handle(), (&self.waker, watch), buffer)
            }
        }
    }

    fn write_all(&self, frame: &[u8]) -> io::Result<()> {
        (&self.stream).write_all(frame)
    }

    fn wake(&self) -> io::Result<()> {
        self.waker.wake()
    }

    fn daemon_pid(&self) -> u32 {
        self.daemon_pid
    }
}

fn open(endpoint: &Endpoint) -> io::Result<Stream> {
    use interprocess::local_socket::prelude::*;
    match endpoint {
        #[cfg(unix)]
        Endpoint::Socket(path) => Stream::connect(
            path.as_path().to_fs_name::<interprocess::local_socket::GenericFilePath>()?,
        ),
        #[cfg(windows)]
        Endpoint::Pipe(name) => Stream::connect(
            name.as_str().to_ns_name::<interprocess::local_socket::GenericNamespaced>()?,
        ),
        _ => Err(io::Error::new(io::ErrorKind::Unsupported, "endpoint of another platform")),
    }
}

#[cfg(unix)]
fn server_pid(stream: &Stream) -> io::Result<u32> {
    use std::os::fd::AsFd as _;
    match stream {
        Stream::UdSocket(socket) => ipc::server_pid(socket.as_fd()),
    }
}

#[cfg(windows)]
fn server_pid(stream: &Stream) -> io::Result<u32> {
    use std::os::windows::io::AsHandle as _;
    match stream {
        Stream::NamedPipe(pipe) => ipc::server_pid(pipe.as_handle()),
    }
}

/// What a read gave.
#[derive(Debug)]
pub(crate) enum Frames {
    /// The whole messages that arrived (none when the read was woken).
    Messages(Vec<DaemonMessage>),
    /// The watched helper is ready.
    Watched,
}

/// Bytes read and not yet a whole frame.
#[derive(Debug, Default)]
pub(crate) struct FrameReader {
    buffer: Vec<u8>,
    chunk: Vec<u8>,
}

impl FrameReader {
    /// Reads once and returns the whole messages that arrived (a message that does not decode is
    /// logged and skipped); none when the read was woken.
    ///
    /// # Errors
    /// The end of the connection (`UnexpectedEof`), a read error, or a malformed frame.
    pub(crate) fn read(&mut self, wire: &dyn Wire, watch: Option<Watch<'_>>) -> io::Result<Frames> {
        self.chunk.resize(READ_CHUNK, 0);
        let read = match wire.read(&mut self.chunk, watch)? {
            Readout::Woken => return Ok(Frames::Messages(Vec::new())),
            Readout::Watched => return Ok(Frames::Watched),
            Readout::Bytes(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Readout::Bytes(read) => read,
        };
        self.buffer.extend_from_slice(self.chunk.get(..read).unwrap_or_default());
        let mut messages = Vec::new();
        let used = self.split(&mut messages)?;
        self.buffer.drain(..used);
        if self.buffer.is_empty() && self.buffer.capacity() > KEEP_BUFFER {
            self.buffer.shrink_to(KEEP_BUFFER);
        }
        Ok(Frames::Messages(messages))
    }

    /// Decodes the whole frames at the start of the buffer; returns the bytes they took.
    fn split(&self, messages: &mut Vec<DaemonMessage>) -> io::Result<usize> {
        let mut used = 0;
        while let Some(frame) =
            split_frame(self.buffer.get(used..).unwrap_or_default()).map_err(io::Error::other)?
        {
            match decode_message::<DaemonMessage>(frame.payload) {
                Ok(message) => messages.push(message),
                Err(error) => tracing::warn!(%error, "a daemon message did not decode"),
            }
            used += frame.consumed;
        }
        Ok(used)
    }
}
