//! Fakes of the IPC thread's outside world for tests: a daemon connection whose bytes the test
//! queues, a connector handing such connections out, a folder picker, and the event channel.

use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use ferrum_platform::ipc::{Readout, Watch};
use ferrum_proto::{DaemonMessage, encode_frame};

use super::wire::Greeting;
use super::{Connector, Events, Ipc, MeterSetting, Picker, Wire};
use crate::app::UserEvent;
use crate::pick::Picked;

/// How long a test waits for something that must happen: a failure deadline, never a pause.
pub(crate) const DEADLINE: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
pub(crate) struct Fake {
    bytes: VecDeque<u8>,
    closed: bool,
    woken: bool,
    written: Vec<u8>,
}

/// A connection whose bytes the test queues; reads block until bytes arrive, it closes or it is
/// woken. It counts its reads and keeps what is written.
#[derive(Debug, Default)]
pub(crate) struct FakeWire {
    state: Mutex<Fake>,
    ready: Condvar,
    pub(crate) reads: AtomicUsize,
}

impl FakeWire {
    pub(crate) fn push(&self, message: &DaemonMessage) {
        let mut frame = Vec::new();
        encode_frame(message, &mut frame).unwrap();
        self.state.lock().unwrap().bytes.extend(frame);
        self.ready.notify_all();
    }

    pub(crate) fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.ready.notify_all();
    }

    /// Waits until what was written ends with `tail`; returns everything written.
    pub(crate) fn written_until(&self, tail: &[u8]) -> Vec<u8> {
        let state = self.state.lock().unwrap();
        let (state, timeout) = self
            .ready
            .wait_timeout_while(state, DEADLINE, |state| !state.written.ends_with(tail))
            .unwrap();
        assert!(!timeout.timed_out(), "the frame was never written");
        state.written.clone()
    }
}

impl Wire for FakeWire {
    fn read(&self, buffer: &mut [u8], _watch: Option<Watch<'_>>) -> io::Result<Readout> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        let mut state = self.state.lock().unwrap();
        while state.bytes.is_empty() && !state.closed && !state.woken {
            state = self.ready.wait(state).unwrap();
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
        self.state.lock().unwrap().written.extend_from_slice(frame);
        self.ready.notify_all();
        Ok(())
    }

    fn wake(&self) -> io::Result<()> {
        self.state.lock().unwrap().woken = true;
        self.ready.notify_all();
        Ok(())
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
    pub(crate) started: Arc<Mutex<Vec<u64>>>,
    pub(crate) answer: Option<Picked>,
    pub(crate) running: Option<u64>,
}

impl Picker for FakePicker {
    fn start(&mut self, token: u64) -> Option<(u64, Picked)> {
        if self.running.is_some() {
            return Some((token, Picked::Failed));
        }
        self.started.lock().unwrap().push(token);
        self.running = Some(token);
        None
    }

    fn watch(&self) -> Option<Watch<'_>> {
        None
    }

    fn collect(&mut self) -> Option<(u64, Picked)> {
        let answer = self.answer.clone()?;
        self.running.take().map(|token| (token, answer))
    }

    fn abort(&mut self) -> Option<(u64, Picked)> {
        self.running.take().map(|token| (token, Picked::Failed))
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

/// A clipboard in memory: what it holds and what was written to it.
#[derive(Debug, Default, Clone)]
pub(crate) struct FakeClipboard {
    pub(crate) written: Arc<Mutex<Vec<(ferrum_platform::clipboard::Board, String)>>>,
}

impl ferrum_platform::clipboard::Clipboard for FakeClipboard {
    fn read(
        &mut self,
        _board: ferrum_platform::clipboard::Board,
        _images: ferrum_platform::clipboard::Images,
    ) -> ferrum_platform::clipboard::Content {
        ferrum_platform::clipboard::Content::Text("pasted".into())
    }

    fn write(&mut self, board: ferrum_platform::clipboard::Board, text: &str) -> bool {
        self.written.lock().unwrap().push((board, text.to_owned()));
        true
    }
}
