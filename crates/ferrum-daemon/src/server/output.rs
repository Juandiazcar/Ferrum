//! PTY output and input: read and parse with per-session fairness, then act on what the terminal
//! reported (replies to the PTY, session events, history chunks to seal, a damage frame or an
//! `Activity`); write waiting input when the PTY has room again.

use std::time::{Duration, Instant};

use ferrum_proto::{Percent, ProgressState, SessionEvent, SessionId, SessionStatus, Text};
use ferrum_vt::ProgressState as VtProgress;

use super::Daemon;
use super::state::MINOR_WITH_FAILED;
use crate::client::Client;
use crate::session::sink::{Changes, Osc52};
use crate::session::writer::InputRefused;
use crate::session::{Pump, Session, UpdateEnds, guarded};
use crate::worker::Job;

/// What a session failed in parsing reports (`SessionEvent::Failed`).
pub(super) const FAILED_IN_PARSER: &str = "internal error while parsing the program's output";

/// What one session's output produced, taken from its terminal.
struct Produced {
    changes: Changes,
    title: Option<Text>,
    uri: Option<String>,
    clipboard: Osc52,
}

impl Daemon {
    /// One fairness quantum for every session with output waiting (`docs/02` §5).
    pub(super) fn pump_sessions(&mut self) {
        let is_ready = |session: &mut Session| {
            session.take_notifications();
            session.is_ready()
        };
        self.each_session(is_ready, Self::pump_session);
    }

    fn pump_session(&mut self, id: SessionId) {
        let ends = self.update_ends(id);
        let Some(session) = self.sessions.get_mut(&id) else { return };
        match session.pump(&mut self.read_buf, ends) {
            Pump::Drained | Pump::More => {
                self.after_output(id);
                self.decode_image(id);
            }
            Pump::Ended => {
                self.after_output(id);
                self.end_output(id);
            }
            Pump::Panicked => self.fail_session(id, FAILED_IN_PARSER),
        }
    }

    /// Whether the end of a synchronized update of session `id` can be shown at once.
    fn update_ends(&self, id: SessionId) -> UpdateEnds {
        let next = self.sessions.get(&id).and_then(|s| next_frame(s, self.config.frame_interval()));
        let due = next.is_none_or(|next| next <= self.ports.clock.now());
        if due && self.is_visible(id) { UpdateEnds::Show } else { UpdateEnds::Pass }
    }

    /// Whether a client shows session `id`.
    fn is_visible(&self, id: SessionId) -> bool {
        self.clients.values().any(|client| client.views.contains_key(&id))
    }

    /// Writes waiting input of every session whose PTY has room again.
    pub(super) fn flush_inputs(&mut self) {
        self.each_session(|session| std::mem::take(&mut session.writable), Self::flush_input);
    }

    fn flush_input(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(input) = session.pty.as_mut().and_then(|pty| pty.input.as_mut()) else { return };
        if input.flush() == Err(InputRefused::Closed) {
            tracing::debug!(session = id.0, "input to a closed session was dropped");
        }
        self.watch_input(id);
    }

    /// Acts on what parsing the last output produced.
    pub(super) fn after_output(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let (Some(term), Some(pty)) = (session.term.as_deref_mut(), session.pty.as_mut()) else {
            return;
        };
        let input = pty.input.as_mut();
        let taken = guarded(|| {
            if let Some(input) = input {
                // A refused reply only means the child is not reading; it would not read it either.
                let _sent = input.send(term.sink().replies());
            }
            term.sink_mut().clear_replies();
            let changes = term.sink_mut().take();
            let title = changes.title.then(|| Text::new(term.title()));
            let uri = changes.cwd.then(|| term.cwd().to_owned());
            let clipboard = term.sink_mut().take_clipboard();
            let mut chunks = Vec::new();
            while let Some(chunk) = term.take_pending_chunk() {
                chunks.push(chunk);
            }
            (Produced { changes, title, uri, clipboard }, chunks)
        });
        let Some((produced, chunks)) = taken else {
            return self.fail_session(id, FAILED_IN_PARSER);
        };
        for chunk in chunks {
            self.submit(Job::Seal { session: id, chunk });
        }
        self.watch_input(id);
        self.watch_transfer(id);
        self.sync_images(id);
        self.report_changes(id, produced);
        self.after_damage(id);
    }

    /// An image that is being sent has some seconds for each piece.
    fn watch_transfer(&mut self, id: SessionId) {
        let now = self.ports.clock.now();
        if let Some(session) = self.sessions.get_mut(&id)
            && let Some(term) = session.term.as_deref()
        {
            session.pictures.sent(term.image_progress(), now);
        }
    }

    /// Tells the clients there are, else the next one that connects.
    fn report_spill_disabled(&mut self, id: SessionId) {
        let mut versions = self.clients.values().filter_map(Client::version);
        if versions.any(|version| version.minor >= MINOR_WITH_FAILED) {
            self.publish(id, SessionEvent::SpillDisabled);
        } else if let Some(session) = self.sessions.get_mut(&id) {
            session.is_spill_untold = true;
        }
    }

    fn report_changes(&mut self, id: SessionId, produced: Produced) {
        let Produced { changes, title, uri, clipboard } = produced;
        self.report_clipboard(id, clipboard);
        let has_title = title.is_some();
        if let Some(title) = title {
            self.publish(id, SessionEvent::Title(title));
        }
        if let Some(uri) = uri {
            self.shell_cwd(id, &uri);
        } else if has_title {
            // A new title usually means another program or directory (`docs/11` §2: on change
            // events only).
            self.refresh_cwd(id);
        }
        if changes.bell {
            self.publish(id, SessionEvent::Bell);
        }
        self.report_work(id, changes);
        if changes.spill_disabled {
            // docs/02 §10: spill disabled for this session, oldest lines dropped, user notified
            // once (the scrollback reports it once).
            let _span = tracing::warn_span!("spill", session = id.0).entered();
            tracing::warn!("scrollback spill disabled; old lines are dropped");
            self.report_spill_disabled(id);
        }
    }

    /// Tells the progress of the program and whether the shell runs a command, when they changed.
    /// Of a program that ended, whose last output may be read after its exit, there is neither.
    fn report_work(&mut self, id: SessionId, changes: Changes) {
        let session = self.sessions.get_mut(&id);
        let Some(session) = session.filter(|s| s.status == SessionStatus::Running) else { return };
        let mut events = [None, None];
        if let Some((state, value)) = changes.progress {
            let value = Percent::try_from(value.min(100)).unwrap_or_default();
            let state = progress(state);
            let now = (state != ProgressState::Remove).then_some((state, value));
            if std::mem::replace(&mut session.progress, now) != now {
                events[0] = Some(SessionEvent::Progress { state, value });
            }
        }
        if let Some(is_running) = changes.command
            && std::mem::replace(&mut session.is_busy, is_running) != is_running
        {
            events[1] = Some(SessionEvent::Command { is_running });
        }
        for event in events.into_iter().flatten() {
            self.publish(id, event);
        }
    }

    /// Schedules a frame for a visible session, or reports activity of a hidden one.
    pub(super) fn after_damage(&mut self, id: SessionId) {
        self.end_sync_hold(id);
        if self.is_visible(id) {
            // Even without row damage the cursor or the modes may have changed.
            self.schedule_frame(id);
            return;
        }
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(term) = session.term.as_deref_mut() else { return };
        if term.damage().is_clean() {
            return;
        }
        term.take_damage();
        if !std::mem::replace(&mut session.activity_sent, true) {
            self.publish(id, SessionEvent::Activity);
        }
    }

    /// Asks for a frame of session `id` at its next frame boundary (`docs/02` §4: coalesced per
    /// frame interval, at most one frame per interval): at once when the interval of the last one
    /// is over, else when it ends. Input never shortens the interval.
    pub(super) fn schedule_frame(&mut self, id: SessionId) {
        let now = self.ports.clock.now();
        let interval = self.config.frame_interval();
        let Some(session) = self.sessions.get_mut(&id) else { return };
        if session.frame_due.is_some() {
            return;
        }
        session.frame_due = Some(next_frame(session, interval).map_or(now, |next| next.max(now)));
    }
}

/// When the next frame of `session` may go out: in the next interval, and not right after a frame
/// that was late in its own.
fn next_frame(session: &Session, interval: Duration) -> Option<Instant> {
    let next = session.last_frame.map(|last| last + interval);
    next.max(session.frame_sent.map(|sent| sent + interval / 2))
}

fn progress(state: VtProgress) -> ProgressState {
    match state {
        VtProgress::Normal => ProgressState::Normal,
        VtProgress::Error => ProgressState::Error,
        VtProgress::Indeterminate => ProgressState::Indeterminate,
        VtProgress::Warning => ProgressState::Warning,
        _ => ProgressState::Remove,
    }
}
