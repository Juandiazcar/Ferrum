//! Selecting and copying (protocol 1.4): the lines a client means, the renumbering of a resize,
//! long logical lines, and an answer for every copy.

use ferrum_proto::SelectionSpan;

use super::*;

/// Lines past which a reflow goes to the worker, with room.
const LONG: usize = 1_500;

fn rig() -> (Rig, TestClient, SessionId) {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    (rig, client, session)
}

fn last_span(client: &mut TestClient) -> Option<SelectionSpan> {
    client.receive();
    client.got.iter().rev().find_map(|m| match m {
        DaemonMessage::Selection { span, .. } => Some(*span),
        _ => None,
    })?
}

fn copy_request(session_id: SessionId, request: u64) -> ClientMessage {
    ClientMessage::CopySelection { session_id, request }
}

/// The click lands on the text the client shows, whatever scrolled since its frame.
#[test]
fn a_click_selects_the_line_the_client_shows() {
    let (mut rig, mut client, session) = rig();
    rig.print(&client, session, "one\r\ntwo\r\nthree", "three");
    client.receive();
    let seen = client.start(1, 0, SelectionKind::Line);
    rig.print(&client, session, "\r\na\r\nb\r\nc\r\nd\r\nlast", "last");
    client.receive();
    assert_ne!(client.start(1, 0, SelectionKind::Line), seen, "the client's top moved");
    rig.select(&client, session, seen);
    assert_eq!(rig.copy(&mut client, session, 1), ("two".into(), false));
    // The hostile ends of the numbers, and a numbering that is not the session's.
    let (numbering, _) = client.top();
    let point = |numbering, line| StablePoint { numbering, line, col: u16::MAX };
    let start = SelectAction::Start { point: point(numbering, 0), kind: SelectionKind::Simple };
    rig.select(&client, session, start);
    rig.select(&client, session, SelectAction::Extend(point(numbering, u64::MAX)));
    assert_eq!(rig.copy(&mut client, session, 2).0, "\ntwo\nthree\na\nb\nc\nd\nlast");
    rig.select(&client, session, SelectAction::Extend(point(numbering + 1, 0)));
    assert_eq!(rig.copy(&mut client, session, 3).0, "\ntwo\nthree\na\nb\nc\nd\nlast");
}

/// Frames of a screen that does not scroll carry no number: only a change is sent.
#[test]
fn the_top_row_is_numbered_again_only_when_it_moved() {
    let (mut rig, mut client, session) = rig();
    let tops = |client: &mut TestClient| {
        client.receive();
        client.got.iter().filter(|m| matches!(m, DaemonMessage::ScreenTop { .. })).count()
    };
    let before = tops(&mut client);
    rig.print(&client, session, "one", "one");
    rig.print(&client, session, " two", "two");
    assert_eq!(tops(&mut client), before);
    rig.print(&client, session, "\r\n\r\n\r\n\r\n\r\nlast", "last");
    assert!(tops(&mut client) > before);
}

/// No selection is made or kept while the lines get new numbers, and the old numbers are not
/// taken for new ones.
#[test]
fn a_selection_never_survives_a_renumbering() {
    let (mut rig, mut client, session) = rig();
    let long = "a line of the test\r\n".repeat(LONG);
    rig.print(&client, session, &(long + "END"), "END");
    client.receive();
    let old = client.start(1, 0, SelectionKind::Line);
    rig.select(&client, session, old);
    assert!(last_span(&mut client).is_some());
    let viewport = Viewport { cols: 11, rows: 5 };
    rig.send(&client, &ClientMessage::Resize { session_id: session, viewport });
    rig.select(&client, session, old); // read in the same turn as the resize
    let selected = |rig: &Rig| rig.daemon.clients[&client.id].views[&session].selection.is_some();
    assert!(!selected(&rig), "asked for between the resize and the reflow");
    rig.until("the reflow", |rig| {
        assert!(!selected(rig));
        !rig.daemon.sessions[&session].is_renumbering()
    });
    rig.select(&client, session, old);
    assert!(!selected(&rig), "a line number from before the reflow");
    rig.turn();
    client.receive();
    let new = client.start(1, 0, SelectionKind::Line);
    assert_ne!(client.top().0, 0, "another numbering");
    rig.select(&client, session, new);
    assert!(last_span(&mut client).is_some());
}

/// Between two slices of a reflow the terminal is here but its lines are not final.
#[test]
fn nothing_is_selected_between_two_slices_of_a_reflow() {
    let (mut rig, mut client, session) = rig();
    rig.turn();
    client.receive();
    let start = client.start(0, 0, SelectionKind::Line);
    for (resume, selects) in [(Some(Duration::ZERO), false), (None, true)] {
        rig.daemon.sessions.get_mut(&session).unwrap().reflow_resume = resume;
        rig.daemon.select(client.id, session, start);
        let selection = &rig.daemon.clients[&client.id].views[&session].selection;
        assert_eq!(selection.is_some(), selects);
    }
}

/// Copy-on-select on Linux asks twice at once (the primary selection, then the clipboard).
#[test]
fn every_copy_gets_its_own_answer() {
    let (mut rig, mut client, session) = rig();
    rig.print(&client, session, "word", "word");
    client.receive();
    rig.select(&client, session, client.start(0, 1, SelectionKind::Word));
    client.wire.pipe().room = 0; // the client is behind
    for request in 0..100 {
        rig.send(&client, &copy_request(session, request));
    }
    rig.send(
        &client,
        &ClientMessage::SelectStable { session_id: session, action: SelectAction::Clear },
    );
    for _ in 0..10 {
        rig.turn();
    }
    client.wire.pipe().room = usize::MAX;
    rig.until("the answers", |_| {
        client.receive();
        (0..100).all(|request| client.got.iter().any(|m| answers(m, request)))
    });
    let given = |request| client.answer(request) == ("word".into(), false);
    let refused = |request| client.answer(request) == (String::new(), true);
    assert!((0..100).all(|request| given(request) || refused(request)));
    assert!((0..64).all(given), "the clear came after them");
    assert!((70..100).all(refused), "the queue is bounded");
}

/// A triple-click on a line longer than the I/O thread walks: the worker finds its ends, a drag
/// and a copy asked for meanwhile wait for it.
#[test]
fn a_long_logical_line_is_selected_whole_by_the_worker() {
    let (mut rig, mut client, session) = rig();
    let long = "x".repeat(20 * 3_000);
    rig.print(&client, session, &format!("first\r\n{long}\r\nlast"), "last");
    client.receive();
    let start = client.start(1, 3, SelectionKind::Line);
    rig.send(&client, &ClientMessage::SelectStable { session_id: session, action: start });
    assert_eq!(rig.copy(&mut client, session, 1), (long.clone(), false));
    rig.turn();
    let span = last_span(&mut client).expect("the line is painted");
    assert_eq!((span.end.line - span.start.line, span.start.col), (2_999, 0));
    // Dragged down to the last line while the worker walks again.
    rig.send(&client, &ClientMessage::SelectStable { session_id: session, action: start });
    let down = SelectAction::Extend(client.point(4, 0));
    rig.send(&client, &ClientMessage::SelectStable { session_id: session, action: down });
    assert_eq!(rig.copy(&mut client, session, 2), (format!("{long}\nlast"), false));
    // A new click while it walks: the copy asked for before it is refused, not of other text.
    rig.send(&client, &ClientMessage::SelectStable { session_id: session, action: start });
    rig.send(&client, &copy_request(session, 3));
    let word = client.start(4, 0, SelectionKind::Word);
    rig.send(&client, &ClientMessage::SelectStable { session_id: session, action: word });
    assert_eq!(rig.copy(&mut client, session, 4), ("last".into(), false));
    assert_eq!(client.answer(3), (String::new(), true));
}

/// `docs/02` §4: the bytes of a message never change within a major version. These are the
/// `Select` frames a UI of 1.0 to 1.3 encodes (`fixtures/proto/client.hex`): ignored, as then.
#[test]
fn the_select_of_a_1_3_client_keeps_it_connected_and_selects_nothing() {
    for minor in [3, PROTOCOL_VERSION.minor] {
        let mut rig = Rig::new();
        let mut client = rig.connect(ProtocolVersion { major: 1, minor });
        let session = rig.session(&mut client);
        rig.print(&client, session, "word", "word");
        let id = u8::try_from(session.0).unwrap();
        assert!(id < 0x80, "one byte on the wire");
        let start = [6, 0, 0, 0, 0x06, id, 0x00, 0x05, 0x09, 0x01];
        let extend = [5, 0, 0, 0, 0x06, id, 0x01, 0x05, 0x09];
        let clear = [3, 0, 0, 0, 0x06, id, 0x02];
        client.wire.pipe().input.extend([&start[..], &extend, &clear, &start].concat());
        rig.daemon.clients.get_mut(&client.id).unwrap().readable = true;
        rig.turn();
        rig.print(&client, session, " more", "more"); // still connected and served
        assert!(rig.daemon.clients[&client.id].views[&session].selection.is_none());
        assert_eq!(last_span(&mut client), None);
    }
}

/// A copy refused right after the one before it was written out is answered in that same turn:
/// nothing would wake the loop for it.
#[test]
fn an_answer_is_never_left_unsent_when_the_loop_sleeps() {
    let (mut rig, mut client, session) = rig();
    rig.print(&client, session, "word", "word");
    client.receive();
    rig.select(&client, session, client.start(0, 1, SelectionKind::Word));
    client.wire.pipe().room = 0;
    rig.send(&client, &copy_request(session, 1));
    rig.until("the first copy", |rig| rig.daemon.clients[&client.id].holds_copy());
    rig.send(&client, &copy_request(session, 2));
    rig.turn();
    rig.daemon.renumbered(session); // the second one's lines are no longer known
    client.wire.pipe().room = usize::MAX;
    rig.turn();
    assert_eq!(rig.daemon.clients[&client.id].pending(), 0, "nothing is left to write");
    client.receive();
    assert_eq!(client.answer(1), ("word".into(), false));
    assert_eq!(client.answer(2), (String::new(), true));
}
