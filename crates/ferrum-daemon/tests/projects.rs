//! The sidebar's project messages of protocol 1.3 (`FR-PROJ-002`, `FR-PROJ-007`, `docs/09`
//! §2–3) against a real daemon: a new project runs its startup recipe (names, roots, layout,
//! typed command); opening a project with no session starts one; quick terminals share one
//! synthetic Scratch project, also after a restart; removing a project closes its sessions and
//! deletes its file; Duplicate layout copies the split tree with new sessions. Each request is
//! answered (`Answered`) with the session to show, after the events it caused. The files,
//! older clients and `AC-PROJ-01` are in `projects_files.rs`.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, reason = "test code")]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/projects.rs"]
mod projects;

use std::path::Path;

use ferrum_proto::{
    Arrangement, Axis, ClientMessage, DaemonMessage, Layout, LayoutNode, List, NewProject,
    PerMille, ProjectChange, ProjectEvent, RecipeEntry, RecipeSpec, Rgb, SessionEvent, SessionId,
    Text,
};

use harness::{Client, Home, kill};
use projects::{
    collect, created_sessions, project_barrier, projects_created, request, session_barrier,
    text_of, two_roots,
};

/// The session child (see `support/helper.rs`); ignored when run directly.
#[test]
#[ignore = "the session child of the daemon tests"]
fn helper_child() {
    helper::run_if_child();
}

const COLOR: Rgb = Rgb { r: 0x22, g: 0x88, b: 0xCC };

fn created_project(messages: &[DaemonMessage]) -> ferrum_proto::ProjectInfo {
    messages
        .iter()
        .find_map(|m| match m {
            DaemonMessage::ProjectEvent(ProjectEvent::Created(info)) => Some(info.clone()),
            _ => None,
        })
        .unwrap()
}

/// The recipe project of these tests, as request `request`.
pub(crate) fn recipe_project(front: &Path, back: &Path, request: u64) -> NewProject {
    let entry = |name: &str, root, command: Option<&str>| RecipeEntry {
        name: Text::new(name),
        profile: None,
        root,
        command: command.map(Text::new),
    };
    let api = RecipeEntry { profile: Some(Text::new("helper")), ..entry("api", 1, None) };
    let sessions = vec![entry("web", 0, Some("title recipe-ran")), api];
    let recipe =
        RecipeSpec { sessions: List::new(sessions).unwrap(), arrangement: Arrangement::SideBySide };
    NewProject {
        name: Text::new("Shop"),
        roots: List::new(vec![text_of(front), text_of(back)]).unwrap(),
        color: COLOR,
        icon: Some(Text::new("λ")),
        recipe: Some(recipe),
        request,
    }
}

#[test]
fn a_new_project_runs_its_startup_recipe() {
    let home = Home::new("p-rcp");
    let _daemon = home.start_daemon();
    let mut client = home.connect();
    let [front, back] = two_roots(&home);
    let message = ClientMessage::NewProject(recipe_project(&front, &back, 1));
    let (answered, shown) = request(&mut client, 1, &message);
    let project = created_project(&answered);
    assert_eq!((project.name.as_str(), project.color), ("Shop", COLOR));
    assert_eq!(project.icon.as_ref().map(Text::as_str), Some("λ"));
    let titled = |m: &DaemonMessage| {
        matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Title(t), .. }
            if t.as_str() == "recipe-ran")
    };
    let back_name = back.file_name().unwrap().to_string_lossy().into_owned();
    let in_back = |m: &DaemonMessage| match m {
        DaemonMessage::SessionEvent { event: SessionEvent::CwdChanged(uri), .. } => {
            uri.as_str().ends_with(&back_name)
        }
        _ => false,
    };
    let what = "the typed command and the second root";
    let mut seen = answered;
    if !(seen.iter().any(titled) && seen.iter().any(in_back)) {
        let before = seen.clone();
        seen.extend(collect(&mut client, what, |more| {
            let all = || before.iter().chain(more);
            all().any(titled) && all().any(in_back)
        }));
    }
    assert_eq!(shown, Some(created_sessions(&seen)[0].0), "the answer names the first session");
    check_recipe_sessions(&seen, &back);
}

/// The recipe's sessions: names and order, layout, the typed command, the second root, and each
/// one's process.
fn check_recipe_sessions(seen: &[DaemonMessage], back: &Path) {
    let created = created_sessions(seen);
    let names: Vec<_> = created.iter().map(|(_, i)| i.name.as_ref().unwrap().as_str()).collect();
    assert_eq!(names, ["web", "api"], "named and ordered as the recipe");
    let (web, api) = (created[0].0, created[1].0);
    let layout = seen.iter().find_map(|m| match m {
        DaemonMessage::LayoutEvent { layout, .. } => Some(layout.clone()),
        _ => None,
    });
    let split = LayoutNode::Split { axis: Axis::Horizontal, ratio: PerMille::HALF };
    let panes = [split, LayoutNode::Pane(web), LayoutNode::Pane(api)];
    assert_eq!(layout.unwrap().0.as_slice(), panes, "Front + back: side by side");
    let event_of = |session: SessionId| {
        seen.iter().filter_map(move |m| match m {
            DaemonMessage::SessionEvent { session_id, event } if *session_id == session => {
                Some(event)
            }
            _ => None,
        })
    };
    let ran = |e: &SessionEvent| matches!(e, SessionEvent::Title(t) if t.as_str() == "recipe-ran");
    assert!(event_of(web).any(ran), "the first session's startup command was typed");
    assert!(!event_of(api).any(ran), "the second session has no startup command");
    let back_name = back.file_name().unwrap().to_string_lossy().into_owned();
    let in_back = |e: &SessionEvent| match e {
        SessionEvent::CwdChanged(uri) => uri.as_str().ends_with(&back_name),
        _ => false,
    };
    assert!(event_of(api).any(in_back), "the second session started in the second root");
    let started = |e: &SessionEvent| match e {
        SessionEvent::Started { pid, started_at, profile } if *pid > 0 && *started_at > 0 => {
            Some(profile.as_ref().map(|p| p.as_str().to_owned()))
        }
        _ => None,
    };
    let processes =
        [web, api].map(|session| event_of(session).filter_map(started).collect::<Vec<_>>());
    let expected = [(); 2].map(|()| vec![Some("helper".to_owned())]);
    assert_eq!(processes, expected, "each session reports its process and profile (tooltip)");
}

#[test]
fn opening_a_project_without_sessions_starts_one_and_only_then() {
    let home = Home::new("p-open");
    let _daemon = home.start_daemon();
    let mut client = home.connect();
    let project = client.create_project(&home.dir("data"));
    let open = |request| ClientMessage::OpenProject { project_id: project, request };
    let (seen, shown) = request(&mut client, 1, &open(1));
    let created = created_sessions(&seen);
    assert_eq!((created.len(), shown), (1, Some(created[0].0)), "one session, shown");
    let (mut seen, shown) = request(&mut client, 2, &open(2));
    assert_eq!(shown, None, "the project has a session: nothing starts");
    seen.extend(session_barrier(&mut client, created[0].0));
    assert!(created_sessions(&seen).is_empty(), "no session was announced before the barrier");
}

/// Sends quick terminal `number` and returns the messages up to its answer.
fn quick_terminal(client: &mut Client, root: &Path, number: u64) -> Vec<DaemonMessage> {
    let name = Text::new("Scratch");
    let message = ClientMessage::QuickTerminal { name, root: text_of(root), request: number };
    let (seen, shown) = request(client, number, &message);
    assert_eq!(shown, created_sessions(&seen).first().map(|(id, _)| *id), "it shows its session");
    seen
}

#[test]
fn quick_terminals_share_one_scratch_project_across_restarts() {
    let home = Home::new("p-scr");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let root = home.dir("data");
    let first = quick_terminal(&mut client, &root, 1);
    let scratch = projects_created(&first);
    assert_eq!(scratch.len(), 1, "the first quick terminal creates the Scratch project");
    let second = quick_terminal(&mut client, &root, 2);
    assert!(projects_created(&second).is_empty(), "the second one reuses it");
    let rename = ProjectChange::Rename(Text::new("Mine"));
    client.send(&ClientMessage::UpdateProject { project_id: scratch[0], change: rename });
    let _renamed = project_barrier(&mut client, scratch[0]);
    drop(client);
    kill(&mut daemon);
    let _daemon = home.start_daemon();
    let mut client = home.connect();
    let third = quick_terminal(&mut client, &root, 3);
    assert!(projects_created(&third).is_empty(), "renamed and restarted, it is still Scratch");
    assert_eq!(created_sessions(&third)[0].1.project_id, scratch[0]);
}

#[test]
fn removing_a_project_closes_its_sessions_and_deletes_its_file() {
    let home = Home::new("p-rm");
    let _daemon = home.start_daemon();
    let mut client = home.connect();
    let project = client.create_project(&home.dir("data"));
    let session = client.create_session(project);
    let file = home.dir("data").join("projects").join(format!("{}.toml", project.0.hyphenated()));
    let _written = project_barrier(&mut client, project);
    assert!(file.exists(), "{file:?}");
    client.send(&ClientMessage::RemoveProject { project_id: project });
    let seen = collect(&mut client, "the removal", |seen| {
        seen.iter().any(|m| matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::Removed { .. })))
    });
    let closed = DaemonMessage::SessionEvent { session_id: session, event: SessionEvent::Closed };
    assert!(seen.contains(&closed), "its session was closed");
    assert!(!file.exists(), "its file is deleted when the removal is announced");
}

#[test]
fn duplicate_layout_copies_the_tree_with_new_sessions() {
    let home = Home::new("p-dup");
    let _daemon = home.start_daemon();
    let mut client = home.connect();
    let project = client.create_project(&home.dir("data"));
    let (first, second) = (client.create_session(project), client.create_session(project));
    let split = LayoutNode::Split { axis: Axis::Vertical, ratio: PerMille::try_from(300).unwrap() };
    let nodes = vec![split, LayoutNode::Pane(second), LayoutNode::Pane(first)];
    let layout = Layout(List::new(nodes).unwrap());
    client.send(&ClientMessage::SaveLayout { project_id: project, layout });
    let _saved = project_barrier(&mut client, project);
    let name = Text::new("copy");
    let message = ClientMessage::DuplicateLayout { project_id: project, name, request: 1 };
    let (seen, shown) = request(&mut client, 1, &message);
    let copy = created_project(&seen);
    assert_eq!(copy.name.as_str(), "copy");
    let new: Vec<SessionId> = created_sessions(&seen).into_iter().map(|(id, _)| id).collect();
    assert_eq!((new.len(), shown), (2, new.first().copied()));
    assert!(!new.contains(&first) && !new.contains(&second), "new sessions");
    let layout = seen.iter().find_map(|m| match m {
        DaemonMessage::LayoutEvent { project_id, layout } if *project_id == copy.project_id => {
            Some(layout.clone())
        }
        _ => None,
    });
    let expected = [split, LayoutNode::Pane(new[0]), LayoutNode::Pane(new[1])];
    assert_eq!(layout.unwrap().0.as_slice(), expected, "same shape, pane for pane");
}

/// Every `SaveLayout` is answered (`docs/02` §4: the daemon is authoritative): a stored one is
/// announced, a refused one (a session the project does not hold) is answered to its sender
/// with the layout stored, so the window goes back to it.
#[test]
fn a_refused_layout_is_answered_with_the_stored_one() {
    let home = Home::new("p-lay");
    let _daemon = home.start_daemon();
    let mut client = home.connect();
    let project = client.create_project(&home.dir("data"));
    let (first, second) = (client.create_session(project), client.create_session(project));
    let split = LayoutNode::Split { axis: Axis::Horizontal, ratio: PerMille::HALF };
    let stored =
        Layout(List::new(vec![split, LayoutNode::Pane(first), LayoutNode::Pane(second)]).unwrap());
    client.send(&ClientMessage::SaveLayout { project_id: project, layout: stored.clone() });
    let echo = client.wait_for("the echo", |m| matches!(m, DaemonMessage::LayoutEvent { .. }));
    assert_eq!(echo, DaemonMessage::LayoutEvent { project_id: project, layout: stored.clone() });
    let unknown = SessionId(second.0 + 1_000);
    let bad =
        Layout(List::new(vec![split, LayoutNode::Pane(first), LayoutNode::Pane(unknown)]).unwrap());
    client.send(&ClientMessage::SaveLayout { project_id: project, layout: bad });
    let answer = client.wait_for("the answer", |m| matches!(m, DaemonMessage::LayoutEvent { .. }));
    assert_eq!(answer, DaemonMessage::LayoutEvent { project_id: project, layout: stored });
}
