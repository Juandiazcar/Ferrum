//! The card shown while there is no project: where it is and what its buttons do (`docs/09` §2).

use super::WindowView;
use crate::action::Action;
use crate::geometry::Point;
use crate::overlay::{Overlay, Reply};
use crate::widgets::empty::{self, Card, EmptyButton};

impl WindowView {
    /// The empty state's card and buttons, while there is no project (`docs/09` §2).
    pub(super) fn empty_card(&self) -> Option<Card> {
        (self.model.is_connected && self.model.projects.is_empty()).then(|| {
            empty::layout(self.layout.terminal, self.spec.scale, &self.text, self.row_height())
        })
    }

    /// A press on the empty state's card; `false` when it is not there.
    pub(super) fn empty_press(&mut self, point: Point, out: &mut Vec<Action>) -> bool {
        let Some((_, buttons)) = self.empty_card() else { return false };
        let Some(button) = empty::hit(&buttons, point) else { return false };
        self.layers.empty.pressed = Some(button);
        self.empty_activate(button, out);
        true
    }

    /// A click (or `Enter`/`Space`) on an empty state's button.
    pub(super) fn empty_activate(&mut self, button: EmptyButton, out: &mut Vec<Action>) {
        match button {
            EmptyButton::ChooseFolders => {
                self.open_new_project();
                let _open = self.with_overlay(out, |overlay, ctx| {
                    if let Overlay::NewProject(dialog) = overlay {
                        dialog.choose_folders(ctx);
                    }
                    Reply::Keep
                });
            }
            EmptyButton::QuickTerminal => out.push(Action::QuickTerminal),
        }
    }

    /// The pointer moved over the empty state's card.
    pub(super) fn hover_empty(&mut self, point: Point, out: &mut Vec<Action>) {
        let hovered = self.empty_card().and_then(|(_, buttons)| empty::hit(&buttons, point));
        if hovered != self.layers.empty.hovered {
            self.layers.empty.hovered = hovered;
            out.push(Action::Redraw);
        }
    }
}
