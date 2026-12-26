//! The IPC thread against a fake daemon: event order, refusals, backoff, requests served with no
//! daemon traffic, no wake-ups while idle, and the shutdown path (`docs/05` §5).

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;
use std::time::Instant;

use ferrum_project::transfer::{ImportMode, TransferFailure, TransferJob, TransferOutcome};
use ferrum_proto::{DaemonMessage, PROTOCOL_VERSION, ProtocolVersion, Refusal, RefusalReason};

use super::fakes::{Channel, DEADLINE, FakeConnector, FakePicker, FakeWire, start};
use super::pacing::{Backoff, METER_PERIOD, Meter, RETRY_FIRST, RETRY_MAX};
use super::*;
use crate::pick::{Picked, Task};

/// Longer than the meter's period: a periodic timer would fire within it.
const IDLE_WINDOW: Duration = Duration::from_millis(2_500);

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
        UserEvent::Inspected(_) => "inspected",
        UserEvent::Branches(_) => "branches",
        UserEvent::Picked { .. } => "picked",
        UserEvent::Pasted { .. } => "pasted",
        UserEvent::Settings(_) => "settings",
        UserEvent::ClipboardFailed | UserEvent::LaunchFailed => "clipboard failed",
        UserEvent::Frames(_) => "frames",
        #[cfg(target_os = "macos")]
        UserEvent::Menu(_) => "menu",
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

fn with_picker(picker: FakePicker) -> (Ipc, Receiver<UserEvent>) {
    let wire = welcomed();
    let (sender, events) = channel();
    let connector = FakeConnector { wires: Arc::new(Mutex::new([wire].into())) };
    let boxes: Services =
        (Box::new(connector), Box::new(picker), Box::new(fakes::FakeClipboard::default()));
    let ipc = Ipc::start(boxes, MeterSetting::Off, Channel(Mutex::new(sender))).unwrap();
    assert_eq!(names(&events, 2), ["connected", "welcome"]);
    (ipc, events)
}

fn picked(events: &Receiver<UserEvent>) -> (u64, Picked) {
    match events.recv_timeout(DEADLINE) {
        Ok(UserEvent::Picked { token, picked }) => (token, picked),
        other => panic!("expected a picker's answer, got {:?}", other.map(|e| name(&e))),
    }
}

#[test]
fn pickers_and_path_checks_are_served_with_no_daemon_traffic() {
    let picker = FakePicker::default();
    let started = Arc::clone(&picker.started);
    let (ipc, events) = with_picker(picker);
    ipc.start_helper(7, Task::Folders);
    ipc.inspect(vec!["relative".into()]);
    assert_eq!(next(&events), "inspected", "served at once, the daemon silent");
    assert_eq!(
        *started.lock().unwrap(),
        [(7, Task::Folders)],
        "the helper started first, on the IPC thread"
    );
    ipc.start_helper(8, Task::Folders);
    assert_eq!(picked(&events), (8, Picked::Failed), "one picker at a time (MAX_PICKERS)");
    drop(ipc);
}

#[test]
fn a_helper_that_exits_without_an_answer_is_reported() {
    let (ipc, events) = with_picker(FakePicker {
        answer: Arc::new(Mutex::new(Some(Picked::Failed))),
        ..FakePicker::default()
    });
    ipc.start_helper(3, Task::Folders);
    assert_eq!(picked(&events), (3, Picked::Failed), "reported, the dialog falls back");
    drop(ipc);
}

#[test]
fn without_a_daemon_a_pick_is_refused_at_once_and_starts_nothing() {
    let picker = FakePicker::default();
    let started = Arc::clone(&picker.started);
    let (sender, events) = channel();
    let connector = FakeConnector { wires: Arc::new(Mutex::new(VecDeque::new())) };
    let boxes: Services =
        (Box::new(connector), Box::new(picker), Box::new(fakes::FakeClipboard::default()));
    let ipc = Ipc::start(boxes, MeterSetting::Off, Channel(Mutex::new(sender))).unwrap();
    ipc.start_helper(6, Task::Folders);
    assert_eq!(picked(&events), (6, Picked::Failed), "the dialog falls back to its path field");
    assert!(started.lock().unwrap().is_empty(), "no helper that nothing would watch or reap");
    drop(ipc);
}

#[test]
fn a_running_helper_ends_with_the_connection() {
    let wire = welcomed();
    let (sender, events) = channel();
    let connector = FakeConnector { wires: Arc::new(Mutex::new([Arc::clone(&wire)].into())) };
    let boxes: Services = (
        Box::new(connector),
        Box::new(FakePicker::default()),
        Box::new(fakes::FakeClipboard::default()),
    );
    let ipc = Ipc::start(boxes, MeterSetting::Off, Channel(Mutex::new(sender))).unwrap();
    assert_eq!(names(&events, 2), ["connected", "welcome"]);
    ipc.start_helper(5, Task::Folders);
    ipc.inspect(vec!["relative".into()]);
    assert_eq!(next(&events), "inspected", "the helper is running");
    wire.close();
    let mut seen = Vec::new();
    while !seen.iter().any(|(_, picked)| *picked == Picked::Failed) {
        if let UserEvent::Picked { token, picked } = events.recv_timeout(DEADLINE).unwrap() {
            seen.push((token, picked));
        }
    }
    assert_eq!(seen, [(5, Picked::Failed)], "ended with the connection, reported once");
    drop(ipc);
}

/// An import ends what it began though the daemon is gone, and its answer is still told; only the
/// end of the UI ends it.
#[test]
fn a_running_import_outlives_the_connection() {
    let wire = welcomed();
    let (sender, events) = channel();
    let connector = FakeConnector { wires: Arc::new(Mutex::new([Arc::clone(&wire)].into())) };
    let picker = FakePicker::default();
    let answer = Arc::clone(&picker.answer);
    let clipboard = Box::new(fakes::FakeClipboard::default());
    let boxes: Services = (Box::new(connector), Box::new(picker), clipboard);
    let ipc = Ipc::start(boxes, MeterSetting::Off, Channel(Mutex::new(sender))).unwrap();
    assert_eq!(names(&events, 2), ["connected", "welcome"]);
    let job = TransferJob::Import { id: 1, mode: ImportMode::Merge, roots: Vec::new() };
    ipc.start_helper(5, Task::Transfer(job));
    ipc.inspect(vec!["relative".into()]);
    assert_eq!(next(&events), "inspected", "the helper is running");
    wire.close();
    assert_eq!(next(&events), "disconnected", "it was not ended");
    let stopped = Picked::Transferred(TransferOutcome::Failed(TransferFailure::Stopped));
    *answer.lock().unwrap() = Some(stopped.clone());
    ipc.inspect(Vec::new()); // wakes the thread, as the helper's output does
    assert_eq!(picked(&events), (5, stopped));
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

#[cfg(unix)]
#[path = "clipboard_tests.rs"]
mod clipboard;

/// A killed daemon's nonce stays until the next one is about to listen: read before connecting,
/// it could be the old one (`FR-SESS-008`). Unix only: the Windows pipe is one per user, which
/// tests running at the same time would share.
#[cfg(unix)]
#[test]
fn the_nonce_is_read_after_connecting() {
    let dir = ferrum_testkit::temp::TempDir::new("nonce").unwrap();
    let runtime = dir.join("run");
    ferrum_platform::prepare_private_dir(&runtime).unwrap();
    let mut listener = ferrum_platform::ipc::listen(&runtime).unwrap();
    let mut connector = DaemonConnector { runtime, daemon: ("unused".into(), &[]), started: None };
    assert!(connector.connect().is_err(), "there is no nonce to read");
    assert!(listener.accept().unwrap().is_some(), "it gave up before connecting");
}

/// NFR-PERF-01, 04: the frames and answers of the sessions go on while an import has the files of
/// the settings, and a change made meanwhile is stored though the app ends.
#[test]
fn a_change_that_has_to_wait_holds_up_nothing() {
    let dir = ferrum_testkit::temp::TempDir::new("busy").unwrap();
    let held = ferrum_config::lock_config(dir.path()).unwrap();
    let (ipc, events) = start(&[welcomed()], MeterSetting::Off);
    assert_eq!(names(&events, 2), ["connected", "welcome"]);
    let value = ferrum_config::SettingValue::Int(20);
    let change = ferrum_config::Change::set("appearance.font_size", value);
    let chore = SettingsChore::Change(vec![change]);
    assert!(ipc.desk(DeskChore::Settings(dir.path().to_owned(), chore)));
    while !ipc.is_desk_queue_empty() {
        std::thread::yield_now();
    }
    ipc.inspect(vec!["relative".into()]);
    assert_eq!(next(&events), "inspected", "before the change is stored or refused");
    drop(held);
    drop(ipc);
    assert!(dir.join(ferrum_config::SETTINGS_FILE).exists());
}

/// What the last window unpacked is asked to go just before the thread ends, perhaps too late for
/// its loop; any other helper would start for no one.
#[test]
fn a_removal_asked_for_at_the_end_still_starts() {
    let picker = FakePicker::default();
    let started = Arc::clone(&picker.started);
    let requests = Arc::new(Requests::new(MeterSetting::Off).unwrap());
    let discard =
        Task::Discard { job: TransferJob::Discard { id: 1, path: None }, ends: Vec::new() };
    lock(&requests.pick).extend([(1, Task::Folders), (2, discard.clone())]);
    requests.stop.store(true, Ordering::Release);
    let connector = FakeConnector { wires: Arc::default() };
    let clipboard = Box::new(fakes::FakeClipboard::default());
    let (sender, _events) = channel();
    let services: Services = (Box::new(connector), Box::new(picker), clipboard);
    Worker::new(services, requests, Channel(Mutex::new(sender))).run();
    assert_eq!(*started.lock().unwrap(), [(2, discard)]);
}

/// What an archive left is removed, and an update is looked for, though no daemon answers: neither
/// needs one.
#[test]
fn removals_and_updates_need_no_daemon() {
    let picker = FakePicker::default();
    let started = Arc::clone(&picker.started);
    let (sender, events) = channel();
    let connector = FakeConnector { wires: Arc::default() };
    let clipboard = Box::new(fakes::FakeClipboard::default());
    let services: Services = (Box::new(connector), Box::new(picker), clipboard);
    let ipc = Ipc::start(services, MeterSetting::Off, Channel(Mutex::new(sender))).unwrap();
    let check =
        crate::pick::Check { channel: ferrum_config::Channel::Stable, state: "state".into() };
    let tasks = [
        (1, Task::Update(check)),
        (2, Task::Discard { job: TransferJob::Discard { id: 1, path: None }, ends: Vec::new() }),
    ];
    for (token, task) in tasks.clone() {
        ipc.start_helper(token, task);
    }
    ipc.inspect(vec!["relative".into()]);
    assert_eq!(next(&events), "inspected", "neither was refused");
    assert_eq!(*started.lock().unwrap(), tasks);
    drop(ipc);
}

/// Many windows and directory changes keep a list with an end, the newest in it.
#[test]
fn the_branches_asked_for_are_limited() {
    let requests = Arc::new(Requests::new(MeterSetting::Off).unwrap());
    let ipc = Ipc { requests: Arc::clone(&requests), thread: None };
    let dirs: Vec<PathBuf> = (0..=MAX_DESK_CHORES).map(|n| n.to_string().into()).collect();
    for dir in &dirs {
        ipc.read_branch(dir.clone());
    }
    assert_eq!(*lock(&requests.branch), dirs[1..]);
}
