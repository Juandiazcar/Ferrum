//! A failure in one session fails that session only (`NFR-REL-01`, `docs/02` §10): panics are
//! injected through the ports, and the daemon, its worker, the other session and the client go on.

use ferrum_pty::{
    ExitSource, ExitStatus, Notify, PtyBackend, PtyChild, PtyError, PtyKiller, PtyReader,
    PtyResize, PtySession, PtySize, PtyWriter, Readiness, SpawnSpec,
};

use super::*;
use crate::echo_pty::EchoBackend;

/// Where the next panic happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    Spawn,
    Read,
    Write,
    Resize,
    Cwd,
    Close,
    Spill,
    Clock,
}

/// The echo PTY, a spill factory and a clock that panic once where the test says.
#[derive(Clone)]
struct Faults(Arc<Mutex<Option<Fault>>>, TestClock);

impl Faults {
    /// Puts itself between the daemon and its ports.
    fn into_rig(rig: &mut Rig) -> Self {
        let faults = Self(Arc::default(), rig.clock.clone());
        rig.daemon.ports.pty = Box::new(faults.clone());
        rig.daemon.ports.spill = Box::new(faults.clone());
        rig.daemon.ports.clock = Box::new(faults.clone());
        faults
    }

    fn set(&self, fault: Fault) {
        *self.0.lock().unwrap() = Some(fault);
    }

    fn has_struck(&self) -> bool {
        self.0.lock().unwrap().is_none()
    }

    fn strike(&self, at: Fault) {
        let is_now = self.0.lock().unwrap().take_if(|fault| *fault == at).is_some();
        assert!(!is_now, "the panic the test injected at {at:?}");
    }
}

impl Clock for Faults {
    fn now(&self) -> Instant {
        self.strike(Fault::Clock);
        self.1.now()
    }

    fn wall(&self) -> SystemTime {
        self.1.wall()
    }
}

impl SpillFactory for Faults {
    fn create(&self, _: u64, _: u64) -> Option<Box<dyn SpillStore>> {
        self.strike(Fault::Spill);
        None
    }
}

impl PtyBackend for Faults {
    fn spawn(&self, spec: &SpawnSpec) -> Result<PtySession, PtyError> {
        self.strike(Fault::Spawn);
        let PtySession { reader, writer, resize, child } = EchoBackend.spawn(spec)?;
        Ok(PtySession {
            reader: Box::new(Faulty(reader, self.clone())),
            writer: Box::new(Faulty(writer, self.clone())),
            resize: Box::new(Faulty(resize, self.clone())),
            child: Box::new(Faulty(child, self.clone())),
        })
    }
}

/// A part of a session that panics where the test says.
struct Faulty<T: ?Sized>(Box<T>, Faults);

impl PtyReader for Faulty<dyn PtyReader> {
    fn readiness(&self) -> Readiness {
        self.0.readiness()
    }
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, PtyError> {
        self.0.read(buf)
    }
    fn try_read(&mut self, buf: &mut [u8]) -> Result<Option<usize>, PtyError> {
        self.1.strike(Fault::Read);
        self.0.try_read(buf)
    }
    fn set_notify(&mut self, notify: Notify) {
        self.0.set_notify(notify);
    }
}

impl PtyWriter for Faulty<dyn PtyWriter> {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), PtyError> {
        self.1.strike(Fault::Write);
        self.0.write_all(bytes)
    }
}

impl PtyResize for Faulty<dyn PtyResize> {
    fn resize(&self, size: PtySize) -> Result<(), PtyError> {
        self.1.strike(Fault::Resize);
        self.0.resize(size)
    }
    fn size(&self) -> PtySize {
        self.0.size()
    }
}

impl PtyChild for Faulty<dyn PtyChild> {
    fn pid(&self) -> Option<u32> {
        self.0.pid()
    }
    fn foreground_cwd(&self) -> Option<std::path::PathBuf> {
        self.1.strike(Fault::Cwd);
        None
    }
    fn try_wait(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        self.0.try_wait()
    }
    fn exit_source(&self) -> ExitSource {
        self.0.exit_source()
    }
    fn kill(&mut self) -> Result<(), PtyError> {
        self.0.kill()
    }
    fn killer(&self) -> Box<dyn PtyKiller> {
        self.0.killer()
    }
    fn close(self: Box<Self>) -> Result<(), PtyError> {
        self.1.strike(Fault::Close);
        self.0.close()
    }
}

/// The daemon with two sessions of one client.
fn two_sessions() -> (Rig, Faults, TestClient, [SessionId; 2]) {
    let mut rig = Rig::new();
    let faults = Faults::into_rig(&mut rig);
    let mut client = rig.connect(PROTOCOL_VERSION);
    let sessions = [rig.session(&mut client), rig.session(&mut client)];
    (rig, faults, client, sessions)
}

#[test]
fn a_panic_in_one_session_fails_it_and_the_rest_goes_on() {
    for fault in [Fault::Read, Fault::Write, Fault::Resize, Fault::Cwd] {
        let (mut rig, faults, mut client, [doomed, other]) = two_sessions();
        rig.until("quiet", |rig| rig.daemon.deadline().is_none());
        faults.set(fault);
        let session_id = doomed;
        let request = match fault {
            Fault::Resize => {
                ClientMessage::Resize { session_id, viewport: Viewport { cols: 30, rows: 6 } }
            }
            Fault::Cwd => ClientMessage::RefreshCwd { session_id },
            _ => ClientMessage::Input { session_id, bytes: Bytes::new(b"x") },
        };
        rig.send(&client, &request);
        rig.wait(&mut client, "the failure", |m| {
            matches!(m, DaemonMessage::SessionEvent { session_id, event: SessionEvent::Failed { .. } }
                if *session_id == doomed)
        });
        assert!(faults.has_struck() && rig.daemon.sessions[&doomed].has_failed(), "{fault:?}");
        rig.print(&client, other, "alive", "alive");
        rig.send(&client, &ClientMessage::Restart { session_id });
        rig.until("the restart", |rig| !rig.daemon.sessions[&doomed].has_failed());
        rig.print(&client, doomed, "again", "again");
        assert!(rig.daemon.clients.contains_key(&client.id), "{fault:?}: the client stays");
    }
}

/// The session is listed without a process, as when its program is missing; a spill store that
/// cannot be made leaves its history in memory.
#[test]
fn a_panic_while_a_session_starts_leaves_the_others() {
    for fault in [Fault::Spawn, Fault::Spill] {
        let (mut rig, faults, mut client, [_, other]) = two_sessions();
        faults.set(fault);
        let third = rig.session(&mut client);
        assert!(faults.has_struck());
        assert_eq!(rig.daemon.sessions[&third].pty.is_none(), fault == Fault::Spawn);
        rig.print(&client, other, "alive", "alive");
    }
}

/// The worker outlives a job that panics: a project is made through it.
#[test]
fn a_panic_while_a_session_closes_leaves_the_worker() {
    let (mut rig, faults, mut client, [doomed, other]) = two_sessions();
    faults.set(Fault::Close);
    rig.send(&client, &ClientMessage::CloseSession { session_id: doomed });
    rig.until("the close", |_| faults.has_struck());
    let _third = rig.session(&mut client);
    rig.print(&client, other, "alive", "alive");
}

/// What fails outside a session costs the client that asked its connection, nothing more.
#[test]
fn a_panic_over_a_request_ends_that_client_only() {
    let (mut rig, faults, client, [session, _]) = two_sessions();
    let other = rig.connect(PROTOCOL_VERSION);
    let name = Text::new("p");
    rig.send(&client, &ClientMessage::CreateProject { name, roots: List::default() });
    faults.set(Fault::Clock);
    rig.daemon.serve_clients();
    assert!(faults.has_struck());
    rig.turn();
    assert!(!rig.daemon.clients.contains_key(&client.id));
    rig.print(&other, session, "alive", "alive");
}
