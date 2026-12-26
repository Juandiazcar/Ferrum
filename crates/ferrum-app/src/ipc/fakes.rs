//! Fakes of the IPC thread's outside world for tests: a daemon connection whose bytes the test
//! queues, a connector handing such connections out, a folder picker, and the event channel.

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ferrum_platform::clipboard::{Board, Content, Images};
use ferrum_platform::ipc::{Readout, Until, Waker, Watch, wait};
use ferrum_project::transfer::TransferJob;
use ferrum_proto::{DaemonMessage, encode_frame};

use super::wire::Greeting;
use super::{Connector, Events, Ipc, MeterSetting, Picker, Wire};
use crate::app::UserEvent;
use crate::pick::{Picked, Task};

/// How long a test waits for something that must happen: a failure deadline, never a pause.
pub(crate) const DEADLINE: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
pub(crate) struct Fake {
    bytes: VecDeque<u8>,
    closed: bool,
    woken: bool,
    written: Vec<u8>,
}

/// A connection whose bytes the test queues; reads block until bytes arrive, it closes, it is
/// woken or something else ends the wait. It counts its reads and keeps what is written.
#[derive(Debug)]
pub(crate) struct FakeWire {
    state: Mutex<Fake>,
    /// Something was written.
    written: Condvar,
    /// Ends the reader's wait, to look at `state` again.
    changed: Waker,
    pub(crate) reads: AtomicUsize,
    /// The daemon does not read: a write never ends.
    pub(crate) is_stuck: AtomicBool,
    /// The daemon went away: a write fails.
    pub(crate) is_gone: AtomicBool,
}

impl Default for FakeWire {
    fn default() -> Self {
        let (state, written, reads, is_stuck, is_gone) = Default::default();
        Self { state, written, changed: Waker::new().unwrap(), reads, is_stuck, is_gone }
    }
}

impl FakeWire {
    pub(crate) fn push(&self, message: &DaemonMessage) {
        let mut frame = Vec::new();
        encode_frame(message, &mut frame).unwrap();
        self.state.lock().unwrap().bytes.extend(frame);
        self.changed.wake().unwrap();
    }

    pub(crate) fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.changed.wake().unwrap();
    }

    /// Waits until what was written ends with `tail`; returns everything written.
    pub(crate) fn written_until(&self, tail: &[u8]) -> Vec<u8> {
        let state = self.state.lock().unwrap();
        let (state, timeout) = self
            .written
            .wait_timeout_while(state, DEADLINE, |state| !state.written.ends_with(tail))
            .unwrap();
        assert!(!timeout.timed_out(), "the frame was never written");
        state.written.clone()
    }
}

impl Wire for FakeWire {
    fn read(&self, buffer: &mut [u8], until: Until<'_>) -> io::Result<Readout> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let mut state = self.state.lock().unwrap();
        while state.bytes.is_empty() && !state.closed && !state.woken {
            drop(state);
            if wait(&self.changed, until)? == Readout::Watched {
                return Ok(Readout::Watched);
            }
            state = self.state.lock().unwrap();
        }
        if std::mem::take(&mut state.woken) {
            return Ok(Readout::Woken);
        }
        let count = buffer.len().min(state.bytes.len());
        for (slot, byte) in buffer.iter_mut().zip(state.bytes.drain(..count)) {
            *slot = byte;
        }
        Ok(Readout::Bytes(count))
    }

    fn write_all(&self, frame: &[u8]) -> io::Result<()> {
        while self.is_stuck.load(Ordering::SeqCst) {
            std::thread::park();
        }
        if self.is_gone.load(Ordering::SeqCst) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.state.lock().unwrap().written.extend_from_slice(frame);
        self.written.notify_all();
        Ok(())
    }

    fn wake(&self) -> io::Result<()> {
        self.state.lock().unwrap().woken = true;
        self.changed.wake()
    }

    fn daemon_pid(&self) -> u32 {
        std::process::id()
    }
}

/// Hands out the wires the test prepared; fails when none is left.
pub(crate) struct FakeConnector {
    pub(crate) wires: Arc<Mutex<VecDeque<Arc<FakeWire>>>>,
}

impl Connector for FakeConnector {
    fn connect(&mut self) -> io::Result<Greeting> {
        let wire = self.wires.lock().unwrap().pop_front();
        let wire = wire.ok_or_else(|| io::Error::from(io::ErrorKind::ConnectionRefused))?;
        Ok((wire, [0; ferrum_proto::NONCE_LEN]))
    }

    fn start_daemon(&mut self) {}
}

/// Records the helpers started; a started one "exits" with `answer` when polled, or keeps
/// running when there is none (then a second start is refused, and an abort fails it).
#[derive(Default)]
pub(crate) struct FakePicker {
    pub(crate) started: Arc<Mutex<Vec<(u64, Task)>>>,
    pub(crate) answer: Arc<Mutex<Option<Picked>>>,
    pub(crate) running: Option<u64>,
    pub(crate) is_import: bool,
}

impl Picker for FakePicker {
    fn start(&mut self, token: u64, task: &Task) -> Vec<(u64, Picked)> {
        if let Task::Discard { .. } = task {
            self.started.lock().unwrap().push((token, task.clone())); // it waits, never refused
            return Vec::new();
        }
        if self.running.is_some() {
            return vec![(token, Picked::Failed)];
        }
        self.started.lock().unwrap().push((token, task.clone()));
        self.running = Some(token);
        self.is_import = matches!(task, Task::Transfer(TransferJob::Import { .. }));
        Vec::new()
    }

    fn watches(&self) -> [Option<Watch<'_>>; 2] {
        [None, None]
    }

    fn collect(&mut self) -> Option<(u64, Picked)> {
        let answer = self.answer.lock().unwrap().clone()?;
        self.running.take().map(|token| (token, answer))
    }

    fn outlives_connection(&self) -> bool {
        self.running.is_some() && self.is_import
    }

    fn abort(&mut self) -> Option<(u64, Picked)> {
        self.running.take().map(|token| (token, Picked::Failed))
    }

    fn leave(&mut self) {
        self.running = None;
    }
}

pub(crate) struct Channel(pub(crate) Mutex<Sender<UserEvent>>);

impl Events for Channel {
    fn send(&self, event: UserEvent) -> bool {
        self.0.lock().unwrap().send(event).is_ok()
    }
}

pub(crate) fn start(wires: &[Arc<FakeWire>], meter: MeterSetting) -> (Ipc, Receiver<UserEvent>) {
    let (sender, receiver) = channel();
    let queue = wires.iter().cloned().collect();
    let connector = FakeConnector { wires: Arc::new(Mutex::new(queue)) };
    let picker = Box::new(FakePicker::default());
    let services: super::Services =
        (Box::new(connector), picker, Box::new(FakeClipboard::default()));
    let ipc = Ipc::start(services, meter, Channel(Mutex::new(sender))).unwrap();
    (ipc, receiver)
}

/// A clipboard in memory that answers at once: what was written to it.
#[derive(Debug, Default, Clone)]
pub(crate) struct FakeClipboard {
    pub(crate) written: Arc<Mutex<Vec<(Board, String)>>>,
}

impl ferrum_platform::clipboard::Clipboard for FakeClipboard {
    fn read(&mut self, _token: u64, _board: Board, _images: Images) -> Option<Content> {
        Some(Content::Text("pasted".into()))
    }

    fn write(&mut self, board: Board, text: &str) -> bool {
        self.written.lock().unwrap().push((board, text.to_owned()));
        true
    }
}

/// A clipboard served by events, as on Linux: a socket stands for its connection. Each byte on it
/// is one paste request of another program; a read is never answered, and fails at its deadline.
#[cfg(unix)]
pub(crate) struct ServedClipboard {
    pub(crate) connection: std::os::unix::net::UnixStream,
    /// How long a read waits.
    pub(crate) patience: Duration,
    /// Reads waiting: the token and the deadline.
    pub(crate) reads: Vec<(u64, std::time::Instant)>,
}

#[cfg(unix)]
impl ServedClipboard {
    /// The clipboard and the other program's end of its connection.
    pub(crate) fn new(patience: Duration) -> (Self, std::os::unix::net::UnixStream) {
        let (connection, program) = std::os::unix::net::UnixStream::pair().unwrap();
        connection.set_nonblocking(true).unwrap();
        program.set_read_timeout(Some(DEADLINE)).unwrap();
        (Self { connection, patience, reads: Vec::new() }, program)
    }
}

#[cfg(unix)]
impl ferrum_platform::clipboard::Clipboard for ServedClipboard {
    fn read(&mut self, token: u64, _board: Board, _images: Images) -> Option<Content> {
        self.reads.push((token, std::time::Instant::now() + self.patience));
        None
    }

    fn write(&mut self, _board: Board, _text: &str) -> bool {
        true
    }

    fn watch(&self) -> Option<Watch<'_>> {
        use std::os::fd::AsFd as _;
        Some(self.connection.as_fd())
    }

    fn deadline(&self) -> Option<std::time::Instant> {
        self.reads.iter().map(|(_, deadline)| *deadline).min()
    }

    /// Answers each request with its byte.
    fn advance(&mut self) -> Vec<ferrum_platform::clipboard::Finished> {
        use std::io::{Read as _, Write as _};
        let mut request = [0; 8];
        while let Ok(count @ 1..) = self.connection.read(&mut request) {
            self.connection.write_all(&request[..count]).unwrap();
        }
        let now = std::time::Instant::now();
        let over = self.reads.extract_if(.., |(_, deadline)| *deadline <= now);
        over.map(|(token, _)| (token, Content::Failed)).collect()
    }
}
