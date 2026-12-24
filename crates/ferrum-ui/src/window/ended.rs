//! Sessions with no program in the window (`FR-SESS-006`, `docs/09` §12): their panes are dimmed
//! and end in a card, whose buttons the pointer, the chrome's focus and the *Restart ended
//! session* command reach.

use ferrum_proto::SessionId;

use super::WindowView;
use super::focus::FocusStop;
use crate::action::Action;
use crate::geometry::Point;
use crate::layout::panes::Sizes;
use crate::widgets::ended::{Details, EndedButton, EndedCard, EndedId};
use crate::widgets::form::Interaction;

/// The cards of the panes and what the pointer and the keyboard do on them.
#[derive(Debug, Default)]
pub(super) struct Ended {
    pub(super) cards: Vec<EndedCard>,
    pub(super) state: Interaction<EndedId>,
    /// The session whose card the pointer is on.
    over: Option<SessionId>,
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
    /// are laid out with `sizes` and `border`.
    pub(super) fn reserve_ended(&mut self, sizes: Sizes, border: u32) {
        let (size, text) = ((self.spec.scale, self.row_height()), &self.text);
        let cards = &self.ended.cards;
        let height =
            |id, room| cards.iter().find(|c| c.session() == id).map(|c| c.height(room, size, text));
        if self.panes.set_footers((self.layout.terminal, sizes, border), height) {
            self.layers.repaint_all = true;
        }
    }

    /// The card whose text its pane has no room for and is shown in a panel over the window, and
    /// that panel: the one the pointer or the keyboard is on, else the focused pane's.
    pub(super) fn ended_details(&self) -> Option<(&EndedCard, Details)> {
        let focused = self.ended.state.focused.map(|(session, _)| session);
        let session = self.ended.over.or(focused).or(self.model.focused)?;
        let card = self.ended.shown().find(|card| card.session() == session)?;
        let size = (self.spec.scale, self.row_height());
        (!card.is_whole()).then(|| (card, card.details(self.layout.window, size, &self.text)))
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
        let card = point.and_then(|point| self.ended.cards.iter().find(|c| c.contains(point)));
        let hovered = card.zip(point).and_then(|(card, point)| card.hit(point));
        let over = card.map(EndedCard::session);
        if (hovered, over) != (self.ended.state.hovered, self.ended.over) {
            (self.ended.state.hovered, self.ended.over) = (hovered, over);
            out.push(Action::Redraw);
        }
        over.is_some()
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
