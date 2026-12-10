//! The empty state (`docs/09` §2): with no project, the terminal area shows a centered card
//! *Create your first project* with *Choose folder(s)…* and *Quick terminal (no project)*.

use ferrum_render::Rect;

use crate::draw::{Canvas, TextSize, TextStyleSpec, UiText};
use crate::geometry::{Point, Scale};
use crate::strings;
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Look, Pointer, Rows};

/// A button of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmptyButton {
    /// *Choose folder(s)…*: the new-project dialog and the folder picker.
    ChooseFolders,
    /// *Quick terminal (no project)*.
    QuickTerminal,
}

/// The card's rectangle and its buttons'.
pub type Card = (Rect, [(EmptyButton, Rect); 2]);

/// The card for the terminal area `area`.
pub fn layout(area: Rect, scale: Scale, text: &UiText, row: u32) -> Card {
    let pad = scale.px(tokens::SPACING * 6);
    let widest = [strings::FIRST_PROJECT, strings::CHOOSE_FOLDERS, strings::QUICK_TERMINAL]
        .iter()
        .map(|label| text.width(label, TextSize::Title))
        .max()
        .unwrap_or_default();
    let width = widest.saturating_add(pad.saturating_mul(2));
    let gap = scale.px(tokens::SPACING * 2);
    let height = row.saturating_add(gap).saturating_mul(3).saturating_add(pad.saturating_mul(2));
    let top = area.height.saturating_sub(height) / 2;
    let card = crate::overlay::placed(area, (width, height), top);
    let mut rows = Rows::new(crate::geometry::inset(card, pad, pad), row, gap);
    let _title = rows.next_row();
    let buttons = [
        (EmptyButton::ChooseFolders, rows.next_row()),
        (EmptyButton::QuickTerminal, rows.next_row()),
    ];
    (card, buttons)
}

/// The button at `point`.
pub fn hit(buttons: &[(EmptyButton, Rect); 2], point: Point) -> Option<EmptyButton> {
    buttons.iter().find(|(_, rect)| point.is_in(*rect)).map(|(button, _)| *button)
}

/// Where the pointer and the keyboard are on the card's buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CardState {
    /// Under the pointer.
    pub hovered: Option<EmptyButton>,
    /// Held down by the pointer.
    pub pressed: Option<EmptyButton>,
    /// With the keyboard (its focus ring).
    pub focused: Option<EmptyButton>,
}

/// Paints the card, its buttons looking as `state` says (`docs/09` §10).
pub fn paint(canvas: &mut Canvas<'_, '_>, (card, buttons): Card, state: CardState) {
    form::panel(canvas, card);
    let chrome = canvas.theme.chrome;
    let pad = canvas.scale.px(tokens::SPACING * 6);
    let title = Rect { y: card.y.saturating_add(pad), height: buttons[0].1.height, ..card };
    let style =
        TextStyleSpec { size: TextSize::Title, weight: tokens::WEIGHT_PROJECT, color: chrome.text };
    let width = canvas.text.width(strings::FIRST_PROJECT, TextSize::Title);
    canvas.text(
        strings::FIRST_PROJECT,
        card.x.saturating_add(card.width.saturating_sub(width) / 2),
        title,
        style,
    );
    for (button, rect) in buttons {
        let (label, base) = match button {
            EmptyButton::ChooseFolders => (strings::CHOOSE_FOLDERS, ButtonLook::Primary),
            EmptyButton::QuickTerminal => (strings::QUICK_TERMINAL, ButtonLook::Plain),
        };
        let pointer = if state.pressed == Some(button) {
            Pointer::Down
        } else if state.hovered == Some(button) {
            Pointer::Over
        } else {
            Pointer::Away
        };
        form::button(canvas, rect, label, Look { base, pointer });
        if state.focused == Some(button) {
            canvas.focus_ring(rect);
        }
    }
}
