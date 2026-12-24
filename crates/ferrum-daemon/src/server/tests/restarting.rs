//! Sessions that ended or never started, and starting them again (`FR-SESS-006`, `docs/09` §12).

use ferrum_proto::{SESSION_STATE_MINOR, SessionStatus};
use ferrum_vt::Mode;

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
fn restart(rig: &mut Rig, client: &mut TestClient, session: SessionId) {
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
    let left = Mode::ALT_SCREEN | Mode::BRACKETED_PASTE | Mode::MOUSE_TRACKING;
    assert!(!term.modes().intersects(left), "{:?}", term.modes());
    assert!(term.modes().contains(Mode::CURSOR_VISIBLE));
    assert!(term.keyboard_flags().is_empty());
    let dump = term.dump();
    let rows = ["|kept ", "|part ", "|new "].map(|text| dump.find(text));
    assert!(rows.iter().all(Option::is_some) && rows.is_sorted(), "{dump}");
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
