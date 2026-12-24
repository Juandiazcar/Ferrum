//! Sessions with no program in the window (`FR-SESS-006`, `docs/09` §12): their panes are dimmed
//! and end in a card, whose buttons the pointer, the chrome's focus and the *Restart ended
//! session* command reach.

use super::WindowView;
use super::focus::FocusStop;
use crate::action::Action;
use crate::geometry::Point;
use crate::widgets::ended::{EndedButton, EndedCard, EndedId};
use crate::widgets::form::Interaction;

/// The cards of the panes and what the pointer and the keyboard do on them.
#[derive(Debug, Default)]
pub(super) struct Ended {
    pub(super) cards: Vec<EndedCard>,
    pub(super) state: Interaction<EndedId>,
}

impl Ended {
    /// The cards on screen: a zoomed pane hides those of the others.
    pub(super) fn shown(&self) -> impl Iterator<Item = &EndedCard> {
        self.cards.iter().filter(|card| !card.is_hidden())
    }
}

impl WindowView {
    /// Makes the cards of the panes' sessions anew: the model changed.
    pub(super) fn follow_ended(&mut self) {
        let entries = self.panes.sessions().filter_map(|id| self.model.session(id));
        self.ended.cards = entries.filter_map(|(_, entry)| EndedCard::of(entry)).collect();
    }

    /// Gives the panes of ended sessions their look and the room of their card; before the panes
    /// are laid out.
    pub(super) fn reserve_ended(&mut self) {
        let (scale, row) = (self.spec.scale, self.row_height());
        let cards = &self.ended.cards;
        let height =
            |id| cards.iter().find(|card| card.session() == id).map(|card| card.height(scale, row));
        if self.panes.set_footers(height) {
            self.layers.repaint_all = true;
        }
    }

    /// Places the cards under the panes' rows.
    pub(super) fn place_ended(&mut self) {
        let size = (self.spec.scale, self.row_height());
        for card in &mut self.ended.cards {
            card.lay_out(self.panes.footer_of(card.session()), size, &self.text);
        }
        if let Some(FocusStop::Ended(id)) = self.focus
            && !self.ended.shown().any(|card| card.buttons().any(|button| button == id))
        {
            self.set_focus(None); // the keyboard never is on a card that is not shown
        }
    }

    /// The pointer moved to `point`, or left; whether a card has it.
    pub(super) fn hover_ended(&mut self, point: Option<Point>, out: &mut Vec<Action>) -> bool {
        let cards = &self.ended.cards;
        let hovered = point.and_then(|point| cards.iter().find_map(|card| card.hit(point)));
        if hovered != self.ended.state.hovered {
            self.ended.state.hovered = hovered;
            out.push(Action::Redraw);
        }
        point.is_some_and(|point| cards.iter().any(|card| card.contains(point)))
    }

    /// A left press on a card; `false` elsewhere.
    pub(super) fn ended_press(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        let Some(card) = self.ended.cards.iter().find(|card| card.contains(point)) else {
            return false;
        };
        let (session, button) = (card.session(), card.hit(point));
        self.focus_pane(session, out);
        if let Some(button) = button {
            self.ended.state.pressed = Some(button);
            Self::ended_activate(button, out);
        }
        out.push(Action::Redraw);
        true
    }

    /// A click (or `Enter`/`Space`) on a card's button.
    pub(super) fn ended_activate((session, button): EndedId, out: &mut Vec<Action>) {
        out.push(match button {
            EndedButton::Restart => Action::RestartSession(session),
            EndedButton::Close => Action::CloseSession(session),
            EndedButton::EditProfile => Action::EditProfile(session),
        });
    }

    /// Whether the focused session has no program.
    pub(super) fn is_focused_ended(&self) -> bool {
        let focused = self.model.focused;
        self.ended.cards.iter().any(|card| Some(card.session()) == focused)
    }

    /// *Restart ended session*; nothing while its program runs.
    pub(super) fn restart_focused(&self, out: &mut Vec<Action>) {
        if let Some(session) = self.model.focused.filter(|_| self.is_focused_ended()) {
            out.push(Action::RestartSession(session));
        }
    }
}
