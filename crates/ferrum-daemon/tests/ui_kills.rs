//! `kill -9` with the real `ferrum` (`NFR-REL-02`, `FR-SESS-001`, `FR-SESS-008`, `docs/02` §10): a
//! window whose daemon is killed starts another one and works on with the sessions it restores,
//! and a window that is killed again and again leaves its session to the next one. Run by `cargo
//! xtask memcheck`, which has the release binaries and a display, never in the ordinary test run;
//! the same without a window is in `kills.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "test code"
)]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::path::PathBuf;
use std::time::Instant;

use ferrum_config::KeepSessions;
use ferrum_proto::{ClientMessage, SessionId};
use harness::{Client, DEADLINE, Guard, Home, kill};
use ui_process::{start_ui, ui_executable, wait_for_title_in, wait_ui_exit, write_script};

/// How often the window is killed.
const ROUNDS: usize = 3;

/// The session child; ignored when run directly.
#[test]
#[ignore = "the session child of these tests, started by ferrumd"]
fn helper_child() {
    helper::run_if_child();
}

/// Closes the session when the test ends, also by a failure: the daemon the window started has no
/// guard of its own, and ends by itself once it has no session and no client.
struct LastSession(PathBuf, SessionId);

impl Drop for LastSession {
    fn drop(&mut self) {
        let _best_effort = std::panic::catch_unwind(|| {
            Home::connect_to(&self.0).send(&ClientMessage::CloseSession { session_id: self.1 });
        });
    }
}

/// A window that answers `go-<n>` on the session's screen with the title `seen-<n>`.
fn window(home: &Home, marks: &[&str]) -> Guard {
    let answer = |mark: &&str| {
        [format!("wait-text OUT:go-{mark}"), format!("type title seen-{mark}"), "key Enter".into()]
    };
    let mut steps: Vec<String> = marks.iter().flat_map(answer).collect();
    steps.extend(["wait-text OUT:end".to_owned(), "quit".to_owned()]);
    start_ui(&ui_executable(), home, &home.run_dir(), &write_script(home, &steps))
}

/// The window shows what the session prints and its keys reach it.
fn check(home: &Home, client: &mut Client, (session, mark): (SessionId, &str)) {
    client.type_line(session, &format!("go-{mark}"));
    wait_for_title_in(home, client, (session, &format!("seen-{mark}")));
}

#[test]
#[ignore = "needs the release binaries and a display: cargo xtask memcheck"]
fn a_window_recovers_from_a_killed_daemon_and_the_next_from_a_killed_window() {
    let home = Home::new("uk");
    home.write_settings(|settings| settings.window.keep_sessions_on_close = KeepSessions::Always);
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let project = client.create_project(home.root.path());
    let session = client.create_session(project);
    let mut ui = window(&home, &["first", "again"]);
    check(&home, &mut client, (session, "first"));

    let killed = Instant::now();
    kill(&mut daemon);
    client = home.connect(); // to the daemon the window starts
    println!("UI-KILLS a new daemon served {:?} after the kill", killed.elapsed());
    let _closes = LastSession(home.run_dir(), session);
    check(&home, &mut client, (session, "again"));

    for round in 0..ROUNDS {
        kill(&mut ui);
        let mark = format!("round-{round}");
        ui = window(&home, &[&mark]);
        check(&home, &mut client, (session, &mark));
    }
    client.type_line(session, "end");
    wait_ui_exit(&mut ui, &home, DEADLINE);
}
