//! The IPC thread's loop: connecting with backoff, serving a connection (reads, the main
//! thread's frames and chores) and the waits between connections.

use std::io;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use ferrum_project::{GitError, Head, read_head};
use ferrum_proto::{
    ClientKind, ClientMessage, DaemonMessage, Hello, Nonce, PROTOCOL_VERSION, Refusal,
    RefusalReason,
};
use ferrum_render::font::SystemFonts;

use super::pacing::{Backoff, Meter};
use super::{
    Connector, Events, KEEP_OUTBOX, Link, MeterSetting, Requests, SHORT_ID, Visibility, Wire, lock,
    wire,
};
use crate::app::UserEvent;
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
        // Only another protocol version waits for the user (`docs/02` §4); a refused nonce (the
        // daemon restarted after it was read) is read again after a backoff (`docs/02` §10).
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
    meter_setting: MeterSetting,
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
        connector: Box<dyn Connector>,
        meter_setting: MeterSetting,
        requests: Arc<Requests>,
        events: E,
    ) -> Self {
        let (meter, backoff, recorder) = (Meter::default(), Backoff::new(), Recorder::default());
        let (daemon_pid, sending) = (None, Vec::new());
        Self {
            connector,
            meter_setting,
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
    }

    /// Runs the chores until `until` (the next connection attempt), or without it until the user
    /// restarts the daemon; returns at once when stopping.
    fn pause(&mut self, until: Option<Instant>) {
        loop {
            self.chores();
            if self.stopping() {
                return;
            }
            match until {
                Some(at) => {
                    let left = at.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return;
                    }
                    std::thread::park_timeout(left);
                }
                None if self.requests.reconnect.swap(false, Ordering::AcqRel) => return,
                None => std::thread::park(),
            }
        }
    }

    /// Connects and sends `Hello` (`docs/05` §8: a span around the IPC handshake).
    fn handshake(&mut self) -> io::Result<Arc<dyn Wire>> {
        let _span = tracing::info_span!("ipc_handshake").entered();
        let (wire, nonce) = self.connector.connect()?;
        let hello = Hello {
            protocol_version: PROTOCOL_VERSION,
            client_kind: ClientKind::Ui,
            nonce: Nonce(nonce),
        };
        let mut frame = Vec::new();
        ferrum_proto::encode_frame(&ClientMessage::Hello(hello), &mut frame)
            .map_err(io::Error::other)?;
        wire.write_all(&frame)?;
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
        self.renew_link();
        self.daemon_pid = None;
        let _gone = self.events.send(UserEvent::Disconnected); // exiting: nothing to tell
        outcome
    }

    /// A new connection: the frames queued for the previous one are dropped.
    fn renew_link(&self) -> Link {
        let mut outbox = lock(&self.requests.outbox);
        outbox.link = outbox.link.wrapping_add(1);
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
            let Ok(messages) = reader.read(wire) else { break };
            for message in messages {
                outcome = outcome_after(&message, outcome);
                if !self.events.send(UserEvent::Daemon(Box::new(message))) {
                    return outcome; // the event loop is gone: the UI is exiting
                }
            }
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
        std::mem::swap(&mut lock(&self.requests.outbox).frames, &mut self.sending);
        self.script_chores();
        let written = if self.sending.is_empty() { Ok(()) } else { wire.write_all(&self.sending) };
        self.sending.clear();
        self.sending.shrink_to(KEEP_OUTBOX);
        written?;
        self.chores();
        Ok(())
    }

    fn chores(&mut self) {
        self.script_chores();
        if self.requests.scan_fonts.swap(false, Ordering::AcqRel) {
            let _gone = self.events.send(UserEvent::Fonts(Box::new(SystemFonts::scan())));
        }
        let dir = lock(&self.requests.branch).take();
        if let Some(dir) = dir {
            let branch = branch_of(&dir);
            let _gone = self.events.send(UserEvent::Branch { dir, branch });
        }
        self.sample_memory();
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
        let Some(pid) = self.daemon_pid.filter(|_| self.meter_setting == MeterSetting::On) else {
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
fn branch_of(dir: &std::path::Path) -> Option<String> {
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
