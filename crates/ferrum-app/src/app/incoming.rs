//! The daemon's messages: applied once to the state all windows share, then followed by the
//! windows they concern (`windows.rs`).

use ferrum_proto::{DaemonMessage, Refusal, RefusalReason, SessionEvent, SessionId};
use ferrum_ui::edit::settings::SettingsNews;

use super::App;
use crate::paint::Brings;

impl App {
    pub(super) fn daemon_message(&mut self, message: &DaemonMessage) {
        if self.is_muted(message) {
            return;
        }
        if matches!(message, DaemonMessage::ImageData { .. }) {
            return self.image_piece(message);
        }
        let is_restart = matches!(message,
            DaemonMessage::SessionEvent { session_id, event: SessionEvent::Created(_) }
                if self.state.has_session(*session_id));
        self.state.apply(message);
        self.keep_leaving(message);
        self.tell_kept_sessions();
        self.bell(message);
        self.set_aside_message(message);
        if let Some(version) = refused_version(message) {
            self.extras.refused = Some(version);
        }
        if let DaemonMessage::Welcome { protocol_version } = message {
            self.protocol_minor = Some(protocol_version.minor);
            self.image_requests.restart();
            self.settle_daemon();
        }
        if let DaemonMessage::Recipe { project_id, recipe } = message {
            self.settings_news(&SettingsNews::Recipe(*project_id, recipe.clone()));
        }
        self.make_room(message);
        match one_window(message) {
            Some(session) => self.in_window_of(session, |app| app.follow(message)),
            None => self.each_window(&mut |app| {
                // Before `Synced`, `Created` tells of what was there; of a session that was here
                // it tells of a restart. No window waits for either.
                if app.state.is_synced && !is_restart {
                    app.project_message(message);
                    app.pane_message(message);
                }
                app.follow(message);
            }),
        }
        if self.state.is_synced && !self.ending.is_leaving && crate::state::changes_dirs(message) {
            self.read_branches();
        }
    }

    /// The window in hand follows a daemon message.
    fn follow(&mut self, message: &DaemonMessage) {
        if let DaemonMessage::Welcome { protocol_version } = message {
            if let Some(window) = &mut self.window {
                window.view.set_protocol_minor(protocol_version.minor);
            }
            self.find_installed(); // no helper runs without a connection
        }
        self.apply_to_view(message);
        self.clipboard_message(message);
        if self.state.is_synced && !self.ending.is_leaving {
            self.ensure_session();
        }
        if let DaemonMessage::SessionEvent { session_id, event: SessionEvent::CwdChanged(_) } =
            message
            && Some(*session_id) == self.focused
        {
            self.request_branch();
        }
        self.refresh_model();
    }

    pub(super) fn apply_to_view(&mut self, message: &DaemonMessage) {
        let Some(window) = &mut self.window else { return };
        // The marks of the scrollbar, asked for by the first notch of a scroll, and not the answer
        // to a jump, which can end in a notice.
        let has_only_marks = matches!(message, DaemonMessage::Prompts { session_id, .. }
            if !window.view.is_jumping(*session_id));
        match window.view.apply(message, &mut self.actions) {
            // A frame of their own takes the buffer that the next notch needs.
            Ok(true) if has_only_marks => self.paint_soon(),
            Ok(true) => {
                // The daemon already paces the frames of a session (`docs/02` §4: damage coalesced
                // per frame interval): paint now rather than wait for the platform's next redraw
                // cycle. With several panes the window has to (§6).
                let is_beside = |session| Some(session) != self.focused;
                let is_beside = ferrum_ui::session_of(message).is_some_and(is_beside);
                window.retry.brings(if is_beside { Brings::OtherRows } else { Brings::Rows });
                let has_turn = window.has_turn();
                self.script_echo();
                if has_turn {
                    self.paint();
                }
            }
            Ok(false) => {}
            Err(error) => tracing::warn!(%error, "a row from the daemon did not decode"),
        }
    }
}

/// The session of a message that one window follows, the one that shows the session: a frame, or a
/// program's clipboard request, which is asked about and answered once.
fn one_window(message: &DaemonMessage) -> Option<SessionId> {
    match message {
        DaemonMessage::Damage(damage) => Some(damage.session_id),
        DaemonMessage::Snapshot(snapshot) => Some(snapshot.session_id),
        DaemonMessage::Rows { session_id, .. } | DaemonMessage::Clipboard { session_id, .. } => {
            Some(*session_id)
        }
        _ => None,
    }
}

/// The daemon's version when it refused this UI's protocol version, for the status bar's
/// restart offer (`docs/02` §4); `None` for any other message, a refused nonce included.
fn refused_version(message: &DaemonMessage) -> Option<String> {
    let DaemonMessage::Refused(Refusal { daemon_version, reason: RefusalReason::VersionMismatch }) =
        message
    else {
        return None;
    };
    Some(format!("{}.{}", daemon_version.major, daemon_version.minor))
}

#[cfg(test)]
mod tests {
    use ferrum_proto::{
        Cursor, CursorShape, Damage, PROTOCOL_VERSION, ProtocolVersion, RowBlock, RowRegion,
    };

    use super::*;

    fn refusal(reason: RefusalReason) -> DaemonMessage {
        let daemon_version = ProtocolVersion { major: 9, minor: 4 };
        DaemonMessage::Refused(Refusal { daemon_version, reason })
    }

    /// A frame is decoded once, by the window that shows its session.
    #[test]
    fn a_frame_is_for_one_window() {
        let session_id = SessionId(3);
        let (shape, rows) = (CursorShape::Block, RowBlock::default());
        let frame = DaemonMessage::Damage(Damage {
            session_id,
            rows: rows.clone(),
            cursor: Cursor { col: 0, row: 0, shape, is_blinking: false, is_visible: true },
            scroll_delta: 0,
            modes: None,
            has_more: false,
        });
        assert_eq!(one_window(&frame), Some(session_id));
        let rest = DaemonMessage::Rows { session_id, region: RowRegion::Screen, rows };
        assert_eq!(one_window(&rest), Some(session_id));
        assert_eq!(one_window(&DaemonMessage::Synced), None);
    }

    #[test]
    fn only_a_version_mismatch_offers_the_restart() {
        let mismatch = refused_version(&refusal(RefusalReason::VersionMismatch));
        assert_eq!(mismatch.as_deref(), Some("9.4"));
        assert_eq!(refused_version(&refusal(RefusalReason::BadNonce)), None, "a stale nonce");
        let welcome = DaemonMessage::Welcome { protocol_version: PROTOCOL_VERSION };
        assert_eq!(refused_version(&welcome), None);
    }
}
