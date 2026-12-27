//! What reaches the window without the user: the daemon's messages and the timers it asked for.

use ferrum_proto::{DaemonMessage, ProtoError, SessionId};

use super::WindowView;
use crate::action::{Action, Wake};
use crate::overlay::Overlay;
use crate::terminal::TerminalView;

impl WindowView {
    /// The connection ended: the panes stay as they are, frozen, until the daemon told its state
    /// again (`Synced`).
    pub fn disconnected(&mut self) {
        self.close_session_overlays();
    }

    /// Closes the questions about a session, the menus of one and its rename: another daemon
    /// numbers its sessions from 1 again, so theirs may be another program there.
    fn close_session_overlays(&mut self) {
        self.sidebar.drop_session_rename();
        for overlay in self.overlays() {
            if let Overlay::QuickSwitch(palette) = overlay {
                palette.forget_session();
            }
        }
        self.close_where(|overlay| match overlay {
            Overlay::Confirm(_) => true,
            Overlay::Menu(menu) => menu.session().is_some(),
            Overlay::QuickSwitch(palette) => palette.is_naming(),
            _ => false,
        });
    }

    /// Applies a daemon message to the pane of its session; `true` when a frame is needed.
    /// A pane that must be attached again, or a history to ask for again, pushes its action.
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row.
    pub fn apply(
        &mut self,
        message: &DaemonMessage,
        out: &mut Vec<Action>,
    ) -> Result<bool, ProtoError> {
        if *message == DaemonMessage::Synced {
            self.close_session_overlays(); // opened on the frozen panes
            self.panes.reconnect();
            self.search_again(out);
            return Ok(false); // the new model asks for the frame
        }
        if self.matches_found(message, out) {
            return Ok(true);
        }
        if let Some(changed) = self.prompts_listed(message, out) {
            return Ok(changed);
        }
        let changed = self.panes.apply(message, out)?;
        if let Some(session) = crate::panes::session_with_new_text(message) {
            self.text_changed(session, out);
            self.panes.view_mut(session).into_iter().for_each(TerminalView::marks_changed);
        }
        Ok(changed)
    }

    /// Whether the next answer about the prompts of `session` is that of a jump to one.
    pub fn is_jumping(&self, session: SessionId) -> bool {
        self.panes.view(session).is_some_and(TerminalView::is_jumping)
    }

    /// A timer of [`Action::Wake`] fired.
    pub fn wake(&mut self, wake: Wake, out: &mut Vec<Action>) {
        match wake {
            Wake::Search => self.refresh_search(out),
            Wake::Marks => self.refresh_marks(out),
            Wake::Scrollbar => self.hide_scrollbars(out),
            Wake::Bell => self.end_ring(out),
            Wake::Spinner => self.step_spinner(out),
        }
    }
}
