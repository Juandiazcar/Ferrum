//! A panic in the code of the terminal, at each guard around it: the session fails, its error says
//! at what, and its client and the other session go on.

use ferrum_proto::{SearchOptions, StageScope};

use super::super::osc52;
use super::*;
use crate::injected;
use crate::server::settings::Reload;

/// Columns of a line that the worker looks through.
const LONG: usize = 100_000;

/// What a test gives the code that leads to a guard.
struct Case<'a> {
    rig: &'a mut Rig,
    faults: &'a Faults,
    client: &'a mut TestClient,
    id: SessionId,
    /// The guard: its file, and how many of that file are reached before.
    guard: (&'static str, usize),
}

impl Case<'_> {
    /// The guard panics from now on. The worker has nothing left to give back.
    fn arm(&mut self) {
        self.rig.daemon.reload_settings(self.client.id);
        self.rig.until("the worker", |rig| rig.daemon.reload == Reload::Idle);
        self.rig.until("quiet", |rig| rig.daemon.deadline().is_none());
        injected::set(self.guard.0, self.guard.1);
    }

    /// Sends `message` with the guard armed.
    fn send(&mut self, message: &ClientMessage) {
        self.arm();
        self.rig.send(self.client, message);
    }

    fn output(&mut self, bytes: &[u8]) {
        let session_id = self.id;
        self.send(&ClientMessage::Input { session_id, bytes: Bytes::new(bytes) });
    }

    fn resize(&mut self, cols: u16) {
        let viewport = Viewport { cols, rows: 6 };
        self.send(&ClientMessage::Resize { session_id: self.id, viewport });
    }

    /// Enough history that a resize goes to the worker.
    fn fill(&mut self) {
        let lines = format!("{}end", "old\r\n".repeat(3_000));
        self.rig.print(self.client, self.id, &lines, "end");
    }

    fn selection(&self, kind: SelectionKind) -> ClientMessage {
        let view = &self.rig.daemon.clients[&self.client.id].views[&self.id];
        let (numbering, line) = view.screen_top.unwrap();
        let point = StablePoint { numbering, line, col: 0 };
        let action = SelectAction::Start { point, kind };
        ClientMessage::SelectStable { session_id: self.id, action }
    }
}

/// Runs `lead`, which leads to `guard` in the first session, and expects `error` of it.
fn fails(guard: (&'static str, usize), error: &str, lead: fn(&mut Case<'_>)) {
    let (mut rig, faults, mut client, sessions) = two_sessions();
    let id = sessions[0];
    lead(&mut Case { rig: &mut rig, faults: &faults, client: &mut client, id, guard });
    let error = format!("internal error while {error}");
    let is_told = |event: &SessionEvent| matches!(event, SessionEvent::Failed { error: e } if e.as_str() == error);
    rig.until(&error, |rig| {
        let is_told = told(&mut client, id).iter().any(is_told);
        let is_owed = injected::has_struck() && !is_told;
        assert!(!is_owed || rig.daemon.next_wait() == Some(Duration::ZERO), "it sleeps on it");
        is_told
    });
    assert!(injected::has_struck());
    rig.print(&client, sessions[1], "alive", "alive");
    assert!(rig.daemon.clients.contains_key(&client.id), "the client stays");
}

#[test]
fn a_panic_over_the_output_fails_the_session() {
    fails(("session.rs", 0), "parsing the program's output", |case| case.output(b"x"));
    fails(("output.rs", 0), "parsing the program's output", |case| case.output(b"x"));
    fails(("frames.rs", 0), "encoding the screen", |case| case.output(b"x"));
    fails(("images.rs", 0), "showing an image", |case| {
        case.rig.send(case.client, &ClientMessage::CellSize { width: 10, height: 20 });
        case.output(b"\x1bPq#0;2;100;0;0#0!10~\x1b\\");
    });
}

#[test]
fn a_panic_over_a_resize_fails_the_session() {
    fails(("lend.rs", 0), "reflowing the terminal", |case| case.resize(30));
    fails(("lend.rs", 0), "reflowing the terminal", |case| {
        case.fill();
        case.faults.set(Fault::Repaints);
        case.resize(30);
    });
    fails(("lend.rs", 0), "storing history", |case| {
        // The terminal comes back from the worker.
        case.arm();
        let term = case.rig.daemon.sessions.get_mut(&case.id).unwrap().term.take();
        case.rig.daemon.returned(case.id, term, ferrum_vt::Reflowed::Complete);
        assert!(injected::has_struck());
    });
}

#[test]
fn a_panic_over_a_sealed_chunk_fails_the_session() {
    fails(("lend.rs", 0), "storing history", |case| {
        case.arm();
        let session_id = case.id;
        let lines = "0123456789abcde\r\n".repeat(1_000);
        for _ in 0..40 {
            let bytes = Bytes::new(lines.as_bytes());
            case.rig.send(case.client, &ClientMessage::Input { session_id, bytes });
            case.rig.turn();
        }
    });
}

#[test]
fn a_panic_over_a_selection_fails_the_session() {
    for skip in 0..3 {
        // The start, the search of the line, too long for this thread, and its answer.
        fails(("select.rs", skip), "selecting text", |case| {
            let line = format!("{}end", "a".repeat(LONG));
            case.rig.print(case.client, case.id, &line, "end");
            let message = case.selection(SelectionKind::Line);
            case.send(&message);
        });
    }
    fails(("copy.rs", 0), "copying text", |case| {
        case.rig.print(case.client, case.id, "word", "word");
        let message = case.selection(SelectionKind::Word);
        case.rig.send(case.client, &message);
        case.send(&ClientMessage::CopySelection { session_id: case.id, request: 1 });
    });
}

#[test]
fn a_panic_over_a_question_fails_the_session() {
    fails(("find.rs", 0), "preparing a search", |case| {
        let (session_id, options) = (case.id, SearchOptions::default());
        case.send(&ClientMessage::Find { session_id, request: 1, query: Text::new("x"), options });
    });
    fails(("listing.rs", 0), "looking for prompts", |case| {
        case.send(&ClientMessage::ListPrompts { session_id: case.id, request: 1, line: 0 });
    });
    fails(("clipboard.rs", 0), "answering a clipboard read", |case| {
        let request = osc52::ask(case.rig, case.client, case.id);
        let (session_id, text) = (case.id, Text::new("x"));
        case.send(&ClientMessage::ClipboardReply { session_id, request, text });
    });
    fails(("transfer.rs", 0), "exporting the history", |case| {
        let scope = StageScope::ProjectsAndHistory;
        let staging = ferrum_project::transfer::staging_dir(&case.rig.dir.join("data"), 7);
        std::fs::create_dir_all(staging).unwrap();
        case.send(&ClientMessage::StageProjects { request: 1, transfer: 7, scope });
    });
}
