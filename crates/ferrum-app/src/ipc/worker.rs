//! The IPC thread's loop: connecting with backoff, serving a connection (reads, the main
//! thread's frames and chores) and the waits between connections.

use std::io;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use ferrum_platform::ipc::Until;
use ferrum_project::{GitError, Head, read_head};
use ferrum_proto::{DaemonMessage, Refusal, RefusalReason};
use ferrum_render::font::SystemFonts;

use super::pacing::{Backoff, Meter};
use super::{
    Connector, Events, KEEP_OUTBOX, Link, Picker, Requests, SHORT_ID, Visibility, Wire, lock, wire,
};
use crate::app::UserEvent;
use crate::pick::Task;
use crate::script::Recorder;

/// How a connection ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// After `Welcome`: the next attempt starts from the first backoff step.
    Welcomed,
    /// Before `Welcome`: the backoff keeps growing.
    Dropped,
    /// Refused for its protocol version: wait for the user to restart the daemon.
    Refused,
}

/// How the connection ends if it ends after `message`.
fn outcome_after(message: &DaemonMessage, before: Outcome) -> Outcome {
    match message {
        DaemonMessage::Welcome { .. } => Outcome::Welcomed,
        // Only another protocol version waits for the user (`docs/02` §4); a refused nonce is
        // read again after a backoff (`docs/02` §10).
        DaemonMessage::Refused(Refusal { reason: RefusalReason::VersionMismatch, .. }) => {
            Outcome::Refused
        }
        DaemonMessage::Refused(_) => Outcome::Dropped,
        _ => before,
    }
}

/// The thread's own state.
pub(super) struct Worker<E> {
    connector: Box<dyn Connector>,
    picker: Box<dyn Picker>,
    desk: super::desk::Desk,
    requests: Arc<Requests>,
    events: E,
    meter: Meter,
    backoff: Backoff,
    daemon_pid: Option<u32>,
    recorder: Recorder,
    /// The frames being written (the outbox's buffer, swapped).
    sending: Vec<u8>,
}

impl<E: Events> Worker<E> {
    pub(super) fn new(
        (connector, picker, clipboard): super::Services,
        requests: Arc<Requests>,
        events: E,
    ) -> Self {
        let (meter, backoff, recorder) = (Meter::default(), Backoff::new(), Recorder::default());
        let (daemon_pid, sending) = (None, Vec::new());
        let desk = super::desk::Desk::new(clipboard);
        Self {
            connector,
            picker,
            desk,
            requests,
            events,
            meter,
            backoff,
            daemon_pid,
            recorder,
            sending,
        }
    }

    fn stopping(&self) -> bool {
        self.requests.stop.load(Ordering::Acquire)
    }

    pub(super) fn run(mut self) {
        while !self.stopping() {
            let outcome = match self.handshake() {
                Ok(wire) => self.serve(&wire),
                Err(error) => {
                    tracing::debug!(kind = ?error.kind(), "the daemon is not reachable yet");
                    self.connector.start_daemon();
                    Outcome::Dropped
                }
            };
            if outcome == Outcome::Refused {
                self.pause(None);
                self.backoff.reset();
                continue;
            }
            if outcome == Outcome::Welcomed {
                self.backoff.reset();
            }
            let next = Instant::now() + self.backoff.step();
            self.pause(Some(next));
        }
        self.script_chores(); // the files of a script that ended with `quit`
        self.desk_chores();
        while self.desk.owes_settings() {
            std::thread::sleep(super::pacing::RETRY_FIRST); // no connection to serve any more
            self.desk_chores();
        }
        // Asked for as the windows closed, and perhaps not seen yet by the loop.
        let picks = std::mem::take(&mut *lock(&self.requests.pick));
        for (token, task) in picks {
            if matches!(task, Task::Discard { .. }) {
                let _exiting = self.picker.start(token, &task);
            }
        }
        self.picker.leave();
    }

    /// Runs the chores and serves the clipboard until `until` (the next connection attempt), or
    /// without it until the user restarts the daemon; returns at once when stopping.
    fn pause(&mut self, until: Option<Instant>) {
        loop {
            self.chores();
            if self.stopping() {
                return;
            }
            match until {
                Some(at) if at <= Instant::now() => return,
                None if self.requests.reconnect.swap(false, Ordering::AcqRel) => return,
                _ => {}
            }
            let mut wait = self.until();
            wait.deadline = wait.deadline.into_iter().chain(until).min();
            if let Err(error) = ferrum_platform::ipc::wait(&self.requests.waker, wait) {
                tracing::error!(kind = ?error.kind(), "the IPC thread could not wait");
                std::thread::sleep(super::pacing::RETRY_FIRST); // not a busy loop
            }
        }
    }

    /// What ends a wait besides the daemon and the main thread: the helpers and
    /// the clipboard, both served by [`Self::chores`].
    fn until(&self) -> Until<'_> {
        let clipboard = &self.desk.clipboard;
        let [helper, updater] = self.picker.watches();
        let watches = [helper, updater, clipboard.watch()];
        Until { watches, deadline: self.desk.deadline() }
    }

    /// Connects and sends `Hello` (`docs/05` §8: a span around the IPC handshake).
    fn handshake(&mut self) -> io::Result<Arc<dyn Wire>> {
        let _span = tracing::info_span!("ipc_handshake").entered();
        let (wire, nonce) = self.connector.connect()?;
        wire.write_all(&super::hello_frame(nonce)?)?;
        Ok(wire)
    }

    /// Announces the connection, then serves it until it ends.
    fn serve(&mut self, wire: &Arc<dyn Wire>) -> Outcome {
        let link = self.renew_link();
        *lock(&self.requests.wire) = Some(Arc::clone(wire));
        self.daemon_pid = Some(wire.daemon_pid());
        // Before any read: the main thread knows the daemon before its first message.
        let connected = UserEvent::Connected { daemon_pid: wire.daemon_pid(), link };
        let outcome =
            if self.events.send(connected) { self.read(wire.as_ref()) } else { Outcome::Dropped };
        *lock(&self.requests.wire) = None;
        // A picker or an export has no use now: it ends, reaped (`Failed`). The others go on, and
        // the waits between connections watch it.
        if !self.picker.outlives_connection() {
            let aborted = self.picker.abort();
            self.report_pick(aborted);
        }
        self.renew_link();
        self.daemon_pid = None;
        let _gone = self.events.send(UserEvent::Disconnected); // exiting: nothing to tell
        outcome
    }

    /// A new connection: the frames queued for the previous one are dropped.
    fn renew_link(&self) -> Link {
        let mut outbox = lock(&self.requests.outbox);
        outbox.link = outbox.link.wrapping_add(1);
        outbox.has_lost |= !outbox.frames.is_empty();
        outbox.frames.clear();
        Link(outbox.link)
    }

    fn read(&mut self, wire: &dyn Wire) -> Outcome {
        let mut reader = wire::FrameReader::default();
        let mut outcome = Outcome::Dropped;
        while !self.stopping() {
            if let Err(error) = self.service(wire) {
                tracing::debug!(kind = ?error.kind(), "writing to the daemon failed");
                break;
            }
            let Ok(messages) = reader.read(wire, self.until()) else { break };
            for message in messages {
                outcome = outcome_after(&message, outcome);
                if !self.events.send(UserEvent::Daemon(Box::new(message))) {
                    return outcome; // the event loop is gone: the UI is exiting
                }
            }
        }
        if self.stopping()
            && let Err(error) = self.write_queued(wire)
        {
            tracing::debug!(kind = ?error.kind(), "the last frames could not be written");
        }
        outcome
    }

    /// The main thread's requests, in an order that keeps a script's files ahead of the frames
    /// queued after them: the frames queued so far are taken, the script's chores run, the
    /// frames are written, then the other chores run (a font scan never delays a keystroke).
    ///
    /// # Errors
    /// The write's error.
    fn service(&mut self, wire: &dyn Wire) -> io::Result<()> {
        self.write_queued(wire)?;
        self.chores();
        Ok(())
    }

    fn write_queued(&mut self, wire: &dyn Wire) -> io::Result<()> {
        std::mem::swap(&mut lock(&self.requests.outbox).frames, &mut self.sending);
        self.script_chores();
        let written = if self.sending.is_empty() { Ok(()) } else { wire.write_all(&self.sending) };
        self.sending.clear();
        self.sending.shrink_to(KEEP_OUTBOX);
        if written.is_err() {
            lock(&self.requests.outbox).has_lost = true;
        }
        written
    }

    fn chores(&mut self) {
        self.script_chores();
        if self.requests.scan_fonts.swap(false, Ordering::AcqRel) {
            let _gone = self.events.send(UserEvent::Fonts(Box::new(SystemFonts::scan())));
        }
        let dirs = std::mem::take(&mut *lock(&self.requests.branch));
        for dir in dirs {
            let branch = branch_of(&dir);
            let _gone = self.events.send(UserEvent::Branch { dir, branch });
        }
        self.project_chores();
        self.desk_chores();
        self.sample_memory();
    }

    /// WP-11: the clipboard, clip and launch chores, in the order asked; then the clipboard is
    /// served (it is before every wait, `ferrum_platform::clipboard::Clipboard::advance`).
    fn desk_chores(&mut self) {
        let chores = std::mem::take(&mut *lock(&self.requests.desk));
        for chore in chores {
            for event in self.desk.run(chore) {
                let _gone = self.events.send(event);
            }
        }
        for event in self.desk.advance() {
            let _gone = self.events.send(event); // exiting: no one waits
        }
    }

    /// WP-09, WP-14: the helpers asked for start while connected (the read watches the one
    /// running); between connections a pick is answered `Failed` at once and the dialog says to
    /// type the path (ADR 0025 decision 3); only what a transfer left is removed, and a check for
    /// updates, which needs no daemon, starts. What a
    /// running helper wrote is taken whenever the thread is awake. Then the paths asked about
    /// are checked and the branches asked for read.
    fn project_chores(&mut self) {
        let connected = lock(&self.requests.wire).is_some();
        let picks = std::mem::take(&mut *lock(&self.requests.pick));
        for (token, task) in picks {
            let needs_daemon = !matches!(task, Task::Update(_) | Task::Discard { .. });
            let answers = if connected || !needs_daemon {
                self.picker.start(token, &task)
            } else {
                vec![(token, crate::pick::Picked::Failed)]
            };
            for answer in answers {
                self.report_pick(Some(answer));
            }
        }
        let answered = self.picker.collect();
        self.report_pick(answered);
        let paths = std::mem::take(&mut *lock(&self.requests.inspect));
        if !paths.is_empty() {
            let _gone = self.events.send(UserEvent::Inspected(super::chores::inspect(&paths)));
        }
        let dirs = std::mem::take(&mut *lock(&self.requests.branches));
        if !dirs.is_empty() {
            let _gone = self.events.send(UserEvent::Branches(super::chores::branches(&dirs)));
        }
    }

    /// Tells the main thread a picker's answer.
    fn report_pick(&self, answer: Option<(u64, crate::pick::Picked)>) {
        if let Some((token, picked)) = answer {
            let _gone = self.events.send(UserEvent::Picked { token, picked }); // exiting
        }
    }

    fn script_chores(&mut self) {
        loop {
            let Some(chore) = lock(&self.requests.script).pop_front() else { return };
            if let Some(stage) = self.recorder.run(chore) {
                let _gone = self.events.send(UserEvent::Sampled(stage)); // exiting: no one waits
            }
        }
    }

    fn sample_memory(&mut self) {
        let Some(pid) = self.daemon_pid.filter(|_| self.requests.meter.load(Ordering::Acquire))
        else {
            return;
        };
        let visibility = if self.requests.visible.load(Ordering::Acquire) {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if !self.meter.due(Instant::now(), visibility) {
            return;
        }
        let own = ferrum_platform::memory::process_memory(std::process::id());
        match own
            .and_then(|own| Ok(own.saturating_add(ferrum_platform::memory::process_memory(pid)?)))
        {
            Ok(bytes) => {
                let _gone = self.events.send(UserEvent::Memory(bytes));
            }
            Err(error) => tracing::debug!(kind = ?error.kind(), "memory could not be read"),
        }
    }
}

/// The git branch of `dir` (`FR-PROJ-004`): the branch or ref name, or a short commit id.
pub(super) fn branch_of(dir: &std::path::Path) -> Option<String> {
    match read_head(dir) {
        Ok(Some(head)) => match head.head {
            Head::Branch(name) | Head::OtherRef(name) => Some(name),
            Head::Detached(id) => Some(id.chars().take(SHORT_ID).collect()),
            _ => None,
        },
        Ok(None) => None,
        Err(GitError::Io { source, .. }) => {
            tracing::debug!(kind = ?source.kind(), "the git HEAD could not be read");
            None
        }
        Err(_) => {
            tracing::debug!("the git HEAD is not usable");
            None
        }
    }
}
