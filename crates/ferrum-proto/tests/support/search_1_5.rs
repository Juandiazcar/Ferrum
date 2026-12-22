//! The messages protocol 1.5 adds (search by stable lines, prompts, the working directory on
//! focus), for the golden bytes of `golden.rs`.

use ferrum_proto::{
    ClientMessage, DaemonMessage, FindOutcome, List, SearchOptions, SessionId, StableMatch, Text,
};

const SESSION: SessionId = SessionId(7);

/// The client messages of 1.5.
pub(crate) fn client() -> Vec<(&'static str, ClientMessage)> {
    use ClientMessage as M;
    let options = SearchOptions { is_case_sensitive: true, is_regex: false };
    let find = M::Find { session_id: SESSION, request: 9, query: Text::new("err"), options };
    vec![
        ("find", find),
        ("list_prompts", M::ListPrompts { session_id: SESSION, request: 10, line: 70_000 }),
        ("refresh_cwd", M::RefreshCwd { session_id: SESSION }),
    ]
}

/// The daemon messages of 1.5.
pub(crate) fn daemon() -> Vec<(&'static str, DaemonMessage)> {
    let wrapped = StableMatch { line: 69_999, col: 70, end_line: 70_000, end_col: 3 };
    let matches = DaemonMessage::Matches {
        session_id: SESSION,
        request: 9,
        numbering: 2,
        outcome: FindOutcome::Truncated,
        matches: List::new(vec![wrapped]).unwrap_or_default(),
    };
    let prompts = DaemonMessage::Prompts {
        session_id: SESSION,
        request: 10,
        numbering: 2,
        first_line: 60_000,
        previous: Some(69_990),
        next: None,
        lines: List::new(vec![60_010, 69_990]).unwrap_or_default(),
    };
    vec![("matches", matches), ("prompts", prompts)]
}

/// How a search ends.
pub(crate) fn outcomes() -> Vec<(&'static str, FindOutcome)> {
    vec![
        ("complete", FindOutcome::Complete),
        ("truncated", FindOutcome::Truncated),
        ("invalid_pattern", FindOutcome::InvalidPattern),
    ]
}
