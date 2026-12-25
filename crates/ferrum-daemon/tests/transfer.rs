//! The daemon's part of exports and imports (protocol 1.5, `FR-DATA-002`, `FR-DATA-003`) against
//! a real daemon with live sessions: an export copies the projects and, when asked, the history;
//! an import replaces or merges the projects, starts their sessions and gives them their history
//! back; one that fails, or a crash in the middle, leaves everything as it was.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, reason = "test code")]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/projects.rs"]
mod projects;

use std::path::{Path, PathBuf};

use ferrum_config::swap::Swap;
use ferrum_project::transfer::{DATA_PART, HISTORY_DIR, READY_DIR, history_file, staging_dir};
use ferrum_proto::{
    ClientMessage, DaemonMessage, ImportMode, ProjectEvent, ProtocolVersion, SessionEvent,
    SessionId, StageScope, TransferResult,
};

use harness::{Client, Home, kill};
use projects::{collect, created_sessions, projects_created, session_barrier, two_roots};

/// The session child (see `support/helper.rs`); ignored when run directly.
#[test]
#[ignore = "the session child of the daemon tests"]
fn helper_child() {
    helper::run_if_child();
}

/// The staging directory of transfer `id`, as the UI's helper creates it.
fn staging(home: &Home, id: u64) -> PathBuf {
    let dir = staging_dir(&home.dir("data"), id);
    std::fs::create_dir_all(dir.join(HISTORY_DIR)).unwrap();
    dir
}

/// Every message up to the answer of request 1, and the answer.
fn transfer(client: &mut Client, message: &ClientMessage) -> (Vec<DaemonMessage>, TransferResult) {
    client.send(message);
    let is_answer = |m: Option<&DaemonMessage>| {
        matches!(m, Some(DaemonMessage::Transferred { request: 1, .. }))
    };
    let seen = collect(client, "the transfer", |seen| is_answer(seen.last()));
    let Some(DaemonMessage::Transferred { result, .. }) = seen.last() else { unreachable!() };
    let result = *result;
    (seen, result)
}

fn export(client: &mut Client, id: u64) -> TransferResult {
    let scope = StageScope::ProjectsAndHistory;
    transfer(client, &ClientMessage::StageProjects { request: 1, transfer: id, scope }).1
}

fn import(client: &mut Client, id: u64, mode: ImportMode) -> (Vec<DaemonMessage>, TransferResult) {
    transfer(client, &ClientMessage::ImportProjects { request: 1, transfer: id, mode })
}

/// Moves what an export staged to where an import takes it from.
fn hand_over(home: &Home, from: u64, to: u64) {
    let (from, to) = (staging(home, from), staging(home, to));
    std::fs::rename(from.join("data"), to.join(READY_DIR)).unwrap();
    std::fs::remove_dir(to.join(HISTORY_DIR)).unwrap();
    std::fs::rename(from.join(HISTORY_DIR), to.join(HISTORY_DIR)).unwrap();
}

/// A daemon with one project and a session that printed 100 lines.
fn with_history(home: &Home) -> (harness::Guard, Client, SessionId) {
    let daemon = home.start_daemon();
    let mut client = home.connect();
    let [front, _] = two_roots(home);
    let project = client.create_project(&front);
    let session = client.create_session(project);
    client.attach(session, 0);
    client.type_line(session, "lines 100");
    client.wait_text(session, "the lines", |text| text.contains("DONE100"));
    (daemon, client, session)
}

fn project_files(dir: &Path) -> usize {
    std::fs::read_dir(dir.join("projects")).map_or(0, Iterator::count)
}

#[test]
fn an_export_and_a_replace_bring_the_projects_and_their_history_back() {
    let home = Home::new("t-rep");
    let (_daemon, mut client, session) = with_history(&home);
    staging(&home, 7);
    assert_eq!(export(&mut client, 7), TransferResult::Done);
    let history = staging(&home, 7).join(HISTORY_DIR).join(history_file(session.0));
    let text = std::fs::read_to_string(history).unwrap();
    assert!(text.contains("LINE0\n") && text.contains("DONE100"), "history and screen");
    hand_over(&home, 7, 8);

    // A live session of the project that goes: it is closed, and the client is told.
    let (seen, result) = import(&mut client, 8, ImportMode::Replace);
    assert_eq!(result, TransferResult::Done);
    let closed = |m: &DaemonMessage| {
        matches!(m, DaemonMessage::SessionEvent { session_id, event: SessionEvent::Closed }
            if *session_id == session)
    };
    let removed =
        |m: &DaemonMessage| matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::Removed { .. }));
    assert!(seen.iter().any(closed) && seen.iter().any(removed));
    assert_eq!(projects_created(&seen).len(), 1);
    let mut new = created_sessions(&seen);
    if new.is_empty() {
        let seen = collect(&mut client, "the session", |seen| !created_sessions(seen).is_empty());
        new = created_sessions(&seen);
    }
    let session = new[0].0;
    client.attach(session, 200);
    client.wait_text(session, "the shell under its history", |text| {
        let line = |wanted: &str| text.lines().position(|line| line == wanted);
        let ready = |(at, line): (usize, &str)| line.contains("READY").then_some(at);
        let shell = text.lines().enumerate().filter_map(ready).last();
        line("LINE0") < line("DONE100") && line("LINE0").is_some() && line("DONE100") < shell
    });
    let backup = Swap::new(&home.dir("data"), DATA_PART, 8).backup_dir();
    assert_eq!(project_files(&backup), 1, "the old project is in the backup");
    assert!(!home.dir("data").join(HISTORY_DIR).exists(), "a history is read back once");
}

#[test]
fn a_merge_keeps_the_live_sessions_and_a_refusal_changes_nothing() {
    let home = Home::new("t-mrg");
    let (_daemon, mut client, session) = with_history(&home);
    staging(&home, 7);
    assert_eq!(export(&mut client, 7), TransferResult::Done);
    hand_over(&home, 7, 8);
    let (seen, result) = import(&mut client, 8, ImportMode::Merge);
    assert_eq!(result, TransferResult::Done);
    assert_eq!(projects_created(&seen).len(), 0, "the same project is here already");
    client.type_line(session, "alive");
    client.wait_text(session, "the live session", |text| text.contains("OUT:alive"));

    let broken = staging(&home, 9).join(READY_DIR).join("projects");
    std::fs::create_dir_all(&broken).unwrap();
    std::fs::write(broken.join("x.toml"), "schema_version = 1\nname = 3\n").unwrap();
    let (_, result) = import(&mut client, 9, ImportMode::Replace);
    assert_eq!(result, TransferResult::Refused);
    client.type_line(session, "still");
    client.wait_text(session, "the live session", |text| text.contains("OUT:still"));
    assert_eq!(project_files(&home.dir("data")), 1);
}

#[test]
fn an_export_that_cannot_write_fails_and_a_second_one_is_refused() {
    let home = Home::new("t-bsy");
    let (_daemon, mut client, session) = with_history(&home);
    let dir = staging(&home, 7);
    std::fs::write(dir.join("data"), "in the way").unwrap();
    assert_eq!(export(&mut client, 7), TransferResult::Failed);
    let second = ClientMessage::ImportProjects { request: 2, transfer: 3, mode: ImportMode::Merge };
    staging(&home, 8);
    let scope = StageScope::ProjectsAndHistory;
    let first = ClientMessage::StageProjects { request: 1, transfer: 8, scope };
    client.send_together(&[&first, &second]);
    let seen = collect(&mut client, "both answers", |seen| {
        let answered = |m: &&DaemonMessage| matches!(m, DaemonMessage::Transferred { .. });
        seen.iter().filter(answered).count() == 2
    });
    let busy = DaemonMessage::Transferred { request: 2, result: TransferResult::Busy };
    let done = DaemonMessage::Transferred { request: 1, result: TransferResult::Done };
    assert!(seen.contains(&busy) && seen.contains(&done));
    session_barrier(&mut client, session);
}

/// A crash between the moves of an import and its commit is undone at the next start.
#[test]
fn a_crash_in_the_middle_of_an_import_is_undone_at_the_next_start() {
    let home = Home::new("t-crs");
    let (mut daemon, client, session) = with_history(&home);
    drop(client);
    kill(&mut daemon);
    let data = home.dir("data");
    let swap = Swap::new(&data, DATA_PART, 7);
    std::fs::create_dir_all(swap.new_dir().join("projects")).unwrap();
    std::fs::write(swap.new_dir().join("project-order.toml"), "schema_version = 1\n").unwrap();
    swap.apply(&["project-order.toml".into(), "projects".into()]).unwrap();
    assert_eq!(project_files(&data), 0, "the crash: the old project is moved away");
    let _daemon = home.start_daemon();
    let client = home.connect();
    assert_eq!(projects_created(&client.state).len(), 1);
    assert_eq!(created_sessions(&client.state)[0].0, session);
    assert_eq!(Swap::pending(&data, DATA_PART).unwrap(), []);
}

/// A client that negotiated less than 1.5 gets nothing of it.
#[test]
fn an_older_client_is_not_answered() {
    let home = Home::new("t-old");
    let _daemon = home.start_daemon();
    let old = ProtocolVersion { major: 1, minor: 4 };
    let mut client = Home::connect_at(&home.run_dir(), old);
    let [front, _] = two_roots(&home);
    let project = client.create_project(&front);
    let session = client.create_session(project);
    let scope = StageScope::Projects;
    client.send(&ClientMessage::StageProjects { request: 1, transfer: 7, scope });
    let seen = session_barrier(&mut client, session);
    assert!(!seen.iter().any(|m| matches!(m, DaemonMessage::Transferred { .. })));
}

/// The user ends the sessions while an import runs, also those of another window, and removes a
/// project: the sessions end at once, the project goes after the import.
#[test]
fn sessions_closed_during_an_import_end() {
    const COUNT: usize = 40;
    let home = Home::new("t-close");
    let (_daemon, mut client, first) = with_history(&home);
    staging(&home, 7);
    assert_eq!(export(&mut client, 7), TransferResult::Done);
    hand_over(&home, 7, 8);
    let mut other = home.connect(); // its creations are not counted against the import
    let project_id = other.create_project(&home.dir("state"));
    let mut open: std::collections::HashSet<SessionId> =
        (1..COUNT).map(|_| other.create_session(project_id)).chain([first]).collect();
    let mode = ImportMode::Merge;
    let mut asked = vec![ClientMessage::ImportProjects { request: 1, transfer: 8, mode }];
    asked.extend(open.iter().map(|&session_id| ClientMessage::CloseSession { session_id }));
    asked.push(ClientMessage::RemoveProject { project_id });
    client.send_together(&asked.iter().collect::<Vec<_>>());
    let removed = DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id });
    let seen = collect(&mut client, "the end of the project", |seen| {
        if let Some(DaemonMessage::SessionEvent { session_id, event: SessionEvent::Closed }) =
            seen.last()
        {
            open.remove(session_id);
        }
        seen.last() == Some(&removed)
    });
    assert!(open.is_empty(), "{open:?}");
    let answers: Vec<_> =
        seen.iter().filter(|m| matches!(m, DaemonMessage::Transferred { .. })).collect();
    let done = DaemonMessage::Transferred { request: 1, result: TransferResult::Done };
    assert_eq!(answers, [&done], "the import happened, and was answered before the removal");
}

/// *End sessions* during an import: none of its sessions starts, and the next daemon has them, with
/// their history.
#[test]
fn an_import_starts_nothing_after_the_end_of_all_and_is_there_later() {
    let home = Home::new("t-end");
    let (mut daemon, mut client, _) = with_history(&home);
    staging(&home, 7);
    assert_eq!(export(&mut client, 7), TransferResult::Done);
    hand_over(&home, 7, 8);
    let mode = ImportMode::Replace;
    client.send_together(&[
        &ClientMessage::ImportProjects { request: 1, transfer: 8, mode },
        &ClientMessage::EndSessions { request: 2 },
    ]);
    let answer = DaemonMessage::Answered { request: 2, session: None };
    let seen = collect(&mut client, "the answer", |seen| seen.last() == Some(&answer));
    let done = DaemonMessage::Transferred { request: 1, result: TransferResult::Done };
    assert!(seen.contains(&done) && created_sessions(&seen).is_empty());
    kill(&mut daemon.0);
    let _daemon = home.start_daemon();
    let mut client = home.connect();
    let sessions = created_sessions(&client.state);
    assert_eq!(sessions.len(), 1);
    client.attach(sessions[0].0, 200);
    client.wait_text(sessions[0].0, "its history", |text| text.contains("DONE100"));
}
