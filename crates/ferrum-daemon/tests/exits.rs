//! Every exit of a program is told, with its code, and the session starts again (`FR-SESS-006`):
//! real processes that end by themselves in a real `ferrumd`, alone and many at once. Which of
//! the end of the output and the exit the daemon sees first is up to the system.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "test code"
)]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;

use std::io::Write;

use ferrum_proto::{ClientMessage, DaemonMessage, SessionEvent, SessionId};
use harness::{Client, Home};

/// Sessions whose programs end at the same time.
const SESSIONS: usize = 8;
/// How often the programs of all sessions end: 104 exits, and 32 of each shell.
const ROUNDS: usize = 13;
#[cfg(unix)]
const SHELL_ROUNDS: usize = 4;

/// `exit <code>`: ends with `code`, right after some output.
fn exit(line: &str, out: &mut dyn Write) -> Option<std::io::Result<()>> {
    let code = line.strip_prefix("exit ")?.parse().unwrap();
    writeln!(out, "BYE").and_then(|()| out.flush()).unwrap();
    std::process::exit(code)
}

/// The session child; ignored when run directly.
#[test]
#[ignore = "the child processes of these tests"]
fn helper_child() {
    helper::run_if_child_with(exit);
}

/// What ends the programs of a round, and the code they end with.
#[derive(Clone, Copy)]
struct End<'a> {
    program: &'a str,
    line: &'a str,
    code: i32,
    round: usize,
}

/// Waits for the exits of `sessions`, which must all come with the code of `end`, once.
fn wait_exits(client: &mut Client, sessions: &[SessionId], end: End<'_>) {
    let End { program, line, code, round } = end;
    let place = format!("{program}, {line:?}, round {round}");
    let mut left = sessions.to_vec();
    while !left.is_empty() {
        let what = format!("the exit of {} of {} sessions ({place})", left.len(), sessions.len());
        client.wait_for(&what, |message| {
            let DaemonMessage::SessionEvent { session_id, event } = message else { return false };
            match event {
                SessionEvent::Exited { code: seen } => assert_eq!(*seen, Some(code), "{place}"),
                SessionEvent::Killed => {
                    panic!("a program that ended by itself was not killed ({place})")
                }
                _ => return false,
            }
            let told = left.iter().position(|id| id == session_id);
            left.swap_remove(told.expect("an exit was told twice"));
            true
        });
    }
}

/// All sessions at once in the even rounds, one after the other in the odd ones.
fn at_once(round: usize) -> usize {
    if round.is_multiple_of(2) { SESSIONS } else { 1 }
}

/// Has every program run the line of `end` and waits for its exit.
fn end_all(client: &mut Client, sessions: &[SessionId], end: End<'_>) {
    let bytes = ferrum_proto::Bytes::new(format!("{}\r", end.line).into_bytes());
    let input = |&session_id: &SessionId| ClientMessage::Input { session_id, bytes: bytes.clone() };
    for group in sessions.chunks(at_once(end.round)) {
        let inputs: Vec<_> = group.iter().map(input).collect();
        client.send_together(&inputs.iter().collect::<Vec<_>>());
        wait_exits(client, group, end);
    }
}

#[test]
fn every_exit_is_told_and_the_session_starts_again() {
    let home = Home::new("ex1");
    let _daemon = home.start_daemon();
    let mut client = home.connect();
    let project = client.create_project(&home.dir("data"));
    let sessions: Vec<_> = (0..SESSIONS).map(|_| client.create_session(project)).collect();
    for round in 0..ROUNDS {
        client = home.connect(); // the restarts of one client are limited in rate
        // The terminal keeps the line until the program reads it.
        end_all(&mut client, &sessions, End { program: "helper", line: "exit 3", code: 3, round });
        for &session_id in &sessions {
            client.send(&ClientMessage::Restart { session_id });
        }
    }
}

/// The shells people use, with their own way to end: `exec` leaves no shell to clean up.
#[cfg(unix)]
#[test]
fn every_exit_of_a_shell_is_told() {
    let cases = [
        ("/bin/zsh", true, "exit 3", 3),
        ("/bin/zsh", true, "exec true", 0),
        ("/bin/bash", true, "exec true", 0),
        ("/bin/sh", false, "exit 3", 3),
    ];
    for (program, integration, line, code) in cases {
        if !std::path::Path::new(program).exists() {
            continue; // Linux without zsh
        }
        let home = Home::new("ex2");
        std::fs::write(home.dir("data").join(".zshrc"), "").unwrap(); // else it asks questions
        // Else Ubuntu's /etc/zsh/zshrc may ask one too, about the owners of its directories, and
        // takes the first letter of the line for the answer.
        std::fs::write(home.dir("data").join(".zshenv"), "skip_global_compinit=1\n").unwrap();
        home.write_settings(|settings| {
            let mut profile = ferrum_config::Profile::new("shell", program);
            profile.shell_integration = integration;
            profile.env.insert("HOME".into(), home.dir("data").to_string_lossy().into_owned());
            settings.shells.profiles = vec![profile];
            settings.shells.default_profile = Some("shell".into());
        });
        let _daemon = home.start_daemon();
        let mut client = home.connect();
        let project = client.create_project(&home.dir("data"));
        for round in 0..SHELL_ROUNDS {
            client = home.connect(); // as above
            let sessions: Vec<_> = (0..SESSIONS).map(|_| client.create_session(project)).collect();
            for &session in &sessions {
                client.attach(session, 0);
                client.wait_text(session, &format!("a prompt of {program}"), |text| {
                    !text.trim().is_empty()
                });
            }
            end_all(&mut client, &sessions, End { program, line, code, round });
            for session_id in sessions {
                client.send(&ClientMessage::CloseSession { session_id });
            }
        }
    }
}
