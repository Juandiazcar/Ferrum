//! The selection and clipboard actions through the app (WP-11, protocol 1.4): a copy asks the
//! daemon for the text and puts its answer on the clipboard through the IPC thread; an allowed
//! OSC 52 read answers the program with the clipboard; a 1.3 daemon is asked for no copy and
//! sent no clipboard reply, and a reconnection drops the answers still being read; an
//! auto-scroll arms one wake-up; dropped paths are quoted for the program a session runs.

use std::time::Instant;

use ferrum_platform::clipboard::Board;
use ferrum_proto::{ClipboardTarget, SelectAction, SelectionKind, StablePoint};

use super::seen::{screen, settle, two, typed};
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

/// Waits until the IPC thread took every chore queued.
fn until_taken(h: &Harness) {
    let start = Instant::now();
    while !h.app.ipc.is_desk_queue_empty() {
        assert!(start.elapsed() < DEADLINE, "the chores are never taken");
        std::thread::yield_now();
    }
}

#[test]
fn a_copy_goes_through_the_daemon_to_the_clipboard() {
    let mut h = harness(4);
    let point = StablePoint { numbering: 0, line: 0, col: 1 };
    let select = SelectAction::Start { point, kind: SelectionKind::Word };
    assert_eq!(h.app.dispatch(Action::Select { session: SessionId(1), action: select }), None);
    let copy = Action::CopySelection { session: SessionId(1), board: ClipboardTarget::Primary };
    assert_eq!(h.app.dispatch(copy), None);
    let sent = h.sent();
    assert_eq!(
        sent.first(),
        Some(&ClientMessage::SelectStable { session_id: SessionId(1), action: select })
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

/// Allows session 2's OSC 52 read and returns the IPC thread's read of the clipboard.
fn allow_read(h: &mut Harness) -> (u64, crate::ipc::Pasted) {
    let (session, board) = (SessionId(2), ClipboardTarget::Clipboard);
    let allow = Action::AnswerClipboardRead { session, board, request: 9 };
    assert_eq!(h.app.dispatch(allow), None);
    loop {
        if let UserEvent::Pasted { token, pasted } = h.events.recv_timeout(DEADLINE).unwrap() {
            return (token, pasted);
        }
    }
}

/// A-08: a 1.3 daemon would close the connection on a `ClipboardReply`: none is sent to it.
#[test]
fn a_1_3_daemon_is_sent_no_clipboard_reply() {
    let mut h = harness(3);
    let (token, pasted) = allow_read(&mut h);
    h.app.pasted(token, pasted);
    assert_eq!(h.sent(), []);
}

/// A-08: the answer to a read of the daemon before a reconnection is not sent to the next one.
#[test]
fn a_reconnection_drops_the_answers_being_read() {
    let mut h = harness(4);
    let (token, pasted) = allow_read(&mut h);
    let link = h.app.link;
    h.app.disconnected();
    // The next daemon speaks 1.4.
    (h.app.link, h.app.protocol_minor) = (link, Some(ferrum_proto::CLIPBOARD_MINOR));
    h.app.pasted(token, pasted);
    assert_eq!(h.sent(), []);
}

/// `docs/10` §3 item 4: an allowed read is answered with the clipboard.
#[test]
fn an_allowed_clipboard_read_answers_the_program() {
    let mut h = harness(4);
    let (token, pasted) = allow_read(&mut h);
    h.app.pasted(token, pasted);
    let (session_id, text) = (SessionId(2), Text::new("pasted"));
    let reply = ClientMessage::ClipboardReply { session_id, request: 9, text };
    assert_eq!(h.sent(), [reply]);
}

#[test]
fn auto_scroll_arms_one_wake_up() {
    let mut h = harness(4);
    let delay = std::time::Duration::from_millis(50);
    assert_eq!(h.app.dispatch(Action::AutoScroll(delay)), None);
    assert!(h.app.pending.auto_scroll_at.is_some());
}

/// What session 1 of the window in hand gets for `name` dropped on it.
fn dropped(h: &mut Harness, name: &str) -> String {
    h.app.clip.drop_path(name.into(), || Some(ferrum_ui::Point::new(700, 400)));
    h.app.take_all_drops();
    settle(h);
    typed(h, 1)
}

fn told(event: SessionEvent) -> DaemonMessage {
    DaemonMessage::SessionEvent { session_id: SessionId(1), event }
}

/// `FR-UI-010`, `docs/10` §3 item 5: a dropped path is quoted for the program that started,
/// whatever became of the profile with its name.
#[test]
fn a_drop_is_quoted_for_the_program_that_runs_not_for_its_profile() {
    let mut settings = Settings::default();
    settings.shells.profiles = vec![ferrum_config::Profile::new("mine", "zsh")];
    settings.shells.default_profile = Some("mine".into());
    let (mut h, _windows) = two(settings);
    let profile = Some(Text::new("mine"));
    h.daemon(&[screen(1), told(SessionEvent::Started { pid: 7, started_at: 1, profile })]);
    let name = r"x\'; touch y #";
    let quoted = [
        ("fish", r"'x\\\'; touch y #'"),
        ("zsh", r"'x'\\''\''; touch y #'"),
        ("pwsh.exe", r"'x\''; touch y #'"),
        ("cmd.exe", r#""x\'; touch y #""#),
    ];
    for (program, expected) in quoted {
        h.daemon(&[told(SessionEvent::Program(Text::new(program)))]);
        let another = ferrum_config::Profile::new("mine", "sh");
        for (profiles, what) in [(vec![another], "its name is another's"), (vec![], "removed")] {
            h.app.settings.shells.profiles = profiles;
            assert_eq!(dropped(&mut h, name), expected, "{program}: {what}");
        }
    }
}

/// A daemon older than 1.10 does not tell the program: nothing is guessed from the settings.
#[test]
fn a_drop_on_an_unknown_shell_takes_plain_names_only() {
    let (mut h, _windows) = two(Settings::default());
    h.daemon(&[screen(1)]);
    assert_eq!(dropped(&mut h, r"x\'; touch y #"), "");
    let notice = h.app.window.as_ref().unwrap().view.notice();
    assert_eq!(notice, Some(strings::SHELL_NOT_KNOWN));
    assert_eq!(dropped(&mut h, "/tmp/a b.png"), r#""/tmp/a b.png""#);
}

fn reply(text: &str) -> ClientMessage {
    ClientMessage::ClipboardReply { session_id: SessionId(2), request: 9, text: Text::new(text) }
}

/// Finding 11: an allowed read is always answered, empty when there is nothing to give, and
/// never with a part of the clipboard.
#[test]
fn an_allowed_read_is_always_answered_and_never_cut() {
    use crate::ipc::Pasted;
    let mut h = harness(4);
    let most = "x".repeat(750_000);
    let given = [
        (Pasted::Nothing, ""),
        (Pasted::Failed, ""),
        (Pasted::Text(String::new()), ""),
        (Pasted::Text(format!("{most}x")), ""),
        (Pasted::Text(most.clone()), most.as_str()),
    ];
    for (pasted, expected) in given {
        let (token, _) = allow_read(&mut h);
        h.app.pasted(token, pasted);
        assert!(h.sent() == [reply(expected)], "{} bytes expected", expected.len());
    }
}

/// Finding 23: a read the full queue refuses ends there: it is answered, and later ones work.
#[test]
fn a_read_dropped_by_a_full_queue_does_not_stay_waiting() {
    let mut h = harness(4);
    let held = Arc::clone(&h.clipboard.written);
    let blocked = held.lock().unwrap(); // the IPC thread stops at its first write
    let write = Action::WriteClipboard { board: ClipboardTarget::Clipboard, text: "x".into() };
    assert_eq!(h.app.dispatch(write), None);
    until_taken(&h);
    let (session, board) = (SessionId(2), ClipboardTarget::Clipboard);
    let allow = Action::AnswerClipboardRead { session, board, request: 9 };
    for _ in 0..crate::ipc::MAX_DESK_CHORES {
        let write = Action::WriteClipboard { board: ClipboardTarget::Clipboard, text: "x".into() };
        assert_eq!(h.app.dispatch(write), None);
    }
    for _ in 0..=crate::ipc::MAX_DESK_CHORES {
        assert_eq!(h.app.dispatch(allow.clone()), None);
    }
    drop(blocked);
    until_taken(&h);
    assert!(h.sent().iter().all(|message| *message == reply("")), "refused: answered empty");
    let (token, pasted) = allow_read(&mut h);
    h.app.pasted(token, pasted);
    assert_eq!(h.sent(), [reply("pasted")]);
}

/// Finding 3: text copied or cut in a text input goes to the clipboard.
#[test]
fn text_copied_in_an_input_goes_to_the_clipboard() {
    let mut h = harness(4);
    assert_eq!(h.app.dispatch(Action::CopyText("name".into())), None);
    let mark = Action::WriteClipboard { board: ClipboardTarget::Clipboard, text: "mark".into() };
    assert_eq!(h.app.dispatch(mark), None);
    assert_eq!(written(&h, 1).first(), Some(&(Board::Clipboard, "name".to_owned())));
}

/// Finding 5: the window's drag outlives the connection, and so does its next step.
#[test]
fn a_disconnect_keeps_the_auto_scroll_step() {
    let mut h = harness(4);
    assert_eq!(h.app.dispatch(Action::AutoScroll(std::time::Duration::from_millis(50))), None);
    h.app.disconnected();
    assert!(h.app.pending.auto_scroll_at.is_some());
}

/// `docs/10` §3 item 6: a link opened with the pointer or the keyboard passes the same checks,
/// and what does not open says why.
#[test]
fn a_link_that_may_not_open_says_why() {
    use ferrum_ui::Notice;
    use ferrum_ui::terminal::Link;
    let h = harness(4);
    let open = |link: &Link| h.app.opener(SessionId(1), link);
    let refused = Notice::LinkRefused("evil".into());
    assert_eq!(open(&Link::Url("evil://x".into())), Err(refused));
    assert_eq!(open(&Link::Url("file://other/x".into())), Err(Notice::FileElsewhere));
    let file = Link::File { path: "src/x.rs".into(), line: 3, col: None };
    assert_eq!(open(&file), Err(Notice::DirectoryUnknown), "no session tells its directory");
    let url = "https://example.test/";
    assert_eq!(open(&Link::Url(url.into())), Ok(crate::ipc::DeskChore::Open(url.into())));
}
