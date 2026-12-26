//! The exit of a session's program is told once, whichever of the end of its output and the exit
//! the daemon sees first (`FR-SESS-006`). The test says when each happens.

use std::sync::MutexGuard;

use ferrum_proto::{PROGRAM_MINOR, ProgressState, SessionStatus};
use ferrum_pty::{
    ExitSource, ExitStatus, ExitWatch, Notify, PtyBackend, PtyChild, PtyError, PtyKiller,
    PtyReader, PtySession, Readiness, SpawnSpec,
};

use super::lifecycle::Start;
use super::restarting::{events, restart};
use super::*;
use crate::echo_pty::EchoBackend;

/// What fails in the system.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    Start,
    Read,
    Watch,
    /// The next call of the watcher takes the exits out and fails.
    LostExits,
}

/// What the system knows of the one program.
#[derive(Default)]
struct State {
    has_output_ended: bool,
    status: Option<ExitStatus>,
    fault: Option<Fault>,
    watched: Vec<u64>,
    told: Vec<u64>,
    notify: Option<Notify>,
}

/// The program, its terminal and the exit watcher.
#[derive(Clone, Default)]
struct Program(Arc<Mutex<State>>);

impl Program {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }
}

impl PtyBackend for Program {
    fn spawn(&self, spec: &SpawnSpec) -> Result<PtySession, PtyError> {
        if self.state().fault == Some(Fault::Start) {
            let source = io::Error::other("no terminal left");
            return Err(PtyError::Io { op: "open a terminal", source });
        }
        let session = EchoBackend.spawn(spec)?;
        (self.state().has_output_ended, self.state().status) = (false, None);
        let reader = Reader(session.reader, self.clone());
        let child = Child(session.child, self.clone());
        Ok(PtySession { reader: Box::new(reader), child: Box::new(child), ..session })
    }
}

struct Reader(Box<dyn PtyReader>, Program);

impl PtyReader for Reader {
    fn readiness(&self) -> Readiness {
        self.0.readiness()
    }
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, PtyError> {
        self.0.read(buf)
    }
    fn try_read(&mut self, buf: &mut [u8]) -> Result<Option<usize>, PtyError> {
        if self.1.state().fault == Some(Fault::Read) {
            return Err(PtyError::Closed);
        }
        let read = self.0.try_read(buf)?;
        Ok(read.or(self.1.state().has_output_ended.then_some(0)))
    }
    fn set_notify(&mut self, notify: Notify) {
        self.0.set_notify(notify);
    }
}

struct Child(Box<dyn PtyChild>, Program);

impl PtyChild for Child {
    fn pid(&self) -> Option<u32> {
        Some(1)
    }
    fn try_wait(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        Ok(self.1.state().status)
    }
    fn exit_source(&self) -> ExitSource {
        ExitSource::Pid(1)
    }
    fn kill(&mut self) -> Result<(), PtyError> {
        self.1.state().status = Some(ExitStatus::Killed);
        Ok(())
    }
    fn killer(&self) -> Box<dyn PtyKiller> {
        self.0.killer()
    }
    fn close(self: Box<Self>) -> Result<(), PtyError> {
        self.0.close()
    }
}

impl ExitWatch for Program {
    fn readiness(&self) -> Readiness {
        Readiness::Notify
    }
    fn set_notify(&mut self, notify: Notify) {
        self.state().notify = Some(notify);
    }
    fn watch(&mut self, key: u64, _: ExitSource) -> Result<(), PtyError> {
        if self.state().fault == Some(Fault::Watch) {
            return Err(PtyError::InvalidSpec("no room"));
        }
        self.state().watched.push(key);
        Ok(())
    }
    fn unwatch(&mut self, key: u64) {
        self.state().watched.retain(|&watched| watched != key);
    }
    fn take_exited(&mut self, out: &mut Vec<u64>) -> Result<(), PtyError> {
        if self.state().fault == Some(Fault::LostExits) {
            self.state().fault = None;
            self.state().told.clear();
            return Err(PtyError::Closed);
        }
        // One at a time, as a system that has more exits than fit in one call.
        out.extend(self.state().told.pop());
        Ok(())
    }
}

/// A daemon whose sessions run `Program`, a client, and its session.
fn running() -> (Rig, TestClient, SessionId, Program) {
    let mut rig = Rig::new();
    let program = Program::default();
    rig.daemon.ports.pty = Box::new(program.clone());
    rig.daemon.ports.exits = Box::new(program.clone());
    let mut client = rig.connect(PROTOCOL_VERSION);
    let session = rig.session(&mut client);
    (rig, client, session, program)
}

fn end_output(rig: &mut Rig, session: SessionId, program: &Program) {
    program.state().has_output_ended = true;
    rig.daemon.sessions.get_mut(&session).unwrap().readable = true;
}

/// The watcher tells of the exit, if it still watches.
fn tell_exit(rig: &mut Rig, program: &Program) {
    let mut state = program.state();
    let watched = std::mem::take(&mut state.watched);
    state.told.extend(watched);
    rig.daemon.exits_ready = true;
}

fn ends(rig: &mut Rig, client: &mut TestClient) -> Vec<SessionEvent> {
    rig.turn();
    client.receive();
    events(client, |event| {
        matches!(event, SessionEvent::Exited { .. } | SessionEvent::Killed).then(|| event.clone())
    })
}

/// What the client was told of commands and progress.
fn work(rig: &mut Rig, client: &mut TestClient) -> Vec<SessionEvent> {
    rig.turn();
    client.receive();
    events(client, |event| {
        let is_work = matches!(event, SessionEvent::Command { .. } | SessionEvent::Progress { .. });
        is_work.then(|| event.clone())
    })
}

fn forty() -> SessionEvent {
    SessionEvent::Progress { state: ProgressState::Normal, value: 40.try_into().unwrap() }
}

const RUNS: SessionEvent = SessionEvent::Command { is_running: true };
const EXITED: SessionEvent = SessionEvent::Exited { code: Some(3) };

/// On Windows the watcher has no descriptor: its notification alone has to bring the exit.
#[test]
fn an_exit_that_the_watcher_notifies_of_is_told() {
    let (mut rig, mut client, session, program) = running();
    rig.daemon.watch_exits().unwrap();
    rig.turn();
    program.state().status = Some(ExitStatus::Exited(3));
    program.state().told.push(session.0);
    program.state().notify.as_ref().unwrap()();
    rig.daemon.cycle(&mut Events::with_capacity(EVENTS_PER_POLL)).unwrap();
    assert_eq!(ends(&mut rig, &mut client), [EXITED]);
}

/// It can be started again, and the end of the new program is told too.
fn restarts(rig: &mut Rig, client: &mut TestClient, session: SessionId, program: &Program) {
    rig.send(client, &ClientMessage::Restart { session_id: session });
    rig.until("it runs again", |rig| {
        let session = &rig.daemon.sessions[&session];
        session.status == SessionStatus::Running && session.announced
    });
    rig.print(client, session, "again", "again");
    end_output(rig, session, program);
    rig.turn();
    program.state().status = Some(ExitStatus::Exited(3));
    tell_exit(rig, program);
    assert_eq!(ends(rig, client), [EXITED, EXITED]);
}

#[test]
fn an_exit_seen_after_the_end_of_the_output_is_told() {
    let (mut rig, mut client, session, program) = running();
    end_output(&mut rig, session, &program);
    assert_eq!(ends(&mut rig, &mut client), []);
    assert_eq!(rig.daemon.sessions[&session].status, SessionStatus::Running, "not known yet");
    let input = ClientMessage::Input { session_id: session, bytes: Bytes::new(b"x".as_slice()) };
    rig.send(&client, &input); // goes nowhere
    rig.turn();
    program.state().status = Some(ExitStatus::Exited(3));
    tell_exit(&mut rig, &program);
    assert_eq!(ends(&mut rig, &mut client), [EXITED]);
    assert!(rig.daemon.sessions[&session].pty.is_none(), "nothing of it is kept");
    restarts(&mut rig, &mut client, session, &program);
}

#[test]
fn an_exit_seen_before_the_end_of_the_output_is_told_and_the_output_read() {
    let (mut rig, mut client, session, program) = running();
    let last = ClientMessage::Input { session_id: session, bytes: Bytes::new(b"last".as_slice()) };
    rig.send(&client, &last); // the echo prints it in the turn after the exit
    program.state().status = Some(ExitStatus::Exited(3));
    rig.daemon.serve_clients();
    tell_exit(&mut rig, &program);
    assert_eq!(ends(&mut rig, &mut client), [EXITED]);
    end_output(&mut rig, session, &program);
    rig.until("the output ends", |rig| rig.daemon.sessions[&session].pty.is_none());
    assert!(rig.daemon.sessions[&session].term.as_deref().unwrap().dump().contains("last"));
    assert_eq!(ends(&mut rig, &mut client), [EXITED], "once");
    restarts(&mut rig, &mut client, session, &program);
}

/// What the program printed at its end may be read after its exit was told: by then no command
/// runs and there is no progress, for the clients of now and the ones that come later.
#[test]
fn a_command_or_progress_read_after_the_exit_is_not_told() {
    let (mut rig, mut client, session, program) = running();
    rig.print(&client, session, "\x1b]133;C\x07\x1b]9;4;1;40\x07busy", "busy");
    assert_eq!(work(&mut rig, &mut client), [forty(), RUNS]);
    let last = b"\x1b]133;D\x07\x1b]133;C\x07\x1b]9;4;1;41\x07last".as_slice();
    rig.send(&client, &ClientMessage::Input { session_id: session, bytes: Bytes::new(last) });
    program.state().status = Some(ExitStatus::Exited(3));
    rig.daemon.serve_clients();
    tell_exit(&mut rig, &program);
    assert_eq!(ends(&mut rig, &mut client), [EXITED]);
    rig.until("the last output", |rig| {
        rig.daemon.sessions[&session].term.as_deref().is_some_and(|t| t.dump().contains("last"))
    });
    assert_eq!(work(&mut rig, &mut client), [forty(), RUNS], "nothing after the exit");
    let mut late = rig.connect(PROTOCOL_VERSION);
    assert_eq!(work(&mut rig, &mut late), []);
}

/// macOS tells of an exit a moment before the status can be read.
#[test]
fn an_exit_told_before_its_status_is_asked_for_again() {
    let (mut rig, mut client, _, program) = running();
    tell_exit(&mut rig, &program);
    assert_eq!(ends(&mut rig, &mut client), []);
    let soon = rig.daemon.ports.clock.now() + EXIT_RETRY;
    assert!(rig.daemon.deadline().is_some_and(|at| at <= soon), "the loop does not sleep on it");
    program.state().status = Some(ExitStatus::Exited(3));
    assert_eq!(ends(&mut rig, &mut client), [EXITED]);
    assert_eq!(rig.daemon.exiting, []);
}

/// NFR-PERF-06: one whose status does not come is asked for it ever less often, and is still told.
#[test]
fn a_status_that_does_not_come_wakes_the_daemon_ever_less_often() {
    let (mut rig, mut client, _, program) = running();
    tell_exit(&mut rig, &program);
    rig.daemon.turn();
    let (from, mut wakes) = (rig.daemon.ports.clock.now(), 0);
    let mut waits = Vec::new();
    while rig.daemon.ports.clock.now() < from + Duration::from_secs(60) {
        let wait = rig.daemon.exit_retry().unwrap() - rig.daemon.ports.clock.now();
        let next = rig.daemon.deadline().unwrap();
        rig.pass(next - rig.daemon.ports.clock.now());
        rig.daemon.turn();
        (wakes, waits) = (wakes + 1, [waits, vec![wait]].concat());
    }
    assert_eq!((waits[0], waits[waits.len() - 1]), (EXIT_RETRY, RETRY));
    assert!(wakes <= 72, "{wakes} in a minute");
    program.state().status = Some(ExitStatus::Exited(3));
    rig.pass(RETRY);
    assert_eq!(ends(&mut rig, &mut client), [EXITED]);
    assert_eq!(rig.daemon.exit_retry(), None);
}

/// A session closed while its status is waited for is asked no more.
#[test]
fn a_closed_session_is_not_asked_for_its_status() {
    let (mut rig, mut client, session, program) = running();
    tell_exit(&mut rig, &program);
    assert_eq!(ends(&mut rig, &mut client), []);
    assert!(rig.daemon.exit_retry().is_some());
    rig.send(&client, &ClientMessage::CloseSession { session_id: session });
    rig.daemon.turn();
    assert_eq!(rig.daemon.exiting, []);
}

/// More exits at once than one call of the watcher takes: the poller tells only once.
#[test]
fn every_exit_told_at_once_is_reported() {
    let (mut rig, mut client, _, program) = running();
    for _ in 0..2 {
        rig.session(&mut client);
    }
    program.state().status = Some(ExitStatus::Exited(3));
    tell_exit(&mut rig, &program);
    assert_eq!(ends(&mut rig, &mut client), [EXITED, EXITED, EXITED]);
}

/// The exits a watcher that fails took out are not known, nor is a status there at once.
#[test]
fn an_exit_the_watcher_lost_is_found_by_asking() {
    let (mut rig, mut client, session, program) = running();
    program.state().fault = Some(Fault::LostExits);
    tell_exit(&mut rig, &program);
    assert_eq!(ends(&mut rig, &mut client), []);
    assert!(rig.daemon.exiting.is_empty(), "a program that runs is not asked every moment");
    program.state().status = Some(ExitStatus::Exited(3));
    let at = rig.daemon.ports.clock.now() + RETRY;
    assert!(rig.daemon.deadline().is_some_and(|next| next <= at));
    rig.pass(RETRY);
    assert_eq!(ends(&mut rig, &mut client), [EXITED]);
    assert_eq!(rig.daemon.ask_all_at, None);
    restarts(&mut rig, &mut client, session, &program);
}

#[test]
fn a_program_whose_output_cannot_be_read_is_ended_and_told() {
    let (mut rig, mut client, session, program) = running();
    program.state().fault = Some(Fault::Read);
    end_output(&mut rig, session, &program);
    rig.turn();
    tell_exit(&mut rig, &program);
    assert_eq!(ends(&mut rig, &mut client), [SessionEvent::Killed]);
}

#[test]
fn a_program_whose_exit_cannot_be_watched_does_not_start() {
    let (mut rig, mut client, _, program) = running();
    program.state().fault = Some(Fault::Watch);
    let session = rig.session(&mut client);
    let session = &rig.daemon.sessions[&session];
    assert_eq!(session.status, SessionStatus::Exited { code: None });
    assert_eq!(session.start_failure.as_ref().unwrap().reason.as_str(), lifecycle::NOT_CONNECTED);
}

/// `docs/09` §12 "Shell fails to start": the reason in the system's words, the command and the
/// profile to edit.
#[test]
fn a_failed_start_has_the_reason_of_the_system_and_its_profile() {
    let (mut rig, _client, session, program) = running();
    program.state().fault = Some(Fault::Start);
    rig.daemon.config.settings.shells.profiles = vec![ferrum_config::Profile::new("work", "none")];
    let start = Start {
        id: SessionId(77),
        project: rig.daemon.sessions[&session].project,
        kind: crate::session::SessionKind::Terminal,
        profile: Some("work".into()),
        cwd: "/".into(),
        size: ferrum_vt::Size::default(),
    };
    let session = rig.daemon.start_session(&start);
    assert_eq!(session.profile.as_str(), "work");
    assert_eq!(session.program.as_str(), "none", "its own program, not the default one's");
    let failure = session.start_failure.unwrap();
    assert_eq!(failure.reason.as_str(), "open a terminal failed: no terminal left");
}

/// The profile a new client is told `session` started with.
fn profile_told(rig: &mut Rig, session: SessionId) -> Option<String> {
    let client = rig.connect(PROTOCOL_VERSION); // with the whole state
    client.got.iter().find_map(|message| match message {
        DaemonMessage::SessionEvent {
            session_id,
            event: SessionEvent::Started { profile, .. } | SessionEvent::StartFailed { profile, .. },
        } if *session_id == session => profile.as_ref().map(|name| name.as_str().to_owned()),
        _ => None,
    })
}

/// The programs `client` was told of.
fn programs(client: &TestClient) -> Vec<String> {
    events(client, |event| match event {
        SessionEvent::Program(name) => Some(name.as_str().to_owned()),
        _ => None,
    })
}

/// What a new client of protocol 1.`minor` is told: the programs, and whether a process runs.
fn told_of_programs(rig: &mut Rig, minor: u16) -> (Vec<String>, bool) {
    let client = rig.connect(ProtocolVersion { minor, ..PROTOCOL_VERSION });
    let started = events(&client, |e| matches!(e, SessionEvent::Started { .. }).then_some(()));
    (programs(&client), !started.is_empty())
}

/// `FR-UI-010`: paths are quoted for the program that runs, whatever its profile is called or
/// starts by now. An older client is told no program, nor the process of a session that is over.
#[test]
fn a_session_keeps_the_program_it_started_with() {
    let (mut rig, mut client, session, _program) = running();
    let set = |rig: &mut Rig, command: &str| {
        let shells = &mut rig.daemon.config.settings.shells;
        shells.profiles = vec![ferrum_config::Profile::new("mine", command)];
        shells.default_profile = Some("mine".to_owned());
    };
    let (now, old) = (PROTOCOL_VERSION.minor, PROGRAM_MINOR - 1);
    set(&mut rig, "/opt/bin/fish");
    assert_eq!(told_of_programs(&mut rig, now), (vec!["echo".to_owned()], true));
    restart(&mut rig, &mut client, session);
    assert_eq!(programs(&client).last().map(String::as_str), Some("fish"), "who was there too");
    set(&mut rig, "zsh");
    assert_eq!(told_of_programs(&mut rig, now), (vec!["fish".to_owned()], true), "same name");
    assert_eq!(told_of_programs(&mut rig, old), (vec![], true));
    rig.daemon.end_pty(session);
    assert_eq!(told_of_programs(&mut rig, now), (vec!["fish".to_owned()], true), "over");
    assert_eq!(told_of_programs(&mut rig, old), (vec![], false), "over");
}

/// `docs/09` §2 names a session after its profile: the one of the program it runs, or ran, whatever
/// the settings say since.
#[test]
fn a_session_keeps_the_profile_it_started_with() {
    let (mut rig, mut client, session, _program) = running();
    let told = |rig: &mut Rig| profile_told(rig, session);
    let set = |rig: &mut Rig, name: &str| {
        let shells = &mut rig.daemon.config.settings.shells;
        shells.profiles = vec![ferrum_config::Profile::new(name, "echo")];
        shells.default_profile = Some(name.to_owned());
    };
    assert_eq!(told(&mut rig).as_deref(), Some("echo"), "the login shell");
    set(&mut rig, "mine");
    assert_eq!(told(&mut rig).as_deref(), Some("echo"), "another default for the next ones");
    restart(&mut rig, &mut client, session);
    assert_eq!(told(&mut rig).as_deref(), Some("mine"), "it runs the default of now");
    set(&mut rig, "other");
    assert_eq!(told(&mut rig).as_deref(), Some("mine"), "removed or renamed");
    rig.daemon.end_pty(session);
    rig.daemon.sessions.get_mut(&session).unwrap().status = SessionStatus::Exited { code: Some(0) };
    assert_eq!(told(&mut rig).as_deref(), Some("mine"), "it has exited");
    rig.daemon.config.settings.shells.default_profile = Some("gone".into());
    restart(&mut rig, &mut client, session);
    assert_eq!(told(&mut rig).as_deref(), Some("echo"), "without that profile: the login shell");
}
