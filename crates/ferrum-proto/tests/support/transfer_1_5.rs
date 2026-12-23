//! The messages protocol 1.5 adds for exports and imports, for the golden bytes of `golden.rs`.

use ferrum_proto::{ClientMessage, DaemonMessage, ImportMode, StageScope, TransferResult};

/// The client messages.
pub(crate) fn client() -> Vec<(&'static str, ClientMessage)> {
    use ClientMessage as M;
    let (request, transfer) = (4, 1_700_000_000_000);
    vec![
        ("stage_projects", M::StageProjects { request, transfer, scope: StageScope::Projects }),
        ("import_projects", M::ImportProjects { request, transfer, mode: ImportMode::Merge }),
    ]
}

/// The daemon message.
pub(crate) fn daemon() -> Vec<(&'static str, DaemonMessage)> {
    let result = TransferResult::Done;
    vec![("transferred", DaemonMessage::Transferred { request: 4, result })]
}

/// The staging scopes.
pub(crate) fn scopes() -> Vec<(&'static str, StageScope)> {
    vec![
        ("projects", StageScope::Projects),
        ("projects_and_history", StageScope::ProjectsAndHistory),
    ]
}

/// The import modes.
pub(crate) fn modes() -> Vec<(&'static str, ImportMode)> {
    vec![("merge", ImportMode::Merge), ("replace", ImportMode::Replace)]
}

/// The results.
pub(crate) fn results() -> Vec<(&'static str, TransferResult)> {
    vec![
        ("done", TransferResult::Done),
        ("refused", TransferResult::Refused),
        ("busy", TransferResult::Busy),
        ("failed", TransferResult::Failed),
    ]
}
