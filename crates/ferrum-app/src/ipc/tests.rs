//! The IPC thread against a fake daemon: event order, refusals, backoff, requests served with no
//! daemon traffic, no wake-ups while idle, and the shutdown path (`docs/05` §5).

use std::sync::Condvar;
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use ferrum_platform::ipc::Readout;
use std::collections::VecDeque;
use std::time::Instant;

use ferrum_proto::{
    DaemonMessage, PROTOCOL_VERSION, ProtocolVersion, Refusal, RefusalReason, encode_frame,
};

use super::pacing::{Backoff, METER_PERIOD, Meter, RETRY_FIRST, RETRY_MAX};
use super::wire::Greeting;
use super::*;

/// How long a test waits for something that must happen: a failure deadline, never a pause.
const DEADLINE: Duration = Duration::from_secs(30);
/// Longer than the meter's period: a periodic timer would fire within it.
const IDLE_WINDOW: Duration = Duration::from_millis(2_500);

#[derive(Debug, Default)]
struct Fake {
    bytes: VecDeque<u8>,
    closed: bool,
    woken: bool,
    written: Vec<u8>,
}

/// A connection whose bytes the test queues; reads block until bytes arrive, it closes or it is
/// woken. It counts its reads and keeps what is written.
#[derive(Debug, Default)]
struct FakeWire {
    state: Mutex<Fake>,
    ready: Condvar,
    reads: AtomicUsize,
}

impl FakeWire {
    fn push(&self, message: &DaemonMessage) {
        let mut frame = Vec::new();
        encode_frame(message, &mut frame).unwrap();
        self.state.lock().unwrap().bytes.extend(frame);
        self.ready.notify_all();
    }

    fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.ready.notify_all();
    }

    /// Waits until what was written ends with `tail`; returns everything written.
    fn written_until(&self, tail: &[u8]) -> Vec<u8> {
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
    fn read(&self, buffer: &mut [u8]) -> io::Result<Readout> {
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
struct FakeConnector {
    wires: Arc<Mutex<VecDeque<Arc<FakeWire>>>>,
}

impl Connector for FakeConnector {
    fn connect(&mut self) -> io::Result<Greeting> {
        let wire = self.wires.lock().unwrap().pop_front();
        let wire = wire.ok_or_else(|| io::Error::from(io::ErrorKind::ConnectionRefused))?;
        Ok((wire, [0; ferrum_proto::NONCE_LEN]))
    }

    fn start_daemon(&mut self) {}
}

struct Channel(Mutex<Sender<UserEvent>>);

impl Events for Channel {
    fn send(&self, event: UserEvent) -> bool {
        self.0.lock().unwrap().send(event).is_ok()
    }
}

fn start(wires: &[Arc<FakeWire>], meter: MeterSetting) -> (Ipc, Receiver<UserEvent>) {
    let (sender, receiver) = channel();
    let queue = wires.iter().cloned().collect();
    let connector = FakeConnector { wires: Arc::new(Mutex::new(queue)) };
    let ipc = Ipc::start(Box::new(connector), meter, Channel(Mutex::new(sender))).unwrap();
    (ipc, receiver)
}

/// The next event's name, failing after [`DEADLINE`].
fn next(events: &Receiver<UserEvent>) -> &'static str {
    name(&events.recv_timeout(DEADLINE).expect("an event"))
}

fn names(events: &Receiver<UserEvent>, count: usize) -> Vec<&'static str> {
    (0..count).map(|_| next(events)).collect()
}

fn welcomed() -> Arc<FakeWire> {
    let wire = Arc::new(FakeWire::default());
    wire.push(&DaemonMessage::Welcome { protocol_version: PROTOCOL_VERSION });
    wire
}

fn refused(reason: RefusalReason) -> Arc<FakeWire> {
    let wire = Arc::new(FakeWire::default());
    let daemon_version = ProtocolVersion { major: PROTOCOL_VERSION.major + 1, minor: 0 };
    wire.push(&DaemonMessage::Refused(Refusal { daemon_version, reason }));
    wire.close();
    wire
}

fn name(event: &UserEvent) -> &'static str {
    match event {
        UserEvent::Connected { .. } => "connected",
        UserEvent::Daemon(message) if matches!(**message, DaemonMessage::Welcome { .. }) => {
            "welcome"
        }
        UserEvent::Daemon(_) => "message",
        UserEvent::Disconnected => "disconnected",
        UserEvent::Memory(_) => "memory",
        UserEvent::Branch { .. } => "branch",
        UserEvent::Fonts(_) => "fonts",
        UserEvent::Sampled(_) => "sampled",
    }
}

#[test]
fn the_daemon_is_announced_before_its_first_message() {
    let (ipc, events) = start(&[welcomed()], MeterSetting::On);
    assert_eq!(names(&events, 3), ["connected", "memory", "welcome"], "C-07: the pid first");
    drop(ipc);
}

#[test]
fn an_idle_connection_has_no_wake_ups_past_the_meter_period() {
    let wire = welcomed();
    let (ipc, events) = start(&[Arc::clone(&wire)], MeterSetting::On);
    assert_eq!(names(&events, 3), ["connected", "memory", "welcome"]);
    // The daemon stays silent for longer than the meter's period: no timer samples the memory
    // and the thread never leaves its read (NFR-PERF-06, AC-PERF-06).
    assert_eq!(events.recv_timeout(IDLE_WINDOW).err(), Some(RecvTimeoutError::Timeout));
    assert_eq!(wire.reads.load(Ordering::SeqCst), 2, "the Welcome's read, then one blocked read");
    drop(ipc);
}

#[test]
fn requests_are_served_with_no_daemon_traffic() {
    let wire = welcomed();
    let (ipc, events) = start(&[Arc::clone(&wire)], MeterSetting::Off);
    let Ok(UserEvent::Connected { link, .. }) = events.recv_timeout(DEADLINE) else {
        panic!("not connected")
    };
    assert_eq!(next(&events), "welcome");
    ipc.read_branch(PathBuf::from("/nonexistent-dir-for-a-test"));
    ipc.scan_fonts();
    let mut seen = names(&events, 2);
    seen.sort_unstable();
    assert_eq!(seen, ["branch", "fonts"], "V-02: served while the daemon is silent");
    let file = std::env::temp_dir().join(format!("ferrum-app-chore-{}", std::process::id()));
    ipc.script(Chore::Write(file.clone(), b"written".to_vec()));
    ipc.send(Link(0), b"stale");
    ipc.send(link, b"frame");
    let written = wire.written_until(b"frame");
    assert!(!written.windows(5).any(|bytes| bytes == b"stale"), "an old link's frame is dropped");
    assert_eq!(std::fs::read(&file).unwrap(), b"written", "the earlier chore ran first");
    std::fs::remove_file(&file).unwrap();
    drop(ipc);
}

#[test]
fn chores_run_without_a_daemon() {
    let (ipc, events) = start(&[], MeterSetting::Off);
    ipc.read_branch(PathBuf::from("/nonexistent-dir-for-a-test"));
    ipc.scan_fonts();
    let mut seen = names(&events, 2);
    seen.sort_unstable();
    assert_eq!(seen, ["branch", "fonts"], "C-06: no request is dropped while retrying");
    drop(ipc);
}

#[test]
fn a_version_mismatch_waits_for_the_restart_and_dropping_stops_the_thread() {
    let next_wire = Arc::new(FakeWire::default());
    let wires = [refused(RefusalReason::VersionMismatch), Arc::clone(&next_wire)];
    let (ipc, events) = start(&wires, MeterSetting::Off);
    assert_eq!(names(&events, 3), ["connected", "message", "disconnected"]);
    assert_eq!(events.recv_timeout(IDLE_WINDOW).err(), Some(RecvTimeoutError::Timeout));
    ipc.reconnect();
    assert_eq!(next(&events), "connected", "after the user's restart");
    // The thread now blocks in a read of `next_wire`: dropping wakes it and joins.
    drop(ipc);
}

#[test]
fn a_refused_nonce_is_retried_with_backoff_without_the_user() {
    let (ipc, events) = start(&[refused(RefusalReason::BadNonce), welcomed()], MeterSetting::Off);
    let seen = names(&events, 5);
    assert_eq!(seen, ["connected", "message", "disconnected", "connected", "welcome"]);
    drop(ipc);
}

#[test]
fn the_backoff_grows_until_a_welcome() {
    let mut backoff = Backoff::new();
    let waits: Vec<_> = (0..10).map(|_| backoff.step()).collect();
    assert_eq!(waits[0], RETRY_FIRST);
    assert_eq!(waits[1], RETRY_FIRST * 2);
    assert_eq!(waits[9], RETRY_MAX);
    backoff.reset();
    assert_eq!(backoff.step(), RETRY_FIRST);
}

#[test]
fn the_meter_samples_at_most_every_two_seconds_while_visible() {
    let mut meter = Meter::default();
    let start = Instant::now();
    assert!(!meter.due(start, Visibility::Hidden));
    assert!(meter.due(start, Visibility::Visible));
    assert!(!meter.due(start + Duration::from_millis(1_999), Visibility::Visible));
    assert!(meter.due(start + METER_PERIOD, Visibility::Visible));
}
