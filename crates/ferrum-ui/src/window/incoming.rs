//! What reaches the window without the user: the daemon's messages and the timers it asked for.

use ferrum_proto::{DaemonMessage, ProtoError};

use super::WindowView;
use crate::action::{Action, Wake};
use crate::terminal::TerminalView;

impl WindowView {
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

    /// A timer of [`Action::Wake`] fired.
    pub fn wake(&mut self, wake: Wake, out: &mut Vec<Action>) {
        match wake {
            Wake::Search => self.refresh_search(out),
            Wake::Marks => self.refresh_marks(out),
            Wake::Scrollbar => self.hide_scrollbars(out),
            Wake::Bell => self.end_ring(out),
        }
    }
}
