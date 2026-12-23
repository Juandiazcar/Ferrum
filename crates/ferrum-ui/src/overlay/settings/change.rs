//! What the controls of a setting do to it: turn, step, choose, put back.

use ferrum_config::{Change, SettingValue};

use crate::action::Action;
use crate::edit::settings::SettingsRequest;
use crate::overlay::Ctx;
use crate::strings::settings::{self as text, Kind, Section, Setting};

use super::{Id, Page, Place, SettingsPanel, lines, values};

impl SettingsPanel {
    /// A control that changes its setting at once.
    pub(super) fn adjust(&mut self, id: Id, ctx: &mut Ctx<'_>) {
        match id {
            Id::Toggle(place)
                if Self::setting(place).is_some_and(|row| row.kind == Kind::Ligatures) =>
            {
                self.set(place, SettingValue::List(self.other_ligatures()), ctx);
            }
            Id::Toggle(place) => {
                let is_on = self.value(place) == Some(SettingValue::Bool(true));
                self.set(place, SettingValue::Bool(!is_on), ctx);
            }
            Id::Step(place, steps) => {
                let kind = Self::setting(place).map(|setting| setting.kind);
                let next = kind.zip(self.value(place));
                let next = next.and_then(|(kind, value)| values::stepped(kind, &value, steps));
                if let Some(next) = next.filter(|next| self.value(place).as_ref() != Some(next)) {
                    self.set(place, next, ctx);
                }
            }
            Id::Choice(place, at) => {
                if let Some(Setting { kind: Kind::Choice(choices), .. }) = Self::setting(place)
                    && let Some((value, _)) = choices.get(at)
                {
                    self.set(place, SettingValue::Text((*value).to_owned()), ctx);
                }
            }
            Id::Pick(place, at) => self.pick(place, at, ctx),
            _ => {}
        }
    }

    /// The name of the font in use: the user's, or the one the theme brings.
    pub(crate) fn font(&self) -> &str {
        self.theme_fonts.family(&self.settings.appearance)
    }

    /// Whether ligatures are on for the font in use.
    pub(super) fn has_ligatures(&self) -> bool {
        let fonts = &self.settings.appearance.ligature_fonts;
        fonts.iter().any(|font| font.eq_ignore_ascii_case(self.font()))
    }

    /// The fonts with ligatures once they are turned on, or off, for the font in use. The others
    /// keep theirs.
    fn other_ligatures(&self) -> Vec<String> {
        let (font, mut fonts) = (self.font(), self.settings.appearance.ligature_fonts.clone());
        if self.has_ligatures() {
            fonts.retain(|known| !known.eq_ignore_ascii_case(font));
        } else {
            fonts.push(font.to_owned());
        }
        fonts
    }

    /// Item `at` of the row's list was chosen.
    pub(super) fn pick(&mut self, place: Place, at: usize, ctx: &mut Ctx<'_>) {
        let name = match Self::setting(place).map(|setting| setting.kind) {
            Some(Kind::Theme) => self.themes.get(at).map(|theme| theme.name.clone()),
            Some(Kind::Font) => lines::fonts(&self.installed).nth(at).map(str::to_owned),
            Some(Kind::DefaultProfile) => return self.pick_profile(place, at, ctx),
            _ => None,
        };
        if let Some(name) = name {
            self.set(place, SettingValue::Text(name), ctx);
        }
    }

    /// Puts every setting of `section` (`None`: of every section, and the shortcuts) back.
    pub(super) fn reset(&mut self, section: Option<Section>, ctx: &mut Ctx<'_>) {
        (self.refused, self.editing) = (None, None);
        let is_in = |group: &&text::Group| section.is_none_or(|section| section == group.section);
        let settings = text::GROUPS.iter().filter(is_in).flat_map(|group| group.settings);
        let own = |kind| matches!(kind, Kind::Fixed(_) | Kind::Profiles);
        let mut changes: Vec<Change> = settings
            .clone()
            .filter(|setting| !setting.key.is_empty() && !own(setting.kind))
            .map(|setting| Change::reset(setting.key))
            .collect();
        if settings.into_iter().any(|setting| setting.kind == Kind::Profiles) {
            let profiles = self.settings.shells.profiles.iter().cloned();
            changes.extend(profiles.map(|profile| Change::RemoveProfile(Box::new(profile))));
        }
        if !changes.is_empty() {
            self.change(Place::Setting(0, 0), changes, ctx);
        }
        if section.is_none_or(|section| section == Section::Keybindings) {
            ctx.out.push(Action::Settings(SettingsRequest::ResetKeys));
        }
        if let Page::Profile(_) = self.page {
            self.show(Page::Section(Section::Shells));
        }
    }
}
