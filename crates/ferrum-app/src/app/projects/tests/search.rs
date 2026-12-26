//! Search, prompts and the working directory over the wire (WP-12): what the window asks for is
//! sent, an older daemon is asked nothing it cannot read, and the timers fire once.

use std::time::{Duration, Instant};

use ferrum_proto::{SEARCH_MINOR, SearchOptions};
use ferrum_ui::Wake;

use super::*;
use crate::app::search::wake_window;
use crate::app::windows::timers_of;

const FIRST: SessionId = SessionId(1);
const SECOND: SessionId = SessionId(2);

fn two_sessions(minor: u16) -> Harness {
    let mut h = harness(minor);
    h.daemon(&[project(1, "work"), session(1, 1), session(2, 1), DaemonMessage::Synced]);
    let _earlier = h.sent();
    h
}

#[test]
fn searches_and_prompt_questions_reach_the_daemon() {
    let mut h = two_sessions(SEARCH_MINOR);
    let options = SearchOptions { is_case_sensitive: true, is_regex: false };
    let find = Action::Find { session: FIRST, request: 7, query: "error".into(), options };
    assert_eq!(h.app.dispatch(find), None);
    assert_eq!(h.app.dispatch(Action::ListPrompts { session: FIRST, request: 8, line: 90 }), None);
    assert_eq!(
        h.sent(),
        [
            ClientMessage::Find {
                session_id: FIRST,
                request: 7,
                query: Text::new("error"),
                options
            },
            ClientMessage::ListPrompts { session_id: FIRST, request: 8, line: 90 },
        ]
    );
}

/// `FR-SESS-008`, `docs/11` §2: a session that gets the keyboard has its directory read again.
#[test]
fn focusing_a_session_refreshes_its_directory() {
    let refresh = |session_id| ClientMessage::RefreshCwd { session_id };
    let mut h = two_sessions(SEARCH_MINOR);
    h.app.focus(SECOND);
    assert!(h.sent().contains(&refresh(SECOND)));
    h.app.focus(SECOND);
    assert_eq!(h.sent(), [], "it had it");

    let mut h = two_sessions(SEARCH_MINOR - 1);
    h.app.focus(SECOND);
    assert!(!h.sent().contains(&refresh(SECOND)), "an older daemon cannot read it");
}

/// `NFR-PERF-06`: a timer is armed by its request, replaced by a newer one, and fires once.
#[test]
fn the_wake_ups_fire_once_and_never_spin() {
    let mut h = two_sessions(SEARCH_MINOR);
    let (soon, later) = (Duration::from_millis(5), Duration::from_secs(60));
    h.app.dispatch(Action::Wake(Wake::Marks, soon));
    h.app.dispatch(Action::Wake(Wake::Scrollbar, later));
    let mut fire = |after| {
        let now = Instant::now() + after;
        wake_window(&mut h.app.pending, None, now, &mut Vec::new())
    };
    assert!(fire(soon));
    assert!(!fire(soon), "consumed; the other one is not due");
    assert!(fire(later));
    assert!(!fire(later * 2));
    for wake in [Wake::Search, Wake::Marks, Wake::Scrollbar, Wake::Bell, Wake::Spinner] {
        h.app.dispatch(Action::Wake(wake, soon));
        let at = *h.app.pending.wake_at(wake).unwrap();
        assert!(at.is_some() && timers_of(None, &h.app.pending, None).any(|t| Some(t) == at));
        assert!(wake_window(&mut h.app.pending, None, at.unwrap(), &mut Vec::new()), "{wake:?}");
    }
    h.app.dispatch(Action::Wake(Wake::Search, soon));
    h.app.pending.reset();
    assert!(h.app.pending.search_at.is_some(), "the window still waits for it");
}
