//! What a panic costs (`NFR-REL-01`, `docs/02` §10): the session it happened in, never the daemon,
//! another session or a program without a session.
//!
//! - Work about one session runs in [`Daemon::isolate`]: a panic fails that session.
//! - The rest of a turn runs in [`Daemon::attempt`]: a panic ends that step, which runs again
//!   after [`RETRY`] at the latest. What is to be done stays marked until it is; the
//!   little a step takes in hand before that (a reply, the start of an imported session) calls no
//!   port outside a guard.
//! - A result of the worker about no session is used once: a panic over it loses it, and the log
//!   says so.
//! - A session stays in the map while its parts go ([`Daemon::end_pty`]), and each step of that is
//!   caught by itself: none that panics skips another one, ending the program least of all.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use ferrum_proto::{SessionEvent, SessionId, Text};
use ferrum_pty::{PtyChild, PtyReader};

use super::Daemon;
use crate::os_source;
use crate::session::pictures::Pictures;
use crate::session::sink::PerClipboard;
use crate::session::writer::Input;
use crate::session::{Pty, Session, failed_status, guarded};
use crate::worker::Job;

/// What a session that failed outside its terminal reports (`SessionEvent::Failed`), also as the
/// reason why it did not start.
pub(super) const FAILED_INSIDE: &str = "internal error";
/// Time until what panicked outside a session is tried again: a port that always panics costs one
/// wake-up a second, and one that did so once is not missed for long.
pub(super) const RETRY: Duration = Duration::from_secs(1);

impl Daemon {
    /// Runs `work`, which is about session `id` only: a panic in it fails that session.
    pub(super) fn isolate(&mut self, id: SessionId, work: impl FnOnce(&mut Self)) {
        if guarded(|| work(self)).is_none() {
            self.fail_session(id, FAILED_INSIDE);
        }
    }

    /// Isolates `work` for each session that `is_due` picks.
    pub(super) fn each_session(
        &mut self,
        mut is_due: impl FnMut(&mut Session) -> bool,
        work: impl Fn(&mut Self, SessionId),
    ) {
        let mut ids = std::mem::take(&mut self.scratch_ids);
        ids.clear();
        ids.extend(self.sessions.values_mut().filter_map(|s| is_due(s).then_some(s.id)));
        for &id in &ids {
            self.isolate(id, |daemon| work(daemon, id));
        }
        self.scratch_ids = ids;
    }

    /// Runs a step of the loop that is about no single session; `None` when it panicked.
    pub(super) fn attempt<R>(&mut self, step: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let done = guarded(|| step(self));
        if done.is_none() {
            tracing::error!("a step of the daemon's loop failed; it runs again within a second");
            self.must_retry = true;
        }
        done
    }

    /// Fails a session after a panic: its processes end, it keeps a blank screen and stays listed,
    /// with `error`, until closed or restarted.
    pub(super) fn fail_session(&mut self, id: SessionId, error: &'static str) {
        let _span = tracing::error_span!("session_failed", session = id.0).entered();
        tracing::error!(error, "a session's terminal failed; the session is stopped");
        let Some(size) = self.sessions.get(&id).map(|session| session.size) else { return };
        self.end_pty(id); // what panicked in it is logged, and the session fails anyway
        let term = self.new_term(id, size);
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let old = session.term.replace(term);
        // A terminal that is lent stops, and is not this session's any more (`is_on_loan`).
        session.reflow_cancel.store(true, Ordering::Release);
        session.reflow_cancel = Arc::default();
        session.reflow_resume = None;
        session.sealed_waiting = Vec::new();
        session.pictures = Pictures::default();
        session.status = failed_status(error);
        session.stop_work();
        session.pending_size = None;
        session.pending_reads = PerClipboard::default(); // its program ended
        session.pending_answers = PerClipboard::default();
        let _dropped = guarded(|| drop(old)); // its spill store
        self.renumbered(id);
        self.publish(id, SessionEvent::Failed { error: Text::new(error) });
        self.start_search(id); // it waited for the terminal that failed
    }

    /// The output of session `id` ended: nothing more is read or written. Its child stays, and
    /// stays watched: on macOS the output ends a moment before the exit is told, and only
    /// `child_exited` tells the clients. What cannot be cleaned up fails the session.
    pub(super) fn end_output(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        (session.readable, session.writable) = (false, false);
        let Some(pty) = session.pty.as_mut() else { return };
        pty.watching_room = false;
        let is_done = if pty.child.is_some() {
            let (reader, input) = (pty.reader.take(), pty.input.take());
            let is_closed = self.end_reader(reader);
            guarded(|| drop(input)).is_some() && is_closed
        } else {
            self.end_pty(id) // its exit was told before
        };
        if !is_done {
            self.fail_session(id, FAILED_INSIDE);
        }
    }

    /// Takes `reader` out of the poller and drops it; false when a step of that panicked.
    fn end_reader(&self, reader: Option<Box<dyn PtyReader>>) -> bool {
        let Some(reader) = reader else { return true };
        let registry = self.poll.registry();
        let out = guarded(|| os_source::deregister(registry, reader.readiness())).is_some();
        guarded(|| drop(reader)).is_some() && out
    }

    /// Takes the PTY out of session `id` and ends it; false when a step of that panicked.
    pub(super) fn end_pty(&mut self, id: SessionId) -> bool {
        let Some(session) = self.sessions.get_mut(&id) else { return true };
        (session.readable, session.writable) = (false, false);
        let Some(pty) = session.pty.take() else { return true };
        self.end(id, pty)
    }

    /// Ends `pty`, of session `id`: its program, its registrations and its handles.
    pub(super) fn end(&mut self, id: SessionId, pty: Pty) -> bool {
        let Pty { reader, resize, child, input, .. } = pty;
        let steps = [
            self.release(id, input, child),
            self.end_reader(reader),
            guarded(|| drop(resize)).is_some(),
        ];
        steps.into_iter().all(|is_done| is_done)
    }

    /// Ends the program of session `id` on the worker and its input at once; false when a step
    /// panicked. The exit is unwatched first: a closed child's process id may be used again.
    pub(super) fn release(
        &mut self,
        id: SessionId,
        input: Option<Input>,
        child: Option<Box<dyn PtyChild>>,
    ) -> bool {
        self.exiting.retain(|exiting| exiting.id != id);
        let is_unwatched = guarded(|| self.ports.exits.unwatch(id.0)).is_some();
        if let Some(child) = child {
            self.submit(Job::Close(child));
        }
        guarded(|| drop(input)).is_some() && is_unwatched
    }
}
