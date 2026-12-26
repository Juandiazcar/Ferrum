//! Moving a session to another project (`FR-PROJ-003`, `FR-UI-003`), whose folders are others.

use std::path::PathBuf;

use ferrum_proto::ProjectId;

use super::*;

impl Rig {
    /// A project over the folders `names` of the test's own.
    fn project_over(&mut self, client: &mut TestClient, names: &[&str]) -> ProjectId {
        let path = |name: &&str| Text::new(self.dir.path().join(name).to_string_lossy());
        let roots = List::new(names.iter().map(path).collect()).unwrap();
        self.send(client, &ClientMessage::CreateProject { name: Text::new("p"), roots });
        let created = self.wait(client, "a project", |m| {
            matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::Created(_)))
        });
        let DaemonMessage::ProjectEvent(ProjectEvent::Created(info)) = created else {
            unreachable!()
        };
        info.project_id
    }

    /// The root of `session` in `project`, and the folder it starts in again.
    fn place(&self, project: ProjectId, session: SessionId) -> (u16, PathBuf) {
        let project = self.daemon.projects.get(ferrum_project::ProjectId(project.0)).unwrap();
        let entry = project.sessions().iter().find(|e| e.key.0 == session.0).unwrap();
        let root = project.roots()[usize::from(entry.root)].clone();
        (entry.root, entry.cwd.clone().unwrap_or(root))
    }
}

/// Whatever folders the other project has: the session belongs to the same one there, else to the
/// first, and starts again where it was.
#[test]
fn a_session_of_any_folder_moves_to_any_project() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let back = rig.dir.path().join("back");
    for (names, root) in [(&["other"][..], 0), (&["a", "b", "back"], 2), (&["c", "d", "e"], 0)] {
        let from = rig.project_over(&mut client, &["front", "back"]);
        let create =
            ClientMessage::CreateSession { project_id: from, kind: SessionKind::Terminal, root: 1 };
        rig.send(&client, &create);
        let created = rig.wait(&mut client, "a session", |m| {
            matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Created(_), .. })
        });
        let DaemonMessage::SessionEvent { session_id, .. } = created else { unreachable!() };
        let project_id = rig.project_over(&mut client, names);
        rig.send(&client, &ClientMessage::MoveSession { session_id, project_id, index: 0 });
        rig.wait(&mut client, "the move", |m| {
            matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::SessionMoved { .. }))
        });
        assert_eq!(rig.place(project_id, session_id), (root, back.clone()), "{names:?}");
    }
}
