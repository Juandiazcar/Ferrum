//! `kill -9` again and again (`NFR-REL-02`, `FR-SESS-001`, `FR-SESS-008`, `docs/02` §10): of the
//! daemon, of the UI, and of both. After each the next daemon finds no stale lock, socket, nonce,
//! spill file or half-written project file in its way and leaves none behind, the programs of a
//! killed daemon end, and the sessions of a killed UI go on. Only processes this test started are
//! signalled, through the `Child` it holds.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, reason = "test code")]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/ui.rs"]
mod ui;
#[path = "support/ui_layout.rs"]
mod ui_layout;

use std::fs::{File, TryLockError};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use ferrum_config::SpillThresholdLines;
use ferrum_platform::{instance::NONCE_FILE, ipc::SOCKET_FILE};
use ferrum_proto::{
    ClientMessage, DaemonMessage, ProjectChange, ProjectId, SessionEvent, SessionId, SessionStatus,
    Text,
};
use harness::{Client, DEADLINE, Home, kill, wait_exit};

/// How often each test kills.
const ROUNDS: usize = 5;
/// How long the idle daemon may take to exit (its grace is 1 s).
const EXIT_WAIT: Duration = Duration::from_secs(20);

/// `hold <file>`: the session's program keeps `file` locked while it lives.
fn hold(line: &str, out: &mut dyn Write) -> Option<std::io::Result<()>> {
    let path = line.strip_prefix("hold ")?;
    let file = File::options().write(true).open(path).unwrap();
    file.lock().unwrap();
    std::mem::forget(file);
    Some(writeln!(out, "HELD").and_then(|()| out.flush()))
}

/// The session child and the UI processes; ignored when run directly.
#[test]
#[ignore = "the child processes of these tests"]
fn helper_child() {
    helper::run_if_child_with(hold);
    ui::run_if_ui();
}

/// The names in `dir` that `wanted` accepts.
fn names(dir: &Path, wanted: impl Fn(&str) -> bool) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap().flatten();
    let names = entries.map(|entry| entry.file_name().to_string_lossy().into_owned());
    names.filter(|name| wanted(name)).collect()
}

fn spill_files(home: &Home) -> Vec<String> {
    names(&home.run_dir(), |name| name.starts_with("spill-"))
}

/// A file of another program next to those of the projects.
const FOREIGN: &str = ".x.toml.tmp";

/// The temporary files of project files.
fn unfinished_files(home: &Home) -> Vec<String> {
    let is_unfinished =
        |name: &str| Path::new(name).extension().is_some_and(|ext| ext == "tmp") && name != FOREIGN;
    let dir = home.dir("data");
    [names(&dir, is_unfinished), names(&dir.join("projects"), is_unfinished)].concat()
}

/// Has the daemon write the file of `project` again and again, and returns in the middle of one.
fn write_projects(client: &mut Client, home: &Home, project: ProjectId) {
    let start = Instant::now();
    for change in 0.. {
        let change = ProjectChange::Rename(Text::new(format!("name {change}")));
        client.send(&ClientMessage::UpdateProject { project_id: project, change });
        let sent = Instant::now();
        while sent.elapsed() < Duration::from_millis(100) {
            if !unfinished_files(home).is_empty() {
                return;
            }
        }
        assert!(start.elapsed() < DEADLINE, "no write was seen");
    }
}

/// The sessions the daemon listed for a new client, all of which must run.
fn running(client: &Client) -> Vec<SessionId> {
    let sessions = client.state.iter().filter_map(|message| match message {
        DaemonMessage::SessionEvent { session_id, event: SessionEvent::Created(info) } => {
            assert_eq!(info.status, SessionStatus::Running);
            Some(*session_id)
        }
        _ => None,
    });
    sessions.collect()
}

/// Fills the history of `session` until part of it is in a spill file, and has its program hold
/// `file`.
fn work(client: &mut Client, home: &Home, (session, file): (SessionId, &Path)) {
    client.attach(session, 0);
    client.wait_text(session, "READY", |text| text.contains("READY"));
    client.type_line(session, "lines 9000");
    client.wait_text(session, "the lines", |text| text.contains("DONE9000"));
    assert_ne!(spill_files(home), [""; 0], "nothing was spilled: the test shows nothing");
    client.type_line(session, &format!("hold {}", file.display()));
    client.wait_text(session, "the lock", |text| text.contains("HELD"));
}

/// Waits until the program that held `file` ended.
fn wait_released(file: &Path) {
    let (start, file) = (Instant::now(), File::options().write(true).open(file).unwrap());
    while let Err(error) = file.try_lock() {
        assert!(matches!(error, TryLockError::WouldBlock), "{error}");
        assert!(start.elapsed() < DEADLINE, "the program of a killed daemon still runs");
        std::thread::yield_now();
    }
}

#[test]
fn a_daemon_killed_again_and_again_starts_clean_and_restores_its_sessions() {
    let home = Home::new("kd");
    home.write_settings(|settings| {
        settings.performance.spill_threshold_lines = SpillThresholdLines::new(1_024).unwrap();
    });
    let held = home.dir("held");
    File::create(&held).unwrap();
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let project = client.create_project(&home.dir("data"));
    let sessions = [client.create_session(project), client.create_session(project)];
    let foreign = home.dir("data").join("projects").join(FOREIGN);
    std::fs::write(&foreign, b"half").unwrap();
    let mut caught = 0;
    for round in 0..ROUNDS {
        work(&mut client, &home, (sessions[round % 2], &held));
        write_projects(&mut client, &home, project);
        kill(&mut daemon);
        wait_released(&held);
        caught += unfinished_files(&home).len();
        daemon = home.start_daemon();
        client = home.connect();
        assert_eq!(running(&client), sessions, "round {round}");
        assert_eq!(spill_files(&home), [""; 0], "round {round}: the old history");
        // One may be there for a moment: the new daemon writes too.
        let start = Instant::now();
        while !unfinished_files(&home).is_empty() {
            assert!(start.elapsed() < DEADLINE, "round {round}: a half-written file stays");
        }
        assert!(foreign.exists(), "round {round}: a file of another program is gone");
    }
    assert_ne!(caught, 0, "no kill hit a write: the test shows nothing");
    for session_id in sessions {
        client.send(&ClientMessage::CloseSession { session_id });
    }
    drop(client);
    assert!(wait_exit(&mut daemon, EXIT_WAIT), "the idle daemon did not exit");
    let left = names(&home.run_dir(), |name| {
        name.starts_with("spill-") || [NONCE_FILE, SOCKET_FILE].contains(&name)
    });
    assert_eq!(left, [""; 0], "a clean exit leaves its lock file only");
}

#[test]
fn a_ui_killed_again_and_again_finds_its_sessions_alive() {
    let home = Home::new("ku");
    let mut daemon = home.start_daemon();
    let mut doomed = ui::start(&home, "setup-wait 2");
    let before = ui::read_report(&mut doomed, "SETUP-DONE").seen;
    let ids: Vec<u64> = before.iter().map(|seen| seen.id).collect();
    let script = format!("check-wait {} {}", ids[0], ids[1]);
    for round in 0..ROUNDS {
        kill(&mut doomed);
        doomed = ui::start(&home, &script);
        let after = ui::read_report(&mut doomed, "CHECK-DONE");
        assert_eq!((&after.listed, &after.alive), (&ids, &ids), "round {round}");
        if round == 0 {
            assert_eq!(after.seen, before, "the sessions changed when the UI was killed");
        }
        assert!(matches!(daemon.try_wait(), Ok(None)), "round {round}: the daemon ended");
    }
    kill(&mut doomed);
    kill(&mut daemon);
}

#[test]
fn both_killed_again_and_again_come_back_with_their_sessions() {
    let home = Home::new("kb");
    let mut daemon = home.start_daemon();
    let mut doomed = ui::start(&home, "setup-wait 2");
    let seen = ui::read_report(&mut doomed, "SETUP-DONE").seen;
    let ids: Vec<SessionId> = seen.iter().map(|seen| SessionId(seen.id)).collect();
    for round in 0..ROUNDS {
        // In both orders: the daemon sees the UI go, or the UI the daemon.
        if round % 2 == 0 {
            kill(&mut doomed);
            kill(&mut daemon);
        } else {
            kill(&mut daemon);
            kill(&mut doomed);
        }
        daemon = home.start_daemon();
        let mut client = home.connect();
        assert_eq!(running(&client), ids, "round {round}");
        for &session in &ids {
            client.attach(session, 0);
            client.type_line(session, "ping");
            client.wait_text(session, "the new shell", |text| text.contains("OUT:ping"));
        }
        drop(client);
        doomed = ui::start(&home, "setup-wait 0");
        ui::read_lines(&mut doomed, "SETUP-DONE");
    }
    kill(&mut doomed);
    kill(&mut daemon);
}
