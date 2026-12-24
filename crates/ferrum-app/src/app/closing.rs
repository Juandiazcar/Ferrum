//! Closing the last window (`window.keep_sessions_on_close`): the sessions go on in the daemon, end
//! with the window, or the user is asked. When they end, the window goes once the daemon has
//! closed them, so none is left behind by a message that was still on its way; without a
//! connection it waits for one, and a second request leaves the sessions as they are. A window
//! that is not the last one just goes: its sessions stay with the windows that are left. *Quit*
//! closes them all, and asks once.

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
        if !self.is_last_window() && !self.is_quitting() {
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

    /// *Quit*: every window closes, as the last one does; `true` when they go now.
    pub(super) fn quit(&mut self) -> bool {
        self.quitting = Some(self.number);
        let goes = self.close();
        if !goes && let Some(window) = &self.window {
            window.raise(); // the question may be in a minimized window
        }
        goes
    }

    /// Whether the window in hand is the one that *Quit* closes first: the others go with it.
    fn is_quitting(&self) -> bool {
        self.quitting == Some(self.number)
    }

    /// Only the window in hand closes, whatever *Quit* asked in it before.
    pub(super) fn close_one(&mut self) -> bool {
        self.quitting = self.quitting.filter(|number| *number != self.number);
        self.close()
    }

    /// The window in hand goes, and with *Quit* all of them.
    pub(super) fn gone(&mut self) {
        self.is_closed = true;
        if self.is_quitting() {
            self.others.iter_mut().for_each(|other| other.is_closed = true);
        }
    }

    /// The app ends. When the system ends it (*Quit* in the Dock, a logout) no window was asked
    /// to close: sessions that shall not be kept end here, without waiting for the daemon to say
    /// so, and *Ask* keeps them.
    pub(super) fn wrap_up(&mut self) {
        let is_sudden = !self.is_closed && !self.is_leaving;
        if is_sudden && self.settings.window.keep_sessions_on_close == KeepSessions::Never {
            self.end_sessions();
            self.ipc.stop();
        }
        super::startup::save_window_state(
            self.places.window_state(),
            self.state_to_keep(),
            self.most_recent(),
        );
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
