//! Searching by stable lines and listing prompts (protocol 1.5).

use ferrum_proto::{FindOutcome, SearchOptions, StableMatch};

use super::*;

/// Lines past which a reflow goes to the worker, with room.
const LONG: usize = 1_500;
const PROMPT: &str = "\x1b]133;A\x07$ ";

fn rig() -> (Rig, TestClient, SessionId) {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    (rig, client, session)
}

fn find(session_id: SessionId, request: u64, query: &str) -> ClientMessage {
    let options = SearchOptions { is_regex: true, ..SearchOptions::default() };
    ClientMessage::Find { session_id, request, query: Text::new(query), options }
}

/// The numbering, outcome and matches that answered `number`.
fn matches(
    rig: &mut Rig,
    client: &mut TestClient,
    number: u64,
) -> (u32, FindOutcome, Vec<StableMatch>) {
    let answer = rig.wait(
        client,
        "matches",
        |m| matches!(m, DaemonMessage::Matches { request, .. } if *request == number),
    );
    let DaemonMessage::Matches { numbering, outcome, matches, .. } = answer else { unreachable!() };
    (numbering, outcome, matches.into_vec())
}

fn is_prompts(message: &DaemonMessage, number: u64) -> bool {
    matches!(message, DaemonMessage::Prompts { request, .. } if *request == number)
}

#[test]
fn matches_name_stable_lines_and_keep_them_while_output_scrolls() {
    let (mut rig, mut client, session) = rig();
    rig.print(&client, session, "one\r\ntwo\r\nthree", "three");
    rig.send(&client, &find(session, 1, "(two|three)"));
    let (numbering, outcome, before) = matches(&mut rig, &mut client, 1);
    let (seen, top) = client.top();
    assert_eq!((numbering, outcome), (seen, FindOutcome::Complete));
    let two = StableMatch { line: top + 1, col: 0, end_line: top + 1, end_col: 3 };
    assert_eq!(before[0], two);
    rig.print(&client, session, "\r\na\r\nb\r\nc\r\nd\r\nlast", "last");
    rig.send(&client, &find(session, 2, "(two|three)"));
    let after = matches(&mut rig, &mut client, 2).2;
    assert_eq!(after, before, "the same lines, now in the history");
}

#[test]
fn an_invalid_expression_is_told_from_no_match() {
    let (mut rig, mut client, session) = rig();
    rig.send(&client, &find(session, 1, "("));
    assert_eq!(matches(&mut rig, &mut client, 1).1, FindOutcome::InvalidPattern);
    rig.send(&client, &find(session, 2, "nothing"));
    let (_, outcome, found) = matches(&mut rig, &mut client, 2);
    assert_eq!((outcome, found), (FindOutcome::Complete, Vec::new()));
}

#[test]
fn every_prompt_request_is_answered() {
    let (mut rig, mut client, session) = rig();
    let text = format!("{PROMPT}a\r\n1\r\n{PROMPT}b\r\n2\r\n3\r\n4\r\n{PROMPT}last");
    rig.print(&client, session, &text, "last");
    // Sent together: the first runs, the ones after it wait in one place.
    for request in 1..=5 {
        rig.send(&client, &ClientMessage::ListPrompts { session_id: session, request, line: 2 });
    }
    // A replaced request is answered at once, so the answers come in any order.
    let new = client.got.len();
    rig.until("every answer", |_| {
        client.receive();
        (1..=5).all(|request| client.got[new..].iter().any(|m| is_prompts(m, request)))
    });
    let last = client.got.iter().find(|m| is_prompts(m, 5)).cloned();
    let Some(DaemonMessage::Prompts { previous, next, lines, first_line, .. }) = last else {
        unreachable!()
    };
    assert_eq!((previous, next, first_line), (Some(0), Some(6), 0));
    assert_eq!(lines.into_vec(), [0, 2, 6]);
}

/// A request that comes while the terminal is lent to a reflow is answered with the lines after
/// it.
#[test]
fn requests_wait_for_a_reflow() {
    let (mut rig, mut client, session) = rig();
    let long = "a line of the test\r\n".repeat(LONG);
    rig.print(&client, session, &format!("{long}{PROMPT}END"), "END");
    let viewport = Viewport { cols: 11, rows: 5 };
    rig.send(&client, &ClientMessage::Resize { session_id: session, viewport });
    rig.send(&client, &find(session, 1, "END"));
    rig.send(&client, &ClientMessage::ListPrompts { session_id: session, request: 2, line: 0 });
    // The two answers may come in one turn.
    let found = |m: &DaemonMessage| match m {
        DaemonMessage::Matches { request: 1, matches, .. } => matches.as_slice().len() == 1,
        _ => false,
    };
    rig.until("both answers", |_| {
        client.receive();
        client.got.iter().any(found) && client.got.iter().any(|m| is_prompts(m, 2))
    });
}

/// A client that negotiated less never gets the messages of 1.5.
#[test]
fn an_older_client_is_not_answered() {
    let mut rig = Rig::new();
    let mut client = rig.connect(ProtocolVersion { major: 1, minor: 4 });
    let session = rig.session(&mut client);
    rig.send(&client, &find(session, 1, "x"));
    rig.send(&client, &ClientMessage::ListPrompts { session_id: session, request: 2, line: 0 });
    let options = SearchOptions::default();
    let search = ClientMessage::Search { session_id: session, query: Text::new("x"), options };
    rig.send(&client, &search);
    rig.wait(&mut client, "the 1.1 answer", |m| matches!(m, DaemonMessage::SearchResults { .. }));
    let newer = |m: &DaemonMessage| {
        matches!(m, DaemonMessage::Matches { .. } | DaemonMessage::Prompts { .. })
    };
    assert!(!client.got.iter().any(newer));
}

/// A restart keeps the screen, so it keeps what was asked about it too.
#[test]
fn requests_that_wait_survive_a_restart() {
    let (mut rig, mut client, session) = rig();
    let long = "a line of the test\r\n".repeat(LONG);
    rig.print(&client, session, &format!("{long}{PROMPT}END"), "END");
    let viewport = Viewport { cols: 11, rows: 5 };
    rig.send(&client, &ClientMessage::Resize { session_id: session, viewport });
    rig.turn();
    // Handled in the turn that lent the terminal, so they wait for it.
    let lent = rig.daemon.sessions.get_mut(&session).unwrap();
    assert!(lent.term.is_none());
    lent.status = ferrum_proto::SessionStatus::Exited { code: None }; // only those restart
    for message in [
        find(session, 1, "END"),
        ClientMessage::ListPrompts { session_id: session, request: 2, line: 0 },
        ClientMessage::Restart { session_id: session },
    ] {
        rig.daemon.handle_request(client.id, message);
    }
    let found = |m: &DaemonMessage| matches!(m, DaemonMessage::Matches { request: 1, .. });
    rig.until("both answers", |_| {
        client.receive();
        client.got.iter().any(found) && client.got.iter().any(|m| is_prompts(m, 2))
    });
}

/// Closing the search bar sends an empty query: the search under way stops and is not answered.
#[test]
fn an_empty_query_ends_the_search_under_way() {
    let (mut rig, mut client, session) = rig();
    let line = "a".repeat(100_000); // one logical line, slow for the expression
    rig.print(&client, session, &format!("{line}END"), "END");
    rig.send(&client, &find(session, 1, ".*z|a"));
    rig.turn();
    rig.send(&client, &find(session, 2, ""));
    rig.send(&client, &ClientMessage::ListPrompts { session_id: session, request: 3, line: 0 });
    let begun = Instant::now();
    rig.until("the worker to be free", |_| {
        client.receive();
        client.got.iter().any(|m| is_prompts(m, 3))
    });
    assert!(begun.elapsed() < DEADLINE / 4, "{:?}", begun.elapsed());
    assert!(!client.got.iter().any(|m| matches!(m, DaemonMessage::Matches { .. })));
}
