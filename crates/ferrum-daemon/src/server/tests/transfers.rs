//! Exports and imports turn by turn (`FR-DATA-002`, `FR-DATA-003`): what ends them, what they do
//! to the queues, and the settings the imported sessions start with.

use ferrum_config::Profile;
use ferrum_project::transfer::{HISTORY_DIR, READY_DIR, history_file, staging_dir};
use ferrum_project::{PROJECT_SCHEMA, PROJECTS_DIR, Project, SessionEntry, SessionKey};
use ferrum_proto::{ImportMode, StageScope, TransferResult};
use ferrum_pty::{PtyError, PtySession, SpawnSpec};
use ferrum_scrollback::LineCursor;

use super::*;
use crate::echo_pty::EchoBackend;
use crate::server::transfer::Stage;
use crate::transfer::{Import, ImportJob};

/// The echo PTY, keeping the program of every session it starts.
#[derive(Clone, Default)]
struct Spawned(Arc<Mutex<Vec<String>>>);

impl PtyBackend for Spawned {
    fn spawn(&self, spec: &SpawnSpec) -> Result<PtySession, PtyError> {
        self.0.lock().unwrap().push(spec.program.to_string_lossy().into_owned());
        EchoBackend.spawn(spec)
    }
}

impl Rig {
    fn staging(&self, transfer: u64) -> std::path::PathBuf {
        let dir = staging_dir(&self.dir.join("data"), transfer);
        std::fs::create_dir_all(dir.join(HISTORY_DIR)).unwrap();
        dir
    }

    /// Stages a project with one session of `profile` for import `transfer`.
    fn stage_project(&self, transfer: u64, profile: &str) {
        stage_project(&self.dir, transfer, profile);
    }

    /// Imports `transfer`, asking again while the daemon is busy.
    fn import_when_free(&mut self, client: &mut TestClient, transfer: u64) {
        for request in transfer * 1_000.. {
            self.send(client, &import(request, transfer));
            match self.result(client, request) {
                TransferResult::Busy => {}
                TransferResult::Done => return,
                other => panic!("{other:?}"),
            }
        }
    }

    /// The first line of every session's history, once all were read back.
    fn histories(&mut self, count: usize) -> Vec<String> {
        let first_line = |session: &Session| {
            let history = session.term.as_deref()?.scrollback().snapshot();
            let mut cursor = LineCursor::default();
            let line = history.read_line(0, &mut cursor);
            Some(line.ok()??.text.trim().to_owned())
        };
        let mut lines = Vec::new();
        self.until("the histories", |rig| {
            lines = rig.daemon.sessions.values().filter_map(first_line).collect();
            lines.len() == count
        });
        lines
    }

    fn result(&mut self, client: &mut TestClient, number: u64) -> TransferResult {
        let is_answer = |m: &DaemonMessage| matches!(m, DaemonMessage::Transferred { request, .. } if *request == number);
        match self.wait(client, "the result", is_answer) {
            DaemonMessage::Transferred { result, .. } => result,
            _ => unreachable!(),
        }
    }
}

/// Stages a project with one session of `profile` and its history, for import `transfer` below
/// `dir`.
pub(super) fn stage_project(dir: &TempDir, transfer: u64, profile: &str) {
    let staging = staging_dir(&dir.join("data"), transfer);
    std::fs::create_dir_all(staging.join(HISTORY_DIR)).unwrap();
    std::fs::write(staging.join(HISTORY_DIR).join(history_file(1)), format!("{transfer}\n"))
        .unwrap();
    let id = ferrum_project::ProjectId::new_random();
    let project = Project::new(id, vec![dir.path().to_path_buf()]).unwrap();
    let mut parts = project.into_parts();
    let mut session = SessionEntry::new(SessionKey(1), 0);
    session.profile = Some(profile.into());
    parts.sessions.push(session);
    let project = Project::try_from(parts).unwrap();
    let text = ferrum_config::store::to_toml_string(&project, &PROJECT_SCHEMA).unwrap();
    let dir = staging.join(READY_DIR).join(PROJECTS_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(id.file_name()), text).unwrap();
}

fn import(request: u64, transfer: u64) -> ClientMessage {
    ClientMessage::ImportProjects { request, transfer, mode: ImportMode::Merge }
}

/// `AC-DATA-01`, `FR-SESS-004`: the daemon read its settings long before the import.
#[test]
fn imported_sessions_start_with_the_imported_profiles() {
    let mut rig = Rig::new();
    let spawned = Spawned::default();
    rig.daemon.ports.pty = Box::new(spawned.clone());
    let mut client = rig.connect(PROTOCOL_VERSION);
    let mut settings = Settings::default();
    settings.shells.profiles = vec![Profile::new("work", "work-shell")];
    settings.shells.default_profile = Some("work".to_owned());
    settings.performance.max_fps = ferrum_config::MaxFps::Fps30;
    settings.save(&rig.dir.join("settings.toml")).unwrap();
    rig.stage_project(7, "work");
    rig.send(&client, &import(1, 7));
    assert_eq!(rig.result(&mut client, 1), TransferResult::Done);
    rig.until("the session", |rig| !rig.daemon.sessions.is_empty());
    assert_eq!(*spawned.0.lock().unwrap(), ["work-shell"]);
    assert_eq!(rig.daemon.config.settings, settings, "for the sessions to come too");
}

/// Sessions closed while an export runs are passed over at once: the daemon has nothing else to
/// wake it for the ones after them.
#[test]
fn an_export_passes_over_closed_sessions_without_waiting() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let gone = [rig.session(&mut client), rig.session(&mut client)];
    let last = rig.session(&mut client);
    let staging = rig.staging(7);
    let scope = StageScope::ProjectsAndHistory;
    rig.send(&client, &ClientMessage::StageProjects { request: 1, transfer: 7, scope });
    rig.turn();
    for session_id in gone {
        rig.daemon.close_session(session_id);
    }
    let is_stuck = |rig: &Rig| {
        let has_no_job =
            matches!(&rig.daemon.transfer.stage, Some(Stage::Export { is_waiting: false, .. }));
        has_no_job && rig.daemon.sessions.values().all(|session| session.term.is_some())
    };
    rig.until("the end of the export", |rig| {
        assert!(!is_stuck(rig), "nothing will wake it");
        rig.daemon.transfer.stage.is_none()
    });
    assert_eq!(rig.result(&mut client, 1), TransferResult::Done);
    assert!(staging.join(HISTORY_DIR).join(history_file(last.0)).is_file());
}

/// `docs/10` §2: transfers count as every other change does, and their refusals queue nothing.
#[test]
fn transfer_requests_are_limited_and_what_an_import_holds_is_bounded() {
    const FLOOD: u64 = 400;
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    rig.stage_project(7, "none");
    rig.send(&client, &import(1, 7));
    rig.daemon.serve_clients();
    assert!(rig.daemon.transfer.is_importing());
    for request in 2..FLOOD {
        rig.send(&client, &import(request, 8));
    }
    for index in 0..FLOOD {
        rig.daemon.remember_cwd(session, &format!("file:///C:/{index}"));
    }
    assert_eq!(rig.daemon.transfer.held(), 1, "one write per project");
    for _ in 0..FLOOD {
        rig.daemon.serve_clients(); // a few requests each time
    }
    assert_eq!(rig.daemon.replies.len(), usize::try_from(FLOOD - 2).unwrap(), "no job for them");
    let now = rig.clock.now();
    let asker = rig.daemon.clients.get_mut(&client.id).unwrap();
    assert!(!asker.allow_mutation(now), "its burst is spent, for every other change too");
    rig.until("every answer", |_| {
        client.receive();
        let answers =
            client.got.iter().filter(|m| matches!(m, DaemonMessage::Transferred { .. })).count();
        u64::try_from(answers).unwrap() == FLOOD - 1
    });
}

/// The client went away: nothing is imported, and the daemon can end afterwards.
#[test]
fn an_import_whose_client_is_gone_is_undone() {
    let mut rig = Rig::new();
    let client = rig.connect(PROTOCOL_VERSION);
    for _ in 0..200 {
        rig.stage_project(7, "none");
    }
    rig.send(&client, &import(1, 7));
    rig.daemon.serve_clients();
    rig.daemon.clients.clear();
    rig.daemon.update_idle();
    assert_eq!(rig.daemon.idle_since, None, "it ends first");
    rig.until("the end of the import", |rig| rig.daemon.transfer.stage.is_none());
    assert_eq!(rig.daemon.projects.order().len(), 0);
    let data = rig.dir.join("data");
    assert_eq!(std::fs::read_dir(data.join(PROJECTS_DIR)).map_or(0, Iterator::count), 0);
    assert_eq!(ferrum_config::swap::Swap::pending(&data, "data").unwrap(), []);
}

/// An import with histories replaces the directory of the ones not read yet, so none starts while
/// a session of the one before has still to read its own.
#[test]
fn a_second_import_waits_for_the_histories_of_the_first() {
    let mut rig = Rig::new();
    let mut client = rig.connect(PROTOCOL_VERSION);
    rig.stage_project(7, "none");
    rig.stage_project(8, "none");
    rig.send(&client, &import(1, 7));
    rig.until("the first import", |rig| !rig.daemon.projects.order().is_empty());
    let is_reading = rig.daemon.sessions.values().all(|session| session.term.is_none());
    assert!(is_reading && rig.daemon.sessions.len() == 1);
    rig.send(&client, &import(2, 8));
    rig.daemon.serve_clients();
    assert_eq!(rig.result(&mut client, 2), TransferResult::Busy);
    rig.import_when_free(&mut client, 8);
    assert_eq!(rig.histories(2), ["7", "8"]);
}

/// The same when the daemon ended between the import and the reading: the sessions read their
/// histories at its next start, before any client can import.
#[test]
fn a_restart_before_the_histories_are_read_loses_none() {
    let dir = TempDir::new("rig").unwrap();
    stage_project(&dir, 7, "none");
    stage_project(&dir, 8, "none");
    let job = ImportJob {
        data_dir: dir.join("data"),
        settings_file: dir.join("settings.toml"),
        settings: Settings::default(),
        transfer: 7,
        mode: ImportMode::Merge,
        order: Vec::new(),
        has_scratch: false,
        next_session: 1,
    };
    let mut import = Import::new(job);
    while import.advance().unwrap().is_none() {}
    drop(import); // committed, and the daemon ends before a session starts
    let mut rig = Rig::of(dir);
    let mut client = rig.connect(PROTOCOL_VERSION);
    rig.import_when_free(&mut client, 8);
    assert_eq!(rig.histories(2), ["7", "8"]);
}
