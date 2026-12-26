//! The keyboard in the settings (`docs/09` §10): `Tab` walks everything, also what is scrolled
//! out of view, stopping once at a list, at a row of choices and at the sections; the arrows
//! walk inside those.

use crate::action::Action;
use crate::input::{Key, KeyEvent, KeyState, NamedKey};
use crate::overlay::controls::KeyUse;
use crate::overlay::{Ctx, Reply};
use crate::strings::settings::Kind;
use crate::text_input::{TextInput, TextOutcome};
use crate::widgets::form::{self, Step};

use super::{Id, Page, SettingsPanel};

impl SettingsPanel {
    /// A key.
    pub(in crate::overlay) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        if self.is_capturing() {
            self.capture(event, ctx);
            return Reply::Keep;
        }
        if event.state == KeyState::Released {
            return Reply::Keep;
        }
        if let Key::Named(NamedKey::Tab) = event.key {
            // A refused text keeps the keyboard, with its reason.
            if self.commit(ctx) {
                self.tab(form::step_of(event.modifiers));
            }
            return Reply::Keep;
        }
        match self.controls.key(event, |id| matches!(id, Id::Search | Id::Field(_))) {
            KeyUse::Close => return self.escape(),
            // A held key acts once: the second press of a reset is the one that resets.
            KeyUse::Activate if event.state == KeyState::Repeated => return Reply::Keep,
            KeyUse::Activate => {
                return self.controls.ui.focused.map_or(Reply::Keep, |id| self.act(id, ctx));
            }
            KeyUse::Moved | KeyUse::Other => {}
        }
        if !self.arrow(event, ctx) {
            self.field_key(event, ctx);
        }
        Reply::Keep
    }

    /// Gives the keyboard to the control after or before the one that has it.
    fn tab(&mut self, step: Step) {
        let focused = self.controls.ui.focused;
        let stops: Vec<Id> =
            self.order.iter().copied().filter(|id| self.is_stop(*id, focused)).collect();
        let at = focused.and_then(|focused| stops.iter().position(|id| *id == focused));
        let last = stops.len().saturating_sub(1);
        let next = match (at, step) {
            (None, Step::Forward) => 0,
            (Some(at), Step::Forward) => {
                if at >= last {
                    0
                } else {
                    at + 1
                }
            }
            (None | Some(0), Step::Backward) => last,
            (Some(at), Step::Backward) => at - 1,
        };
        self.focus(stops.get(next).copied());
    }

    fn focus(&mut self, id: Option<Id>) {
        self.armed = None;
        self.controls.ui.focused = id;
        if let Some(Id::Field(place)) = id {
            self.edit(place);
        }
    }

    /// Whether `Tab` stops at `id`: of controls that belong together, only at the chosen one, or
    /// at the first when none is.
    fn is_stop(&self, id: Id, focused: Option<Id>) -> bool {
        if focused == Some(id) || !is_grouped(id) {
            return true;
        }
        let mut group = self.order.iter().copied().filter(|other| is_together(id, *other));
        let first = group.next();
        let chosen = first.into_iter().chain(group).find(|id| self.is_chosen(*id));
        chosen.or(first) == Some(id)
    }

    /// Moves the keyboard to the neighbour of the focused control in its group.
    fn walk(&mut self, step: Step) {
        let Some(focused) = self.controls.ui.focused else { return };
        let group: Vec<Id> =
            self.order.iter().copied().filter(|id| is_together(focused, *id)).collect();
        let at = group.iter().position(|id| *id == focused).unwrap_or_default();
        let next = match step {
            Step::Forward => at.saturating_add(1).min(group.len().saturating_sub(1)),
            Step::Backward => at.saturating_sub(1),
        };
        self.focus(group.get(next).copied());
    }

    /// `Esc` gives up the text being edited, then the search, then closes.
    fn escape(&mut self) -> Reply {
        let changed = |editing: &mut super::Editing| editing.input.text() != editing.before;
        if let Some(editing) = self.editing.take_if(changed) {
            self.refused = None;
            self.edit(editing.place);
        } else if !self.search.text().is_empty() {
            self.search = TextInput::new("", super::SEARCH_CHARS);
            self.focus(Some(Id::Search));
        } else {
            return Reply::Close;
        }
        Reply::Keep
    }

    /// The arrows walk the sections, the choices of a setting and its list, and step a number;
    /// Page Up and Page Down scroll. `true` when the key was one.
    fn arrow(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> bool {
        let Key::Named(key) = event.key else { return false };
        let step = match key {
            NamedKey::PageUp | NamedKey::PageDown => {
                self.scroll.page(if key == NamedKey::PageUp { -1 } else { 1 });
                return true;
            }
            NamedKey::Up | NamedKey::Left => Step::Backward,
            NamedKey::Down | NamedKey::Right => Step::Forward,
            _ => return false,
        };
        let is_vertical = matches!(key, NamedKey::Up | NamedKey::Down);
        match self.controls.ui.focused {
            Some(Id::Section(_)) if is_vertical => {
                self.walk(step);
                if let Some(Id::Section(section)) = self.controls.ui.focused {
                    self.show(Page::Section(section));
                }
            }
            Some(Id::Choice(..) | Id::Pick(..) | Id::Recent(_) | Id::Arrange(_)) => self.walk(step),
            Some(Id::Field(place)) if is_vertical && self.is_number(place) => {
                if self.commit(ctx) {
                    let steps = if step == Step::Forward { -1 } else { 1 };
                    self.adjust(Id::Step(place, steps), ctx);
                    self.edit(place);
                }
            }
            _ => return false,
        }
        true
    }

    /// A key for the text input with the keyboard.
    fn field_key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) {
        let platform = ctx.platform;
        if event.key != Key::Named(NamedKey::Enter) {
            self.armed = None; // what was asked was about the text as it was
        }
        let Some(input) = self.focused_input() else { return };
        match input.handle_key(event, platform) {
            TextOutcome::Submit if event.state == KeyState::Pressed => self.submit(ctx),
            TextOutcome::Copy(text) => ctx.out.push(Action::CopyText(text)),
            TextOutcome::PasteRequested(input) => ctx.out.push(Action::PasteText(input)),
            _ => {}
        }
    }

    /// Enter in a field: its text is taken, and a path is used as the button of its row does.
    fn submit(&mut self, ctx: &mut Ctx<'_>) {
        let Some(Id::Field(place)) = self.controls.ui.focused else { return };
        if !self.commit(ctx) {
            return;
        }
        self.edit(place); // the field keeps the keyboard, and shows it
        if let Some(Kind::File(..)) = Self::setting(place).map(|setting| setting.kind) {
            let _keep = self.act(Id::Button(place), ctx);
        }
    }

    /// The text input with the keyboard.
    pub(in crate::overlay) fn focused_input(&mut self) -> Option<&mut TextInput> {
        match self.controls.ui.focused? {
            Id::Search => Some(&mut self.search),
            Id::Field(_) => self.editing.as_mut().map(|editing| &mut editing.input),
            _ => None,
        }
    }
}

/// Whether `id` is one of several controls that are one stop of `Tab`.
fn is_grouped(id: Id) -> bool {
    matches!(id, Id::Section(_) | Id::Choice(..) | Id::Pick(..) | Id::Recent(_) | Id::Arrange(_))
}

/// Whether `a` and `b` belong to the same group.
fn is_together(a: Id, b: Id) -> bool {
    match (a, b) {
        (Id::Section(_), Id::Section(_))
        | (Id::Recent(_), Id::Recent(_))
        | (Id::Arrange(_), Id::Arrange(_)) => true,
        (Id::Choice(a, _), Id::Choice(b, _)) | (Id::Pick(a, _), Id::Pick(b, _)) => a == b,
        _ => false,
    }
}
