//! `AC-PROJ-01` "branch shown", end to end through the window's state: a project with two
//! roots in different git repositories; each session's branch is read by the IPC thread from
//! where it works, and its chip shows it when it differs from the project's (`docs/09` §2).

use std::path::Path;

use ferrum_testkit::temp::TempDir;

use super::*;

fn repository(root: &Path, branch: &str) {
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git").join("HEAD"), format!("ref: refs/heads/{branch}\n")).unwrap();
}

#[test]
fn a_sessions_branch_shows_when_it_differs_from_the_projects() {
    let dir = TempDir::new("chips").unwrap();
    let (front, back) = (dir.join("front"), dir.join("back"));
    repository(&front, "main");
    repository(&back, "feature");
    let mut h = harness(PROJECTS_MINOR);
    let roots = [&front, &back].map(|root| Text::new(root.to_str().unwrap()));
    let info = ProjectInfo {
        project_id: ProjectId(Uuid::from_u128(1)),
        name: Text::new("shop"),
        color: Rgb { r: 1, g: 2, b: 3 },
        icon: None,
        roots: List::new(roots.to_vec()).unwrap(),
        sessions: List::default(),
        layout: Layout::default(),
    };
    // OSC 7's form: `file://host/path`, forward slashes (`file://host/C:/...` on Windows).
    let path = back.to_str().unwrap().replace('\\', "/");
    let uri = Text::new(format!("file://host/{}", path.trim_start_matches('/')));
    let cwd = DaemonMessage::SessionEvent {
        session_id: SessionId(2),
        event: SessionEvent::CwdChanged(uri),
    };
    let created = DaemonMessage::ProjectEvent(ProjectEvent::Created(info));
    h.daemon(&[created, session(1, 1), session(2, 1), cwd, DaemonMessage::Synced]);
    let mut read = Vec::new();
    while read.len() < 2 {
        if let UserEvent::Branches(branches) = h.events.recv_timeout(DEADLINE).unwrap() {
            read.extend(branches);
        }
    }
    h.app.state.set_branches(read);
    let model = h.app.state.model((h.app.shown, h.app.focused), crate::state::Extras::default());
    let chips: Vec<_> = model.projects[0].sessions.iter().map(|s| s.chips.branch.clone()).collect();
    assert_eq!(
        chips,
        [None, Some("feature".to_owned())],
        "the project's own branch is not repeated"
    );
}
