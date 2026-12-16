//! The selection and the clipboard over a real session (protocol 1.4, WP-11): a client's
//! selection is painted back and copied (`FR-TERM-014`, `FR-UI-009`), OSC 52 requests reach the
//! client's policy and an allowed read is answered (`docs/10` §3 item 4, `AC-SEC-01`), and a 1.3
//! client gets none of it.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test code: a failure is a failed test"
)]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;

use std::io::Write;

use ferrum_proto::{
    ClientMessage, ClipboardRequest, ClipboardTarget, DaemonMessage, Point, ProtocolVersion,
    SelectAction, SelectionKind, SelectionShape, SelectionSpan, SessionId, Text,
};
use harness::{Client, Home, kill};

/// The session child (see `support/helper.rs`); ignored when run directly.
#[test]
#[ignore = "the session child of the daemon tests, started by ferrumd"]
fn helper_child() {
    helper::run_if_child_with(osc52);
}

/// `osc52 set`: writes `hello` to the clipboard; `osc52 get`: asks to read it; a line holding an
/// OSC 52 answer is echoed back as `GOT <base64>`.
fn osc52(line: &str, out: &mut dyn Write) -> Option<std::io::Result<()>> {
    let answer = match line {
        "osc52 set" => write!(out, "\x1b]52;c;aGVsbG8=\x07"),
        "osc52 get" => write!(out, "\x1b]52;c;?\x07READING\r\n"),
        _ => {
            let (_, rest) = line.split_once("]52;c;")?;
            let payload: String = rest.chars().take_while(char::is_ascii_alphanumeric).collect();
            write!(out, "GOT {payload}\r\n")
        }
    };
    Some(answer.and_then(|()| out.flush()))
}

/// A session showing `LINE0`..`LINE2`, and the screen row of `LINE1`.
fn session_with_lines(client: &mut Client, home: &Home) -> (SessionId, i32) {
    let project = client.create_project(&home.dir("data"));
    let session = client.create_session(project);
    client.attach(session, 0);
    client.wait_text(session, "READY", |text| text.contains("READY"));
    client.type_line(session, "lines 3");
    client.wait_text(session, "DONE3", |text| text.contains("DONE3"));
    let text = client.mirrors[&session].text();
    let row = text.lines().position(|line| line == "LINE1").unwrap();
    (session, i32::try_from(row).unwrap())
}

fn select(client: &mut Client, session: SessionId, action: SelectAction) {
    client.send(&ClientMessage::Select { session_id: session, action });
}

fn wait_span(client: &mut Client) -> Option<SelectionSpan> {
    let message = client.wait_for("a selection", |m| matches!(m, DaemonMessage::Selection { .. }));
    let DaemonMessage::Selection { span, .. } = message else { unreachable!() };
    span
}

fn copy(client: &mut Client, session: SessionId, request: u64) -> String {
    client.send(&ClientMessage::CopySelection { session_id: session, request });
    let message = client.wait_for(
        "the selection's text",
        |m| matches!(m, DaemonMessage::SelectionText { request: r, .. } if *r == request),
    );
    let DaemonMessage::SelectionText { text, is_truncated, .. } = message else { unreachable!() };
    assert!(!is_truncated);
    text.as_str().to_owned()
}

#[test]
fn a_selection_is_painted_back_and_copied() {
    let home = Home::new("clip");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let (session, row) = session_with_lines(&mut client, &home);
    let start = Point { line: row, col: 0 };
    select(&mut client, session, SelectAction::Start { point: start, kind: SelectionKind::Simple });
    select(&mut client, session, SelectAction::Extend(Point { line: row + 1, col: 2 }));
    let end = Point { line: row + 1, col: 2 };
    let mut span = wait_span(&mut client);
    while span.is_some_and(|span| span.end != end) {
        span = wait_span(&mut client); // the frame after the start, then the one after the end
    }
    assert_eq!(span, Some(SelectionSpan { start, end, shape: SelectionShape::Linear }));
    assert_eq!(copy(&mut client, session, 1), "LINE1\nLIN");
    // A double-click takes the word; a clear ends the selection.
    let word =
        SelectAction::Start { point: Point { line: row, col: 2 }, kind: SelectionKind::Word };
    select(&mut client, session, word);
    assert_eq!(copy(&mut client, session, 2), "LINE1");
    select(&mut client, session, SelectAction::Clear);
    assert_eq!(copy(&mut client, session, 3), "");
    kill(&mut daemon);
}

#[test]
fn osc_52_reaches_the_client_and_an_allowed_read_is_answered() {
    let home = Home::new("osc52");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let (session, _) = session_with_lines(&mut client, &home);
    client.type_line(session, "osc52 set");
    let store =
        client.wait_for("the OSC 52 write", |m| matches!(m, DaemonMessage::Clipboard { .. }));
    let expected =
        ClipboardRequest::Store { target: ClipboardTarget::Clipboard, text: Text::new("hello") };
    assert_eq!(store, DaemonMessage::Clipboard { session_id: session, request: expected });
    client.type_line(session, "osc52 get");
    // The read goes out before the frame that shows the line printed after it.
    client.wait_text(session, "READING", |text| text.contains("READING"));
    if cfg!(windows) {
        // ConPTY does not pass a program's OSC 52 read on to the terminal (measured on the
        // windows-latest runner, run 49742994118): nothing to answer there.
        assert_eq!(client.clipboard.len(), 1, "ConPTY passed the read on");
        return kill(&mut daemon);
    }
    let load = ClipboardRequest::Load { target: ClipboardTarget::Clipboard };
    assert_eq!(client.clipboard.last(), Some(&load), "the read reached the client");
    let reply = ClientMessage::ClipboardReply { session_id: session, text: Text::new("hi") };
    client.send(&reply);
    client.type_line(session, "");
    client.wait_text(session, "the answer", |text| text.contains("GOT aGk"));
    // A second reply has no read waiting: nothing reaches the program.
    client.send(&reply);
    client.type_line(session, "lines 1");
    client.wait_text(session, "DONE1", |text| text.contains("DONE1"));
    assert_eq!(client.mirrors[&session].text().matches("GOT").count(), 1);
    kill(&mut daemon);
}

#[test]
fn a_1_3_client_gets_no_selection_and_no_clipboard_request() {
    let home = Home::new("clip13");
    let mut daemon = home.start_daemon();
    let mut client = Home::connect_at(&home.run_dir(), ProtocolVersion { major: 1, minor: 3 });
    let (session, row) = session_with_lines(&mut client, &home);
    let start =
        SelectAction::Start { point: Point { line: row, col: 0 }, kind: SelectionKind::Line };
    select(&mut client, session, start);
    client.type_line(session, "osc52 set");
    client.type_line(session, "lines 1");
    client.wait_text(session, "DONE1", |text| text.contains("DONE1"));
    client.type_line(session, "lines 2");
    // Every frame after the select and the OSC 52 write went by: none carried 1.4 messages.
    client.wait_text(session, "DONE2", |text| text.contains("DONE2"));
    assert_eq!(client.selections, 0, "a 1.3 client got a selection or an OSC 52 request");
    kill(&mut daemon);
}
