//! The panes' input in the window (`docs/09` §1, §4): a pane under the pointer gets its mouse
//! events and, pressed, the keyboard; *Zoom pane* toggles the focused pane over the whole area.

use ferrum_proto::SessionId;

use super::WindowView;
use crate::action::Action;
use crate::geometry::Point;
use crate::input::MouseAction;

impl WindowView {
    /// The pane of `session` gets the keyboard (a click on it, `Focus pane`).
    pub(super) fn focus_pane(&mut self, session: SessionId, out: &mut Vec<Action>) {
        if self.model.focused != Some(session) {
            self.model.focused = Some(session);
            out.push(Action::FocusSession(session));
            out.push(Action::Redraw);
        }
    }

    /// A mouse event for the pane of `session`.
    pub(super) fn pane_mouse(
        &mut self,
        session: SessionId,
        action: MouseAction,
        point: Point,
        out: &mut Vec<Action>,
    ) {
        if let Some(view) = self.panes.view_mut(session) {
            view.mouse(action, point, self.modifiers, out);
        }
    }

    /// The session of the pane under `point`.
    pub(super) fn pane_at(&self, point: Point) -> Option<SessionId> {
        self.panes.geometry.frame_at(point).map(|frame| frame.session)
    }

    /// Lays the panes out again with the last sizes (a zoom changed what is shown).
    pub(super) fn relayout_panes(&mut self, out: &mut Vec<Action>) {
        if let Some((sizes, cell)) = self.pane_state.laid_out {
            self.reserve_ended(sizes, cell.border);
            self.layers.repaint_all |= self.panes.lay_out(self.layout.terminal, sizes, cell, out);
        }
        self.place_ended();
    }

    /// Ends a zoom, if one is on, and lays the panes out again.
    pub(super) fn end_zoom(&mut self, out: &mut Vec<Action>) {
        if let Some(zoomed) = self.panes.zoomed() {
            self.panes.toggle_zoom(zoomed);
            self.relayout_panes(out);
        }
    }

    /// *Zoom pane* (`docs/09` §4: "Zoom pane (toggle): fills the area; sidebar remains").
    pub(super) fn zoom_pane(&mut self, out: &mut Vec<Action>) {
        if let Some(session) = self.model.focused {
            self.panes.toggle_zoom(session);
            self.relayout_panes(out);
        }
    }
}
