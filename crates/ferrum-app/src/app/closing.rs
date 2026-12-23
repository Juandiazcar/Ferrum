//! Closing the window (`window.keep_sessions_on_close`): the sessions go on in the daemon, end
//! with the window, or the user is asked. When they end, the window goes once the daemon has
//! closed them, so none is left behind by a message that was still on its way; without a
//! connection it waits for one, and a second request leaves the sessions as they are.

use ferrum_config::KeepSessions;
use ferrum_proto::{ClientMessage, DaemonMessage};
use ferrum_ui::{Leaving, Notice};

use super::App;

impl App {
    /// The window was asked to close; `true` when it goes now.
    pub(super) fn close(&mut self) -> bool {
        if self.is_leaving {
            return true; // asked again while the sessions end: it waits no longer
        }
        match self.settings.window.keep_sessions_on_close {
            KeepSessions::Never => self.leave(Leaving::EndSessions),
            KeepSessions::Ask => {
                let running = self.is_known().then(|| self.state.running_count());
                let Some(window) = self.window.as_mut().filter(|_| running != Some(0)) else {
                    return true;
                };
                window.view.ask_to_close(running);
                window.window.request_redraw();
                false
            }
            _ => true,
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
