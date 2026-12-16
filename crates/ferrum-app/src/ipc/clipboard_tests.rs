//! The clipboard served from the IPC thread (`docs/14` Q-50) with a fake one that, as on Linux, is
//! waited for: other programs are answered with and without a daemon, a slow owner delays
//! nothing, and at rest nothing wakes the thread.

use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;

use ferrum_platform::clipboard::Board;

use super::super::fakes::ServedClipboard;
use super::*;

/// The thread with [`ServedClipboard`] and the connections `wires`.
fn serving(wires: &[Arc<FakeWire>], patience: Duration) -> (Ipc, Receiver<UserEvent>, UnixStream) {
    let (clipboard, program) = ServedClipboard::new(patience);
    let (sender, events) = channel();
    let connector = FakeConnector { wires: Arc::new(Mutex::new(wires.iter().cloned().collect())) };
    let boxes: Services =
        (Box::new(connector), Box::new(FakePicker::default()), Box::new(clipboard));
    let ipc = Ipc::start(boxes, MeterSetting::Off, Channel(Mutex::new(sender))).unwrap();
    (ipc, events, program)
}

/// Another program pastes: it is answered.
fn paste_elsewhere(program: &mut UnixStream, request: u8) {
    program.write_all(&[request]).unwrap();
    let mut answer = [0];
    program.read_exact(&mut answer).expect("answered");
    assert_eq!(answer, [request]);
}

fn read(token: u64) -> DeskChore {
    DeskChore::Read { token, board: Board::Clipboard, clips: None }
}

#[test]
fn other_programs_are_served_while_connected_and_without_a_daemon() {
    let wire = welcomed();
    let (ipc, events, mut program) = serving(&[Arc::clone(&wire)], DEADLINE);
    assert_eq!(names(&events, 2), ["connected", "welcome"]);
    paste_elsewhere(&mut program, 1);
    wire.close();
    assert_eq!(next(&events), "disconnected");
    // Nobody listens any more: the thread retries with growing waits.
    for request in 2..6 {
        paste_elsewhere(&mut program, request);
    }
    drop(ipc);
}

/// After a refusal the thread waits for the user with no deadline: the clipboard still works.
#[test]
fn other_programs_are_served_after_a_refusal() {
    let wires = [refused(RefusalReason::VersionMismatch)];
    let (ipc, events, mut program) = serving(&wires, DEADLINE);
    assert_eq!(names(&events, 3), ["connected", "message", "disconnected"]);
    paste_elsewhere(&mut program, 9);
    drop(ipc);
}

#[test]
fn a_slow_owner_does_not_delay_frames() {
    let wire = welcomed();
    let (ipc, events, mut program) = serving(&[Arc::clone(&wire)], DEADLINE);
    let Ok(UserEvent::Connected { link, .. }) = events.recv_timeout(DEADLINE) else {
        panic!("not connected")
    };
    assert_eq!(next(&events), "welcome");
    let start = Instant::now();
    assert!(ipc.desk(read(1)), "its owner never answers");
    ipc.send(link, b"a key");
    wire.written_until(b"a key");
    wire.push(&DaemonMessage::Welcome { protocol_version: PROTOCOL_VERSION });
    assert_eq!(next(&events), "welcome", "a frame of the daemon");
    paste_elsewhere(&mut program, 1);
    assert!(start.elapsed() < DEADLINE / 2, "none waited for the read");
    drop(ipc);
}

/// A read ends at its deadline, with and without a daemon.
#[test]
fn a_read_that_nobody_answers_fails_in_time() {
    for wires in [vec![welcomed()], vec![refused(RefusalReason::VersionMismatch)]] {
        let (ipc, events, _program) = serving(&wires, Duration::from_millis(20));
        assert!(ipc.desk(read(7)));
        loop {
            if let UserEvent::Pasted { token, pasted, .. } = events.recv_timeout(DEADLINE).unwrap()
            {
                assert_eq!((token, pasted), (7, Pasted::Failed));
                break;
            }
        }
        drop(ipc);
    }
}

/// `AC-PERF-06`: a clipboard at rest, after a transfer too, never wakes the thread.
#[test]
fn a_served_clipboard_at_rest_has_no_wake_ups() {
    let wire = welcomed();
    let (ipc, events, mut program) = serving(&[Arc::clone(&wire)], Duration::from_millis(1));
    assert_eq!(names(&events, 2), ["connected", "welcome"]);
    assert!(ipc.desk(read(1)));
    assert_eq!(next(&events), "pasted");
    paste_elsewhere(&mut program, 1);
    assert_eq!(events.recv_timeout(IDLE_WINDOW).err(), Some(RecvTimeoutError::Timeout));
    // Ended by the `Welcome`, the request, the read's deadline and the paste; then one blocked.
    assert!(wire.reads.load(Ordering::SeqCst) <= 5, "nothing else ended a read");
    drop(ipc);
}
