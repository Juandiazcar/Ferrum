//! Moving a session to another project (`FR-PROJ-003`, `FR-UI-003`), whose folders are others.

use std::path::PathBuf;

use ferrum_config::{MaxRoots, MaxSessions};
use ferrum_proto::{ProjectChange, ProjectId};

use super::*;

impl Rig {
    /// A project over the folders `names` of the test's own.
    pub(super) fn project_over(&mut self, client: &mut TestClient, names: &[&str]) -> ProjectId {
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
    pub(super) fn place(&self, project: ProjectId, session: SessionId) -> (u16, PathBuf) {
        let project = self.daemon.projects.get(ferrum_project::ProjectId(project.0)).unwrap();
        let entry = project.sessions().iter().find(|e| e.key.0 == session.0).unwrap();
        let root = project.roots()[usize::from(entry.root)].clone();
        (entry.root, entry.cwd.clone().unwrap_or(root))
    }

    /// A session of `project_id`; `None` when a later request is done and none was made.
    pub(super) fn started(
        &mut self,
        client: &mut TestClient,
        project_id: ProjectId,
    ) -> Option<SessionId> {
        let known = self.daemon.sessions.len();
        let create =
            ClientMessage::CreateSession { project_id, kind: SessionKind::Terminal, root: 0 };
        self.send(client, &create);
        self.settle(client);
        (self.daemon.sessions.len() > known).then(|| *self.daemon.sessions.keys().max().unwrap())
    }

    /// Waits until everything asked before is done and on disk: the answer comes after it. A move to
    /// another project goes on once the first file is stored, so the second one is asked for then.
    pub(super) fn settle(&mut self, client: &mut TestClient) {
        for _ in 0..2 {
            let request = u64::try_from(client.got.len()).unwrap(); // not used before
            let project_id = ProjectId(ferrum_project::ProjectId::new_random().0);
            self.send(client, &ClientMessage::OpenProject { project_id, request });
            self.wait(
                client,
                "the answer",
                |m| matches!(m, DaemonMessage::Answered { request: r, .. } if *r == request),
            );
        }
    }

    /// The sessions stored of `project`.
    pub(super) fn listed(&self, project: ProjectId) -> Vec<SessionId> {
        let project = self.daemon.projects.get(ferrum_project::ProjectId(project.0)).unwrap();
        project.sessions().iter().map(|entry| SessionId(entry.key.0)).collect()
    }

    /// Lowers the limits to one session and one folder.
    pub(super) fn lower_limits(&mut self) {
        let limits = &mut self.daemon.config.settings.projects.limits;
        limits.max_sessions = MaxSessions::new(1).unwrap();
        limits.max_roots = MaxRoots::new(1).unwrap();
    }

    /// The daemon ends and another one starts on the same files.
    pub(super) fn restarted(self) -> Self {
        let Self { daemon, dir, .. } = self;
        drop(daemon);
        Self::of(dir)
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

/// A move within the project changes only the order: the session keeps its folder, and what is
/// stored of it does not grow a directory of its own.
#[test]
fn a_move_within_a_project_changes_only_the_order() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let project_id = rig.project_over(&mut client, &["front", "back"]);
    let create = ClientMessage::CreateSession { project_id, kind: SessionKind::Terminal, root: 1 };
    let ids = [(); 2].map(|()| {
        rig.send(&client, &create);
        let created = rig.wait(&mut client, "a session", |m| {
            matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Created(_), .. })
        });
        let DaemonMessage::SessionEvent { session_id, .. } = created else { unreachable!() };
        session_id
    });
    let [first, second] = ids;
    rig.send(&client, &ClientMessage::MoveSession { session_id: second, project_id, index: 0 });
    rig.wait(&mut client, "the move", |m| {
        matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::SessionMoved { .. }))
    });
    let project = rig.daemon.projects.get(ferrum_project::ProjectId(project_id.0)).unwrap();
    let kept: Vec<_> =
        project.sessions().iter().map(|e| (e.key.0, e.root, e.cwd.clone())).collect();
    assert_eq!(kept, [(second.0, 1, None), (first.0, 1, None)]);
}

/// A limit lowered below what a project has refuses only what adds: a session closed or moved there
/// is gone from it for good, also after a restart of the daemon.
#[test]
fn a_project_over_its_limits_gets_smaller() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let full = rig.project_over(&mut client, &["front", "back"]);
    let other = rig.project_over(&mut client, &["other"]);
    let [closed, moved, first, second] = [(); 4].map(|()| rig.started(&mut client, full).unwrap());
    rig.lower_limits();

    rig.send(&client, &ClientMessage::CloseSession { session_id: closed });
    let to_other = ClientMessage::MoveSession { session_id: moved, project_id: other, index: 0 };
    rig.send(&client, &to_other);
    // The order, a name and a folder less.
    let up = ClientMessage::MoveSession { session_id: second, project_id: full, index: 0 };
    rig.send(&client, &up);
    let change = |change| ClientMessage::UpdateProject { project_id: full, change };
    rig.send(&client, &change(ProjectChange::Rename(Text::new("new"))));
    rig.settle(&mut client);
    let mut rig = rig.restarted();
    assert_eq!(rig.listed(full), [second, first]);
    assert_eq!(rig.listed(other), [moved]);

    // Read again as it is, over the limits; only what adds is refused.
    rig.lower_limits();
    let mut client = rig.connect(PROTOCOL_VERSION);
    assert_eq!(rig.started(&mut client, full), None);
    let into_full = ClientMessage::MoveSession { session_id: moved, project_id: full, index: 0 };
    rig.send(&client, &into_full);
    let roots = |rig: &Rig, names: &[&str]| {
        let path = |name: &&str| Text::new(rig.dir.path().join(name).to_string_lossy());
        List::new(names.iter().map(path).collect()).unwrap()
    };
    let more = roots(&rig, &["front", "back", "more"]);
    rig.send(&client, &change(ProjectChange::SetRoots(more)));
    rig.settle(&mut client);
    assert_eq!(rig.listed(full), [second, first]);
    let stored = |rig: &Rig| {
        let project = rig.daemon.projects.get(ferrum_project::ProjectId(full.0)).unwrap();
        (project.name().to_owned(), project.roots().len())
    };
    assert_eq!(stored(&rig), ("new".to_owned(), 2));
    let fewer = roots(&rig, &["front"]);
    rig.send(&client, &change(ProjectChange::SetRoots(fewer)));
    rig.settle(&mut client);
    assert_eq!(stored(&rig), ("new".to_owned(), 1));
}
