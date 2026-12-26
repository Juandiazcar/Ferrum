//! What is stored of a session that moves to another project, whatever happens meanwhile
//! (`FR-UI-003`, `FR-SESS-008`): it is never in neither project, and once closed in none.

use std::path::PathBuf;

use ferrum_config::store;
use ferrum_project::{Axis, PROJECT_SCHEMA, PROJECTS_DIR, Project, ProjectError, SessionKey};
use ferrum_proto::{ImportMode, ProjectId, TransferResult};

use super::*;
use crate::worker::Job;

/// A session of the second of two projects, the first of which has one too.
struct Moving {
    rig: Rig,
    client: TestClient,
    to: ProjectId,
    from: ProjectId,
    there: SessionId,
    id: SessionId,
}

fn key(project: ProjectId) -> ferrum_project::ProjectId {
    ferrum_project::ProjectId(project.0)
}

fn is_move(message: &DaemonMessage) -> bool {
    matches!(message, DaemonMessage::ProjectEvent(ProjectEvent::SessionMoved { .. }))
}

fn sessions(text: &str) -> Vec<SessionId> {
    let project = store::parse::<Project>(text, &PROJECT_SCHEMA).unwrap().0;
    project.sessions().iter().map(|entry| SessionId(entry.key.0)).collect()
}

impl Moving {
    fn new() -> Self {
        let mut rig = Rig::new();
        let mut client = rig.connect(PROTOCOL_VERSION);
        let to = rig.project_over(&mut client, &["other"]);
        let from = rig.project_over(&mut client, &["own"]);
        let there = rig.started(&mut client, to).unwrap();
        let id = rig.started(&mut client, from).unwrap();
        Self { rig, client, to, from, there, id }
    }

    /// Asks for it with no turn after, so that nothing is heard of the worker yet.
    fn ask(&mut self, message: ClientMessage) {
        self.rig.daemon.handle_mutation(self.client.id, message);
    }

    fn go(&mut self, session_id: SessionId, project_id: ProjectId) {
        self.ask(ClientMessage::MoveSession { session_id, project_id, index: 0 });
    }

    fn close(&mut self, session_id: SessionId) {
        self.ask(ClientMessage::CloseSession { session_id });
    }

    fn cwd(&mut self, id: SessionId, name: &str) {
        // As shells send it: with `/`, also before the drive of Windows.
        let path = self.rig.dir.join(name).to_str().unwrap().replace('\\', "/");
        let uri = format!("file://h/{}", path.trim_start_matches('/'));
        self.rig.daemon.remember_cwd(id, &uri);
    }

    /// The worker is busy: a write of the other project waits already, and newer ones take its place.
    fn busy(&mut self) {
        let write = self.rig.daemon.projects.file_of(key(self.to)).unwrap();
        self.rig.daemon.backlog.push(Job::Write(write));
    }

    fn settle(&mut self) {
        self.rig.settle(&mut self.client);
    }

    fn file(&self, project: ProjectId) -> PathBuf {
        self.rig.dir.join("data").join(PROJECTS_DIR).join(key(project).file_name())
    }

    /// The sessions that the file of `project` has.
    fn stored(&self, project: ProjectId) -> Vec<SessionId> {
        sessions(&std::fs::read_to_string(self.file(project)).unwrap())
    }

    /// What is stored of the projects the session goes to and comes from is this, and in memory too.
    fn check(&self, to: &[SessionId], from: &[SessionId]) {
        assert_eq!((&*self.stored(self.to), &*self.stored(self.from)), (to, from), "stored");
        let listed = (self.rig.listed(self.to), self.rig.listed(self.from));
        assert_eq!((&*listed.0, &*listed.1), (to, from), "in memory");
    }

    /// The file of `project` cannot be written until what is returned is put back.
    fn block(&self, project: ProjectId) -> Vec<u8> {
        let file = self.file(project);
        let before = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir_all(file.join("in the way")).unwrap(); // no file takes its place
        before
    }

    fn unblock(&self, project: ProjectId, before: Vec<u8>) {
        std::fs::remove_dir_all(self.file(project)).unwrap();
        std::fs::write(self.file(project), before).unwrap();
    }
}

/// A full disk for the file of the other project, room for that of its own.
#[test]
fn a_move_that_cannot_be_stored_moves_nothing() {
    let mut m = Moving::new();
    let before = m.block(m.to);
    m.go(m.id, m.to);
    m.settle();
    assert!(!m.client.got.iter().any(is_move));
    m.unblock(m.to, before);
    m.check(&[m.there], &[m.id]);
    m.go(m.id, m.to); // there is room again
    m.settle();
    assert!(m.client.got.iter().any(is_move));
    m.check(&[m.id, m.there], &[]);
}

/// Another session of the project goes to a folder and back, or closes, which writes its file: every
/// version has the session that arrives, for the next one may not find room. An export has it once.
#[test]
fn every_version_of_the_file_has_the_session() {
    let mut m = Moving::new();
    m.cwd(m.there, "a");
    m.go(m.id, m.to);
    for name in ["b", "a"] {
        m.cwd(m.there, name);
        let change = m.rig.daemon.projects.update::<ProjectError>(key(m.to), |_| Ok(()));
        assert_eq!(sessions(&change.unwrap().unwrap().text), [m.id, m.there]);
        let exported = m.rig.daemon.projects.file_of(key(m.to)).unwrap().text;
        assert_eq!(sessions(&exported), [m.there]);
    }
    m.settle();
    m.check(&[m.id, m.there], &[]);

    let mut m = Moving::new();
    m.go(m.id, m.to);
    m.close(m.there);
    m.settle();
    m.check(&[m.id], &[]);
}

/// The folder it goes to meanwhile, and a name it gets.
#[test]
fn what_changes_of_the_session_meanwhile_moves_with_it() {
    let mut m = Moving::new();
    m.go(m.id, m.to);
    m.cwd(m.id, "deeper");
    m.settle();
    m.check(&[m.id, m.there], &[]);
    let rig = m.rig.restarted();
    assert_eq!(rig.place(m.to, m.id).1, rig.dir.join("deeper"));
}

/// A program that names a new folder at every turn holds up neither the move nor another request.
#[test]
fn a_program_that_never_rests_holds_nothing_up() {
    let mut m = Moving::new();
    m.go(m.id, m.to);
    m.rig.send(
        &m.client,
        &ClientMessage::RenameSession { session_id: m.there, name: Text::new("new") },
    );
    let is_renamed = |m: &DaemonMessage| {
        matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Renamed(_), .. })
    };
    let (start, mut turn) = (Instant::now(), 0);
    while !(m.client.got.iter().any(is_move) && m.client.got.iter().any(is_renamed)) {
        turn += 1;
        assert!(start.elapsed() < DEADLINE, "the move or the name still waits");
        m.cwd(m.there, &format!("{turn}"));
        m.rig.turn();
        m.client.receive();
        std::thread::yield_now();
    }
}

/// Closed, and the daemon ends before it hears that the move is stored: whatever waited already.
#[test]
fn a_session_closed_during_its_move_is_gone() {
    for has_backlog in [false, true] {
        let mut m = Moving::new();
        if has_backlog {
            m.busy();
        }
        m.go(m.id, m.to);
        m.close(m.id);
        m.rig.daemon.shutdown();
        m.check(&[m.there], &[]);
    }
    let mut m = Moving::new();
    m.go(m.id, m.to);
    m.close(m.id);
    m.settle();
    m.check(&[m.there], &[]);
}

/// A signal ends the daemon before it hears that the move is stored: both files have the session,
/// and the next start keeps it once.
#[test]
fn an_end_during_a_move_keeps_the_session_once() {
    let mut m = Moving::new();
    m.go(m.id, m.to);
    m.rig.daemon.shutdown();
    assert_eq!((m.stored(m.to), m.stored(m.from)), (vec![m.id, m.there], vec![m.id]));
    m.rig = m.rig.restarted();
    m.check(&[m.id, m.there], &[]);
}

/// As after a SIGKILL between the two files, or when the second could not be written; the session is
/// in a pane of the project that loses it.
#[test]
fn a_session_in_two_projects_is_kept_in_one() {
    let mut m = Moving::new();
    let stays = m.rig.started(&mut m.client, m.from).unwrap();
    let panes =
        ferrum_project::Layout::equal(&[m.id, stays].map(|id| SessionKey(id.0)), Axis::Horizontal);
    assert!(m.rig.daemon.change_project(m.from, |parts| {
        parts.layout = panes;
        Ok(())
    }));
    m.settle();
    let before = m.block(m.from);
    m.go(m.id, m.to);
    m.settle();
    m.unblock(m.from, before);
    assert_eq!(m.stored(m.from), [m.id, stays]);
    m.rig = m.rig.restarted();
    m.check(&[m.id, m.there], &[stays]);
    let project = m.rig.daemon.projects.get(key(m.from)).unwrap();
    assert_eq!(project.layout().unwrap().sessions(), [SessionKey(stays.0)]);
}

/// The last move counts, also one within its own project, and one that cannot be stored moves nothing.
#[test]
fn a_second_move_takes_the_place_of_the_first() {
    let mut m = Moving::new();
    let third = m.rig.project_over(&mut m.client, &["third"]);
    m.go(m.id, m.to);
    m.go(m.id, m.from);
    m.settle();
    m.check(&[m.there], &[m.id]);
    let before = m.block(third);
    m.go(m.id, m.to);
    m.go(m.id, third);
    m.settle();
    m.unblock(third, before);
    m.check(&[m.there], &[m.id]);
    m.go(m.id, m.to);
    m.go(m.id, third);
    m.go(m.id, m.to);
    m.go(m.id, third);
    m.settle();
    m.check(&[m.there], &[]);
    assert_eq!((m.stored(third), m.rig.listed(third)), (vec![m.id], vec![m.id]));
}

/// Their writes become one while the worker is busy.
#[test]
fn two_sessions_move_at_once() {
    let mut m = Moving::new();
    let second = m.rig.started(&mut m.client, m.from).unwrap();
    m.busy();
    m.go(m.id, m.to);
    m.go(second, m.to);
    m.cwd(m.there, "a");
    m.settle();
    m.check(&[second, m.id, m.there], &[]);
}

/// What is stored of one project says nothing of another, whose file is written later.
#[test]
fn moves_to_two_projects_are_told_apart() {
    let mut m = Moving::new();
    let third = m.rig.project_over(&mut m.client, &["third"]);
    let second = m.rig.started(&mut m.client, m.from).unwrap();
    let before = m.block(third);
    m.busy();
    m.go(m.id, third);
    m.go(second, m.to); // stored before the other
    m.settle();
    m.unblock(third, before);
    m.check(&[second, m.there], &[m.id]);
}

/// The limit was lowered meanwhile: it stays, and is not left in the other file.
#[test]
fn a_move_refused_after_it_was_stored_leaves_nothing() {
    let mut m = Moving::new();
    m.go(m.id, m.to);
    m.rig.lower_limits();
    m.settle();
    m.check(&[m.there], &[m.id]);
}

/// A program that ends or fails is listed still, so it moves.
#[test]
fn a_session_that_ends_during_its_move_moves() {
    let mut m = Moving::new();
    m.go(m.id, m.to);
    m.rig.daemon.fail_session(m.id, "test");
    m.settle();
    m.check(&[m.id, m.there], &[]);
}

#[test]
fn a_project_removed_during_a_move() {
    let mut m = Moving::new();
    m.go(m.id, m.to);
    m.ask(ClientMessage::RemoveProject { project_id: m.to });
    m.settle();
    assert_eq!((m.stored(m.from), m.rig.listed(m.from)), (vec![m.id], vec![m.id]));
    assert!(!m.file(m.to).exists());

    let mut m = Moving::new();
    m.go(m.id, m.to);
    m.ask(ClientMessage::RemoveProject { project_id: m.from });
    m.settle();
    let both = vec![m.id, m.there];
    assert_eq!((m.stored(m.to), m.rig.listed(m.to)), (both.clone(), both));
    assert!(!m.file(m.from).exists() && m.rig.daemon.sessions.contains_key(&m.id));
}

/// One that replaces the projects takes both; one that adds leaves the move.
#[test]
fn an_import_during_a_move() {
    for mode in [ImportMode::Merge, ImportMode::Replace] {
        let mut m = Moving::new();
        m.rig.stage_project(7, "none");
        m.go(m.id, m.to);
        m.rig.send(&m.client, &ClientMessage::ImportProjects { request: 1, transfer: 7, mode });
        assert_eq!(m.rig.result(&mut m.client, 1), TransferResult::Done);
        m.settle();
        if mode == ImportMode::Merge {
            m.check(&[m.id, m.there], &[]);
        } else {
            assert!(!m.file(m.to).exists() && !m.file(m.from).exists());
            assert!(!m.rig.daemon.sessions.contains_key(&m.id));
            assert_eq!(m.rig.daemon.projects.ordered().count(), 1);
        }
    }
}
