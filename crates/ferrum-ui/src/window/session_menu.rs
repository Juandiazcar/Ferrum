//! What a session's menu does (`docs/09` §2, §4, Q-60), on that session and not on the focused one, and
//! *Hide pane*: the session leaves the layout, the other panes take its space and its program goes
//! on.

use ferrum_project::{Axis, SessionKey};
use ferrum_proto::SessionId;

use super::WindowView;
use crate::action::{Action, Command};
use crate::overlay::MenuPane;

impl WindowView {
    /// The number of panes on screen when `session` has one of them (a zoom counts the panes it
    /// hides); 0 when it has none.
    fn panes_with(&self, session: SessionId) -> usize {
        let tree = self.panes.tree().filter(|tree| tree.contains(SessionKey(session.0)));
        tree.map_or(0, |tree| tree.splits() + 1)
    }

    /// The pane of `session`, for its menu.
    pub(super) fn menu_pane(&self, session: SessionId) -> MenuPane {
        let is_zoomed = self.panes.zoomed() == Some(session);
        match self.panes_with(session) {
            0 => {
                let project = self.model.shown_project();
                let is_shown = project.is_some_and(|p| p.sessions.iter().any(|s| s.id == session));
                if is_shown { MenuPane::Hidden } else { MenuPane::Elsewhere }
            }
            1 if is_zoomed => MenuPane::ZoomedAlone,
            1 => MenuPane::Alone,
            _ if is_zoomed => MenuPane::Zoomed,
            _ => MenuPane::Shown,
        }
    }

    /// Runs `command` of a session's menu on `session`.
    pub(super) fn session_command(
        &mut self,
        command: Command,
        session: SessionId,
        out: &mut Vec<Action>,
    ) {
        match command {
            Command::RenameSession => {
                let chars = self.settings.name_chars;
                let _renaming = self.sidebar.rename_session(&self.model, session, chars);
            }
            Command::CloseSession => out.push(Action::CloseSession(session)),
            // The layout may have changed since the menu opened.
            _ if self.panes_with(session) == 0 => {}
            Command::HidePane => self.hide_pane(session, out),
            Command::SplitRight => self.split_pane(session, Axis::Horizontal, out),
            Command::SplitDown => self.split_pane(session, Axis::Vertical, out),
            // It only starts a zoom: the menu has another item to end one.
            Command::ZoomPane if self.panes.zoomed() == Some(session) => {}
            Command::ZoomPane | Command::Find => {
                if self.panes.zoomed() != Some(session) {
                    self.end_zoom(out); // that of another pane
                }
                self.focus_pane(session, out);
                self.command(command, out);
            }
            _ => {}
        }
    }

    /// Shows `session` right of the focused pane, when that one has room for two (`docs/09` §4).
    pub(super) fn show_beside(&mut self, session: SessionId, out: &mut Vec<Action>) {
        self.end_zoom(out);
        if self.model.focused.is_some_and(|focused| self.can_split(focused, Axis::Horizontal)) {
            out.push(Action::OpenInSplit(session));
        } else {
            self.refuse(out);
        }
    }

    /// Takes the pane of `session` out of the layout; the last one stays (`without` leaves none). The first pane gets the
    /// keyboard from a hidden one, as after a close.
    fn hide_pane(&mut self, session: SessionId, out: &mut Vec<Action>) {
        let tree = self.panes.tree().cloned();
        let Some(rest) = tree.and_then(|tree| tree.without(SessionKey(session.0))) else { return };
        if self.model.focused == Some(session) {
            // First: the app shows a focused session that the layout lacks.
            self.focus_pane(SessionId(rest.first_pane().0), out);
        }
        out.push(Action::SaveLayout(rest));
    }
}
