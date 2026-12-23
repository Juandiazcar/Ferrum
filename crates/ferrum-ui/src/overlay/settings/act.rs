//! What a click or a key on a control of the settings does, and which controls ask twice.

use super::keys;
use super::lines::Cell;
use super::{Ctx, Id, Page, Reply, SettingsPanel};
use crate::edit::settings::Act;
use crate::widgets::form::ButtonLook;

impl SettingsPanel {
    /// A click on `id`, or `Enter` or `Space` on it.
    pub(super) fn act(&mut self, id: Id, ctx: &mut Ctx<'_>) -> Reply {
        let is_sure = self.armed.take() == Some(id) || !self.discards(id);
        self.news = None;
        if !is_sure {
            (self.armed, self.shortcut) = (Some(id), keys::Edit::None);
            return Reply::Keep;
        }
        if matches!(id, Id::Shortcut(_) | Id::ResetShortcut(_) | Id::UseHere | Id::KeepOther) {
            self.shortcut_act(id, ctx);
            return Reply::Keep;
        }
        self.shortcut = keys::Edit::None;
        match id {
            Id::Search | Id::Shortcut(_) | Id::ResetShortcut(_) | Id::UseHere | Id::KeepOther => {}
            Id::Section(section) => self.show(Page::Section(section)),
            Id::Back => self.back(),
            Id::Done => return Reply::Close,
            Id::ResetSection => self.reset(Some(self.section()), ctx),
            Id::ResetAll => self.reset(None, ctx),
            Id::Field(place) => self.edit(place),
            Id::List(place) => {
                self.open_list = if self.open_list == Some(place) { None } else { Some(place) };
            }
            Id::Toggle(_) | Id::Step(..) | Id::Choice(..) | Id::Pick(..) => self.adjust(id, ctx),
            Id::Browse(place) => self.browse(place, ctx),
            Id::Button(place) => return self.button(place, ctx),
            Id::EditProfile(_) | Id::RemoveProfile(_) | Id::AddProfile | Id::AddShell(_) => {
                self.profile_act(id, ctx);
            }
            Id::Recent(_) => {
                self.recipe_act(id, ctx);
                return Reply::Close;
            }
            Id::EditRecipe(_)
            | Id::Arrange(_)
            | Id::NextRoot(_)
            | Id::RemoveStart(_)
            | Id::AddStart => self.recipe_act(id, ctx),
        }
        Reply::Keep
    }

    /// Whether `id` takes away what the user made, with no way back: it asks for a second press.
    pub(super) fn discards(&self, id: Id) -> bool {
        match id {
            Id::ResetSection
            | Id::ResetAll
            | Id::RemoveProfile(_)
            | Id::RemoveStart(_)
            | Id::ResetShortcut(_) => true,
            Id::Button(place) => match Self::act_of(place) {
                Some(Act::ResetKeys) => true,
                Some(Act::ImportKeys) => self.path_of(place).is_absolute(),
                _ => false,
            },
            _ => false,
        }
    }

    /// `label`, or `sure` once `id` was pressed and waits for the second press.
    pub(super) fn sure_button(&self, id: Id, label: &str, sure: &str) -> Cell {
        if self.armed == Some(id) {
            return Cell::button(id, sure, ButtonLook::Primary);
        }
        Cell::button(id, label, ButtonLook::Plain)
    }

    /// Goes back to the section of the page shown, on the control that opened it.
    fn back(&mut self) {
        self.controls.ui.focused = Some(match self.page {
            Page::Recipe(project) => Id::EditRecipe(project),
            _ => Id::AddProfile,
        });
        self.show(Page::Section(self.section()));
    }
}
