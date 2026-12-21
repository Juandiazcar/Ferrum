//! The slow-client limits and the whole messages (A-03).

use std::io;
use std::sync::Mutex;

use ferrum_proto::{ClipboardRequest, ClipboardTarget, MAX_SELECTION_TEXT_BYTES, Text};

use super::*;

/// A connection that takes `room` bytes, then reports a full socket.
struct Stuck {
    room: Arc<Mutex<usize>>,
    written: Arc<Mutex<Vec<u8>>>,
}

impl mio::event::Source for Stuck {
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

impl Read for Stuck {
    fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(ErrorKind::WouldBlock.into())
    }
}

impl Write for Stuck {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut room = self.room.lock().unwrap();
        let taken = bytes.len().min(*room);
        if taken == 0 {
            return Err(ErrorKind::WouldBlock.into());
        }
        *room -= taken;
        self.written.lock().unwrap().extend_from_slice(&bytes[..taken]);
        Ok(taken)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Connection for Stuck {
    fn is_peer_owner(&mut self) -> io::Result<bool> {
        Ok(true)
    }
}

fn copy_at_the_cap() -> DaemonMessage {
    // Four-byte scalars: the most a cut text can hold, the largest message.
    let text = Text::new("\u{1F600}".repeat(MAX_SELECTION_TEXT_BYTES / 4));
    DaemonMessage::SelectionText { request: u64::MAX, text, is_truncated: true }
}

fn frame_len(message: &DaemonMessage) -> usize {
    let mut frame = Vec::new();
    encode_frame(message, &mut frame).unwrap();
    frame.len()
}

/// A-03: the largest copy and the largest OSC 52 write are below the limit of one client.
#[test]
fn the_whole_messages_are_below_the_client_limit() {
    assert!(frame_len(&copy_at_the_cap()) <= MAX_OUTBOX_BYTES);
    let text = Text::new("x".repeat(ferrum_vt::MAX_CLIPBOARD_REPLY_BYTES));
    let request = ClipboardRequest::Store { target: ClipboardTarget::Clipboard, text };
    let store = DaemonMessage::Clipboard { session_id: SessionId(u64::MAX), request };
    assert!(frame_len(&store) <= MAX_OUTBOX_BYTES);
}

/// A-03: a copy at its cap, sent while the client is behind, waits for its output to drain,
/// then goes out whole; neither it nor the messages after it disconnect the client.
#[test]
fn a_copy_at_the_cap_never_disconnects_a_client_that_is_behind() {
    let (room, written) = (Arc::new(Mutex::new(0)), Arc::new(Mutex::new(Vec::new())));
    let conn = Stuck { room: Arc::clone(&room), written: Arc::clone(&written) };
    let total = Arc::new(AtomicUsize::new(0));
    let mut client = Client::new(Box::new(conn), Instant::now(), Arc::clone(&total));
    client.phase = Phase::Ready(ferrum_proto::PROTOCOL_VERSION);
    let filler = DaemonMessage::Synced;
    let filler_len = frame_len(&filler);
    while client.pending() < CONGESTED_BYTES {
        client.send(&filler);
    }
    let behind = client.pending();
    client.send_whole(&copy_at_the_cap(), Whole::Copy);
    for _ in 0..1_000 {
        client.send(&filler); // the client's own limits still hold, without the copy
    }
    assert_ne!(client.phase, Phase::Closing);
    assert_eq!(total.load(Ordering::Relaxed), behind + 1_000 * filler_len, "copy uncounted");
    *room.lock().unwrap() = usize::MAX;
    assert_eq!(client.flush(), Received::Open);
    assert_eq!(client.pending(), 0);
    let written = written.lock().unwrap();
    let (copy, rest) = (frame_len(&copy_at_the_cap()), behind + 1_000 * filler_len);
    assert_eq!(written.len(), rest + copy);
    let split = split_frame(&written[rest..]).unwrap().unwrap();
    assert_eq!(split.consumed, copy, "the copy went whole once the outbox was empty");
    assert_eq!(total.load(Ordering::Relaxed), 0);
}
