//! A program's bell (`FR-TERM-018`, `terminal.bell`): the sidebar's dot and the pane's pulse, the
//! system's sound when asked for, and attention for a window in the background.

use std::time::Instant;

use ferrum_config::Bell;
use ferrum_proto::{DaemonMessage, SessionEvent, SessionId};
use ferrum_ui::BELL_PULSE;

use super::App;

impl App {
    /// Whether `message` is a bell that shall do nothing (`terminal.bell = "off"`).
    pub(super) fn is_muted(&self, message: &DaemonMessage) -> bool {
        let is_bell =
            matches!(message, DaemonMessage::SessionEvent { event: SessionEvent::Bell, .. });
        is_bell && self.settings.terminal.bell == Bell::Off
    }

    /// Rings for a bell, at most once per pulse: a program that rings without end neither piles
    /// up sounds nor keeps the border lit for ever.
    pub(super) fn bell(&mut self, message: &DaemonMessage) {
        let DaemonMessage::SessionEvent { session_id, event: SessionEvent::Bell } = message else {
            return;
        };
        self.in_window_of(*session_id, |app| app.ring(*session_id));
    }

    fn ring(&mut self, session: SessionId) {
        let now = Instant::now();
        let pause = BELL_PULSE * 2;
        if self.pending.rang_at.is_some_and(|at| now.duration_since(at) < pause) {
            return;
        }
        self.pending.rang_at = Some(now);
        if let Some(window) = &mut self.window {
            window.view.ring(session, &mut self.actions);
            window.ring(&self.settings.terminal);
        }
    }
}
