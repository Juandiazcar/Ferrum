//! Clashes between packages: each test states what should hold.

use std::time::{Duration, Instant};

use ferrum_config::KeepSessions;
use ferrum_proto::PROTOCOL_VERSION;

use super::seen::open;
use super::*;
use crate::app::closing::ASK_AGAIN;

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
