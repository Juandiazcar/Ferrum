//! Resizes (reflow, FR-TERM-010) and what the worker gives back. A large history is reflowed on
//! the worker (`docs/02` §3.2: large reflows run on a worker, with a time budget and yield)
//! while the UI keeps painting the other sessions, a small one inline. The worker gives the
//! terminal back after [`REFLOW_BUDGET`]; the session's output waiting meanwhile is read, then
//! the reflow resumes with twice the budget, so it always ends. Only the latest pending size is
//! kept, and a newer size stops a running reflow at its next chunk boundary (`docs/05` §5), so a
//! burst of resizes costs about one reflow; the rows not reached keep their width until the next.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ferrum_proto::SessionId;
use ferrum_pty::{PtySize, ResizeOutput};
use ferrum_scrollback::SealedBlob;
use ferrum_vt::{Reflowed, Size};

use super::Daemon;
use crate::encode::Term;
use crate::session::{Session, guarded};
use crate::worker::{Done, Job, REFLOW_BUDGET, ReflowJob, ReflowTarget};

/// History lines above which a reflow goes to the worker: below this a reflow takes well under a
/// frame interval (10 000 lines take at most 40 ms, `docs/03` §4, so 1 000 lines take ~4 ms).
const INLINE_REFLOW_LINES: usize = 1_000;
/// What a failed reflow or install reports (`SessionEvent::Failed`).
const FAILED_IN_REFLOW: &str = "internal error while reflowing the terminal";
/// What a terminal that could not be handed to a restarted program reports.
pub(super) const FAILED_IN_RESTART: &str = "internal error while restarting";
/// What a failed install of a compressed history chunk reports.
const FAILED_IN_INSTALL: &str = "internal error while storing history";

/// Whether what the worker did takes large buffers: not its housekeeping.
fn is_large(done: &Done) -> bool {
    let is_small = matches!(
        done,
        Done::Swept(_) | Done::Settings(_) | Done::Announced(_) | Done::Replied { .. }
    );
    !is_small
}

impl Daemon {
    /// Applies the pending size of every session whose terminal is here.
    pub(super) fn dispatch_resizes(&mut self) {
        // A yielded reflow resumes once the frame showing the output read meanwhile went out.
        let is_waiting = |s: &mut Session| {
            let resume = s.reflow_resume.is_some() && s.frame_due.is_none();
            s.term.is_some() && (s.pending_size.is_some() || resume)
        };
        self.each_session(is_waiting, Self::dispatch_resize);
    }

    fn dispatch_resize(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(size) = session.pending_size.take() else {
            return self.resume_reflow(id);
        };
        session.reflow_resume = None; // a new size rewraps everything
        let Some(mut term) = session.term.take() else { return };
        let _span = tracing::debug_span!("resize", session = id.0).entered();
        if resize_pty(session.pty.as_ref(), pty_size(size, self.cell_size))
            == ResizeOutput::VisibleRows
            && guarded(|| term.expect_repaint()).is_none()
        {
            session.term = Some(term);
            return self.fail_session(id, FAILED_IN_REFLOW);
        }
        if term.scrollback().len() > INLINE_REFLOW_LINES {
            return self.lend_reflow(id, term, (ReflowTarget::Resize(size), REFLOW_BUDGET));
        }
        let applied = guarded(|| term.resize(size));
        session.term = Some(term);
        self.release.work_ended();
        match applied {
            Some(Err(error)) => tracing::warn!(%error, "part of a session's history was lost"),
            Some(Ok(_)) => {}
            None => return self.fail_session(id, FAILED_IN_REFLOW),
        }
        self.renumbered(id);
        self.resized(id);
    }

    /// Continues a reflow that yielded, with its doubled budget.
    fn resume_reflow(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let (Some(budget), Some(term)) = (session.reflow_resume.take(), session.term.take()) else {
            return;
        };
        self.lend_reflow(id, term, (ReflowTarget::Resume, budget));
    }

    /// Lends the terminal of session `id` to the worker for a reflow.
    fn lend_reflow(
        &mut self,
        id: SessionId,
        term: Box<Term>,
        (target, budget): (ReflowTarget, Duration),
    ) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        session.reflow_cancel = Arc::clone(&cancel);
        session.reflow_budget = budget;
        self.submit(Job::Reflow(Box::new(ReflowJob { session: id, term, target, cancel, budget })));
    }

    /// Every view of a resized session gets a fresh snapshot at the size applied.
    fn resized(&mut self, id: SessionId) {
        self.owe_snapshots(id);
        self.schedule_frame(id);
    }

    /// The next frame of session `id` is a snapshot, which tells its size, for every view.
    fn owe_snapshots(&mut self, id: SessionId) {
        for client in self.clients.values_mut() {
            if let Some(view) = client.views.get_mut(&id) {
                view.snapshot.get_or_insert(0);
            }
        }
    }

    /// Acts on everything the worker finished.
    pub(super) fn drain_worker(&mut self) {
        while let Ok(done) = self.worker.done.try_recv() {
            if is_large(&done) {
                self.release.work_ended();
            }
            match session_of(&done) {
                Some(session) => self.isolate(session, |daemon| daemon.finished(done)),
                None if guarded(|| self.finished(done)).is_none() => {
                    tracing::error!("a result of the worker could not be used; it is lost");
                }
                None => {}
            }
        }
    }

    fn finished(&mut self, done: Done) {
        match done {
            Done::Sealed { session, blob } => self.sealed(session, blob),
            Done::Returned { session, loan, term, reflowed } => {
                self.transfer.replayed(session);
                if self.is_on_loan(session, &loan) {
                    self.returned(session, term, reflowed);
                } else {
                    let _dropped = guarded(|| drop(term)); // its session failed or closed
                }
            }
            Done::Searched { session, asker, found, cancel } => {
                self.searched(session, asker, found, &cancel);
            }
            Done::Prompts { client, session, ask, stamp, list } => {
                self.prompts_listed((client, session), ask, (stamp, list));
            }
            Done::Copied { client, request, copied } => self.copied(client, request, copied),
            Done::Walked { client, session, line, cancel } => {
                self.walked((client, session), line, &cancel);
            }
            Done::Decoded { session, result, cancel } => self.decoded(session, result, &cancel),
            Done::Swept(next) => self.swept(next),
            Done::Settings(settings) => self.settings_read(settings),
            Done::Staged(staged) => self.staged(staged),
            Done::Dumped(dumped) => self.dumped(dumped),
            Done::Importing(import) => self.importing(import),
            Done::Imported(imported) => self.imported(imported.map(|imported| *imported)),
            Done::Replaying(replay) => self.replaying(replay),
            Done::Announced(message) => self.announced(*message),
            Done::Replied { client, message } => {
                // At once, after the session events before it: a project event that the worker
                // finished later in this turn is broadcast at once too.
                self.deliver_events();
                self.replies.push((client, *message));
                self.deliver_replies();
            }
        }
    }

    /// Whether session `id` still waits for the terminal it lent as `loan`: one that failed got
    /// another terminal, which the old one must not replace, not even after a restart.
    pub(super) fn is_on_loan(&self, id: SessionId, loan: &Arc<AtomicBool>) -> bool {
        self.sessions.get(&id).is_some_and(|session| Arc::ptr_eq(&session.reflow_cancel, loan))
    }

    fn sealed(
        &mut self,
        id: SessionId,
        blob: Result<SealedBlob, ferrum_scrollback::ScrollbackError>,
    ) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let blob = match blob {
            Ok(blob) => blob,
            Err(error) => {
                tracing::error!(%error, "a history chunk could not be compressed");
                return;
            }
        };
        let Some(term) = session.term.as_deref_mut() else {
            session.sealed_waiting.push(blob);
            return;
        };
        match guarded(|| term.install_sealed_chunk(blob)) {
            Some(Ok(())) => {}
            Some(Err(error)) => tracing::error!(%error, "a sealed chunk did not fit its history"),
            None => self.fail_session(id, FAILED_IN_INSTALL),
        }
    }

    pub(super) fn returned(&mut self, id: SessionId, term: Option<Box<Term>>, reflowed: Reflowed) {
        let Some(mut term) = term else {
            return self.fail_session(id, FAILED_IN_REFLOW);
        };
        self.fit_images(&mut term);
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let waiting = std::mem::take(&mut session.sealed_waiting);
        // A blob whose chunk the reflow rewrote is ignored by the history.
        let installed =
            guarded(|| waiting.into_iter().for_each(|b| drop(term.install_sealed_chunk(b))));
        session.term = Some(term);
        session.readable = true; // output waited while the terminal was away
        if installed.is_none() {
            return self.fail_session(id, FAILED_IN_INSTALL);
        }
        if !session.begin_program() {
            return self.fail_session(id, FAILED_IN_RESTART);
        }
        self.renumbered(id);
        self.answer_reads(id);
        self.sync_images(id);
        self.show_image(id);
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let newer_size = session.reflow_cancel.load(Ordering::Acquire);
        if reflowed == Reflowed::Interrupted && newer_size {
            // The newer size is pending and rewraps everything: no frame for this one, but one that
            // is due already tells it, or its rows would not fit the size the client knows.
            tracing::debug!(session = id.0, "a reflow gave way to a newer size");
            self.owe_snapshots(id);
            return self.start_search(id);
        }
        if reflowed == Reflowed::Interrupted {
            session.reflow_resume = Some(session.reflow_budget.saturating_mul(2));
        }
        self.resized(id);
        self.start_search(id);
    }
}

/// The session a result of the worker is about.
fn session_of(done: &Done) -> Option<SessionId> {
    match done {
        Done::Sealed { session, .. }
        | Done::Returned { session, .. }
        | Done::Searched { session, .. }
        | Done::Prompts { session, .. }
        | Done::Walked { session, .. }
        | Done::Decoded { session, .. } => Some(*session),
        _ => None,
    }
}

/// The size of a PTY of `size` cells, each of `cell` pixels when that is known.
pub(super) fn pty_size(size: Size, cell: Option<(u16, u16)>) -> Option<PtySize> {
    let cols = u16::try_from(size.cols()).ok().and_then(std::num::NonZeroU16::new)?;
    let rows = u16::try_from(size.rows()).ok().and_then(std::num::NonZeroU16::new)?;
    Some(PtySize { cols, rows, cell: cell.unwrap_or_default() })
}

/// Resizes the session's PTY; what it writes on its own afterwards (the repaint that follows is
/// reconciled with the history, Q-48). A PTY that failed to resize writes nothing for it.
fn resize_pty(pty: Option<&crate::session::Pty>, size: Option<PtySize>) -> ResizeOutput {
    let (Some(pty), Some(pty_size)) = (pty, size) else { return ResizeOutput::Nothing };
    match pty.resize.resize(pty_size) {
        Ok(()) => pty.resize.output_after_resize(),
        Err(error) => {
            tracing::warn!(%error, "a session's PTY could not be resized");
            ResizeOutput::Nothing
        }
    }
}
