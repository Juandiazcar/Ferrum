//! What every overlay does with its controls (`docs/09` §10): the laid-out elements, the
//! control under the pointer, the one held down and the one with the keyboard; `Tab` and
//! `Shift+Tab` walk the controls in layout order (wrapping), `Enter` and `Space` act on the
//! focused one as a click does. A dialog taller than the window scrolls its body ([`Scroll`]).

use ferrum_render::Rect;

use super::sheet::Sheet;
use crate::draw::Canvas;
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, NamedKey};
use crate::widgets::form::{self, ButtonLook, Element, Focus, Interaction, Look, Step};

/// What a key asks of the controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyUse {
    /// Tab or Shift+Tab moved the keyboard.
    Moved,
    /// Enter or Space on a control that is not a text input: act on it.
    Activate,
    /// `Esc`.
    Close,
    /// Another key: the focused text input's, if any.
    Other,
}

/// The elements of an overlay and how the pointer and the keyboard are on them.
#[derive(Debug)]
pub(super) struct Controls<Id> {
    /// What is in view.
    pub(super) elements: Vec<Element<Id>>,
    /// Every control in layout order, when the body scrolls: also those out of view.
    order: Vec<Id>,
    pub(super) ui: Interaction<Id>,
}

impl<Id> Default for Controls<Id> {
    fn default() -> Self {
        Self { elements: Vec::new(), order: Vec::new(), ui: Interaction::default() }
    }
}

impl<Id: Copy + PartialEq> Controls<Id> {
    /// Takes the elements of a dialog: `title` above, `footer` below, and between them what
    /// `scroll` shows of `body` (laid out unscrolled).
    pub(super) fn place(
        &mut self,
        (scroll, sheet): (&mut Scroll, &Sheet),
        title: Element<Id>,
        (mut body, footer): (Vec<Element<Id>>, Vec<Element<Id>>),
    ) {
        self.order = body.iter().chain(&footer).filter_map(Element::id).collect();
        let focused =
            body.iter().find(|element| element.id().is_some_and(|id| self.ui.focused == Some(id)));
        let focused = focused.map(Element::rect);
        scroll.apply(&mut body, (sheet.body, sheet.content), focused);
        self.elements = vec![title];
        self.elements.extend(body);
        self.elements.extend(footer);
    }

    /// Moves the keyboard to the next or previous control, wherever the body is scrolled.
    pub(super) fn step(&mut self, step: Step) {
        if self.order.is_empty() {
            self.ui.step(self.elements.iter().filter_map(Element::id), step);
        } else {
            self.ui.step(self.order.iter().copied(), step);
        }
    }

    /// The control at `point`.
    pub(super) fn hit(&self, point: Point) -> Option<Id> {
        Element::hit(&self.elements, point)
    }

    /// The pointer moved; `true` when the look changed.
    pub(super) fn hover(&mut self, point: Point) -> bool {
        let hovered = self.hit(point);
        let changed = hovered != self.ui.hovered;
        self.ui.hovered = hovered;
        changed
    }

    /// The left button went down at `point`: the control there is held and gets the keyboard.
    pub(super) fn press(&mut self, point: Point) -> Option<Id> {
        let id = self.hit(point);
        self.ui.pressed = id;
        if id.is_some() {
            self.ui.focused = id;
        }
        id
    }

    /// The left button went up; `true` when a control was held.
    pub(super) fn release(&mut self) -> bool {
        self.ui.pressed.take().is_some()
    }

    /// What `event` asks; `is_input` tells the text inputs, which take Enter and Space.
    pub(super) fn key(&mut self, event: &KeyEvent<'_>, is_input: impl Fn(Id) -> bool) -> KeyUse {
        if event.state == KeyState::Released {
            return KeyUse::Other;
        }
        let on_input = self.ui.focused.is_some_and(&is_input);
        match event.key {
            Key::Named(NamedKey::Escape) => KeyUse::Close,
            Key::Named(NamedKey::Tab) => {
                self.step(form::step_of(event.modifiers));
                KeyUse::Moved
            }
            Key::Named(NamedKey::Enter) | Key::Char(' ')
                if self.ui.focused.is_some() && !on_input =>
            {
                KeyUse::Activate
            }
            _ => KeyUse::Other,
        }
    }

    /// Moves the keyboard to the next or previous control for which `among` holds (arrow keys
    /// on a row of swatches); `false` when the focused control is not one of them.
    pub(super) fn step_among(&mut self, step: Step, among: impl Fn(Id) -> bool) -> bool {
        let Some(focused) = self.ui.focused.filter(|id| among(*id)) else { return false };
        let ids: Vec<Id> =
            self.elements.iter().filter_map(Element::id).filter(|id| among(*id)).collect();
        let at = ids.iter().position(|id| *id == focused).unwrap_or_default();
        let next = match step {
            Step::Forward => at.saturating_add(1).min(ids.len().saturating_sub(1)),
            Step::Backward => at.saturating_sub(1),
        };
        self.ui.focused = ids.get(next).copied();
        true
    }

    /// The look of button `id` whose own look is `base`.
    pub(super) fn look(&self, id: Id, base: ButtonLook) -> Look {
        self.ui.look(id, base)
    }

    /// Whether `id` has the keyboard.
    pub(super) fn focus_of(&self, id: Id) -> Focus {
        self.ui.focus_of(id)
    }

    /// The rectangle of control `id`, as laid out.
    #[cfg(test)]
    pub(super) fn rect_of(&self, id: Id) -> Option<Rect> {
        self.elements.iter().find_map(|element| match element {
            Element::Control { rect, id: known } if *known == id => Some(*rect),
            _ => None,
        })
    }

    /// Paints the focus ring (text inputs show focus by their border).
    pub(super) fn paint_ring(&self, canvas: &mut Canvas<'_, '_>, is_input: impl Fn(Id) -> bool) {
        self.ui.paint_ring(canvas, &self.elements, is_input);
    }
}

/// The body of a dialog between its title and its buttons, scrolled when its rows do not fit
/// (`docs/09` §10: every control stays reachable). The keyboard's control is kept in view.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Scroll {
    /// Pixels scrolled.
    offset: u32,
    /// The body's rectangle, as last laid out.
    body: Rect,
    /// The height of everything in the body, unscrolled.
    content: u32,
    /// The height of its tallest row.
    row: u32,
    /// The keyboard's control (unscrolled) last brought into view: the wheel can move away
    /// from it until the keyboard moves again.
    revealed: Option<Rect>,
}

impl Scroll {
    /// Scrolls `elements` (laid out unscrolled from the top of `body`, `content` tall) so that
    /// `focused` (unscrolled) shows, and keeps those that fit.
    pub(super) fn apply<Id: Copy>(
        &mut self,
        elements: &mut Vec<Element<Id>>,
        (body, content): (Rect, u32),
        focused: Option<Rect>,
    ) {
        self.body = body;
        self.content = content;
        self.row = elements.iter().map(|element| element.rect().height).max().unwrap_or_default();
        let focused = focused.filter(|rect| rect.y >= body.y);
        if focused != self.revealed {
            self.revealed = focused;
            if let Some(rect) = focused {
                self.offset = form::reveal(rect, body, self.offset);
            }
        }
        self.offset = self.offset.min(content.saturating_sub(body.height));
        form::scroll_body(elements, body, self.offset);
    }

    /// The body's visible rectangle, as last laid out.
    #[cfg(test)]
    pub(super) fn body(&self) -> Rect {
        self.body
    }

    /// The wheel turned by `pixels` (up when negative) over the body; `true` when it moved.
    pub(super) fn wheel(&mut self, pixels: i32, point: Point) -> bool {
        point.is_in(self.body) && self.by(pixels)
    }

    /// Page Up (-1) and Page Down (1): text away from every control is within the keyboard's reach.
    /// Two pages share the height of a row: one that does not fit whole is not drawn, and is on
    /// the next page then.
    pub(super) fn page(&mut self, pages: i32) {
        let page = self.body.height.saturating_sub(self.row).max(1);
        let page = i32::try_from(page).unwrap_or(i32::MAX);
        let _moved = self.by(page.saturating_mul(pages));
    }

    fn by(&mut self, pixels: i32) -> bool {
        let max = self.content.saturating_sub(self.body.height);
        let offset = self.offset.saturating_add_signed(pixels).min(max);
        let moved = offset != self.offset;
        self.offset = offset;
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Modifiers, NamedKey};
    use crate::widgets::form::Pointer;

    fn controls() -> Controls<u8> {
        let control = |id, x| Element::Control { rect: Rect::new(x, 0, 10, 10), id };
        Controls { elements: vec![control(1, 0), control(2, 20)], ..Controls::default() }
    }

    #[test]
    fn hover_pressed_and_focus_show_on_the_control() {
        let look = |base, pointer| Look { base, pointer };
        let mut controls = controls();
        assert!(controls.hover(Point::new(25, 5)));
        for base in [ButtonLook::Plain, ButtonLook::Primary, ButtonLook::Selected] {
            assert_eq!(controls.look(2, base), look(base, Pointer::Over), "{base:?} hovered");
            assert_eq!(controls.look(1, base), look(base, Pointer::Away));
        }
        assert_eq!(controls.press(Point::new(5, 5)), Some(1));
        for base in [ButtonLook::Plain, ButtonLook::Primary, ButtonLook::Selected] {
            assert_eq!(controls.look(1, base), look(base, Pointer::Down), "{base:?} held down");
        }
        assert_eq!(controls.focus_of(1), Focus::Focused, "a press gives it the keyboard");
        assert!(controls.release());
        assert_eq!(controls.look(1, ButtonLook::Primary), look(ButtonLook::Primary, Pointer::Away));
    }

    #[test]
    fn tab_walks_both_ways_and_enter_or_space_act() {
        let mut controls = controls();
        let key = |key| KeyEvent::press(key, Modifiers::NONE);
        assert_eq!(controls.key(&key(Key::Named(NamedKey::Tab)), |_| false), KeyUse::Moved);
        assert_eq!(controls.ui.focused, Some(1));
        let back = KeyEvent::press(Key::Named(NamedKey::Tab), Modifiers::SHIFT);
        assert_eq!(controls.key(&back, |_| false), KeyUse::Moved);
        assert_eq!(controls.ui.focused, Some(2), "Shift+Tab wraps backwards");
        assert_eq!(controls.key(&key(Key::Char(' ')), |_| false), KeyUse::Activate);
        assert_eq!(controls.key(&key(Key::Named(NamedKey::Enter)), |id| id == 2), KeyUse::Other);
    }
}
