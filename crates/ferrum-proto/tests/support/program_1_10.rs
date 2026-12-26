//! The session event protocol 1.10 adds, for the golden bytes of `golden.rs`.

use ferrum_proto::{DaemonMessage, SessionEvent, SessionId, Text};

/// The daemon messages of 1.10.
pub(crate) fn daemon() -> Vec<(&'static str, DaemonMessage)> {
    let event = SessionEvent::Program(Text::new("fish"));
    vec![("program", DaemonMessage::SessionEvent { session_id: SessionId(7), event })]
}
