//! Pane commands of the window (`FR-UI-004`, `docs/09` §4): splitting the focused pane, refused
//! below 10 × 3 cells with a shake of its border (one `Action::Animate` wake-up a step), or with a
//! static danger border when transitions are off.

use ferrum_project::{Axis, MAX_LAYOUT_DEPTH, SessionKey};
use ferrum_proto::SessionId;

use super::WindowView;
use super::pane_state::Refusal;
use super::settings::Motion;
use crate::action::{Action, Command};
use crate::input::KeyState;
use crate::layout::panes as geometry;

/// The steps of the shake: right, left, back at rest (the fewest that read as a shake).
pub(super) const SHAKE_STEPS: u8 = 3;

impl WindowView {
    /// The commands about panes (`docs/09` §4, §7); `false` for others.
    pub(super) fn pane_command(&mut self, command: Command, out: &mut Vec<Action>) -> bool {
        match command {
            Command::SplitRight => self.split(Axis::Horizontal, out),
            Command::SplitDown => self.split(Axis::Vertical, out),
            _ => return false,
        }
        out.push(Action::Redraw);
        true
    }

    /// Whether the pane of `session` can be split along `axis`: two panes of 10 × 3 cells fit
    /// (`docs/09` §4) and the tree is under its depth cap.
    pub(super) fn can_split(&self, session: SessionId, axis: Axis) -> bool {
        let frame = self.panes.geometry.frame_of(session).map(|frame| frame.rect);
        let sizes = self.pane_state.laid_out.map(|(sizes, _)| sizes);
        let deep = self.panes.tree().and_then(|tree| tree.depth_of(SessionKey(session.0)));
        let fits =
            frame.zip(sizes).is_some_and(|(rect, sizes)| geometry::fits_split(rect, axis, sizes));
        fits && deep.is_some_and(|depth| depth < MAX_LAYOUT_DEPTH)
    }

    /// Asks for a new session beside the focused pane, or answers that it cannot hold two.
    fn split(&mut self, axis: Axis, out: &mut Vec<Action>) {
        let Some(session) = self.model.focused else { return };
        self.end_zoom(out);
        if self.can_split(session, axis) {
            out.push(Action::SplitPane { session, axis });
        } else {
            self.refuse(out);
        }
    }

    /// A refused split: the border shakes (`appearance.chrome.shake_ms`, one wake-up a step),
    /// or with transitions off it turns the danger color until the next input, with no timer.
    fn refuse(&mut self, out: &mut Vec<Action>) {
        match self.settings.motion {
            Motion::Full => {
                self.pane_state.refusal = Some(Refusal::Shaking(0));
                out.push(Action::Animate(self.shake_step()));
            }
            Motion::Still => self.pane_state.refusal = Some(Refusal::Marked),
        }
    }

    fn shake_step(&self) -> std::time::Duration {
        self.settings.shake / u32::from(SHAKE_STEPS)
    }

    /// The animation timer of [`Action::Animate`] fired: the shake takes its next step, and
    /// after the last one no other wake-up is asked for.
    pub fn animate(&mut self, out: &mut Vec<Action>) {
        let Some(Refusal::Shaking(step)) = self.pane_state.refusal else { return };
        let next = step.saturating_add(1);
        if next < SHAKE_STEPS {
            self.pane_state.refusal = Some(Refusal::Shaking(next));
            out.push(Action::Animate(self.shake_step()));
        } else {
            self.pane_state.refusal = None;
        }
        out.push(Action::Redraw);
    }

    /// A key reached the window: a press ends a static refusal mark.
    pub(super) fn pane_input(&mut self, state: KeyState, out: &mut Vec<Action>) {
        match state {
            KeyState::Released => {}
            KeyState::Pressed | KeyState::Repeated => self.clear_refusal(out),
        }
    }

    /// The next input ends a static refusal mark.
    pub(super) fn clear_refusal(&mut self, out: &mut Vec<Action>) {
        if self.pane_state.refusal == Some(Refusal::Marked) {
            self.pane_state.refusal = None;
            out.push(Action::Redraw);
        }
    }
}
