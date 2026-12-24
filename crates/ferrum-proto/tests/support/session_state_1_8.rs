//! The session events protocol 1.8 adds, for the golden bytes of `golden.rs`.

use ferrum_proto::{DaemonMessage, SessionEvent, SessionId, Text};

/// The daemon messages of 1.8.
pub(crate) fn daemon() -> Vec<(&'static str, DaemonMessage)> {
    let message = |event| DaemonMessage::SessionEvent { session_id: SessionId(7), event };
    let failed = SessionEvent::StartFailed {
        reason: Text::new("the program was not found or is not executable"),
        command: Text::new("fihs -l"),
        profile: Some(Text::new("Fish")),
    };
    vec![
        ("start_failed", message(failed)),
        ("command_running", message(SessionEvent::Command { is_running: true })),
    ]
}
