//! The settings (`docs/09` §8): the sections on the left, a search over all of them on top and
//! the settings of the page on the right, generated from the table in
//! [`strings::settings`](crate::strings::settings). A change is checked by the model and applies
//! at once; the app stores it. Everything here is made when the settings open and dropped when
//! they close.

mod act;
mod change;
mod files;
mod ids;
mod keyboard;
mod keys;
mod layout;
mod lines;
mod paint;
mod profiles;
mod recipes;
#[cfg(test)]
mod tests;
mod values;

use ferrum_config::{Change, Keybindings, SettingValue, Settings, ThemeFonts, Values};
use ferrum_render::Rect;

use super::controls::{Controls, Scroll};
use super::{Ctx, Reply};
use crate::action::Action;
use crate::edit::settings::{Installed, SettingsNews, SettingsRequest, ThemeChoice};
use crate::geometry::Point;
use crate::keymap::Keymap;
use crate::layout::Platform;
use crate::strings::settings::{self as text, Kind, Section, Setting};
use crate::text_input::{Cap, TextInput};
use crate::widgets::form::ButtonLook;
use ids::{Id, Page, Place};
use lines::Face;

/// Longest text of a field in bytes: the longest path or text `ferrum-project` stores.
const FIELD_BYTES: usize = ferrum_project::MAX_TEXT_BYTES;

/// Longest search in characters: longer than any name of a setting.
const SEARCH_CHARS: usize = 64;

/// The field being edited.
#[derive(Debug)]
struct Editing {
    place: Place,
    input: TextInput,
    /// Its text when the keyboard came.
    before: String,
}

/// The settings.
#[derive(Debug)]
pub(crate) struct SettingsPanel {
    pub(super) rect: Rect,
    platform: Platform,
    pub(crate) settings: Settings,
    values: Values,
    bindings: Keybindings,
    keymap: Keymap,
    /// The font the theme in use brings.
    theme_fonts: ThemeFonts,
    /// The themes to choose from.
    themes: Vec<ThemeChoice>,
    /// The fonts and shells to choose from.
    installed: Installed,
    projects: recipes::Projects,
    page: Page,
    search: TextInput,
    editing: Option<Editing>,
    /// Paths typed or picked for the file rows.
    paths: Vec<(Place, String)>,
    /// The row whose list is open.
    open_list: Option<Place>,
    /// The reset or removal pressed once.
    armed: Option<Id>,
    shortcut: keys::Edit,
    /// What a row says about its last change.
    refused: Option<(Place, String)>,
    /// What came of the last request; an error or not.
    news: Option<(String, bool)>,
    controls: Controls<Id>,
    /// Every control of the page, also those scrolled out of view, in the order `Tab` takes.
    order: Vec<Id>,
    faces: Vec<(Id, Face)>,
    sections: Scroll,
    scroll: Scroll,
}

impl SettingsPanel {
    /// The settings `settings` and shortcuts `bindings`, on the first page.
    pub(crate) fn new(
        platform: Platform,
        settings: &Settings,
        bindings: &Keybindings,
    ) -> Option<Self> {
        let mut controls = Controls::default();
        controls.ui.focused = Some(Id::Search);
        Some(Self {
            rect: Rect::default(),
            platform,
            // Fails only for a model that cannot be written as TOML, which a test excludes.
            values: Values::of(settings).ok()?,
            settings: settings.clone(),
            keymap: Keymap::new(platform, bindings),
            bindings: bindings.clone(),
            theme_fonts: ThemeFonts::default(),
            themes: Vec::new(),
            installed: Installed::default(),
            projects: recipes::Projects::default(),
            page: Page::Section(Section::Appearance),
            search: TextInput::new("", SEARCH_CHARS),
            editing: None,
            paths: Vec::new(),
            open_list: None,
            armed: None,
            shortcut: keys::Edit::None,
            refused: None,
            news: None,
            controls,
            order: Vec::new(),
            faces: Vec::new(),
            sections: Scroll::default(),
            scroll: Scroll::default(),
        })
    }

    /// The settings are others now: those on disk, or those of an import. What a control was
    /// made for may be gone, so none can be pressed before the page is laid out again.
    pub(crate) fn refresh(&mut self, settings: &Settings, bindings: &Keybindings) {
        if self.settings == *settings && self.bindings == *bindings {
            return;
        }
        let was = &self.settings.shells.profiles;
        if *was != settings.shells.profiles {
            self.armed = None; // a removal pressed once names a place in the old list
            if let Page::Profile(index) = self.page {
                let name = was.get(index).map(|profile| &profile.name);
                let mut now = settings.shells.profiles.iter();
                match now.position(|profile| Some(&profile.name) == name) {
                    Some(index) => self.page = Page::Profile(index),
                    None => self.show(Page::Section(Section::Shells)),
                }
            }
        }
        self.controls.elements.clear();
        self.adopt(settings, bindings);
    }

    /// The theme in use brings `fonts`.
    pub(crate) fn set_theme_fonts(&mut self, fonts: &ThemeFonts) {
        self.theme_fonts.clone_from(fonts);
    }

    /// Goes on with `settings` and `bindings`.
    fn adopt(&mut self, settings: &Settings, bindings: &Keybindings) {
        if let Ok(values) = Values::of(settings) {
            self.values = values;
        }
        self.settings = settings.clone();
        if self.bindings != *bindings {
            self.bindings = bindings.clone();
            self.keymap = Keymap::new(self.platform, bindings);
        }
    }

    /// What came of a request.
    pub(crate) fn news(&mut self, news: SettingsNews) {
        match news {
            SettingsNews::Themes(themes) => self.themes = themes,
            SettingsNews::Installed(installed) => self.installed = installed,
            SettingsNews::Recent(recent) => self.set_recent(recent),
            SettingsNews::Recipe(project, recipe) => self.recipe_told(project, recipe),
            news => {
                if news == SettingsNews::DaemonTooOld {
                    self.recipe_unknown();
                }
                self.news = lines::news_text(&news);
                return;
            }
        }
        self.controls.elements.clear(); // they stand for places in the old lists
    }

    /// Whether the next keys are a new shortcut.
    pub(crate) fn is_capturing(&self) -> bool {
        matches!(self.shortcut, keys::Edit::Capturing { .. })
    }

    fn show(&mut self, page: Page) {
        self.page = page;
        self.search = TextInput::new("", SEARCH_CHARS);
        (self.editing, self.refused, self.open_list) = (None, None, None);
        self.shortcut = keys::Edit::None;
        self.scroll = Scroll::default();
    }

    /// Shows the profile `name`, or the profiles when none has it.
    pub(crate) fn show_profile(&mut self, name: Option<&str>) {
        let mut profiles = self.settings.shells.profiles.iter();
        let at = profiles.position(|profile| Some(profile.name.as_str()) == name);
        self.show(at.map_or(Page::Section(Section::Shells), Page::Profile));
    }

    /// The index of the profile whose page is shown.
    #[cfg(test)]
    pub(crate) fn profile_shown(&self) -> Option<usize> {
        match self.page {
            Page::Profile(at) => Some(at),
            _ => None,
        }
    }

    /// Whether the control `id` is the chosen one of its group.
    fn is_chosen(&self, id: Id) -> bool {
        let face = self.faces.iter().find(|(known, _)| *known == id).map(|(_, face)| face);
        matches!(
            face,
            Some(Face::Item { is_chosen: true, .. } | Face::Button(_, ButtonLook::Selected))
        )
    }

    /// Whether the setting at `place` is a number.
    fn is_number(&self, place: Place) -> bool {
        matches!(self.value(place), Some(SettingValue::Int(_) | SettingValue::Float(_)))
    }

    fn setting(place: Place) -> Option<&'static Setting> {
        match place {
            Place::Setting(group, at) => text::GROUPS.get(group)?.settings.get(at),
            Place::Profile(at) => text::PROFILE.get(at),
            Place::Start(_, row) => text::START.get(row),
        }
    }

    /// The key of the setting at `place` in the file.
    fn key_of(&self, place: Place) -> String {
        let key = Self::setting(place).map_or("", |setting| setting.key);
        match (place, self.page) {
            (Place::Profile(_), Page::Profile(index)) => profiles::key(index, key),
            _ => key.to_owned(),
        }
    }

    fn value(&self, place: Place) -> Option<SettingValue> {
        if let Place::Start(at, row) = place {
            return self.start_value(at, row);
        }
        self.values.get(&self.key_of(place))
    }

    /// Applies `changes`, asked for at `place`.
    fn change(&mut self, place: Place, changes: Vec<Change>, ctx: &mut Ctx<'_>) {
        match self.settings.changed(&changes) {
            Ok(settings) => {
                self.refused = None;
                self.editing.take_if(|editing| editing.place == place);
                let bindings = self.bindings.clone();
                self.adopt(&settings, &bindings);
                ctx.out.push(Action::Settings(SettingsRequest::Change(changes)));
            }
            Err(_) => self.refused = Some((place, text::NOT_ALLOWED.to_owned())),
        }
    }

    fn set(&mut self, place: Place, value: SettingValue, ctx: &mut Ctx<'_>) {
        let change = self.change_of(place, Some(value));
        self.change(place, vec![change], ctx);
    }

    /// What makes the setting at `place` `value`: a profile is named by what it is now, and a
    /// list by what it holds, so neither is taken for another one in the file.
    fn change_of(&self, place: Place, value: Option<SettingValue>) -> Change {
        let key = Self::setting(place).map_or("", |setting| setting.key).to_owned();
        if let (Place::Profile(_), Page::Profile(index)) = (place, self.page) {
            let was = self.settings.shells.profiles.get(index).cloned().unwrap_or_default();
            return Change::EditProfile { was: Box::new(was), key, value };
        }
        match self.values.get(&key) {
            was @ Some(SettingValue::List(_) | SettingValue::Map(_)) => {
                Change::Replace { key, was, value }
            }
            _ => Change::Set { key, value },
        }
    }

    /// The text of the field `place` while it is not edited.
    fn shown(&self, place: Place) -> String {
        match Self::setting(place).map(|setting| setting.kind) {
            Some(Kind::File(..)) => {
                let known = self.paths.iter().find(|(known, _)| *known == place);
                known.map(|(_, path)| path.clone()).unwrap_or_default()
            }
            _ => values::shown(self.value(place).as_ref()),
        }
    }

    /// Gives the field `place` the keyboard, its text selected.
    fn edit(&mut self, place: Place) {
        self.refused.take_if(|(refused, _)| *refused != place);
        let before = self.shown(place);
        let mut input = TextInput::with_cap(&before, Cap::Bytes(FIELD_BYTES));
        input.select_all();
        self.editing = Some(Editing { place, input, before });
        self.controls.ui.focused = Some(Id::Field(place));
    }

    /// Takes the text of the field being edited; a refused one stays in it with the reason.
    /// `false` when it was refused.
    fn commit(&mut self, ctx: &mut Ctx<'_>) -> bool {
        let Some(editing) = &self.editing else { return true };
        let (place, typed) = (editing.place, editing.input.text().to_owned());
        let Some(setting) = Self::setting(place) else { return true };
        if let Kind::File(..) = setting.kind {
            self.paths.retain(|(known, _)| *known != place);
            self.paths.push((place, typed));
        } else if typed != editing.before {
            let value = values::parsed(setting.kind, &typed)
                .and_then(|value| values::checked(setting.key, value.as_ref()).map(|()| value))
                .and_then(|value| self.store(place, value, ctx));
            if let Err(values::Refused(why)) = value {
                self.refused = Some((place, why));
            }
            if self.refused.as_ref().is_some_and(|(refused, _)| *refused == place) {
                return false;
            }
        }
        self.editing = None;
        true
    }

    fn store(
        &mut self,
        place: Place,
        value: Option<SettingValue>,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), values::Refused> {
        if let Place::Start(at, row) = place {
            if row == 0 {
                self.checked_name(at, value.as_ref())?;
            }
            self.refused = None;
            self.set_start((at, row), value, ctx);
        } else {
            let changes = self.changes(place, value)?;
            self.change(place, changes, ctx);
        }
        Ok(())
    }

    /// What storing `value` at `place` changes: a profile's new name also where it is referred
    /// to.
    fn changes(
        &self,
        place: Place,
        value: Option<SettingValue>,
    ) -> Result<Vec<Change>, values::Refused> {
        let change = self.change_of(place, value);
        let default = profiles::renamed(&self.settings.shells, &change)?;
        Ok(std::iter::once(change).chain(default).collect())
    }

    pub(super) fn click(&mut self, point: Point, ctx: &mut Ctx<'_>) -> Reply {
        let Some(id) = self.controls.hit(point) else { return Reply::Keep };
        if self.editing.as_ref().is_some_and(|editing| Id::Field(editing.place) == id) {
            return Reply::Keep;
        }
        if !self.commit(ctx) {
            return Reply::Keep; // the field says why its text is refused
        }
        let _held = self.controls.press(point);
        self.act(id, ctx)
    }

    fn section(&self) -> Section {
        match self.page {
            Page::Section(section) => section,
            Page::Profile(_) => Section::Shells,
            Page::Recipe(_) => Section::Projects,
        }
    }

    pub(super) fn hover(&mut self, point: Point) -> bool {
        self.controls.hover(point)
    }

    pub(super) fn release(&mut self) -> bool {
        self.controls.release()
    }

    pub(super) fn wheel(&mut self, pixels: i32, point: Point) -> bool {
        self.sections.wheel(pixels, point) || self.scroll.wheel(pixels, point)
    }
}
