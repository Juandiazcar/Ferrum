//! Clashes between packages: each test states what should hold.

use std::time::{Duration, Instant};

use ferrum_config::KeepSessions;
use ferrum_proto::{PROTOCOL_VERSION, SESSION_STATE_MINOR};
use ferrum_ui::Command;
use winit::event::WindowEvent;

use super::seen::{open, settle};
use super::windows::id;
use super::*;
use crate::app::closing::ASK_AGAIN;
use crate::app::updates::Updates;

fn notice(h: &Harness) -> Option<String> {
    h.app.window.as_ref().unwrap().view.notice().map(str::to_owned)
}

/// Running dot (gaps) and hidden windows (WP-17).
#[test]
fn a_hidden_window_arms_no_timer_for_the_running_dot() {
    let mut h = harness(SESSION_STATE_MINOR);
    let _asked = open(&mut h.app);
    let system = h.app.window.as_ref().unwrap().window.id();
    let size = UiEvent::Resized { size: (1_200, 800), scale_factor: 1.0 };
    let focus = UiEvent::Focus(ferrum_ui::terminal::WindowFocus::Focused);
    for event in [size, focus] {
        h.app.window.as_mut().unwrap().view.handle(&event, &mut h.app.actions);
    }
    let session_id = SessionId(1);
    let busy = SessionEvent::Command { is_running: true };
    h.daemon(&[project(1, "one"), session(1, 1), DaemonMessage::Synced]);
    h.daemon(&[DaemonMessage::SessionEvent { session_id, event: busy }]);
    settle(&mut h);
    assert!(h.app.pending.spinner_at.is_some(), "seen: it beats");
    assert!(h.app.deliver(system, &WindowEvent::Occluded(true)));
    settle(&mut h);
    assert_eq!(h.app.pending.spinner_at, None, "hidden: it rests");
    // Another command starts, and the dot of the first is due: nothing is armed.
    let busy = SessionEvent::Command { is_running: true };
    h.daemon(&[session(2, 1)]);
    h.daemon(&[DaemonMessage::SessionEvent { session_id: SessionId(2), event: busy }]);
    settle(&mut h);
    assert_eq!(h.app.pending.spinner_at, None);
    assert!(h.app.deliver(system, &WindowEvent::Occluded(false)));
    settle(&mut h);
    assert!(h.app.pending.spinner_at.is_some(), "shown again: it beats on");
}

/// Update notices (WP-18) and `SessionsKept` (WP-16).
#[test]
fn what_an_update_did_is_told_also_when_sessions_were_kept() {
    let mut h = harness(PROTOCOL_VERSION.minor);
    let _asked = open(&mut h.app);
    h.app.updates =
        Updates::with_keys(&[], std::time::SystemTime::now(), Some(crate::Update::Halfway));
    h.app.ending.has_kept_sessions = true;
    h.app.tell_updated();
    let told = notice(&h);
    assert!(told.is_some());
    h.daemon(&[project(1, "one"), session(1, 1), DaemonMessage::Synced]);
    assert_eq!(notice(&h), told, "the user pressed no key: it is still there");
    let key = Key::Named(NamedKey::Escape);
    let key = UiEvent::Key(KeyEvent::press(key, Modifiers::NONE));
    h.app.window.as_mut().unwrap().view.handle(&key, &mut h.app.actions);
    h.daemon(&[session(2, 1)]);
    assert_eq!(notice(&h).as_deref(), Some(strings::close::SESSIONS_KEPT), "then the other");
}

/// Restart (gaps) and split / new session (WP-10).
#[test]
fn a_restarted_session_is_not_taken_for_the_new_one() {
    let asks: [fn(&mut Harness); 2] = [
        |h| assert_eq!(h.app.dispatch(Action::Command(Command::NewSession)), None),
        |h| {
            let axis = ferrum_project::Axis::Horizontal;
            assert_eq!(h.app.dispatch(Action::SplitPane { session: SessionId(1), axis }), None);
        },
    ];
    for (at, ask) in asks.into_iter().enumerate() {
        let mut h = harness(PROTOCOL_VERSION.minor);
        h.daemon(&[project(1, "one"), session(1, 1), session(3, 1), DaemonMessage::Synced]);
        h.app.focus(SessionId(1));
        h.act(Action::RestartSession(SessionId(3)));
        ask(&mut h);
        h.daemon(&[session(3, 1), session(2, 1)]);
        assert_eq!(h.app.focused, Some(SessionId(2)), "ask {at}");
    }
}

/// Frozen panes (gaps) and *Close session*.
#[test]
fn closing_while_away_moves_no_focus_after_the_recovery() {
    let asks: [fn(&mut Harness); 3] = [
        |h| assert_eq!(h.app.dispatch(Action::Command(Command::CloseSession)), None),
        |h| assert_eq!(h.app.dispatch(Action::CloseSession(SessionId(3))), None),
        |h| h.act(Action::EditProject(id(1), ProjectEdit::CloseAllSessions)),
    ];
    let mut wrong = Vec::new();
    for (at, ask) in asks.into_iter().enumerate() {
        let mut h = harness(PROTOCOL_VERSION.minor);
        let told = [project(1, "one"), session(1, 1), session(3, 1)];
        h.daemon(&told);
        h.daemon(&[DaemonMessage::Synced]);
        h.app.focus(SessionId(3));
        let link = h.app.link;
        h.app.disconnected();
        ask(&mut h);
        h.app.link = link;
        h.daemon(&[DaemonMessage::Welcome { protocol_version: PROTOCOL_VERSION }]);
        h.daemon(&told);
        h.daemon(&[DaemonMessage::Synced]);
        if h.app.focused != Some(SessionId(3)) {
            wrong.push((at, h.app.focused));
        }
    }
    assert_eq!(wrong, [], "every session came back");
}

/// *End sessions* asks for each at once, and again for those that are left: a daemon of before
/// `waiting.rs` ends 32 and says nothing of the others, and an import starts some meanwhile.
#[test]
fn ending_sessions_goes_on_until_none_is_left() {
    let mut settings = Settings::default();
    settings.window.keep_sessions_on_close = KeepSessions::Never;
    let mut h = harness_with(PROTOCOL_VERSION.minor, settings);
    let _asked = open(&mut h.app);
    h.daemon(&[project(1, "one")]);
    for session_id in 1..=40 {
        h.daemon(&[session(session_id, 1)]);
    }
    h.daemon(&[DaemonMessage::Synced]);
    let _earlier = h.sent();
    assert_eq!(h.app.ending.again_at, None, "no timer while nothing ends");
    assert!(!h.app.close(), "it waits for them");
    assert_eq!(h.sent().len(), 40);
    for session_id in 1..=32 {
        h.daemon(&[closed(session_id)]);
    }
    h.daemon(&[session(41, 1)]);
    let again = h.app.ending.again_at.unwrap();
    assert!(h.app.timers().any(|at| at == again), "the loop wakes for it");
    h.app.end_the_rest(again.checked_sub(Duration::from_millis(1)).unwrap());
    assert_eq!(h.sent(), [], "not before");
    h.app.end_the_rest(again);
    let close = |id| ClientMessage::CloseSession { session_id: SessionId(id) };
    let mut left = h.sent();
    left.sort_by_key(ClientMessage::session_id);
    assert_eq!(left, (33..=41).map(close).collect::<Vec<_>>());
    assert!(h.app.ending.again_at > Some(again), "and again");
    h.app.disconnected();
    h.app.end_the_rest(Instant::now() + 2 * ASK_AGAIN);
    assert_eq!(h.app.ending.again_at, None, "the next connection's list asks for them");
}
