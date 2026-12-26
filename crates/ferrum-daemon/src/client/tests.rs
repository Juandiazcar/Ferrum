//! The slow-client limits and the whole messages (A-03).

use ferrum_proto::{
    ClipboardRequest, ClipboardTarget, MAX_SELECTION_TEXT_BYTES, PROTOCOL_VERSION, SessionEvent,
    Text,
};

use super::*;
use crate::test_wire::Wire;

fn copy_at_the_cap() -> DaemonMessage {
    // Four-byte scalars: the most a cut text can hold, the largest message.
    let text = Text::new("\u{1F600}".repeat(MAX_SELECTION_TEXT_BYTES / 4));
    DaemonMessage::SelectionText { request: u64::MAX, text, is_truncated: true }
}

fn store(target: ClipboardTarget, text: &str) -> DaemonMessage {
    let request = ClipboardRequest::Store { target, text: Text::new(text) };
    DaemonMessage::Clipboard { session_id: SessionId(1), request }
}

fn frame_len(message: &DaemonMessage) -> usize {
    let mut frame = Vec::new();
    encode_frame(message, &mut frame).unwrap();
    frame.len()
}

/// An accepted client whose socket is full.
fn stuck_client(totals: &Arc<Outputs>) -> (Client, Wire) {
    let wire = Wire::with_room(0);
    let mut client = Client::new(Box::new(wire.clone()), Instant::now(), Arc::clone(totals));
    client.phase = Phase::Ready(PROTOCOL_VERSION);
    (client, wire)
}

/// Makes room and returns the messages the client got.
fn drain(client: &mut Client, wire: &Wire) -> Vec<DaemonMessage> {
    wire.pipe().room = usize::MAX;
    assert_eq!(client.flush(), Received::Open);
    assert_eq!(client.pending(), 0);
    let output = std::mem::take(&mut wire.pipe().output);
    let mut rest = output.as_slice();
    let mut messages = Vec::new();
    while let Some(frame) = split_frame(rest).unwrap() {
        messages.push(decode_message(frame.payload).unwrap());
        rest = &rest[frame.consumed..];
    }
    messages
}

/// A-03: the largest copy and the largest OSC 52 write are below the limit of one client.
#[test]
fn the_whole_messages_are_below_the_client_limit() {
    assert!(frame_len(&copy_at_the_cap()) <= MAX_OUTBOX_BYTES);
    let text = "x".repeat(ferrum_vt::MAX_CLIPBOARD_REPLY_BYTES);
    assert!(frame_len(&store(ClipboardTarget::Clipboard, &text)) <= MAX_OUTBOX_BYTES);
}

/// A-03: a copy at its cap, sent while the client is behind, waits for its output to drain,
/// then goes out whole; neither it nor the messages after it disconnect the client. Its bytes
/// count in the total of all clients until they are written.
#[test]
fn a_copy_at_the_cap_never_disconnects_a_client_that_is_behind() {
    let totals = Arc::<Outputs>::default();
    let (mut client, wire) = stuck_client(&totals);
    let filler = DaemonMessage::Synced;
    let mut fillers = 0;
    while client.pending() < CONGESTED_BYTES {
        client.send(&filler);
        fillers += 1;
    }
    assert!(client.send_whole(&copy_at_the_cap(), Whole::Copy(0)));
    assert!(client.holds_copy());
    for _ in 0..1_000 {
        client.send(&filler); // the client's own limits still hold, without the copy
    }
    fillers += 1_000;
    assert_ne!(client.phase, Phase::Closing);
    let ordinary = fillers * frame_len(&filler);
    assert_eq!(totals.all(), ordinary + frame_len(&copy_at_the_cap()), "the copy counts");
    let messages = drain(&mut client, &wire);
    assert_eq!(messages.len(), fillers + 1);
    assert_eq!(messages.last(), Some(&copy_at_the_cap()), "whole, once the outbox was empty");
    assert!(!client.holds_copy());
    assert_eq!(totals.all(), 0);
}

/// `docs/03` §2: whole messages are refused, not queued, past the reserve of all clients, and
/// the client keeps its connection; its ordinary messages still go out.
#[test]
fn whole_messages_past_the_reserve_of_all_clients_are_refused() {
    let totals = Arc::<Outputs>::default();
    let (mut first, _full) = stuck_client(&totals);
    let (mut second, wire) = stuck_client(&totals);
    assert!(first.send_whole(&copy_at_the_cap(), Whole::Copy(0)));
    assert!(first.send_whole(&copy_at_the_cap(), Whole::Copy(0)));
    assert!(!second.send_whole(&copy_at_the_cap(), Whole::Copy(0)), "it does not fit");
    assert!(totals.all() <= TOTAL_OUTBOX_BYTES);
    for _ in 0..20_000 {
        second.send(&DaemonMessage::Synced);
    }
    assert_ne!(second.phase, Phase::Closing, "the first client's copies cost it nothing");
    assert_eq!(drain(&mut second, &wire).len(), 20_000);
    drop(first);
    assert_eq!(totals.all(), 0, "a client gone gives its room back");
    assert!(second.send_whole(&copy_at_the_cap(), Whole::Copy(0)));
}

/// Each clipboard of each session keeps its latest write, and a read is not lost behind one.
#[test]
fn waiting_osc_52_requests_replace_only_their_own_kind() {
    let totals = Arc::<Outputs>::default();
    let (mut client, wire) = stuck_client(&totals);
    client.send(&DaemonMessage::Synced);
    let (clipboard, primary) = (ClipboardTarget::Clipboard, ClipboardTarget::Primary);
    let load = |request| DaemonMessage::Clipboard {
        session_id: SessionId(1),
        request: ClipboardRequest::Load { request, target: clipboard },
    };
    let (one, two) = (SessionId(1), SessionId(2));
    assert!(client.send_whole(&store(clipboard, "older"), Whole::Store(one, clipboard)));
    assert!(client.send_whole(&store(primary, "p"), Whole::Store(one, primary)));
    assert!(client.send_whole(&store(clipboard, "other"), Whole::Store(two, clipboard)));
    assert!(client.send_whole(&load(1), Whole::Load(one, clipboard)));
    assert!(client.send_whole(&store(clipboard, "newer"), Whole::Store(one, clipboard)));
    assert!(client.send_whole(&load(2), Whole::Load(one, clipboard)));
    let expected = [
        DaemonMessage::Synced,
        store(clipboard, "newer"),
        store(primary, "p"),
        store(clipboard, "other"),
        load(2),
    ];
    assert_eq!(drain(&mut client, &wire), expected);
    assert_eq!(totals.all(), 0);
}

/// An ordinary message of about 60 KB.
fn event() -> DaemonMessage {
    let event = SessionEvent::Renamed(Text::new("n".repeat(60_000)));
    DaemonMessage::SessionEvent { session_id: SessionId(1), event }
}

/// Whether the daemon drops `client` at its next flush.
fn is_dropped(client: &mut Client) -> bool {
    client.flush() == Received::Gone || client.phase == Phase::Closing
}

fn copy(request: u64) -> DaemonMessage {
    let text = Text::new("c".repeat(MAX_SELECTION_TEXT_BYTES));
    DaemonMessage::SelectionText { request, text, is_truncated: false }
}

/// `docs/03` §2: whatever three clients that read nothing are sent, copies included, all of it
/// together stays in the reserve.
#[test]
fn the_output_of_three_slow_clients_never_passes_the_reserve() {
    let totals = Arc::<Outputs>::default();
    let mut clients: Vec<_> = (0..3).map(|_| stuck_client(&totals).0).collect();
    for request in 0..40 {
        for client in &mut clients {
            let _queued = client.send_whole(&copy(request), Whole::Copy(request));
            assert!(totals.all() <= TOTAL_OUTBOX_BYTES, "{} after a copy", totals.all());
            client.send(&event());
            assert!(totals.all() <= TOTAL_OUTBOX_BYTES, "{} after an event", totals.all());
        }
    }
}

/// Ordinary output takes the room of the copies that wait, of every client: each copy is
/// answered empty and truncated instead, once, and nobody is disconnected.
#[test]
fn waiting_copies_give_their_room_to_ordinary_output() {
    let totals = Arc::<Outputs>::default();
    let (mut first, first_wire) = stuck_client(&totals);
    let (mut second, second_wire) = stuck_client(&totals);
    first.send(&DaemonMessage::Synced);
    assert!(first.send_whole(&copy(1), Whole::Copy(1))); // waits behind the message before it
    assert!(second.send_whole(&copy(2), Whole::Copy(2))); // at the head, not a byte written
    for _ in 0..15 {
        first.send(&event());
        second.send(&event());
        assert!(totals.all() <= TOTAL_OUTBOX_BYTES);
    }
    for (client, wire, request) in [(&mut first, first_wire, 1), (&mut second, second_wire, 2)] {
        assert!(!is_dropped(client));
        let got = drain(client, &wire);
        assert_eq!(got.iter().filter(|m| **m == event()).count(), 15);
        let text = Text::new("");
        let refused = DaemonMessage::SelectionText { request, text, is_truncated: true };
        let answers = got.iter().filter(|m| matches!(m, DaemonMessage::SelectionText { .. }));
        assert_eq!(answers.collect::<Vec<_>>(), [&refused]);
    }
    assert_eq!(totals.all(), 0);
}

/// With nothing left to give up, the client that reads least goes, not the one that reads.
#[test]
fn the_client_with_the_largest_backlog_is_dropped_for_one_that_reads() {
    let totals = Arc::<Outputs>::default();
    let (mut worst, _full) = stuck_client(&totals);
    let (mut slow, _full) = stuck_client(&totals);
    let (mut reader, wire) = stuck_client(&totals);
    for _ in 0..17 {
        worst.send(&event());
    }
    for _ in 0..16 {
        slow.send(&event());
    }
    reader.send(&copy_at_the_cap()); // any message the rest of the reserve does not take
    assert!(totals.all() <= TOTAL_OUTBOX_BYTES);
    assert!(is_dropped(&mut worst) && !is_dropped(&mut slow) && !is_dropped(&mut reader));
    assert_eq!(drain(&mut reader, &wire), [copy_at_the_cap()]);
}

/// A key clears little memory, a large message is read in large pieces, and none is cut.
#[test]
fn the_first_read_of_a_turn_is_small() {
    let (mut client, wire) = stuck_client(&Arc::default());
    let input = |bytes: usize| ClientMessage::Input {
        session_id: SessionId(1),
        bytes: ferrum_proto::Bytes::new(vec![b'x'; bytes]),
    };
    for (bytes, capacity) in [(1, FIRST_READ_BYTES * 2), (300_000, usize::MAX), (1, usize::MAX)] {
        encode_frame(&input(bytes), &mut wire.pipe().input).unwrap();
        assert_eq!(client.receive(), Received::Open);
        assert!(client.inbox.capacity() <= capacity, "{}", client.inbox.capacity());
        assert_eq!(client.next_message().unwrap(), Some(input(bytes)));
        assert!(!client.has_input());
    }
}
