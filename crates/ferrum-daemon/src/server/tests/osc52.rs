//! OSC 52 between a program and the clients (`docs/10` §3 item 4). On the echo PTY the answer
//! to a read comes back as output: a write of the same text, which the clients get.

use ferrum_proto::{ClipboardRequest, ClipboardTarget};
use ferrum_vt::Reflowed;

use super::*;

const READ: &str = "\x1b]52;c;?\x07";
const READ_PRIMARY: &str = "\x1b]52;p;?\x07";

fn stores(client: &TestClient) -> Vec<(ClipboardTarget, String)> {
    let stores = client.got.iter().filter_map(|m| match m {
        DaemonMessage::Clipboard { request: ClipboardRequest::Store { target, text }, .. } => {
            Some((*target, text.as_str().to_owned()))
        }
        _ => None,
    });
    stores.collect()
}

/// The program asks to read the clipboard; the number of its request.
pub(super) fn ask(rig: &mut Rig, client: &mut TestClient, session_id: SessionId) -> u64 {
    ask_with(rig, client, (session_id, READ))
}

/// The program asks with the sequence `read`.
fn ask_with(rig: &mut Rig, client: &mut TestClient, (session_id, read): (SessionId, &str)) -> u64 {
    rig.send(client, &ClientMessage::Input { session_id, bytes: Bytes::new(read.as_bytes()) });
    let load = rig.wait(client, "a read", |m| {
        matches!(m, DaemonMessage::Clipboard { request: ClipboardRequest::Load { .. }, .. })
    });
    let DaemonMessage::Clipboard { request: ClipboardRequest::Load { request, .. }, .. } = load
    else {
        unreachable!()
    };
    request
}

fn allow(rig: &mut Rig, client: &TestClient, (session_id, request): (SessionId, u64), text: &str) {
    let text = Text::new(text);
    rig.send(client, &ClientMessage::ClipboardReply { session_id, request, text });
}

/// The user's approval is of the read they saw: a newer one is not answered with it.
#[test]
fn an_approval_answers_only_the_read_it_was_given_for() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let first = ask(&mut rig, &mut client, session);
    let second = ask(&mut rig, &mut client, session);
    assert_ne!(first, second);
    allow(&mut rig, &client, (session, first), "for the first");
    allow(&mut rig, &client, (session, second), "for the second");
    allow(&mut rig, &client, (session, second), "again");
    rig.print(&client, session, "END", "END");
    client.receive();
    assert_eq!(stores(&client), [(ClipboardTarget::Clipboard, "for the second".into())]);
}

/// Each clipboard has its own waiting read: a read of one never takes the place of the other's,
/// so the one the user approved is answered.
#[test]
fn a_read_of_another_clipboard_does_not_silence_the_first() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let first = ask(&mut rig, &mut client, session);
    let other = ask_with(&mut rig, &mut client, (session, READ_PRIMARY));
    // Both answers also wait side by side while the terminal is lent to a reflow.
    let term = rig.daemon.sessions.get_mut(&session).unwrap().term.take();
    allow(&mut rig, &client, (session, first), "clipboard");
    allow(&mut rig, &client, (session, other), "primary");
    rig.turn();
    rig.daemon.returned(session, term, Reflowed::Complete);
    rig.print(&client, session, "END", "END");
    client.receive();
    let expected = [
        (ClipboardTarget::Clipboard, "clipboard".to_owned()),
        (ClipboardTarget::Primary, "primary".to_owned()),
    ];
    assert_eq!(stores(&client), expected);
}

/// Reads of both clipboards in one output of the program both reach the client.
#[test]
fn reads_of_both_clipboards_in_one_output_both_reach_the_client() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.print(&client, session, &format!("{READ_PRIMARY}{READ}{READ_PRIMARY}END"), "END");
    client.receive();
    let loads = client.got.iter().filter_map(|m| match m {
        DaemonMessage::Clipboard { request: ClipboardRequest::Load { target, .. }, .. } => {
            Some(*target)
        }
        _ => None,
    });
    let expected = [ClipboardTarget::Clipboard, ClipboardTarget::Primary];
    assert_eq!(loads.collect::<Vec<_>>(), expected);
}

/// The answer waits for a terminal lent to a reflow instead of being lost.
#[test]
fn an_answer_allowed_during_a_reflow_is_delivered_after_it() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let request = ask(&mut rig, &mut client, session);
    let term = rig.daemon.sessions.get_mut(&session).unwrap().term.take();
    allow(&mut rig, &client, (session, request), "late");
    rig.turn();
    rig.daemon.returned(session, term, Reflowed::Complete);
    rig.wait(&mut client, "the answer", |m| matches!(m, DaemonMessage::Clipboard { .. }));
    assert_eq!(stores(&client), [(ClipboardTarget::Clipboard, "late".into())]);
}

/// Several requests of one read of the PTY all reach the client.
#[test]
fn writes_and_a_read_in_one_output_all_reach_the_client() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let all = format!("\x1b]52;c;b25l\x07\x1b]52;p;dHdv\x07{READ}END");
    rig.print(&client, session, &all, "END");
    client.receive();
    let expected = [
        (ClipboardTarget::Clipboard, "one".to_owned()),
        (ClipboardTarget::Primary, "two".to_owned()),
    ];
    assert_eq!(stores(&client), expected);
    assert!(rig.daemon.sessions[&session].pending_reads.clipboard.is_some());
}

/// A client that negotiated less than 1.4 neither selects nor answers a read.
#[test]
fn a_1_3_client_cannot_select_or_answer_a_read() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let mut old = rig.connect(ProtocolVersion { major: 1, minor: 3 });
    rig.attach(&mut old, session);
    let request = ask(&mut rig, &mut client, session);
    allow(&mut rig, &old, (session, request), "from 1.3");
    let start = client.start(0, 0, SelectionKind::Line);
    rig.select(&old, session, start);
    rig.turn();
    assert!(rig.daemon.sessions[&session].pending_reads.clipboard.is_some(), "still waiting");
    assert!(rig.daemon.clients[&old.id].views[&session].selection.is_none());
    old.receive();
    assert!(!old.got.iter().any(|m| matches!(m, DaemonMessage::ScreenTop { .. })));
}
