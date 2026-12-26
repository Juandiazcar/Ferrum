//! Clashes between packages: each test states what should hold.

use std::rc::Rc;
use std::time::{Duration, Instant};

use ferrum_config::KeepSessions;
use ferrum_proto::{END_SESSIONS_MINOR, PROTOCOL_VERSION, SESSION_STATE_MINOR};
use ferrum_ui::Command;
use winit::event::WindowEvent;
use winit::window::WindowId;

use super::seen::{open, screen, settle};
use super::windows::id;
use super::*;
use crate::app::closing::ASK_AGAIN;
use crate::app::updates::Updates;
use crate::ipc::Visibility;
use crate::window::fakes::Asked;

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
    assert!(h.app.deliver(system, &WindowEvent::Occluded(true)));
    h.daemon(&[DaemonMessage::SessionEvent { session_id, event: busy }]);
    settle(&mut h);
    assert_eq!(h.app.pending.spinner_at, None, "a command starts while it is hidden");
    for (is_hidden, what) in [(false, "seen"), (true, "hidden"), (false, "seen again")] {
        assert!(h.app.deliver(system, &WindowEvent::Occluded(is_hidden)));
        settle(&mut h);
        assert_eq!(h.app.pending.spinner_at.is_none(), is_hidden, "{what}");
    }
}

/// On X11 nothing tells that a window was minimized, and it can keep the keyboard: the first beat of
/// a timer that repeats finds it, and is the last one.
#[test]
fn a_window_minimized_without_a_word_rests_until_it_is_seen() {
    let frame = WindowEvent::RedrawRequested;
    for back in [WindowEvent::Occluded(false), WindowEvent::Focused(true), frame] {
        let mut h = harness(SESSION_STATE_MINOR);
        let asked = open(&mut h.app);
        let system = h.app.window.as_ref().unwrap().window.id();
        let busy = SessionEvent::Command { is_running: true };
        h.daemon(&[project(1, "one"), session(1, 1), DaemonMessage::Synced]);
        let DaemonMessage::Snapshot(mut first) = screen(1) else { unreachable!() };
        first.cursor.is_blinking = true;
        h.daemon(&[DaemonMessage::Snapshot(first)]);
        assert!(h.app.deliver(system, &WindowEvent::Focused(true)));
        h.daemon(&[DaemonMessage::SessionEvent { session_id: SessionId(1), event: busy }]);
        settle(&mut h);
        h.app.arm_blink();
        let blink = h.app.next_blink.expect("it blinks in view");
        assert!(h.app.pending.spinner_at.is_some());
        h.app.wake_up(blink);
        assert!(h.app.next_blink.is_none_or(|next| next > blink), "one beat a time");

        asked.is_minimized.set(true);
        h.app.arm_blink();
        h.app.wake_up(h.app.next_blink.unwrap());
        settle(&mut h);
        h.app.arm_blink();
        assert_eq!((h.app.next_blink, h.app.pending.spinner_at), (None, None), "at rest");

        // The window manager says a moment later that it is minimized no more, but before a frame.
        asked.is_minimized.set(back != WindowEvent::RedrawRequested);
        assert!(h.app.deliver(system, &back));
        asked.is_minimized.set(false);
        settle(&mut h);
        h.app.arm_blink();
        assert!(h.app.next_blink.is_some() && h.app.pending.spinner_at.is_some(), "{back:?}");
    }
}

/// A window with the keyboard and a cursor that blinks, minimized without a word and found so.
fn quietly_minimized() -> (Harness, Rc<Asked>, WindowId) {
    let mut h = harness(SESSION_STATE_MINOR);
    let asked = open(&mut h.app);
    let system = h.app.window.as_ref().unwrap().window.id();
    h.daemon(&[project(1, "one"), session(1, 1), DaemonMessage::Synced]);
    let DaemonMessage::Snapshot(mut first) = screen(1) else { unreachable!() };
    first.cursor.is_blinking = true;
    h.daemon(&[DaemonMessage::Snapshot(first)]);
    assert!(h.app.deliver(system, &WindowEvent::Focused(true)));
    settle(&mut h);
    h.app.arm_blink();
    asked.is_minimized.set(true);
    let before = asked.redraws.get();
    h.app.wake_up(h.app.next_blink.unwrap());
    assert_eq!(asked.redraws.get(), before, "the beat that finds it asks for no frame");
    assert_eq!(seen(&h), Visibility::Hidden);
    (h, asked, system)
}

fn seen(h: &Harness) -> Visibility {
    h.app.window.as_ref().unwrap().visibility
}

/// A window manager that keeps minimized windows mapped and restores one without the keyboard
/// (*restore all*) only has it asked for a frame.
#[test]
fn a_window_restored_without_the_keyboard_is_painted() {
    let (mut h, asked, system) = quietly_minimized();
    assert!(h.app.deliver(system, &WindowEvent::Focused(false)));
    assert!(h.app.deliver(system, &WindowEvent::RedrawRequested));
    assert_eq!(seen(&h), Visibility::Hidden, "Ferrum itself asks for frames meanwhile");
    asked.is_minimized.set(false);
    assert!(h.app.deliver(system, &WindowEvent::RedrawRequested));
    assert_eq!(seen(&h), Visibility::Visible);
}

/// On X11 the question waits for the server and allocates: no frame of a window in view asks it.
#[test]
fn a_frame_in_view_does_not_ask_whether_the_window_is_minimized() {
    let mut h = harness(SESSION_STATE_MINOR);
    let asked = open(&mut h.app);
    let system = h.app.window.as_ref().unwrap().window.id();
    h.daemon(&[project(1, "one"), session(1, 1), DaemonMessage::Synced, screen(1)]);
    settle(&mut h);
    let before = asked.minimized_asks.get();
    for _ in 0..10 {
        assert!(h.app.deliver(system, &WindowEvent::RedrawRequested));
    }
    assert_eq!(asked.minimized_asks.get(), before);
}

/// However it came back, a frame is asked for, and it is not taken for minimized any more: a
/// window that is covered later and gets the keyboard (a locked screen) stays hidden.
#[test]
fn a_window_that_came_back_is_minimized_no_more() {
    for back in [WindowEvent::Occluded(false), WindowEvent::Focused(true)] {
        let (mut h, asked, system) = quietly_minimized();
        asked.is_minimized.set(false);
        settle(&mut h);
        let before = asked.redraws.get();
        assert!(h.app.deliver(system, &back));
        assert!(h.app.actions.contains(&Action::Redraw), "{back:?}");
        settle(&mut h);
        assert!(asked.redraws.get() > before, "{back:?}");
        assert!(h.app.deliver(system, &WindowEvent::Occluded(true)));
        assert!(h.app.deliver(system, &WindowEvent::Focused(true)));
        assert_eq!(seen(&h), Visibility::Hidden, "{back:?}");
    }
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

/// *End sessions* asks an older daemon for each at once, and again for those that are left: one
/// of before `waiting.rs` ends 32 and says nothing of the others, and an import starts some.
#[test]
fn ending_sessions_goes_on_until_none_is_left() {
    let mut settings = Settings::default();
    settings.window.keep_sessions_on_close = KeepSessions::Never;
    let mut h = harness_with(END_SESSIONS_MINOR - 1, settings);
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

/// A daemon of protocol 1.9 says when nothing starts any more: the window goes then, not when it
/// sees no session, for an import or a *New session* that waits brings one.
#[test]
fn the_window_goes_when_the_daemon_says_that_all_ended() {
    let mut settings = Settings::default();
    settings.window.keep_sessions_on_close = KeepSessions::Never;
    let mut h = harness_with(END_SESSIONS_MINOR, settings);
    h.daemon(&[project(1, "one"), session(1, 1), DaemonMessage::Synced]);
    let _earlier = h.sent();
    assert!(!h.app.close(), "it waits");
    let sent = h.sent();
    let [ClientMessage::EndSessions { request }] = *sent.as_slice() else { panic!("{sent:?}") };
    h.daemon(&[closed(1)]);
    assert!(!h.app.has_left(), "none is left, but one may start");
    h.daemon(&[session(2, 1), closed(2)]);
    let answer = |request| DaemonMessage::Answered { request, session: None };
    h.daemon(&[answer(request + 1)]);
    assert!(!h.app.has_left(), "the answer of something else");
    let again = h.app.ending.again_at.unwrap();
    h.app.end_the_rest(again);
    let sent = h.sent();
    let [ClientMessage::EndSessions { request }] = *sent.as_slice() else { panic!("{sent:?}") };
    h.daemon(&[answer(request)]);
    assert!(h.app.has_left());
}
