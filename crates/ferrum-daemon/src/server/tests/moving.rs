//! Moving a session to another project (`FR-PROJ-003`, `FR-UI-003`), whose folders are others.

use std::path::PathBuf;

use ferrum_config::{MaxRoots, MaxSessions};
use ferrum_proto::{ProjectChange, ProjectId};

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

    /// A session of `project_id`; `None` when a later request is done and none was made.
    fn started(&mut self, client: &mut TestClient, project_id: ProjectId) -> Option<SessionId> {
        let known = self.daemon.sessions.len();
        let create =
            ClientMessage::CreateSession { project_id, kind: SessionKind::Terminal, root: 0 };
        self.send(client, &create);
        self.settle(client);
        (self.daemon.sessions.len() > known).then(|| *self.daemon.sessions.keys().max().unwrap())
    }

    /// Waits until everything asked before is done and on disk: the answer comes after it.
    fn settle(&mut self, client: &mut TestClient) {
        let request = u64::try_from(client.got.len()).unwrap(); // not used before
        let project_id = ProjectId(ferrum_project::ProjectId::new_random().0);
        self.send(client, &ClientMessage::OpenProject { project_id, request });
        self.wait(
            client,
            "the answer",
            |m| matches!(m, DaemonMessage::Answered { request: r, .. } if *r == request),
        );
    }

    /// The sessions stored of `project`.
    fn listed(&self, project: ProjectId) -> Vec<SessionId> {
        let project = self.daemon.projects.get(ferrum_project::ProjectId(project.0)).unwrap();
        project.sessions().iter().map(|entry| SessionId(entry.key.0)).collect()
    }

    /// The file of `project`.
    fn file(&self, project: ProjectId) -> PathBuf {
        let name = ferrum_project::ProjectId(project.0).file_name();
        self.dir.join("data").join(ferrum_project::PROJECTS_DIR).join(name)
    }

    /// Lowers the limits to one session and one folder.
    fn lower_limits(&mut self) {
        let limits = &mut self.daemon.config.settings.projects.limits;
        limits.max_sessions = MaxSessions::new(1).unwrap();
        limits.max_roots = MaxRoots::new(1).unwrap();
    }

    /// The daemon ends and another one starts on the same files.
    fn restarted(self) -> Self {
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

/// The file of the other project cannot be written (a full disk), that of its own one can: the
/// session stays where it is, also after a restart.
#[test]
fn a_move_that_cannot_be_stored_moves_nothing() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let from = rig.project_over(&mut client, &["front"]);
    let to = rig.project_over(&mut client, &["other"]);
    let session_id = rig.started(&mut client, from).unwrap();
    let file = rig.file(to);
    let before = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir_all(file.join("in the way")).unwrap(); // no file takes its place
    rig.send(&client, &ClientMessage::MoveSession { session_id, project_id: to, index: 0 });
    rig.settle(&mut client);
    assert_eq!((rig.listed(from), rig.listed(to)), (vec![session_id], vec![]));
    let is_move = |m: &DaemonMessage| {
        matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::SessionMoved { .. }))
    };
    assert!(!client.got.iter().any(is_move));

    std::fs::remove_dir_all(&file).unwrap();
    std::fs::write(&file, before).unwrap();
    let mut rig = rig.restarted();
    assert_eq!((rig.listed(from), rig.listed(to)), (vec![session_id], vec![]));
    let mut client = rig.connect(PROTOCOL_VERSION); // and moves once there is room
    rig.send(&client, &ClientMessage::MoveSession { session_id, project_id: to, index: 0 });
    rig.wait(&mut client, "the move", is_move);
    let rig = rig.restarted();
    assert_eq!((rig.listed(from), rig.listed(to)), (vec![], vec![session_id]));
}

/// Closed while its move is being stored: it is in neither project.
#[test]
fn a_session_closed_during_its_move_is_gone() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let from = rig.project_over(&mut client, &["front"]);
    let to = rig.project_over(&mut client, &["other"]);
    let session_id = rig.started(&mut client, from).unwrap();
    rig.send(&client, &ClientMessage::MoveSession { session_id, project_id: to, index: 0 });
    rig.send(&client, &ClientMessage::CloseSession { session_id });
    rig.settle(&mut client);
    let rig = rig.restarted();
    assert_eq!((rig.listed(from), rig.listed(to)), (vec![], vec![]));
}

/// A daemon killed between the two files of a move leaves the session in both projects: the next
/// one keeps it in one, for good.
#[test]
fn a_session_in_two_projects_is_kept_in_one() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let from = rig.project_over(&mut client, &["front"]);
    let to = rig.project_over(&mut client, &["other"]);
    let [session_id, stays] = [(); 2].map(|()| rig.started(&mut client, from).unwrap());
    let file = rig.file(from);
    let before = std::fs::read(&file).unwrap();
    rig.send(&client, &ClientMessage::MoveSession { session_id, project_id: to, index: 0 });
    rig.settle(&mut client);
    assert_eq!(rig.listed(to), [session_id]);
    let Rig { daemon, dir, .. } = rig;
    drop(daemon);
    std::fs::write(&file, before).unwrap();

    let mut rig = Rig::of(dir);
    let all = |rig: &Rig| [rig.listed(from), rig.listed(to)].concat();
    assert_eq!(all(&rig).iter().filter(|id| **id == session_id).count(), 1);
    let mut client = rig.connect(PROTOCOL_VERSION);
    rig.send(&client, &ClientMessage::CloseSession { session_id });
    rig.settle(&mut client);
    assert_eq!(all(&rig.restarted()), [stays], "closed in one, it does not come back in the other");
}

/// A session of the other project closes while the move is being stored, which writes that file too:
/// the moved one is in it all the same.
#[test]
fn a_close_during_a_move_loses_nothing() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let from = rig.project_over(&mut client, &["front"]);
    let to = rig.project_over(&mut client, &["other"]);
    let session_id = rig.started(&mut client, from).unwrap();
    let closed = rig.started(&mut client, to).unwrap();
    rig.send(&client, &ClientMessage::MoveSession { session_id, project_id: to, index: 0 });
    rig.send(&client, &ClientMessage::CloseSession { session_id: closed });
    rig.settle(&mut client);
    let rig = rig.restarted();
    assert_eq!((rig.listed(from), rig.listed(to)), (vec![], vec![session_id]));
}
