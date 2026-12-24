//! The notification of files set aside (`docs/09` §12 "Config corrupt") and of sessions without
//! history on disk (`docs/02` §10) in the window: the
//! pointer, the chrome's focus and two commands reach its buttons.

use super::WindowView;
use super::focus::FocusStop;
use crate::action::{Action, Command};
use crate::geometry::Point;
use crate::widgets::form::Interaction;
use crate::widgets::set_aside::SetAsideCard;
use crate::widgets::{Click, PointerButton};

/// The card, while there is something to tell, and what the pointer and the keyboard do on it.
#[derive(Debug, Default)]
pub(super) struct SetAside {
    pub(super) card: Option<SetAsideCard>,
    pub(super) state: Interaction<Command>,
}

impl WindowView {
    /// Makes the card anew: the model changed.
    pub(super) fn follow_set_aside(&mut self) {
        let card = SetAsideCard::of(&self.model.set_aside, &self.model.unspilled);
        let has = |command| card.iter().flat_map(SetAsideCard::buttons).any(|of| of == command);
        let state = &mut self.set_aside.state;
        state.hovered = state.hovered.filter(|command| has(*command));
        state.pressed = state.pressed.filter(|command| has(*command));
        let is_lost = matches!(self.focus, Some(FocusStop::SetAside(command)) if !has(command));
        self.set_aside.card = card;
        if is_lost {
            self.set_focus(None);
        }
    }

    /// Places the card over the end of the panes.
    pub(super) fn place_set_aside(&mut self) {
        let size = (self.spec.scale, self.row_height());
        if let Some(card) = &mut self.set_aside.card {
            card.lay_out((self.layout.terminal, self.layout.window), size, &self.text);
        }
    }

    /// The pointer moved to `point`, or left; whether the card has it.
    pub(super) fn hover_set_aside(&mut self, point: Option<Point>, out: &mut Vec<Action>) -> bool {
        let at = self.set_aside.card.as_ref().zip(point).filter(|(card, p)| p.is_in(card.rect()));
        let hovered = at.and_then(|(card, point)| card.hit(point));
        let is_over = at.is_some();
        if hovered != self.set_aside.state.hovered {
            self.set_aside.state.hovered = hovered;
            out.push(Action::Redraw);
        }
        is_over
    }

    /// A press on the card; `false` elsewhere.
    pub(super) fn set_aside_press(&mut self, click: Click, out: &mut Vec<Action>) -> bool {
        let card = self.set_aside.card.as_ref().filter(|card| click.point.is_in(card.rect()));
        let Some(card) = card else { return false };
        if click.button == PointerButton::Left
            && let Some(command) = card.hit(click.point)
        {
            self.set_aside.state.pressed = Some(command);
            out.extend([Action::Command(command), Action::Redraw]);
        }
        true
    }
}
