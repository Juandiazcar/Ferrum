//! Mutations that cannot run at once, for their number or for an import under way: none is dropped.

use super::*;

fn many(rig: &mut Rig, client: &mut TestClient, count: usize) -> Vec<SessionId> {
    (0..count).for_each(|_| {
        rig.session(client);
    });
    rig.pass(Duration::from_secs(60)); // a full burst again
    rig.daemon.sessions.keys().copied().collect()
}

#[test]
fn every_session_ends_when_all_are_closed_at_once() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    for session_id in many(&mut rig, &mut client, 40) {
        rig.send(&client, &ClientMessage::CloseSession { session_id });
    }
    rig.daemon.serve_clients();
    assert_eq!(rig.daemon.sessions.len(), 0, "sessions left running, and nobody was told");
}

#[test]
fn sessions_closed_during_an_import_end() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let ids = many(&mut rig, &mut client, 2);
    rig.stage_project(7, "none");
    // It merges, so it closes no session by itself.
    let mode = ferrum_proto::ImportMode::Merge;
    rig.send(&client, &ClientMessage::ImportProjects { request: 1, transfer: 7, mode });
    rig.daemon.serve_clients();
    assert!(rig.daemon.transfer.is_importing());
    for session_id in &ids {
        rig.send(&client, &ClientMessage::CloseSession { session_id: *session_id });
    }
    rig.daemon.serve_clients();
    assert!(rig.daemon.transfer.is_importing());
    let has_any = |rig: &Rig| ids.iter().any(|id| rig.daemon.sessions.contains_key(id));
    assert!(!has_any(&rig), "they do not wait for it");
    rig.until("the import", |rig| !rig.daemon.transfer.is_importing());
    assert!(!has_any(&rig), "and it does not bring them back");
}

/// Every change is made, however fast they come, and the loop wakes for those that wait.
#[test]
fn changes_that_come_too_fast_are_made_later() {
    let mut rig = Rig::new();
    let client = rig.connect(PROTOCOL_VERSION);
    let roots = List::new(vec![Text::new(rig.dir.path().to_string_lossy())]).unwrap();
    let creation = |number: u32| ClientMessage::CreateProject {
        name: Text::new(format!("made {number}")),
        roots: roots.clone(),
    };
    for number in 0..40 {
        rig.send(&client, &creation(number));
    }
    rig.daemon.serve_clients();
    let made = rig.daemon.projects.order().len();
    assert!(made < 40, "the limit holds: {made}");
    let due = rig.daemon.deadline().unwrap() - rig.clock.now();
    assert!(due <= Duration::from_millis(50), "{due:?}");
    rig.pass(Duration::from_secs(1));
    rig.send(&client, &creation(40));
    rig.daemon.serve_clients(); // before the turn of the others
    rig.daemon.clients.remove(&client.id);
    rig.daemon.update_idle();
    assert_eq!(rig.daemon.idle_since, None, "the daemon does not end before they are made");
    rig.until("every project", |rig| rig.daemon.projects.order().len() == 41);
    assert_eq!(rig.daemon.waiting_deadline(), None);
    rig.turn();
    assert!(rig.daemon.idle_since.is_some());
    assert!(!rig.daemon.waiting.knows(client.id), "nothing is kept of who is gone");
    let projects = &rig.daemon.projects;
    let last = projects.order().last().and_then(|id| projects.get(*id)).unwrap();
    assert_eq!(last.name(), "made 40", "in the order they were asked for");
}

/// *Remove project* ends its sessions: asked for during an import, it does when that is over,
/// though the window is gone by then.
#[test]
fn a_project_removed_during_an_import_goes_after_it() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let mut other = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let project_id = rig.daemon.sessions[&session].project;
    rig.stage_project(7, "none");
    let mode = ferrum_proto::ImportMode::Merge;
    rig.send(&other, &ClientMessage::ImportProjects { request: 1, transfer: 7, mode });
    rig.daemon.serve_clients();
    rig.send(&client, &ClientMessage::RemoveProject { project_id });
    rig.daemon.serve_clients();
    assert!(rig.daemon.transfer.is_importing());
    assert!(rig.daemon.sessions.contains_key(&session), "it waits");
    assert_eq!(rig.daemon.waiting_deadline(), None, "for the end of the import, not for a time");
    rig.daemon.clients.remove(&client.id);
    rig.until("the removal", |rig| !rig.daemon.sessions.contains_key(&session));
    assert!(!rig.daemon.transfer.is_importing());
    rig.wait(&mut other, "the news", |m| {
        matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id: id })
            if *id == project_id)
    });
    let kept = rig.daemon.projects.order().len();
    assert_eq!(kept, 1, "the imported one");
}

/// `docs/10` §2: what waits is bounded. Who sends more is disconnected, not left waiting.
#[test]
fn a_client_cannot_make_the_daemon_keep_without_end() {
    for (clients, changes, bound) in [(1, 200, 64 * 1_024), (6, 90, 256 * 1_024)] {
        let mut rig = Rig::new();
        let flooders: Vec<_> = (0..clients).map(|_| rig.connect(PROTOCOL_VERSION)).collect();
        let calm = rig.connect(PROTOCOL_VERSION);
        let name = Text::new("n".repeat(1_000));
        let change = ClientMessage::RenameSession { session_id: SessionId(1), name };
        for flooder in &flooders {
            (0..changes).for_each(|_| rig.send(flooder, &change));
        }
        rig.until("the end of a connection", |rig| {
            assert!(rig.daemon.waiting.bytes() <= bound);
            flooders.iter().any(|flooder| !rig.daemon.clients.contains_key(&flooder.id))
        });
        rig.send(&calm, &change);
        rig.until("what waited", |rig| rig.daemon.waiting.is_empty());
        assert!(rig.daemon.clients.contains_key(&calm.id));
    }
}
