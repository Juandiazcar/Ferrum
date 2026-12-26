//! Session lifecycle (FR-SESS-006/008): start, respawn after a restart of the daemon, and exit.
//! What ends one is in `isolation`.

use std::num::NonZeroU16;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use ferrum_project::{Project, ProjectId as ProjectKey, SessionEntry};
use ferrum_proto::{ProjectId, SessionEvent, SessionId, SessionStatus, Text};
use ferrum_pty::{ExitSource, PtyError, PtySize, shell_integration};
use ferrum_scrollback::Scrollback;
use ferrum_vt::{Size, Terminal};
use mio::Interest;

use super::isolation::{FAILED_INSIDE, RETRY};
use super::lend::pty_size;
use super::{Daemon, EXIT_RETRY, EXITS, SESSION_BIT, TIMER, session_token};
use crate::encode::Term;
use crate::error::DaemonError;
use crate::os_source::{self, Slot};
use crate::session::sink::Sink;
use crate::session::spawn::{Launch, command_line, profile_name, program_name, spawn_spec};
use crate::session::{Parts, Pty, Session, SessionKind, StartFailure, guarded};

/// Why a session whose terminal or exit cannot be watched did not start.
pub(super) const NOT_CONNECTED: &str = "the terminal could not be read";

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

/// A session whose child is exiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Exiting {
    pub(super) id: SessionId,
    /// When the watcher told of it.
    told_at: Instant,
}

/// Why a child is asked for its exit status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// The watcher told of its exit, at this time.
    Told(Instant),
    /// Every one is, as the watcher failed.
    All,
}

impl Daemon {
    /// Registers the exit watcher with the loop.
    pub(super) fn watch_exits(&mut self) -> Result<(), DaemonError> {
        let readiness = self.ports.exits.readiness();
        let (waker, told) = (Arc::clone(&self.waker), Arc::clone(&self.exits_told));
        let notify = Box::new(move || {
            told.store(true, Ordering::Release); // the waker's event does not say who woke it
            let _woken = waker.wake(); // a lost wake-up is caught by the next event
        });
        let slot = Slot { token: EXITS, interest: Interest::READABLE };
        let installed = os_source::register(self.poll.registry(), readiness, slot, notify)
            .map_err(DaemonError::poll("register the exit watcher"))?;
        if let Some(notify) = installed {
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
        let profile = Text::new(profile_name(&self.config, start.profile.as_deref()));
        let program = Text::new(program_name(&self.config, start.profile.as_deref()));
        let (id, project, kind) = (start.id, start.project, start.kind);
        let parts = Parts { id, project, kind, profile, program, term };
        let mut session = Session::new(parts, pty);
        let is_connected = guarded(|| self.connect_pty(&mut session)).unwrap_or_default();
        if !is_connected && let Some(pty) = session.pty.take() {
            self.end(start.id, pty);
            session.status = SessionStatus::Exited { code: None };
            failure = Some(NOT_CONNECTED.to_owned());
        }
        session.start_failure = failure.map(|reason| StartFailure {
            reason: Text::new(reason),
            command: Text::new(command_line(&self.config, start.profile.as_deref())),
        });
        session
    }

    pub(super) fn new_term(&self, id: SessionId, size: Size) -> Box<Term> {
        let config = self.config.scrollback();
        let cap = self.config.spill_cap_bytes();
        let with_spill = || {
            self.ports.spill.create(id.0, cap).map(|spill| Scrollback::with_spill(config, spill))
        };
        let scrollback = guarded(with_spill).flatten();
        let scrollback = scrollback.unwrap_or_else(|| Scrollback::new(config));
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
        let Some(spawned) = guarded(|| self.ports.pty.spawn(&spec).map(Pty::new)) else {
            return Err(FAILED_INSIDE.to_owned());
        };
        spawned.map_err(|error| {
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
        let Some(reader) = pty.reader.as_mut() else { return false };
        match os_source::register(self.poll.registry(), reader.readiness(), slot, output) {
            Ok(Some(notify)) => reader.set_notify(notify),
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
        let source = pty.child.as_ref().map(|child| child.exit_source());
        let Some(source) = source else { return true };
        // `Polling`: the echo PTY of the tests, which has no process that could exit.
        if let Err(error) = self.ports.exits.watch(session.id.0, source)
            && source != ExitSource::Polling
        {
            // Its end could never be told: it does not start.
            tracing::error!(%error, "a session's exit cannot be watched");
            return false;
        }
        self.exits_ready = true; // it may have exited before it was watched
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
        let Some(reader) = pty.reader.as_ref() else { return };
        let slot = Slot { token: session_token(id), interest };
        os_source::reregister(self.poll.registry(), reader.readiness(), slot);
    }

    /// Children that exited: their status is read and announced, and their terminals closed.
    pub(super) fn handle_exits(&mut self) {
        let must_ask_all = self.ask_all_at.is_some_and(|at| at <= self.ports.clock.now());
        let is_told = self.exits_told.swap(false, Ordering::AcqRel);
        let is_ready = std::mem::take(&mut self.exits_ready) || is_told;
        if !is_ready && self.exiting.is_empty() && !must_ask_all {
            return;
        }
        let mut keys = Vec::new();
        let (mut is_known, now) = (true, self.ports.clock.now());
        loop {
            let told = keys.len();
            let taken = guarded(|| self.ports.exits.take_exited(&mut keys));
            if !matches!(taken, Some(Ok(()))) {
                tracing::error!(?taken, "the exit watcher failed");
                is_known = false;
                break;
            }
            if keys.len() == told {
                break; // a call may leave some for the next one, and the poller tells only once
            }
        }
        let retried = std::mem::take(&mut self.exiting);
        let told = keys.into_iter().map(|key| Exiting { id: SessionId(key), told_at: now });
        for Exiting { id, told_at } in told.chain(retried) {
            self.isolate(id, |daemon| daemon.child_exited(id, Asked::Told(told_at)));
        }
        if must_ask_all || !is_known {
            // What a watcher that failed took out is not known: every child is asked, and again
            // later, since the status of one that has just exited may not be there yet.
            self.ask_all_at = (!is_known).then(|| now + RETRY);
            let all = |daemon: &mut Self, id| daemon.child_exited(id, Asked::All);
            self.each_session(|session| session.pty.is_some(), all);
        }
    }

    /// When the children that are exiting are asked for their status again.
    pub(super) fn exit_retry(&self) -> Option<Instant> {
        let last_told = self.exiting.iter().map(|exiting| exiting.told_at).max()?;
        let now = self.ports.clock.now();
        Some(now + now.saturating_duration_since(last_told).clamp(EXIT_RETRY, RETRY))
    }

    fn child_exited(&mut self, id: SessionId, asked: Asked) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let status =
            session.pty.as_mut().and_then(|pty| pty.child.as_mut()).map(|child| child.try_wait());
        match status {
            Some(Ok(Some(status))) => session.exited(status),
            Some(Err(error)) => {
                tracing::warn!(%error, "an exit status could not be read");
                session.stop_work();
                session.status = SessionStatus::Exited { code: None };
            }
            // It is exiting, and no longer watched: its status is asked for again.
            Some(Ok(None)) => {
                if let Asked::Told(told_at) = asked {
                    self.exiting.push(Exiting { id, told_at });
                }
                return;
            }
            None => return, // it was closed meanwhile
        }
        let _span = tracing::info_span!("session_exit", session = id.0).entered();
        let event = match session.status {
            SessionStatus::Exited { code } => SessionEvent::Exited { code },
            _ => SessionEvent::Killed,
        };
        // The output written before the exit is still read: the reader ends after the close.
        let Some(pty) = session.pty.as_mut() else { return };
        let has_output = pty.reader.is_some();
        let (input, child) = (pty.input.take(), pty.child.take());
        let is_released = self.release(id, input, child);
        if !is_released || (!has_output && !self.end_pty(id)) {
            return self.fail_session(id, FAILED_INSIDE);
        }
        self.publish(id, event);
    }
}
