//! The real `ferrum` UI (`FERRUM_TEST_FERRUM`, a release build from `xtask`) started on a test
//! home's directories and driven by a test script (`FERRUM_TEST_SCRIPT`, `ferrum-app`'s
//! `script.rs`), for the measurements with the UI (`docs/03` §1, §4, §6, ADR 0022).
//!
//! Every wait here is on an event: a message from the daemon (the UI's sessions, a title its
//! script makes the session's helper set) or the end of the UI's stdout pipe when it exits.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    dead_code,
    unreachable_pub,
    reason = "test support"
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::sync_channel;
use std::time::Duration;

use ferrum_proto::{DaemonMessage, ProjectEvent, ProjectId, SessionEvent, SessionId, Text};

use super::harness::{Client, Guard, Home};

/// The UI executable chosen by `xtask`.
pub fn ui_executable() -> PathBuf {
    std::env::var_os("FERRUM_TEST_FERRUM").map(PathBuf::from).expect("FERRUM_TEST_FERRUM (xtask)")
}

/// The variable naming the UI's test script (`ferrum-app` `script::SCRIPT_VAR`).
const SCRIPT_VAR: &str = "FERRUM_TEST_SCRIPT";

/// Writes the script `steps` (one step per line) into `home` and returns its path.
pub fn write_script(home: &Home, steps: &[String]) -> PathBuf {
    let path = home.dir("ui-script.txt");
    std::fs::write(&path, steps.join("\n")).unwrap();
    path
}

/// Starts `ui` on `home`'s directories with `run` as its run directory, running `script`;
/// killed when dropped. Its home (`HOME`, and `USERPROFILE` on Windows), where it creates its
/// first project, is the test home's `home` directory, never the user's (`docs/08` §7). Its
/// stdout is a pipe that ends when it exits ([`wait_ui_exit`]); the UI never writes to it.
pub fn start_ui(ui: &Path, home: &Home, run: &Path, script: &Path) -> Guard {
    let user_home = home.dir("home");
    std::fs::create_dir_all(&user_home).unwrap();
    let child = Command::new(ui)
        .env(ferrum_platform::CONFIG_DIR_VAR, home.dir("config"))
        .env(ferrum_platform::DATA_DIR_VAR, home.dir("data"))
        .env(ferrum_platform::STATE_DIR_VAR, home.dir("state"))
        .env(ferrum_platform::RUNTIME_DIR_VAR, run)
        .env("HOME", &user_home)
        .env("USERPROFILE", &user_home)
        .env(SCRIPT_VAR, script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    Guard(child)
}

/// Waits until the UI exits (its stdout pipe ends), within `deadline`; it is reaped. Reading
/// the pipe on a thread blocks without polling and leaves the guard here, so a UI that never
/// ends is still killed when the guard drops.
pub fn wait_ui_exit(ui: &mut Guard, home: &Home, deadline: Duration) {
    let mut stdout = ui.stdout.take().expect("the UI's stdout is a pipe");
    let (done, ended) = sync_channel(1);
    std::thread::spawn(move || {
        let _drained = std::io::copy(&mut stdout, &mut std::io::sink());
        let _sent = done.send(());
    });
    if ended.recv_timeout(deadline).is_err() {
        print_diagnostics(home);
        panic!("the UI did not finish its script in time");
    }
    let status = ui.wait().unwrap();
    assert!(status.success(), "the UI failed: {status}");
}

/// The times the UI's script wrote (`latency`, `scroll`, `frames`, `shown`), one a line.
///
/// # Panics
/// The window was covered or minimized while they were taken: it paints nothing then, rightly, so
/// a time can be that of the cover. Such a run is void, whatever its percentiles say.
pub fn times_in_view(text: &str) -> Vec<u64> {
    let (times, others): (Vec<_>, Vec<_>) =
        text.lines().map(str::trim).partition(|line| *line != "covered");
    assert!(
        others.is_empty(),
        "nothing was measured: the window was covered: run it again (before that: {times:?})"
    );
    times.into_iter().map(|line| line.parse().unwrap()).collect()
}

/// Prints what the test home holds (the script's outputs so far) and the UI's and the daemon's
/// logs, for a run that timed out on a machine the developer cannot reach (CI).
pub fn print_diagnostics(home: &Home) {
    let mut files: Vec<_> = std::fs::read_dir(home.root.path())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| (entry.file_name(), entry.metadata().map_or(0, |m| m.len())))
        .collect();
    files.sort();
    println!("UI-DIAGNOSTICS test home: {files:?}");
    for log in ["ferrum.log", "ferrumd.log"] {
        let text = std::fs::read_to_string(home.dir("state").join(log)).unwrap_or_default();
        println!("UI-DIAGNOSTICS {log}:\n{text}");
    }
}

/// How long a timed-out test watches the session's screen before printing it.
const SCREEN_WATCH: Duration = Duration::from_secs(2);

/// Prints the session's screen as the daemon has it (whether the UI's keys reached it).
fn print_screen(client: &mut Client, session: SessionId) {
    client.attach(session, 0);
    client.drain_until(std::time::Instant::now() + SCREEN_WATCH);
    let text = client.mirrors.get(&session).map(super::harness::Mirror::text).unwrap_or_default();
    println!("UI-DIAGNOSTICS screen of the session:\n{text}");
}

/// Waits until the UI, started on an empty daemon, created its project and first session
/// (the UI shows the first project's first session and attaches it as it is created); returns
/// them.
pub fn wait_for_ui_session(client: &mut Client) -> (ProjectId, SessionId) {
    let created = client.wait_for("the UI's project", |m| {
        matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::Created(_)))
    });
    let DaemonMessage::ProjectEvent(ProjectEvent::Created(project)) = created else {
        unreachable!()
    };
    let session = wait_for_new_session(client);
    (project.project_id, session)
}

/// Waits for the next session created in the daemon (by the UI) and returns it.
pub fn wait_for_new_session(client: &mut Client) -> SessionId {
    let session = client.wait_for("a session", |m| {
        matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Created(_), .. })
    });
    let DaemonMessage::SessionEvent { session_id, .. } = session else { unreachable!() };
    session_id
}

/// Waits until `session`'s title becomes `title`: the UI's script typed `title <title>` into the
/// session's helper (`helper.rs`), so the UI reached that step.
pub fn wait_for_title(client: &mut Client, session: SessionId, title: &str) {
    let wanted = Text::new(title);
    client.wait_for(title, |m| {
        matches!(
            m,
            DaemonMessage::SessionEvent { session_id, event: SessionEvent::Title(seen) }
                if *session_id == session && *seen == wanted
        )
    });
}

/// [`wait_for_title`] that prints the test home's state and logs before failing, for a step of
/// the UI's script that never finished on a machine the developer cannot reach (CI).
pub fn wait_for_title_in(home: &Home, client: &mut Client, (session, title): (SessionId, &str)) {
    let wanted = Text::new(title);
    let deadline = std::time::Instant::now() + super::harness::DEADLINE;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let Some(message) = client.next_message(left) else {
            print_diagnostics(home);
            print_screen(client, session);
            panic!("timed out waiting for {title}");
        };
        if matches!(
            message,
            DaemonMessage::SessionEvent { session_id, event: SessionEvent::Title(seen) }
                if session_id == session && seen == wanted
        ) {
            return;
        }
    }
}
