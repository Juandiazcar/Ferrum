//! The selection and clipboard actions through the app (WP-11, protocol 1.4): a copy asks the
//! daemon for the text and puts its answer on the clipboard through the IPC thread; an allowed
//! OSC 52 read answers the program with the clipboard; a 1.3 daemon is asked for no copy; an
//! auto-scroll arms one wake-up; a session's shell comes from its profile.

use std::time::Instant;

use ferrum_platform::clipboard::Board;
use ferrum_proto::{ClipboardTarget, Point, SelectAction, SelectionKind};
use ferrum_ui::quote::ShellKind;

use super::*;

fn written(h: &Harness, count: usize) -> Vec<(Board, String)> {
    let start = Instant::now();
    loop {
        let written = h.clipboard.written.lock().unwrap().clone();
        if written.len() >= count || start.elapsed() > DEADLINE {
            return written;
        }
        std::thread::yield_now();
    }
}

#[test]
fn a_copy_goes_through_the_daemon_to_the_clipboard() {
    let mut h = harness(4);
    let select =
        SelectAction::Start { point: Point { line: 0, col: 1 }, kind: SelectionKind::Word };
    assert_eq!(h.app.dispatch(Action::Select { session: SessionId(1), action: select }), None);
    let copy = Action::CopySelection { session: SessionId(1), board: ClipboardTarget::Primary };
    assert_eq!(h.app.dispatch(copy), None);
    let sent = h.sent();
    assert_eq!(
        sent.first(),
        Some(&ClientMessage::Select { session_id: SessionId(1), action: select })
    );
    let Some(ClientMessage::CopySelection { session_id: SessionId(1), request }) = sent.get(1)
    else {
        panic!("a copy request: {sent:?}");
    };
    let reply = DaemonMessage::SelectionText {
        request: *request,
        text: Text::new("word"),
        is_truncated: false,
    };
    h.daemon(std::slice::from_ref(&reply));
    assert_eq!(written(&h, 1), [(Board::Primary, "word".to_owned())]);
    h.daemon(&[reply]); // answered already: nothing more
    let unknown =
        DaemonMessage::SelectionText { request: 999, text: Text::new("x"), is_truncated: false };
    h.daemon(&[unknown]);
    // A write of its own after them shows that nothing came between.
    let mark = Action::WriteClipboard { board: ClipboardTarget::Clipboard, text: "mark".into() };
    assert_eq!(h.app.dispatch(mark), None);
    let expected = [(Board::Primary, "word".to_owned()), (Board::Clipboard, "mark".to_owned())];
    assert_eq!(written(&h, 2), expected);
}

#[test]
fn a_1_3_daemon_is_asked_for_no_copy() {
    let mut h = harness(3);
    let copy = Action::CopySelection { session: SessionId(1), board: ClipboardTarget::Clipboard };
    assert_eq!(h.app.dispatch(copy), None);
    assert_eq!(h.sent(), []);
}

/// `docs/10` §3 item 4: an allowed read is answered with the clipboard.
#[test]
fn an_allowed_clipboard_read_answers_the_program() {
    let mut h = harness(4);
    let allow =
        Action::AnswerClipboardRead { session: SessionId(2), board: ClipboardTarget::Clipboard };
    assert_eq!(h.app.dispatch(allow), None);
    let event = loop {
        if let UserEvent::Pasted { token, pasted, next_sweep } =
            h.events.recv_timeout(DEADLINE).unwrap()
        {
            break (token, pasted, next_sweep);
        }
    };
    h.app.pasted(event.0, event.1, event.2);
    let reply =
        ClientMessage::ClipboardReply { session_id: SessionId(2), text: Text::new("pasted") };
    assert_eq!(h.sent(), [reply]);
}

#[test]
fn auto_scroll_arms_one_wake_up_and_shells_come_from_profiles() {
    let mut settings = Settings::default();
    let fish = ferrum_config::Profile::new("fish", "/usr/bin/fish");
    settings.shells.profiles = vec![fish];
    let mut h = harness_with(4, settings);
    let delay = std::time::Duration::from_millis(50);
    assert_eq!(h.app.dispatch(Action::AutoScroll(delay)), None);
    assert!(h.app.pending.auto_scroll_at.is_some());
    assert_eq!(h.app.shell_of(SessionId(7)), ShellKind::Posix, "the login shell, /bin/sh");
    h.app.settings.shells.default_profile = Some("fish".into());
    assert_eq!(h.app.shell_of(SessionId(7)), ShellKind::Fish, "the default profile");
}
