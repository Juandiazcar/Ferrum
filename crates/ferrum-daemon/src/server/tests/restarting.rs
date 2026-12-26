//! Sessions that ended or never started, and starting them again (`FR-SESS-006`, `docs/09` §12).

use ferrum_proto::{ProgressState, SESSION_STATE_MINOR, SessionStatus};
use ferrum_vt::{EventSink as _, Mode};

use super::*;

/// Every event of `session_id` that `pick` takes.
pub(super) fn events<T>(client: &TestClient, pick: impl Fn(&SessionEvent) -> Option<T>) -> Vec<T> {
    let of = |message: &DaemonMessage| match message {
        DaemonMessage::SessionEvent { event, .. } => pick(event),
        _ => None,
    };
    client.got.iter().filter_map(of).collect()
}

fn failures(client: &TestClient) -> Vec<(String, String)> {
    events(client, |event| match event {
        SessionEvent::StartFailed { reason, command, .. } => {
            Some((reason.as_str().to_owned(), command.as_str().to_owned()))
        }
        _ => None,
    })
}

fn commands(client: &TestClient) -> Vec<bool> {
    events(client, |event| match event {
        SessionEvent::Command { is_running } => Some(*is_running),
        _ => None,
    })
}

/// Ends the program of `session` and starts it again.
pub(super) fn restart(rig: &mut Rig, client: &mut TestClient, session: SessionId) {
    rig.daemon.sessions.get_mut(&session).unwrap().status = SessionStatus::Exited { code: Some(0) };
    let before = client.got.len();
    rig.send(client, &ClientMessage::Restart { session_id: session });
    rig.until("the session again", |_| {
        client.receive();
        client.got[before..].iter().any(|m| {
            matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Created(_), .. })
        })
    });
}

#[test]
fn a_restarted_program_has_the_size_shown_and_none_of_the_modes_left_on() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let left_on = "kept\r\npart\x1b[?1049h\x1b[?1003h\x1b[?2004h\x1b[>1u\x1b[?25lvim";
    rig.print(&client, session, left_on, "vim");
    restart(&mut rig, &mut client, session);
    rig.print(&client, session, "new", "new");
    let running = &rig.daemon.sessions[&session];
    let size = running.pty.as_ref().unwrap().resize.size();
    assert_eq!((size.cols.get(), size.rows.get()), (SCREEN.cols, SCREEN.rows));
    let term = running.term.as_deref().unwrap();
    assert_eq!(term.modes(), Mode::default());
    assert!(term.keyboard_flags().is_empty());
    let dump = term.dump();
    let rows = ["|kept ", "|part ", "|new "].map(|text| dump.find(text));
    assert!(rows.iter().all(Option::is_some) && rows.is_sorted(), "{dump}");
}

/// The answers to what the old program asked are not typed into the new one.
#[test]
fn a_restarted_program_gets_no_answer_of_the_last_one() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let term = rig.daemon.sessions.get_mut(&session).unwrap().term.as_deref_mut().unwrap();
    term.sink_mut().event(ferrum_vt::Event::Reply(b"answer"));
    restart(&mut rig, &mut client, session);
    rig.print(&client, session, "new", "new");
    let dump = rig.daemon.sessions[&session].term.as_deref().unwrap().dump();
    assert!(!dump.contains("answer"), "{dump}");
}

/// The terminal comes back from the worker with what the old program left, after the new one began.
#[test]
fn a_program_restarted_during_a_reflow_goes_on_with_the_terminal_that_comes_back() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let history = "a line of the test\r\n".repeat(2_000);
    rig.print(&client, session, &format!("{history}\x1b[?1003hold"), "old");
    let viewport = Viewport { cols: 11, rows: 5 };
    rig.send(&client, &ClientMessage::Resize { session_id: session, viewport });
    rig.turn();
    let lent = rig.daemon.sessions.get_mut(&session).unwrap();
    assert!(lent.term.is_none());
    lent.status = SessionStatus::Exited { code: Some(0) };
    let input = ClientMessage::Input { session_id: session, bytes: Bytes::new(b"new".as_slice()) };
    for message in [ClientMessage::Restart { session_id: session }, input] {
        rig.daemon.handle_request(client.id, message);
    }
    rig.until("the new program's output", |rig| {
        let term = rig.daemon.sessions[&session].term.as_deref();
        term.is_some_and(|term| term.dump().contains("|new "))
    });
    let term = rig.daemon.sessions[&session].term.as_deref().unwrap();
    assert!(term.dump().contains("|old "), "{}", term.dump());
    assert_eq!(term.modes(), Mode::default());
    assert!(term.scrollback().len() > 2_000, "its history too");
}

#[test]
fn a_program_that_cannot_start_tells_why_and_can_be_retried() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let mut old =
        rig.connect(ProtocolVersion { minor: SESSION_STATE_MINOR - 1, ..PROTOCOL_VERSION });
    rig.daemon.config.default_shell = "no\0shell".into();
    let session = rig.session(&mut client);
    let reason = "invalid spawn request: NUL byte in the program or an argument";
    let expected = [(reason.to_owned(), "no\0shell".to_owned())];
    assert_eq!(failures(&client), expected);
    old.receive();
    assert!(failures(&old).is_empty(), "an older client cannot read it");
    let mut late = rig.connect(PROTOCOL_VERSION);
    late.receive();
    assert_eq!(failures(&late), expected, "a client that comes later is told too");
    rig.daemon.config.default_shell = "echo".into();
    restart(&mut rig, &mut client, session);
    assert_eq!(rig.daemon.sessions[&session].status, SessionStatus::Running);
    assert_eq!(failures(&client).len(), 1, "it started");
}

#[test]
fn a_command_of_the_shell_is_told_when_it_begins_and_ends() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.print(&client, session, "\x1b]133;A\x07$ \x1b]133;C\x07one", "one");
    let mut late = rig.connect(PROTOCOL_VERSION);
    late.receive();
    assert_eq!(commands(&late), [true], "part of the state");
    rig.print(&client, session, "\x1b]133;D;0\x07\x1b]133;A\x07two", "two");
    client.receive();
    assert_eq!(commands(&client), [true, false], "each change once");
}

#[test]
fn the_progress_is_told_once_and_to_clients_that_come_later() {
    let progress = |client: &TestClient| {
        events(client, |event| match event {
            SessionEvent::Progress { state, value } => Some((*state, value.get())),
            _ => None,
        })
    };
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.print(&client, session, "\x1b]9;4;2;40\x07\x1b]9;4;2;40\x07one", "one");
    let mut late = rig.connect(PROTOCOL_VERSION);
    late.receive();
    assert_eq!(progress(&late), [(ProgressState::Error, 40)], "part of the state");
    rig.print(&client, session, "\x1b]9;4;2;40\x07two\x1b]9;4;0\x07three", "three");
    client.receive();
    let told = progress(&client);
    assert_eq!(told, [(ProgressState::Error, 40), (ProgressState::Remove, 0)], "each change once");
    let mut late = rig.connect(PROTOCOL_VERSION);
    late.receive();
    assert_eq!(progress(&late), [], "over");
    rig.print(&client, session, "\x1b]9;4;1;7\x07four", "four");
    restart(&mut rig, &mut client, session);
    assert_eq!(rig.daemon.sessions[&session].progress, None, "the new program has none");
}
