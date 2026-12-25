//! `FR-UI-018` with real windows: the real `ferrum`, driven by a test script, against a real
//! `ferrumd` ("a window shows one project at a time; multiple windows may show different
//! projects"), and what a second window adds to the memory. Run by `cargo xtask memcheck`, which
//! has the release binaries and a display (`FERRUM_TEST_FERRUM`, `FERRUM_TEST_FERRUMD`), never in
//! the ordinary test run. What needs no window is in `ferrum-app`'s
//! `app/projects/tests/windows.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "test code; the measurement is printed for xtask"
)]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/memory.rs"]
mod memory;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::time::{Duration, Instant};

use ferrum_config::{KeepSessions, OpenProjectIn};
use ferrum_proto::{ClientMessage, SessionId, Text};
use harness::{Client, DEADLINE, Guard, Home};
use ui_process::{print_diagnostics, start_ui, ui_executable, wait_ui_exit, write_script};

/// *New window* and *Quick switch* on this platform (`ferrum-ui` `action/table.rs`).
const NEW_WINDOW: &str = if cfg!(target_os = "macos") { "Cmd+N" } else { "Ctrl+Shift+S" };
const QUICK_SWITCH: &str = if cfg!(target_os = "macos") { "Cmd+P" } else { "Ctrl+P" };
/// Idleness before a memory sample, part of the measurement's definition (`docs/03` §1).
const IDLE: Duration = Duration::from_secs(10);

/// The session child; ignored when run directly.
#[test]
#[ignore = "the session child of these tests, started by ferrumd"]
fn helper_child() {
    helper::run_if_child();
}

/// A daemon with the projects `alpha`, `bravo` and `charlie`, each with one session, and a UI
/// that runs `script` on them. The first window shows `alpha`.
struct Desk {
    home: Home,
    client: Client,
    ui: Guard,
    sessions: [SessionId; 3],
    _daemon: Guard,
}

impl Desk {
    fn new(label: &str, place: OpenProjectIn, script: &[String]) -> Self {
        let home = Home::new(label);
        home.write_settings(|settings| {
            settings.window.open_project_in = place;
            settings.window.keep_sessions_on_close = KeepSessions::Always;
        });
        let daemon = home.start_daemon();
        let mut client = home.connect();
        let sessions = ["alpha", "bravo", "charlie"].map(|name| {
            let project = client.create_project(home.root.path());
            let change = ferrum_proto::ProjectChange::Rename(Text::new(name));
            client.send(&ClientMessage::UpdateProject { project_id: project, change });
            client.create_session(project)
        });
        let script = write_script(&home, script);
        let ui = start_ui(&ui_executable(), &home, &home.run_dir(), &script);
        Self { home, client, ui, sessions, _daemon: daemon }
    }

    /// Waits until the script typed `title <title>` into the session at `index`, also before
    /// this call: two sessions report theirs in any order.
    fn expect(&mut self, index: usize, title: &str) {
        let session = *self.sessions.get(index).unwrap();
        let deadline = Instant::now() + DEADLINE;
        while !self.client.titles.iter().any(|(id, seen, _)| *id == session && seen == title) {
            let left = deadline.saturating_duration_since(Instant::now());
            if self.client.next_message(left).is_none() {
                print_diagnostics(&self.home);
                panic!("timed out waiting for {title}");
            }
        }
    }

    /// The session at `index` prints `OUT:<mark>`.
    fn print(&mut self, index: usize, mark: &str) {
        let session = *self.sessions.get(index).unwrap();
        self.client.type_line(session, mark);
    }
}

/// The steps that type `title <title>` into the window's focused session.
fn tell(title: &str) -> Vec<String> {
    vec![format!("type title {title}"), "key Enter".to_owned()]
}

/// The steps that go to the project `name` with the quick switch.
fn go_to(name: &str) -> Vec<String> {
    vec![format!("chord {QUICK_SWITCH}"), format!("type {name}"), "key Enter".to_owned()]
}

fn steps(steps: &[&str]) -> Vec<String> {
    steps.iter().map(|step| (*step).to_owned()).collect()
}

/// Two windows show two projects at once and each has its keys; a project that is shown is gone
/// to; closing one window leaves the other one and every session. Their titles tell them apart.
#[test]
#[ignore = "needs the release binaries and a display: cargo xtask memcheck"]
fn two_windows_show_two_projects() {
    let script = [
        steps(&["wait-text READY", &format!("chord {NEW_WINDOW}"), "window 2", "wait-text READY"]),
        steps(&["wait-title bravo - Ferrum"]),
        tell("in-bravo"),
        steps(&["window 1", "wait-title alpha - Ferrum"]),
        tell("in-alpha"),
        steps(&["wait-text OUT:mark-alpha", "window 2", "wait-text OUT:mark-bravo", "window 1"]),
        go_to("bravo"), // it is in window 2, and this one keeps its project
        steps(&["windows 2"]),
        tell("still-in-alpha"),
        steps(&["close-window", "windows 1", "window 2"]),
        tell("left-in-bravo"),
        steps(&["wait-text OUT:last", "close-window"]), // the last one: the app ends
    ]
    .concat();
    let mut desk = Desk::new("win2", OpenProjectIn::CurrentWindow, &script);
    desk.expect(1, "in-bravo");
    desk.expect(0, "in-alpha");
    // Both windows get the frames of their sessions.
    desk.print(0, "mark-alpha");
    desk.print(1, "mark-bravo");
    desk.expect(0, "still-in-alpha");
    desk.expect(1, "left-in-bravo");
    desk.print(1, "last");
    wait_ui_exit(&mut desk.ui, &desk.home, DEADLINE);
    for session in desk.sessions {
        desk.client.attach(session, 0);
        desk.client.type_line(session, "ping");
        desk.client.wait_text(session, "the kept session", |text| text.contains("OUT:ping"));
    }
}

/// With *Open projects in: New window* a project opens beside the one shown; the project of a
/// window that closed opens in the next one, with its session and its frames.
#[test]
#[ignore = "needs the release binaries and a display: cargo xtask memcheck"]
fn a_project_opens_in_a_new_window_and_moves_between_them() {
    let script = [
        steps(&["wait-text READY"]),
        go_to("bravo"),
        steps(&["window 2", "wait-text READY"]),
        tell("in-bravo"),
        steps(&["window 1"]),
        tell("in-alpha"),
        // Of two titles in one batch of output the daemon tells the last one.
        steps(&["wait-text OUT:seen-alpha"]),
        steps(&["close-window", "windows 1", "window 2", &format!("chord {NEW_WINDOW}")]),
        steps(&["window 3", "wait-text READY"]), // it shows the project shown last, alpha
        tell("alpha-again"),
        steps(&["wait-text OUT:mark-alpha", "quit"]),
    ]
    .concat();
    let mut desk = Desk::new("winnew", OpenProjectIn::NewWindow, &script);
    desk.expect(1, "in-bravo");
    desk.expect(0, "in-alpha");
    desk.print(0, "seen-alpha");
    desk.expect(0, "alpha-again");
    desk.print(0, "mark-alpha");
    wait_ui_exit(&mut desk.ui, &desk.home, DEADLINE);
}

/// What a second window adds (`docs/03` budgets one): the UI idle with one window, then with two
/// that each show a session.
#[test]
#[ignore = "a measurement: cargo xtask memcheck"]
fn the_memory_a_second_window_adds() {
    let script = [
        steps(&["wait-text READY"]),
        tell("one-window"),
        steps(&["wait-text OUT:open", &format!("chord {NEW_WINDOW}"), "window 2"]),
        steps(&["wait-text READY"]),
        tell("two-windows"),
    ]
    .concat();
    let mut desk = Desk::new("winmem", OpenProjectIn::CurrentWindow, &script);
    let idle = |desk: &mut Desk| {
        desk.client.drain_until(Instant::now() + IDLE);
        memory::process_memory(desk.ui.id())
    };
    desk.expect(0, "one-window");
    let one = idle(&mut desk);
    desk.print(0, "open");
    desk.expect(1, "two-windows");
    let two = idle(&mut desk);
    println!(
        "WINDOWS ui with one {} bytes, with two {} bytes, the second adds {} ({})",
        one.bytes,
        two.bytes,
        two.bytes.saturating_sub(one.bytes),
        one.metric
    );
}
