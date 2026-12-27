//! Pane commands of the window (`FR-UI-004`, `docs/09` §4): focusing a pane by direction (`Focus
//! pane` arrows), splitting it (refused below 10 × 3 cells with a shake, or a static danger
//! border when transitions are off), resizing from the keyboard, equalizing, swapping and moving
//! a pane beside a neighbour. Ratio changes are previewed in place and stored through the daemon
//! (`Action::SaveLayout`) when the gesture ends: a divider's release, a resize key's release.

use ferrum_project::{Axis, Layout, MAX_LAYOUT_DEPTH, SessionKey};
use ferrum_proto::SessionId;

use super::WindowView;
use super::pane_state::Refusal;
use super::settings::Motion;
use crate::action::{Action, Command, Direction};
use crate::input::KeyState;
use crate::layout::panes::{self as geometry, slot};
use crate::panes::Placement;

/// The steps of the shake: right, left, back at rest (the fewest that read as a shake).
pub(super) const SHAKE_STEPS: u8 = 3;

impl WindowView {
    /// The commands about panes (`docs/09` §4, §7); `false` for others.
    pub(super) fn pane_command(&mut self, command: Command, out: &mut Vec<Action>) -> bool {
        match command {
            Command::SplitRight | Command::SplitDown | Command::HidePane => {
                if let Some(session) = self.model.focused {
                    self.session_command(command, session, out);
                }
            }
            Command::FocusPane(direction) => self.focus_toward(direction, out),
            Command::ResizePane(direction) => self.resize_by_key(direction, out),
            Command::EqualizePanes => {
                if let Some(tree) = self.panes.tree_mut() {
                    tree.equalize();
                }
                self.save_layout(out);
            }
            Command::SwapPane(direction) => self.swap(direction, out),
            Command::MovePane(direction) => self.move_pane(direction, out),
            _ => return false,
        }
        out.push(Action::Redraw);
        true
    }

    fn focus_toward(&mut self, direction: Direction, out: &mut Vec<Action>) {
        let Some(focused) = self.model.focused else { return };
        self.end_zoom(out);
        if let Some(next) = self.panes.geometry.neighbor(focused, direction) {
            self.focus_pane(next, out);
        }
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

    /// Asks for a new session beside the pane of `session`, or answers that it cannot hold two.
    pub(super) fn split_pane(&mut self, session: SessionId, axis: Axis, out: &mut Vec<Action>) {
        self.end_zoom(out);
        if self.can_split(session, axis) {
            out.push(Action::SplitPane { session, axis });
        } else {
            self.refuse(out);
        }
    }

    /// A refused split: the border shakes (`appearance.chrome.shake_ms`, one wake-up a step),
    /// or with transitions off it turns the danger color until the next input, with no timer.
    pub(super) fn refuse(&mut self, out: &mut Vec<Action>) {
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
            self.layers.repaint_all = true; // the border moved over the padding
        }
        out.push(Action::Redraw);
    }

    /// A key reached the window: its release stores a keyboard resize (a held key stores once,
    /// when let go); a press ends a static refusal mark.
    pub(super) fn pane_input(&mut self, state: KeyState, out: &mut Vec<Action>) {
        match state {
            KeyState::Released => self.end_resize(out),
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

    pub(super) fn set_ratio(&mut self, index: usize, ratio: Option<u16>, out: &mut Vec<Action>) {
        let (Some(ratio), Some(tree)) = (ratio, self.panes.tree_mut()) else { return };
        if tree.ratio(index) != Some(ratio) && tree.set_ratio(index, ratio) {
            out.push(Action::Redraw);
        }
    }

    /// Moves the divider nearest the focused pane across `direction`'s axis by
    /// `window.pane_resize_cells` cells (`docs/09` §4 "keyboard resize"); stored when the key
    /// is released ([`Self::end_resize`]), so a held key stores once.
    fn resize_by_key(&mut self, direction: Direction, out: &mut Vec<Action>) {
        let (Some(focused), Some((sizes, cell))) = (self.model.focused, self.pane_state.laid_out)
        else {
            return;
        };
        let axis = axis_of(direction);
        let Some(frame) = self.panes.geometry.frame_of(focused) else { return };
        let Some(index) = frame.splits.get(slot(axis)).copied().flatten() else { return };
        let Some(divider) = self.panes.geometry.dividers.get(index).copied() else { return };
        let cell_px = match axis {
            Axis::Horizontal => cell.metrics.width,
            Axis::Vertical => cell.metrics.height,
        };
        let step = cell_px.saturating_mul(self.settings.pane_resize_cells);
        let start = geometry::line_start(&divider);
        let position = match direction {
            Direction::Left | Direction::Up => start.saturating_sub(step),
            Direction::Right | Direction::Down => start.saturating_add(step),
        };
        self.set_ratio(index, geometry::ratio_at(&divider, position, sizes.line), out);
        self.pane_state.resizing = true;
    }

    /// A key was released (or the window lost the keyboard): a keyboard resize is stored.
    pub(super) fn end_resize(&mut self, out: &mut Vec<Action>) {
        if std::mem::take(&mut self.pane_state.resizing) {
            self.save_layout(out);
        }
    }

    /// The focused pane trades places with the next (`Right`) or previous pane, wrapping.
    fn swap(&mut self, direction: Direction, out: &mut Vec<Action>) {
        let Some(focused) = self.model.focused else { return };
        let Some(tree) = self.panes.tree_mut() else { return };
        let order = tree.sessions();
        let Some(at) = order.iter().position(|key| key.0 == focused.0) else { return };
        let count = order.len();
        let other = match direction {
            Direction::Right | Direction::Down => (at + 1) % count,
            Direction::Left | Direction::Up => (at + count - 1) % count,
        };
        if let Some(&other) = order.get(other)
            && tree.swap(SessionKey(focused.0), other)
        {
            self.save_layout(out);
        }
    }

    /// The keyboard form of dropping a pane on a neighbour's edge zone (`docs/09` §4 "Move
    /// pane", `FR-UI-014`): the focused pane goes to the `direction` side of its neighbour that
    /// way, when that neighbour has room for two panes.
    fn move_pane(&mut self, direction: Direction, out: &mut Vec<Action>) {
        let Some(focused) = self.model.focused else { return };
        self.end_zoom(out);
        let Some(target) = self.panes.geometry.neighbor(focused, direction) else { return };
        if self.can_split(target, axis_of(direction)) {
            let placement = Placement::Beside(direction);
            out.push(Action::PlacePane { session: focused, target, placement });
        } else {
            self.refuse(out);
        }
    }

    /// Stores the panes' layout when it differs from the project's (`FR-PROJ-005`).
    pub(super) fn save_layout(&mut self, out: &mut Vec<Action>) {
        // Without a stored layout the focused session alone is shown: nothing to store.
        let alone =
            self.model.layout.is_none() && matches!(self.panes.tree(), Some(Layout::Pane { .. }));
        if let Some(tree) = self.panes.tree()
            && !alone
            && self.model.layout.as_ref() != Some(tree)
        {
            out.push(Action::SaveLayout(tree.clone()));
        }
    }
}

/// The axis of a split on `direction`'s side.
pub(super) const fn axis_of(direction: Direction) -> Axis {
    match direction {
        Direction::Left | Direction::Right => Axis::Horizontal,
        Direction::Up | Direction::Down => Axis::Vertical,
    }
}
