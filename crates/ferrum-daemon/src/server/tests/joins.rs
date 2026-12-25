//! Mutations that cannot run at once, for their number or for an import under way: none is dropped.

use super::*;
use crate::client::Phase;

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

/// Spends the changes `client` may do at once: its next ones wait.
pub(super) fn spend(rig: &mut Rig, client: &TestClient) {
    let now = rig.clock.now();
    while rig.daemon.waiting.allow(client.id, now) {}
}

/// `client` starts the import of staged transfer 7.
pub(super) fn begin_import(rig: &mut Rig, client: &TestClient, mode: ferrum_proto::ImportMode) {
    rig.pass(Duration::from_secs(60)); // a full burst again
    rig.send(client, &ClientMessage::ImportProjects { request: 1, transfer: 7, mode });
    rig.daemon.serve_clients();
    assert!(rig.daemon.transfer.is_importing());
}

fn rename(session_id: SessionId, name: &str) -> ClientMessage {
    ClientMessage::RenameSession { session_id, name: Text::new(name) }
}

/// `docs/10` §2: what waits is bounded, in changes and in bytes. Who sends more is disconnected.
#[test]
fn a_client_cannot_make_the_daemon_keep_without_end() {
    for length in [1, 4_000] {
        let mut rig = Rig::new();
        let flooder = rig.connect(PROTOCOL_VERSION);
        spend(&mut rig, &flooder);
        let change = rename(SessionId(1), &"n".repeat(length));
        (0..4_100).for_each(|_| rig.send(&flooder, &change));
        rig.until("the end of its connection", |rig| {
            assert!(rig.daemon.waiting.bytes() <= 520 * 1_024);
            !rig.daemon.clients.contains_key(&flooder.id)
        });
        assert!(!rig.daemon.waiting.is_empty(), "what came before is still done");
    }
}

/// A process that connects again and again fills only the room of those that are gone, and not
/// all of that: the change of another client waits, and is done also when that one leaves.
#[test]
fn a_client_that_reconnects_costs_no_other_its_changes() {
    let mut rig = Rig::new();
    let mut calm = rig.connect(PROTOCOL_VERSION);
    let session_id = rig.session(&mut calm);
    for _ in 0..12 {
        let flooder = rig.connect(PROTOCOL_VERSION);
        spend(&mut rig, &flooder);
        let change = rename(SessionId(9), &"n".repeat(1_000));
        (0..200).for_each(|_| rig.send(&flooder, &change));
        while rig.daemon.clients[&flooder.id].readable {
            rig.daemon.serve_clients();
        }
        rig.daemon.clients.remove(&flooder.id);
        rig.daemon.run_waiting();
        assert!(rig.daemon.waiting.bytes() < 1_024 * 1_024);
    }
    assert!(rig.daemon.waiting.bytes() > 512 * 1_024, "their room is full");
    let calm = rig.connect(PROTOCOL_VERSION); // after them, and still first with its few
    spend(&mut rig, &calm);
    rig.send(&calm, &rename(session_id, "mine"));
    rig.daemon.serve_clients();
    assert_eq!(rig.daemon.clients[&calm.id].phase, Phase::Ready(PROTOCOL_VERSION));
    rig.daemon.clients.remove(&calm.id);
    rig.until("what waited", |rig| rig.daemon.waiting.is_empty());
    let project = rig.daemon.projects.ordered().next().unwrap();
    assert_eq!(project.sessions()[0].name.as_deref(), Some("mine"));
}

/// A recipe of any size waits like every other change, also behind one, and one may follow it.
#[test]
fn a_large_recipe_waits_for_an_import() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let other = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let project_id = rig.daemon.sessions[&session].project;
    rig.stage_project(7, "none");
    begin_import(&mut rig, &other, ferrum_proto::ImportMode::Merge);
    let start = ferrum_proto::StoredStart {
        name: Text::new("n"),
        profile: None,
        root: 0,
        subdir: None,
        command: Some(Text::new("c".repeat(4_000))),
    };
    let recipe = Some(ferrum_proto::StoredRecipe {
        sessions: List::new(vec![start; 30]).unwrap(),
        arrangement: ferrum_proto::Arrangement::Single,
    });
    rig.send(&client, &rename(session, "before"));
    let was = None;
    rig.send(&client, &ClientMessage::SetRecipe { project_id, was, recipe: recipe.clone() });
    rig.send(&client, &rename(session, "after"));
    rig.daemon.serve_clients();
    assert!(rig.daemon.transfer.is_importing());
    let answer = rig.wait(&mut client, "the recipe", |m| matches!(m, DaemonMessage::Recipe { .. }));
    assert_eq!(answer, DaemonMessage::Recipe { project_id, recipe });
    rig.until("the rest", |rig| rig.daemon.waiting.is_empty());
    let project = rig.daemon.projects.ordered().next().unwrap();
    assert_eq!(project.sessions()[0].name.as_deref(), Some("after"));
}

/// A divider was moved and then a pane closed: the close goes first, and the move is kept.
#[test]
fn a_layout_that_waited_keeps_what_did_not_close() {
    use ferrum_proto::{Axis, Layout, LayoutNode, PerMille};
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let first = rig.session(&mut client);
    let project_id = rig.daemon.sessions[&first].project;
    let kind = SessionKind::Terminal;
    let [second, third] = [2, 3].map(|count| {
        rig.send(&client, &ClientMessage::CreateSession { project_id, kind, root: 0 });
        rig.until("a session", |rig| rig.daemon.sessions.len() == count);
        *rig.daemon.sessions.keys().last().unwrap()
    });
    let split = |ratio: u16| {
        let ratio = PerMille::try_from(ratio).unwrap();
        LayoutNode::Split { axis: Axis::Horizontal, ratio }
    };
    let [a, b, c] = [first, second, third].map(LayoutNode::Pane);
    let save = |nodes: Vec<LayoutNode>| {
        let layout = Layout(List::new(nodes).unwrap());
        ClientMessage::SaveLayout { project_id, layout }
    };
    rig.send(&client, &save(vec![split(500), a, split(500), b, c]));
    rig.daemon.serve_clients();
    spend(&mut rig, &client);
    rig.send(&client, &save(vec![split(300), a, split(500), b, c]));
    rig.send(&client, &ClientMessage::CloseSession { session_id: third });
    rig.daemon.serve_clients();
    assert!(!rig.daemon.waiting.is_empty() && rig.daemon.sessions.len() == 2);
    rig.until("the layout", |rig| rig.daemon.waiting.is_empty());
    let layout = crate::layout::to_proto(rig.daemon.projects.ordered().next().unwrap().layout());
    assert_eq!(layout, Layout(List::new(vec![split(300), a, b]).unwrap()));
}

/// *Remove project* waits for an import that brings the same project back from a backup: it was
/// asked of the one before. A project made meanwhile is still made.
#[test]
fn what_waited_is_not_done_to_a_project_that_an_import_replaced() {
    use ferrum_project::transfer::{READY_DIR, staging_dir};
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let other = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    let project_id = rig.daemon.sessions[&session].project;
    let key = ferrum_project::ProjectId(project_id.0);
    let ready = staging_dir(&rig.dir.join("data"), 7).join(READY_DIR).join("projects");
    std::fs::create_dir_all(&ready).unwrap();
    let project = rig.daemon.projects.get(key).unwrap();
    let schema = &ferrum_project::PROJECT_SCHEMA;
    let text = ferrum_config::store::to_toml_string(project, schema).unwrap();
    std::fs::write(ready.join(key.file_name()), text).unwrap();
    begin_import(&mut rig, &other, ferrum_proto::ImportMode::Replace);
    let roots = List::new(vec![Text::new(rig.dir.path().to_string_lossy())]).unwrap();
    let layout = ferrum_proto::Layout::default();
    for message in [
        ClientMessage::CreateProject { name: Text::new("made meanwhile"), roots },
        ClientMessage::SaveLayout { project_id, layout },
        ClientMessage::SetRecipe { project_id, was: None, recipe: None },
        ClientMessage::RemoveProject { project_id },
        ClientMessage::OpenProject { project_id, request: 9 },
    ] {
        rig.send(&client, &message);
    }
    rig.daemon.serve_clients();
    assert!(rig.daemon.transfer.is_importing());
    rig.wait(&mut client, "the answer", |m| {
        matches!(m, DaemonMessage::Answered { request: 9, session: None })
    });
    rig.until("the rest", |rig| rig.daemon.waiting.is_empty());
    client.receive();
    let has = |is: fn(&DaemonMessage) -> bool| client.got.iter().any(is);
    assert!(has(|m| matches!(m, DaemonMessage::LayoutEvent { .. })), "the save is answered");
    assert!(has(|m| matches!(m, DaemonMessage::Recipe { .. })), "and the recipe");
    assert!(!rig.daemon.transfer.is_importing());
    let names: Vec<&str> =
        rig.daemon.projects.ordered().map(ferrum_project::Project::name).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(rig.daemon.projects.get(key).is_some() && names[1] == "made meanwhile");
}
