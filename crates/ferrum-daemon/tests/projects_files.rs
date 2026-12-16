//! Projects on disk and across versions (`FR-DATA-004`, `docs/02` §4): a project's directories
//! change and keep at least one; a client of protocol 1.2 gets none of the 1.3 messages; a data
//! directory of an earlier build (`<id>.toml.toml` files) is migrated at start, so a removed
//! project stays removed; and `AC-PROJ-01` (`docs/08` §5): a project with two roots groups its
//! sessions and its layout survives a restart of the daemon (the branch shown is the UI's, in
//! `ferrum-app`'s state tests).

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, reason = "test code")]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/projects.rs"]
mod projects;

use ferrum_config::store;
use ferrum_project::{PROJECT_SCHEMA, Project, ProjectId as ProjectKey};
use ferrum_proto::{
    ClientMessage, DaemonMessage, List, ProjectChange, ProjectEvent, ProjectId, ProtocolVersion,
    SessionEvent, Text,
};

use harness::{Home, kill};
use projects::{collect, project_barrier, request, text_of, two_roots};

/// The session child (see `support/helper.rs`); ignored when run directly.
#[test]
#[ignore = "the session child of the daemon tests"]
fn helper_child() {
    helper::run_if_child();
}

#[test]
fn a_projects_directories_change_and_keep_one() {
    let home = Home::new("p-roots");
    let _daemon = home.start_daemon();
    let mut client = home.connect();
    let [front, back] = two_roots(&home);
    let project = client.create_project(&front);
    let roots = List::new(vec![text_of(&front), text_of(&back)]).unwrap();
    let change = ProjectChange::SetRoots(roots);
    client.send(&ClientMessage::UpdateProject { project_id: project, change: change.clone() });
    let updated =
        DaemonMessage::ProjectEvent(ProjectEvent::Updated { project_id: project, change });
    client.wait_for("the new roots", |m| *m == updated);
    let empty = ProjectChange::SetRoots(List::default());
    client.send(&ClientMessage::UpdateProject { project_id: project, change: empty });
    let seen = project_barrier(&mut client, project);
    let refused = !seen
        .iter()
        .any(|m| matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::Updated { .. })));
    assert!(refused, "a project keeps at least one root");
}

#[test]
fn older_clients_get_no_1_3_message() {
    let home = Home::new("p-old");
    let _daemon = home.start_daemon();
    let mut ui = home.connect();
    let mut old = Home::connect_at(&home.run_dir(), ProtocolVersion { major: 1, minor: 2 });
    let project = ui.create_project(&home.dir("data"));
    let message = ClientMessage::OpenProject { project_id: project, request: 1 };
    let (_opened, _shown) = request(&mut ui, 1, &message);
    ui.send(&ClientMessage::RemoveProject { project_id: project });
    ui.wait_for("the removal", |m| {
        matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::Removed { .. }))
    });
    let barrier = ui.create_project(&home.dir("data"));
    let seen = collect(&mut old, "the barrier", |seen| is_created(seen.last(), barrier));
    let newer = seen.iter().any(|m| {
        matches!(
            m,
            DaemonMessage::Answered { .. }
                | DaemonMessage::ProjectEvent(ProjectEvent::Removed { .. })
                | DaemonMessage::SessionEvent { event: SessionEvent::Started { .. }, .. }
        )
    });
    assert!(!newer, "a 1.2 client decodes none of the 1.3 messages: {seen:?}");
    assert!(
        seen.iter().any(|m| matches!(m, DaemonMessage::SessionEvent { .. })),
        "it saw the session"
    );
}

#[test]
fn files_of_an_earlier_build_are_migrated_and_a_removed_project_stays_removed() {
    let home = Home::new("p-mig");
    let dir = home.dir("data").join(ferrum_project::PROJECTS_DIR);
    let project = Project::new(ProjectKey::new_random(), vec![home.dir("data")]).unwrap();
    // The layout `main` writes: `<id>.toml` plus another `.toml`.
    let legacy = dir.join(format!("{}.toml", project.id().file_name()));
    store::save(&legacy, &project, &PROJECT_SCHEMA).unwrap();
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let id = ProjectId(project.id().0);
    let listed = client.state.iter().any(|m| is_created(Some(m), id));
    assert!(listed, "the earlier build's project is loaded");
    assert!(!legacy.exists() && dir.join(project.id().file_name()).exists(), "renamed");
    client.send(&ClientMessage::UpdateProject {
        project_id: id,
        change: ProjectChange::Rename(Text::new("x")),
    });
    client.send(&ClientMessage::RemoveProject { project_id: id });
    client.wait_for("the removal", |m| {
        matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::Removed { .. }))
    });
    drop(client);
    kill(&mut daemon);
    let _daemon = home.start_daemon();
    let client = home.connect();
    let back = client.state.iter().any(|m| is_created(Some(m), id));
    assert!(!back, "the removed project does not come back from an old file");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "no project file is left");
}

/// `AC-PROJ-01`: two roots, the sessions grouped under the project, the layout across a restart.
#[test]
fn ac_proj_01_two_roots_group_sessions_and_the_layout_survives_a_restart() {
    let home = Home::new("p-ac01");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let [front, back] = two_roots(&home);
    let spec = ferrum_proto::NewProject {
        name: Text::new("Shop"),
        roots: List::new(vec![text_of(&front), text_of(&back)]).unwrap(),
        color: ferrum_proto::Rgb { r: 1, g: 2, b: 3 },
        icon: None,
        recipe: Some(ferrum_proto::RecipeSpec {
            sessions: List::new(vec![entry("web", 0), entry("api", 1)]).unwrap(),
            arrangement: ferrum_proto::Arrangement::SideBySide,
        }),
        request: 1,
    };
    let (seen, _shown) = request(&mut client, 1, &ClientMessage::NewProject(spec));
    let layout = seen.iter().find_map(|m| match m {
        DaemonMessage::LayoutEvent { layout, .. } => Some(layout.clone()),
        _ => None,
    });
    let project = projects::projects_created(&seen)[0];
    drop(client);
    kill(&mut daemon);
    let _daemon = home.start_daemon();
    let client = home.connect();
    let listed = client.state.iter().find_map(|m| match m {
        DaemonMessage::ProjectEvent(ProjectEvent::Created(info)) if info.project_id == project => {
            Some(info.clone())
        }
        _ => None,
    });
    let listed = listed.expect("the project is restored");
    assert_eq!(listed.roots.as_slice().len(), 2, "both roots");
    assert_eq!(listed.sessions.as_slice().len(), 2, "its sessions stay grouped under it");
    assert_eq!(Some(listed.layout), layout, "the layout persisted across the restart");
}

/// Whether `message` lists project `id`.
fn is_created(message: Option<&DaemonMessage>, id: ProjectId) -> bool {
    match message {
        Some(DaemonMessage::ProjectEvent(ProjectEvent::Created(info))) => info.project_id == id,
        _ => false,
    }
}

fn entry(name: &str, root: u16) -> ferrum_proto::RecipeEntry {
    ferrum_proto::RecipeEntry { name: Text::new(name), profile: None, root, command: None }
}
