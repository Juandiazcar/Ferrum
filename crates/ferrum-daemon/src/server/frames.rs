//! Damage frames (`docs/02` §4): at most one per frame interval and session, from the session's
//! accumulated damage to every view that is not congested. The intervals follow each other without
//! a gap while frames do, so a frame that goes out late in its interval does not put the next one
//! off, but that one goes out half an interval later at the earliest. Pacing is per session, so a
//! busy session never delays the first frame of another one (NFR-PERF-04). Synchronized output (mode
//! 2026, FR-TERM-007) holds a session's damage back until the program ends the update, or at
//! most `performance.sync_hold_ms` (a program that never ends its update cannot freeze its view);
//! the frame goes at the next frame boundary once it ends. Each update has its own hold, and when a
//! frame may go the output is read only up to the end of the update (`Session::pump`), so a
//! program whose updates follow each other without a pause never shows half of one.

use std::time::Instant;

use ferrum_proto::{CLIPBOARD_MINOR, DaemonMessage, IMAGES_MINOR, SessionId};
use ferrum_vt::Mode;

use super::Daemon;
use super::images::send_images;
use crate::client::Client;
use crate::encode::Term;
use crate::frame::{
    FrameEncoder, HistoryForm, HistoryReply, ImageMarks, Tail, WrapMarks, screen_top,
};
use crate::session::Session;
use crate::view::View;

/// History rows sent between two checks of the client's buffer: about 50 KiB of rows at 200
/// columns, so a client is never more than one step past congestion.
const HISTORY_STEP_ROWS: u32 = 256;
/// What a session failed while its screen was encoded reports (`SessionEvent::Failed`).
const FAILED_IN_FRAME: &str = "internal error while encoding the screen";

impl Daemon {
    /// Sends the frames that are due.
    pub(super) fn send_frames(&mut self) {
        let now = self.ports.clock.now();
        let interval = self.config.frame_interval();
        let is_due = |session: &mut Session| session.frame_due.take_if(|at| *at <= now).is_some();
        self.each_session(is_due, |daemon, id| {
            if daemon.collect_damage(id) {
                if let Some(session) = daemon.sessions.get_mut(&id) {
                    // A loop that was a little late does not put the next frames off as well, or
                    // a flood is shown below its rate (`NFR-PERF-04`).
                    let is_now = |at: &Instant| (*at..*at + interval).contains(&now);
                    let next = session.last_frame.map(|last| last + interval);
                    session.last_frame = next.filter(is_now).or(Some(now));
                    session.frame_sent = Some(now);
                }
                daemon.send_views(id);
            }
        });
    }

    /// Schedules the frames of the clients that were congested and take output again, at the next
    /// frame boundary of their sessions. They stay marked until that is done.
    pub(super) fn resume_frames(&mut self) {
        let mut ids = std::mem::take(&mut self.scratch_ids);
        ids.clear();
        let resuming = self.clients.values().filter(|client| client.has_room);
        ids.extend(resuming.flat_map(|client| client.views.keys().copied()));
        for &id in &ids {
            self.schedule_frame(id);
        }
        self.scratch_ids = ids;
        for client in self.clients.values_mut() {
            if std::mem::take(&mut client.has_room) {
                client.skipped_frames = false;
            }
        }
    }

    /// Ends a synchronized-output hold as soon as the program ends its update: the frame goes at
    /// the next frame boundary instead of at the end of the hold (FR-TERM-007).
    pub(super) fn end_sync_hold(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(term) = session.term.as_deref() else { return };
        let ended = std::mem::take(&mut session.update_ended);
        let holds = term.modes().contains(Mode::SYNC_UPDATE) && !ended;
        if session.sync_since.is_none() || holds {
            return;
        }
        session.sync_since = None;
        session.frame_due = None;
        self.schedule_frame(id);
    }

    /// Moves a session's damage into its views; false while the terminal is lent (it gets a
    /// frame when it comes back) or held by synchronized output.
    fn collect_damage(&mut self, id: SessionId) -> bool {
        let (now, hold) = (self.ports.clock.now(), self.config.sync_hold());
        let Some(session) = self.sessions.get_mut(&id) else { return false };
        let Some(term) = session.term.as_deref_mut() else { return false };
        if term.modes().contains(Mode::SYNC_UPDATE) {
            let since = *session.sync_since.get_or_insert(now);
            if now.duration_since(since) < hold {
                session.frame_due = Some(since + hold);
                return false;
            }
        } else {
            session.sync_since = None;
        }
        let lines = term.grid().lines();
        for client in self.clients.values_mut() {
            if let Some(view) = client.views.get_mut(&id) {
                view.dirty.merge(term.damage(), lines);
            }
        }
        term.take_damage();
        true
    }

    /// Sends each view of session `id` what it owes: a snapshot, history rows, or damage.
    fn send_views(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get(&id) else { return };
        let Some(term) = session.term.as_deref() else { return };
        let encoder = &mut self.encoder;
        let mut failed = false;
        for client in self.clients.values_mut() {
            if client.version().is_none() {
                continue;
            }
            if client.is_congested() {
                // The views keep their damage; the client gets a frame once it drained.
                client.skipped_frames = true;
                continue;
            }
            let Some(mut view) = client.views.remove(&id) else { continue };
            encoder.mark_wraps(wrap_marks(client));
            encoder.mark_images(image_marks(client));
            let outcome = crate::session::guarded(|| {
                send_view(client, (encoder, term), (id, session.numbering), &mut view);
            });
            // A panic while reading the terminal fails the session (`docs/02` §10); the view
            // gets a fresh snapshot of the blank failed screen.
            if outcome.is_none() {
                failed = true;
                view.restart(0);
            }
            client.views.insert(id, view);
        }
        if failed {
            self.fail_session(id, FAILED_IN_FRAME);
        }
    }
}

/// Sends `client` what its `view` of the session owes.
fn send_view(
    client: &mut Client,
    (encoder, term): (&mut FrameEncoder, &Term),
    (id, numbering): (SessionId, u32),
    view: &mut View,
) {
    if client.speaks(CLIPBOARD_MINOR) {
        // Before the rows it numbers, so the client never has one without the other.
        let top = &mut |message: &DaemonMessage| client.send(message);
        screen_top(term, (id, numbering), view, top);
    }
    send_images(client, term, (id, numbering), view);
    let mut send = |message: &DaemonMessage| client.send(message);
    // However the terminal got another size (a reflow that gave way, a new one after a failure).
    if view.told.replace(term.size()) != Some(term.size()) {
        view.snapshot.get_or_insert(0);
    }
    if let Some(history) = view.snapshot.take() {
        encoder.snapshot(term, (id, history), view, &mut send);
    }
    encoder.damage(term, id, view, &mut send);
    send_history(client, (encoder, term), id, view);
    super::select::send_selection(client, term, id, view);
}

/// Whether `client` decodes the mark of a soft-wrapped row.
fn wrap_marks(client: &Client) -> WrapMarks {
    if client.speaks(CLIPBOARD_MINOR) { WrapMarks::Sent } else { WrapMarks::Omitted }
}

/// Whether `client` decodes the mark of a cell that shows an image.
fn image_marks(client: &Client) -> ImageMarks {
    if client.speaks(IMAGES_MINOR) { ImageMarks::Sent } else { ImageMarks::Omitted }
}

/// Sends the history rows `view` owes, [`HISTORY_STEP_ROWS`] at a time, until they are all sent
/// or the client is congested; then the rest waits for the client to drain (`docs/02` §4).
fn send_history(
    client: &mut Client,
    (encoder, term): (&mut FrameEncoder, &Term),
    id: SessionId,
    view: &mut View,
) {
    while let Some(range) = view.history.take() {
        if range.is_empty() {
            return;
        }
        if client.is_congested() {
            view.history = Some(range);
            client.skipped_frames = true;
            return;
        }
        let step = range.start..range.end.min(range.start.saturating_add(HISTORY_STEP_ROWS));
        view.history = Some(step.end..range.end);
        let form = match view.history_form {
            HistoryReply::Rows => HistoryForm::Rows,
            HistoryReply::Window if step.end < range.end => HistoryForm::Window(Tail::More),
            HistoryReply::Window => HistoryForm::Window(Tail::Last),
        };
        encoder.history_rows(term, (id, form), step, &mut |message| client.send(message));
    }
}
