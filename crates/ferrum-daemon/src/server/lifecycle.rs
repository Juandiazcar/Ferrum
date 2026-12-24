//! Session lifecycle (FR-SESS-006/008): start, respawn after a restart of the daemon, exit, close,
//! restart, and failure after an isolated panic.

use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use ferrum_project::{Project, ProjectId as ProjectKey, SessionEntry};
use ferrum_proto::{ProjectId, SessionEvent, SessionId, SessionStatus, Text};
use ferrum_pty::{PtyError, PtySize, shell_integration};
use ferrum_scrollback::Scrollback;
use ferrum_vt::{Size, Terminal};
use mio::Interest;

use super::lend::pty_size;
use super::{Daemon, EXITS, SESSION_BIT, TIMER, session_token};
use crate::encode::Term;
use crate::error::DaemonError;
use crate::os_source::{self, Slot};
use crate::session::pictures::Pictures;
use crate::session::sink::{PerClipboard, Sink};
use crate::session::spawn::{Launch, command_line, spawn_spec};
use crate::session::{Parts, Pty, Session, SessionKind, StartFailure, failed_status, guarded};
use crate::worker::Job;

/// What a session that failed outside its terminal reports (`SessionEvent::Failed`), also as the
/// reason why it did not start.
const FAILED_INSIDE: &str = "internal error";

/// Why a session whose output cannot be read did not start.
const NOT_CONNECTED: &str = "the terminal could not be read";

/// `error` in words for the user, with the system's own when it has any (no user data: see
/// [`PtyError`]).
fn reason_of(error: &PtyError) -> String {
    match error {
        PtyError::Io { source, .. } => format!("{error}: {source}"),
        _ => error.to_string(),
    }
}

/// Where and how a session's child starts.
pub(super) struct Start {
    pub(super) id: SessionId,
    pub(super) project: ProjectId,
    pub(super) kind: SessionKind,
    pub(super) profile: Option<String>,
    pub(super) cwd: PathBuf,
    /// The size of its terminal; a client that shows it asks for another.
    pub(super) size: Size,
}

impl Start {
    /// The start of every session `project` lists, each in its remembered directory or, when
    /// that is gone, its root (FR-SESS-008).
    pub(super) fn listed(project: &Project) -> Vec<Self> {
        let start = |entry: &SessionEntry| {
            let root = project.roots().get(usize::from(entry.root));
            let root = root.map_or_else(|| project.default_root(), PathBuf::as_path);
            let cwd = entry.cwd.clone().filter(|cwd| cwd.is_dir());
            Self {
                id: SessionId(entry.key.0),
                project: ProjectId(project.id().0),
                kind: SessionKind::Terminal,
                profile: entry.profile.clone(),
                cwd: cwd.unwrap_or_else(|| root.to_path_buf()),
                size: Size::default(),
            }
        };
        project.sessions().iter().map(start).collect()
    }
}

impl Daemon {
    /// Registers the exit watcher with the loop.
    pub(super) fn watch_exits(&mut self) -> Result<(), DaemonError> {
        let readiness = self.ports.exits.readiness();
        let waker = Arc::clone(&self.waker);
        let notify = Box::new(move || {
            let _woken = waker.wake(); // a lost wake-up is caught by the next event
        });
        let slot = Slot { token: EXITS, interest: Interest::READABLE };
        let installed = os_source::register(self.poll.registry(), readiness, slot, notify)
            .map_err(DaemonError::poll("register the exit watcher"))?;
        if let Some(notify) = installed {
            // Windows: every notification also means "look at the exit watcher".
            self.ports.exits.set_notify(notify);
            self.exits_ready = true;
        }
        Ok(())
    }

    /// Has the poller end its wait when the timer fires.
    pub(super) fn watch_timer(&self) -> Result<(), DaemonError> {
        os_source::register_timer(self.poll.registry(), &*self.ports.timer, TIMER)
            .map_err(DaemonError::poll("register the timer"))
    }

    /// Writes the shell integration scripts.
    pub(super) fn prepare_runtime(&self) {
        if let Err(error) =
            shell_integration::write_bootstrap_files(&self.config.shell_integration_dir())
        {
            tracing::warn!(%error, "the shell integration scripts could not be written");
        }
    }

    /// Respawns every session of every project (FR-SESS-008: the processes are new, the layout
    /// and the working directories are the remembered ones).
    pub(super) fn restore_sessions(&mut self) {
        let mut starts: Vec<Start> = self.projects.ordered().flat_map(Start::listed).collect();
        starts.retain(|start| usize::try_from(start.id.0).is_ok_and(|id| id < SESSION_BIT));
        for start in starts {
            self.next_session = self.next_session.max(start.id.0.saturating_add(1));
            let mut session = self.start_session(&start);
            session.announced = true; // no client is connected yet: the state lists it
            self.sessions.insert(start.id, session);
            self.replay_history(start.id);
        }
        self.drop_histories();
    }

    /// A session with a running child, or, when the spawn fails, an exited one.
    pub(super) fn start_session(&mut self, start: &Start) -> Session {
        let _span = tracing::info_span!("session_start", session = start.id.0).entered();
        let term = self.new_term(start.id, start.size);
        let (pty, mut failure) = match self.spawn_pty(start) {
            Ok(pty) => (Some(pty), None),
            Err(reason) => (None, Some(reason)),
        };
        let parts = Parts { id: start.id, project: start.project, kind: start.kind, term };
        let mut session = Session::new(parts, pty);
        let is_connected = |daemon: &mut Self, session: &mut Session| {
            guarded(|| daemon.connect_pty(session)).unwrap_or_default()
        };
        if session.pty.is_some() && !is_connected(self, &mut session) {
            self.release_pty(&mut session);
            session.pty = None;
            session.status = SessionStatus::Exited { code: None };
            failure = Some(NOT_CONNECTED.to_owned());
        }
        session.start_failure = failure.map(|reason| StartFailure {
            reason: Text::new(reason),
            command: Text::new(command_line(&self.config, start.profile.as_deref())),
            profile: start.profile.as_deref().map(Text::new),
        });
        session
    }

    fn new_term(&self, id: SessionId, size: Size) -> Box<Term> {
        let config = self.config.scrollback();
        let cap = self.config.spill_cap_bytes();
        let scrollback = match guarded(|| self.ports.spill.create(id.0, cap)).flatten() {
            Some(spill) => Scrollback::with_spill(config, spill),
            None => Scrollback::new(config),
        };
        let mut term = Box::new(Terminal::new(size, scrollback, Sink::default()));
        self.fit_images(&mut term);
        term
    }

    fn spawn_pty(&self, start: &Start) -> Result<Pty, String> {
        let one = NonZeroU16::MIN;
        let smallest = PtySize { cols: one, rows: one, cell: (0, 0) };
        let launch = Launch {
            session: start.id.0,
            project: ProjectKey(start.project.0).to_string(),
            profile: start.profile.as_deref(),
            cwd: start.cwd.clone(),
            size: pty_size(start.size, self.cell_size).unwrap_or(smallest),
        };
        let spec = spawn_spec(&self.config, &launch);
        let Some(spawned) = guarded(|| self.ports.pty.spawn(&spec)) else {
            return Err(FAILED_INSIDE.to_owned());
        };
        spawned.map(Pty::new).map_err(|error| {
            tracing::warn!(%error, "a session could not start");
            reason_of(&error)
        })
    }

    /// Registers the session's output, input room and exit with the loop; false when that fails.
    fn connect_pty(&mut self, session: &mut Session) -> bool {
        let Some(pty) = session.pty.as_mut() else { return false };
        let notified = Arc::clone(&session.notified);
        let waker = Arc::clone(&self.waker);
        let output = Box::new(move || {
            notified.output.store(true, Ordering::Release);
            let _woken = waker.wake(); // the flag stays set for the next turn
        });
        let slot = Slot { token: session_token(session.id), interest: Interest::READABLE };
        match os_source::register(self.poll.registry(), pty.reader.readiness(), slot, output) {
            Ok(Some(notify)) => pty.reader.set_notify(notify),
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, "a session's output could not be registered");
                return false;
            }
        }
        if let Some(input) = pty.input.as_mut() {
            // A descriptor writer shares the reader's registration (`watch_input`).
            let notified = Arc::clone(&session.notified);
            let waker = Arc::clone(&self.waker);
            input.set_notify(Box::new(move || {
                notified.input.store(true, Ordering::Release);
                let _woken = waker.wake();
            }));
        }
        let watched = pty
            .child
            .as_ref()
            .map(|child| self.ports.exits.watch(session.id.0, child.exit_source()));
        if let Some(Err(error)) = watched {
            // Without the watcher the exit is still seen when the session is closed.
            tracing::warn!(%error, "a session's exit cannot be watched");
        }
        true
    }

    /// Makes the loop wait for room in a session's PTY while input is waiting, and only then:
    /// a descriptor is registered for writability (`docs/11` §5: non-blocking writes on the
    /// loop); a notifying writer reports by itself.
    pub(super) fn watch_input(&mut self, id: SessionId) {
        let Some(pty) = self.sessions.get_mut(&id).and_then(|s| s.pty.as_mut()) else { return };
        let waiting = pty.input.as_ref().is_some_and(crate::session::writer::Input::is_waiting);
        if waiting == pty.watching_room {
            return;
        }
        pty.watching_room = waiting;
        let interest =
            if waiting { Interest::READABLE | Interest::WRITABLE } else { Interest::READABLE };
        let slot = Slot { token: session_token(id), interest };
        os_source::reregister(self.poll.registry(), pty.reader.readiness(), slot);
    }

    /// Ends a session's processes on the worker; the reader stays until its output ends.
    pub(super) fn release_pty(&mut self, session: &mut Session) {
        let Some(pty) = session.pty.as_mut() else { return };
        self.ports.exits.unwatch(session.id.0);
        pty.input = None;
        if let Some(child) = pty.child.take() {
            self.submit(Job::Close(child));
        }
    }

    /// Drops a session's PTY after its output ended.
    pub(super) fn drop_pty(&mut self, session: &mut Session) {
        if let Some(pty) = session.pty.as_ref() {
            os_source::deregister(self.poll.registry(), pty.reader.readiness());
        }
        self.release_pty(session);
        session.pty = None;
        session.readable = false;
        session.writable = false;
    }

    /// Children that exited: their status is read and announced, and their terminals closed.
    pub(super) fn handle_exits(&mut self) {
        if !std::mem::take(&mut self.exits_ready) {
            return;
        }
        let mut keys = Vec::new();
        if let Err(error) = self.ports.exits.take_exited(&mut keys) {
            tracing::error!(%error, "the exit watcher failed");
        }
        for key in keys {
            self.isolate(SessionId(key), |daemon| daemon.child_exited(SessionId(key)));
        }
    }

    fn child_exited(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let status =
            session.pty.as_mut().and_then(|pty| pty.child.as_mut()).map(|child| child.try_wait());
        match status {
            Some(Ok(Some(status))) => session.exited(status),
            Some(Err(error)) => {
                tracing::warn!(%error, "an exit status could not be read");
                session.status = SessionStatus::Exited { code: None };
            }
            // Not exited after all (or already closed): keep watching.
            _ => return,
        }
        let _span = tracing::info_span!("session_exit", session = id.0).entered();
        let event = match session.status {
            SessionStatus::Exited { code } => SessionEvent::Exited { code },
            _ => SessionEvent::Killed,
        };
        // The output written before the exit is still read: the reader ends after the close.
        let Some(mut session) = self.sessions.remove(&id) else { return };
        self.release_pty(&mut session);
        self.sessions.insert(id, session);
        self.publish(id, event);
    }

    /// Runs `work`, which is about session `id` only: a panic in it fails that session and the loop
    /// goes on (`NFR-REL-01`, `docs/02` §10).
    pub(super) fn isolate(&mut self, id: SessionId, work: impl FnOnce(&mut Self)) {
        if guarded(|| work(self)).is_none() {
            self.fail_session(id, FAILED_INSIDE);
        }
    }

    /// Fails a session after a panic in its terminal: its processes end, it keeps a blank screen
    /// and stays listed, with `error`, until closed or restarted (`docs/02` §10).
    pub(super) fn fail_session(&mut self, id: SessionId, error: &'static str) {
        let _span = tracing::error_span!("session_failed", session = id.0).entered();
        tracing::error!(error, "a session's terminal failed; the session is stopped");
        let Some(size) = self.sessions.get(&id).map(|session| session.size) else { return };
        let term = self.new_term(id, size);
        let Some(mut session) = self.sessions.remove(&id) else { return };
        self.drop_pty(&mut session);
        session.term = Some(term);
        session.pictures = Pictures::default();
        session.status = failed_status(error);
        (session.is_busy, session.pending_size) = (false, None);
        session.pending_reads = PerClipboard::default(); // its program ended
        session.pending_answers = PerClipboard::default();
        self.sessions.insert(id, session);
        self.renumbered(id);
        self.publish(id, SessionEvent::Failed { error: Text::new(error) });
        self.start_search(id); // it waited for the terminal that failed
    }
}
