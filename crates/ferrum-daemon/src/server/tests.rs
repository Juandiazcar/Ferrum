//! The daemon run turn by turn in the test's thread: a clock the test moves, connections in memory
//! ([`Wire`]), and sessions on the echo PTY, whose output is what a client types.

use std::collections::VecDeque;
use std::io;
use std::sync::Mutex;

use ferrum_config::Settings;
use ferrum_platform::ipc::Connection;
use ferrum_proto::{
    Bytes, ClientKind, ClientMessage, Hello, List, Nonce, PROTOCOL_VERSION, ProjectEvent,
    ProtocolVersion, SelectAction, SelectionKind, SessionEvent, SessionKind, StablePoint, Viewport,
    decode_message, encode_frame, split_frame,
};
use ferrum_testkit::temp::TempDir;

use super::*;
use crate::echo_pty::EchoBackend;
use crate::test_wire::Wire;

mod osc52;
mod selecting;
mod wrapping;

const NONCE: [u8; 32] = [7; 32];
/// Real time any wait may take (the worker is a real thread).
const DEADLINE: Duration = Duration::from_secs(30);
/// Time of the fake clock per turn: more than a frame interval.
const TURN: Duration = Duration::from_millis(20);
/// The screen of the test's sessions.
const SCREEN: Viewport = Viewport { cols: 20, rows: 5 };

#[derive(Clone)]
struct TestClock(Arc<Mutex<Instant>>);

impl Clock for TestClock {
    fn now(&self) -> Instant {
        *self.0.lock().unwrap()
    }
}

#[derive(Clone, Default)]
struct TestListener(Arc<Mutex<VecDeque<Wire>>>);

impl mio::event::Source for TestListener {
    fn register(&mut self, _: &mio::Registry, _: Token, _: Interest) -> io::Result<()> {
        Ok(())
    }
    fn reregister(&mut self, _: &mio::Registry, _: Token, _: Interest) -> io::Result<()> {
        Ok(())
    }
    fn deregister(&mut self, _: &mio::Registry) -> io::Result<()> {
        Ok(())
    }
}

impl Listener for TestListener {
    fn accept(&mut self) -> io::Result<Option<Box<dyn Connection>>> {
        let next = self.0.lock().unwrap().pop_front();
        Ok(next.map(|wire| Box::new(wire) as Box<dyn Connection>))
    }
}

struct NoSpill;

impl SpillFactory for NoSpill {
    fn create(&self, _: u64) -> Option<Box<dyn SpillStore>> {
        None
    }
}

struct NoRelease;

impl MemoryRelease for NoRelease {
    fn release(&self) {}
}

/// A connected client: its wire and the messages it got.
struct TestClient {
    id: u64,
    wire: Wire,
    got: Vec<DaemonMessage>,
}

struct Rig {
    daemon: Daemon,
    clock: TestClock,
    listener: TestListener,
    /// The directories of the daemon, removed with the rig.
    dir: TempDir,
}

impl Rig {
    fn new() -> Self {
        let dir = TempDir::new("rig").unwrap();
        let config = DaemonConfig {
            data_dir: dir.join("data"),
            runtime_dir: dir.join("run"),
            nonce: NONCE,
            default_shell: "echo".into(),
            settings: Settings::default(),
        };
        let clock = TestClock(Arc::new(Mutex::new(Instant::now())));
        let listener = TestListener::default();
        let ports = Ports {
            pty: Box::new(EchoBackend),
            exits: ferrum_pty::native_exit_watch().unwrap(),
            listener: Box::new(listener.clone()),
            spill: Box::new(NoSpill),
            memory: Box::new(NoRelease),
            clock: Box::new(clock.clone()),
        };
        let daemon = Daemon::new(config, ports).unwrap();
        Self { daemon, clock, listener, dir }
    }

    fn pass(&self, time: Duration) {
        *self.clock.0.lock().unwrap() += time;
    }

    /// One turn, a frame interval after the one before.
    fn turn(&mut self) {
        self.pass(TURN);
        self.daemon.turn();
    }

    /// Runs turns until `done` holds.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(start.elapsed() < DEADLINE, "timed out waiting for {what}");
            self.turn();
            std::thread::yield_now();
        }
    }

    fn connect(&mut self, version: ProtocolVersion) -> TestClient {
        let wire = Wire::with_room(usize::MAX);
        self.listener.0.lock().unwrap().push_back(wire.clone());
        self.daemon.accept_ready = true;
        let mut client = TestClient { id: self.daemon.next_client, wire, got: Vec::new() };
        self.turn();
        let (client_kind, nonce) = (ClientKind::Ui, Nonce(NONCE));
        self.send(
            &client,
            &ClientMessage::Hello(Hello { protocol_version: version, client_kind, nonce }),
        );
        self.wait(&mut client, "synced", |m| matches!(m, DaemonMessage::Synced));
        client
    }

    /// Puts `message` in the client's socket; the next turn reads it.
    fn send(&mut self, client: &TestClient, message: &ClientMessage) {
        let mut frame = Vec::new();
        encode_frame(message, &mut frame).unwrap();
        client.wire.pipe().input.extend_from_slice(&frame);
        if let Some(c) = self.daemon.clients.get_mut(&client.id) {
            c.readable = true;
        }
    }

    /// Runs turns until the client got a message that `found` matches, and returns it.
    fn wait(
        &mut self,
        client: &mut TestClient,
        what: &str,
        found: impl Fn(&DaemonMessage) -> bool,
    ) -> DaemonMessage {
        let mut hit = None;
        self.until(what, |_| {
            let new = client.receive();
            hit = client.got[new..].iter().find(|m| found(m)).cloned();
            hit.is_some()
        });
        hit.unwrap()
    }

    /// A session of a new project, shown by `client` at [`SCREEN`], with its first frame.
    fn session(&mut self, client: &mut TestClient) -> SessionId {
        let roots = List::new(vec![Text::new(self.dir.path().to_string_lossy())]).unwrap();
        self.send(client, &ClientMessage::CreateProject { name: Text::new("t"), roots });
        let created = self.wait(client, "a project", |m| {
            matches!(m, DaemonMessage::ProjectEvent(ProjectEvent::Created(_)))
        });
        let DaemonMessage::ProjectEvent(ProjectEvent::Created(info)) = created else {
            unreachable!()
        };
        let (project_id, kind) = (info.project_id, SessionKind::Terminal);
        self.send(client, &ClientMessage::CreateSession { project_id, kind, root: 0 });
        let created = self.wait(client, "a session", |m| {
            matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Created(_), .. })
        });
        let DaemonMessage::SessionEvent { session_id, .. } = created else { unreachable!() };
        self.attach(client, session_id);
        session_id
    }

    fn attach(&mut self, client: &mut TestClient, session_id: SessionId) {
        let attach =
            ClientMessage::Attach { session_id, viewport: SCREEN, want_scrollback_rows: 0 };
        self.send(client, &attach);
        // The first one may come before the resize to this size.
        self.wait(
            client,
            "a snapshot",
            |m| matches!(m, DaemonMessage::Snapshot(s) if s.viewport == SCREEN),
        );
    }

    /// Prints `text` in `session` (the echo PTY gives the input back as output) and waits until the
    /// daemon parsed it, `marker` being on the screen.
    fn print(&mut self, client: &TestClient, session_id: SessionId, text: &str, marker: &str) {
        for part in text.as_bytes().chunks(32 * 1_024) {
            self.send(client, &ClientMessage::Input { session_id, bytes: Bytes::new(part) });
            self.turn(); // the input queue of a session is bounded
        }
        self.until(marker, |rig| {
            let term = rig.daemon.sessions[&session_id].term.as_deref();
            term.is_some_and(|term| term.dump().contains(marker))
        });
        self.turn(); // its frame
    }

    fn select(&mut self, client: &TestClient, session_id: SessionId, action: SelectAction) {
        self.send(client, &ClientMessage::SelectStable { session_id, action });
        self.turn();
    }

    /// Copies the selection and returns the text and whether it was cut.
    fn copy(
        &mut self,
        client: &mut TestClient,
        session_id: SessionId,
        request: u64,
    ) -> (String, bool) {
        self.send(client, &ClientMessage::CopySelection { session_id, request });
        self.wait(client, "a copy", |m| answers(m, request));
        client.answer(request)
    }
}

fn answers(message: &DaemonMessage, number: u64) -> bool {
    matches!(message, DaemonMessage::SelectionText { request, .. } if *request == number)
}

impl TestClient {
    /// Decodes what the daemon wrote; returns the index of the first new message.
    fn receive(&mut self) -> usize {
        let new = self.got.len();
        let mut pipe = self.wire.pipe();
        let mut used = 0;
        while let Some(frame) = split_frame(&pipe.output[used..]).unwrap() {
            self.got.push(decode_message(frame.payload).unwrap());
            used += frame.consumed;
        }
        pipe.output.drain(..used);
        new
    }

    /// The text that answered copy `request`, which must be answered once.
    fn answer(&self, request: u64) -> (String, bool) {
        let mut found = self.got.iter().filter(|m| answers(m, request));
        let Some(DaemonMessage::SelectionText { text, is_truncated, .. }) = found.next() else {
            unreachable!("copy {request} was answered")
        };
        assert!(found.next().is_none(), "copy {request} was answered twice");
        (text.as_str().to_owned(), *is_truncated)
    }

    /// The numbering and line of the last `ScreenTop`.
    fn top(&self) -> (u32, u64) {
        let top = self.got.iter().rev().find_map(|m| match m {
            DaemonMessage::ScreenTop { numbering, line, .. } => Some((*numbering, *line)),
            _ => None,
        });
        top.expect("a frame came")
    }

    /// Column `col` of row `row` of the screen as the client last got it.
    fn point(&self, row: u64, col: u16) -> StablePoint {
        let (numbering, line) = self.top();
        StablePoint { numbering, line: line + row, col }
    }

    fn start(&self, row: u64, col: u16, kind: SelectionKind) -> SelectAction {
        SelectAction::Start { point: self.point(row, col), kind }
    }
}
