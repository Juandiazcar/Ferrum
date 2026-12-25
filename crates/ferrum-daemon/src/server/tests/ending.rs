//! *End sessions* (protocol 1.9): after its answer nothing starts that was asked for before it.

use super::joins::{begin_import, spend};
use super::*;
use ferrum_proto::{END_SESSIONS_MINOR, ImportMode, ProjectId};

fn new_session(project_id: ProjectId) -> ClientMessage {
    ClientMessage::CreateSession { project_id, kind: SessionKind::Terminal, root: 0 }
}

fn is_answer(message: &DaemonMessage) -> bool {
    matches!(message, DaemonMessage::Answered { request: 5, session: None })
}

/// Whether an imported project lists a session, and has its history on disk.
fn imported(rig: &Rig) -> (usize, usize) {
    let listed = rig.daemon.projects.ordered().map(|project| project.sessions().len()).sum();
    let dir = rig.dir.join("data").join(ferrum_project::transfer::HISTORY_DIR);
    (listed, std::fs::read_dir(dir).map_or(0, Iterator::count))
}

/// The *New session* that waits for the import starts and ends before the answer; the imported
/// session stays listed with its history, and starts when a window comes.
#[test]
fn an_import_starts_nothing_after_the_end_of_all() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let other = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let project_id = rig.daemon.sessions[&session].project;
    rig.stage_project(7, "none");
    begin_import(&mut rig, &other, ImportMode::Merge);
    rig.send(&client, &new_session(project_id));
    rig.send(&client, &ClientMessage::OpenProject { project_id, request: 4 }); // no window's wish
    rig.send(&client, &ClientMessage::EndSessions { request: 5 });
    rig.daemon.serve_clients();
    assert!(rig.daemon.sessions.is_empty(), "they end at once");
    rig.wait(&mut client, "the answer", is_answer);
    let closed = |m: &&DaemonMessage| {
        matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Closed, .. })
    };
    assert_eq!(client.got.iter().filter(closed).count(), 2, "told before the answer");
    assert!(!rig.daemon.transfer.is_importing() && rig.daemon.waiting.is_empty());
    (0..5).for_each(|_| rig.turn());
    assert!(rig.daemon.sessions.is_empty(), "nothing starts, though a client is here");
    assert_eq!(rig.daemon.deadline(), None, "and nothing keeps the loop awake");
    assert_eq!(imported(&rig), (1, 1));
    let _window = rig.connect(PROTOCOL_VERSION);
    rig.until("the imported session", |rig| rig.daemon.sessions.len() == 1);
}

/// A client that was there all the time gets them when it opens a project, or asks for a transfer,
/// for which the daemon would stay busy. The answer comes after the end it tells of.
#[test]
fn a_client_that_stays_gets_the_imported_sessions_when_it_asks() {
    for is_opening in [true, false] {
        let mut rig = Rig::new();
        let mut client = rig.connect(PROTOCOL_VERSION);
        let other = rig.connect(PROTOCOL_VERSION);
        let _session = rig.session(&mut client);
        rig.stage_project(7, "none");
        begin_import(&mut rig, &other, ImportMode::Merge);
        rig.send(&client, &ClientMessage::EndSessions { request: 5 });
        rig.wait(&mut client, "the answer", is_answer);
        let closed = |m: &DaemonMessage| {
            matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Closed, .. })
        };
        let at = |found: &dyn Fn(&DaemonMessage) -> bool| client.got.iter().position(found);
        assert!(at(&closed).is_some() && at(&closed) < at(&is_answer));
        (0..5).for_each(|_| rig.turn());
        assert!(rig.daemon.sessions.is_empty());
        let project = rig.daemon.projects.ordered().last().unwrap();
        let project_id = ProjectId(project.id().0);
        rig.send(
            &other,
            &if is_opening {
                ClientMessage::OpenProject { project_id, request: 6 }
            } else {
                let scope = ferrum_proto::StageScope::Projects;
                ClientMessage::StageProjects { request: 6, transfer: 8, scope }
            },
        );
        rig.until("the imported session", |rig| !rig.daemon.sessions.is_empty());
        (0..5).for_each(|_| rig.turn());
        assert_eq!(rig.daemon.sessions.len(), 1, "and no second one");
    }
}

/// The same when only the rate holds *New session* back, and when the window did not wait for the
/// answer: *Quit* in the Dock, a logout.
#[test]
fn a_window_that_is_gone_leaves_nothing_that_starts() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let other = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let project_id = rig.daemon.sessions[&session].project;
    spend(&mut rig, &client);
    (0..3).for_each(|_| rig.send(&client, &new_session(project_id)));
    rig.send(&client, &ClientMessage::EndSessions { request: 5 });
    rig.daemon.serve_clients();
    rig.daemon.clients.remove(&client.id);
    rig.until("the end", |rig| rig.daemon.endings.is_empty());
    assert!(rig.daemon.waiting.is_empty() && rig.daemon.sessions.is_empty());
    assert!(rig.daemon.next_session > session.0 + 3, "each was made, and ended");
    assert!(rig.daemon.clients.contains_key(&other.id));
}

/// A window that comes meanwhile gets the imported sessions once all is ended.
#[test]
fn a_window_that_comes_meanwhile_gets_the_imported_sessions() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let other = rig.connect(PROTOCOL_VERSION);
    rig.stage_project(7, "none");
    begin_import(&mut rig, &other, ImportMode::Merge);
    rig.send(&client, &ClientMessage::EndSessions { request: 5 });
    rig.daemon.serve_clients();
    let _window = rig.connect(PROTOCOL_VERSION);
    rig.wait(&mut client, "the answer", is_answer);
    rig.until("the imported session", |rig| rig.daemon.sessions.len() == 1);
}

/// A client that did not negotiate 1.9 cannot have sent it.
#[test]
fn an_older_client_ends_nothing_with_it() {
    let mut rig = Rig::new();
    let minor = END_SESSIONS_MINOR - 1;
    let mut client = rig.connect(ProtocolVersion { minor, ..PROTOCOL_VERSION });
    let session = rig.session(&mut client);
    rig.send(&client, &ClientMessage::EndSessions { request: 5 });
    rig.daemon.serve_clients();
    assert!(rig.daemon.sessions.contains_key(&session) && rig.daemon.endings.is_empty());
}

/// It is answered once, with the number it asked with last.
#[test]
fn a_client_that_asks_twice_waits_once() {
    let mut rig = Rig::new();
    let client = rig.connect(PROTOCOL_VERSION);
    let other = rig.connect(PROTOCOL_VERSION);
    rig.stage_project(7, "none");
    begin_import(&mut rig, &other, ImportMode::Merge);
    for request in [4, 5] {
        rig.send(&client, &ClientMessage::EndSessions { request });
    }
    rig.daemon.serve_clients();
    assert_eq!(rig.daemon.endings, [(client.id, 5)]);
}
