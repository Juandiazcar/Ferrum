//! Closing the last window (`window.keep_sessions_on_close`): the sessions go on in the daemon, end
//! with the window, or the user is asked. When they end, the window goes once the daemon has
//! closed them, so none is left behind by a message that was still on its way; without a
//! connection it waits for one, and a second request leaves the sessions as they are. A window
//! that is not the last one just goes: its sessions stay with the windows that are left.

use ferrum_config::KeepSessions;
use ferrum_proto::{ClientMessage, DaemonMessage};
use ferrum_ui::{Leaving, Notice};

use super::App;

/// What a request to close the window does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Closing {
    /// It goes, and this becomes of the sessions.
    Leave(Leaving),
    /// The user is asked; how many sessions run, `None` when the daemon did not say.
    Ask(Option<usize>),
}

impl App {
    /// The window was asked to close; `true` when it goes now.
    pub(super) fn close(&mut self) -> bool {
        if !self.is_last_window() {
            return true;
        }
        if self.is_leaving {
            return true; // asked again while the sessions end: it waits no longer
        }
        match self.closing() {
            Closing::Leave(leaving) => self.leave(leaving),
            Closing::Ask(running) => {
                let Some(window) = self.window.as_mut() else { return true };
                window.view.ask_to_close(running);
                window.window.request_redraw();
                false
            }
        }
    }

    /// What the setting says a request to close does now.
    pub(super) fn closing(&self) -> Closing {
        let running = self.is_known().then(|| self.state.running_count());
        match self.settings.window.keep_sessions_on_close {
            KeepSessions::Never => Closing::Leave(Leaving::EndSessions),
            KeepSessions::Ask if running != Some(0) => Closing::Ask(running),
            _ => Closing::Leave(Leaving::KeepSessions),
        }
    }

    /// Whether the daemon said which sessions there are. Without a connection none is listed,
    /// and they run all the same.
    fn is_known(&self) -> bool {
        self.link.is_some() && self.state.is_synced
    }

    /// The window closes as the user said; `true` when it goes now.
    pub(super) fn leave(&mut self, leaving: Leaving) -> bool {
        if leaving == Leaving::KeepSessions {
            return true;
        }
        self.is_leaving = true;
        if self.is_known() {
            self.end_sessions();
        } else {
            self.notify(&Notice::EndsLater);
        }
        self.has_left()
    }

    /// The daemon listed its sessions: those that shall end do so now.
    pub(super) fn keep_leaving(&mut self, message: &DaemonMessage) {
        if self.is_leaving && *message == DaemonMessage::Synced {
            self.end_sessions();
        }
    }

    fn end_sessions(&mut self) {
        for session_id in self.state.session_ids() {
            self.send(&ClientMessage::CloseSession { session_id });
        }
    }

    /// Whether the window waited for its sessions to end and they did.
    pub(super) fn has_left(&self) -> bool {
        self.is_leaving && self.is_known() && self.state.session_count() == 0
    }
}
