//! Helpers of the project tests (`projects.rs`, `projects_files.rs`): requests answered with
//! `Answered`, and barriers made of announced events. The daemon announces every change only
//! after the worker wrote it (`Job::Announce`), in order: project events go out as they are
//! announced, session events through the bus at the end of the turn, and `Answered` after them.
//! So a barrier of the same kind proves that an earlier request caused no such event.

#![allow(clippy::unwrap_used, dead_code, unreachable_pub, reason = "test support")]

use std::path::Path;

use ferrum_proto::{
    ClientMessage, DaemonMessage, ProjectEvent, ProjectId, SessionEvent, SessionId, SessionInfo,
    Text,
};

use super::harness::{Client, Home};

/// A path as protocol text (test paths are UTF-8).
pub fn text_of(path: &Path) -> Text {
    Text::new(path.to_str().unwrap())
}

/// Every message until `done` matched one of them.
pub fn collect(
    client: &mut Client,
    what: &str,
    mut done: impl FnMut(&[DaemonMessage]) -> bool,
) -> Vec<DaemonMessage> {
    let mut seen = Vec::new();
    client.wait_for(what, |m| {
        seen.push(m.clone());
        done(&seen)
    });
    seen
}

/// Sends a request numbered `request` and returns every message up to its `Answered`, and the
/// session it names.
pub fn request(
    client: &mut Client,
    request: u64,
    message: &ClientMessage,
) -> (Vec<DaemonMessage>, Option<SessionId>) {
    client.send(message);
    let seen = collect(client, "the answer", |seen| match seen.last() {
        Some(DaemonMessage::Answered { request: answered, .. }) => *answered == request,
        _ => false,
    });
    let session = match seen.last() {
        Some(DaemonMessage::Answered { session, .. }) => *session,
        _ => None,
    };
    (seen, session)
}

/// Every message up to the `Reordered` of `project` (a project event, announced in order).
pub fn project_barrier(client: &mut Client, project: ProjectId) -> Vec<DaemonMessage> {
    client.send(&ClientMessage::ReorderProject { project_id: project, index: 0 });
    collect(client, "the project barrier", |seen| match seen.last() {
        Some(DaemonMessage::ProjectEvent(ProjectEvent::Reordered { project_id, .. })) => {
            *project_id == project
        }
        _ => false,
    })
}

/// Every message up to the `Renamed` of `session` (a session event, delivered in order).
pub fn session_barrier(client: &mut Client, session: SessionId) -> Vec<DaemonMessage> {
    let name = Text::new("barrier");
    client.send(&ClientMessage::RenameSession { session_id: session, name });
    collect(client, "the session barrier", |seen| match seen.last() {
        Some(DaemonMessage::SessionEvent { session_id, event: SessionEvent::Renamed(_) }) => {
            *session_id == session
        }
        _ => false,
    })
}

/// The sessions created among `messages`.
pub fn created_sessions(messages: &[DaemonMessage]) -> Vec<(SessionId, SessionInfo)> {
    messages
        .iter()
        .filter_map(|m| match m {
            DaemonMessage::SessionEvent { session_id, event: SessionEvent::Created(info) } => {
                Some((*session_id, info.clone()))
            }
            _ => None,
        })
        .collect()
}

/// The projects created among `messages`.
pub fn projects_created(messages: &[DaemonMessage]) -> Vec<ProjectId> {
    messages
        .iter()
        .filter_map(|m| match m {
            DaemonMessage::ProjectEvent(ProjectEvent::Created(info)) => Some(info.project_id),
            _ => None,
        })
        .collect()
}

/// Two root directories under the test home's data directory.
pub fn two_roots(home: &Home) -> [std::path::PathBuf; 2] {
    let [front, back] = [home.dir("data").join("front"), home.dir("data").join("back")];
    std::fs::create_dir_all(&front).unwrap();
    std::fs::create_dir_all(&back).unwrap();
    [front, back]
}
