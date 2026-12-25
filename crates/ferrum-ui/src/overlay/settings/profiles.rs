//! The shell profiles in the settings (`FR-SESS-004`, `docs/09` §8 *Shells & profiles*): the
//! user's, the shells found on this computer, and a page with the fields of one.

use ferrum_config::{Change, Profile, SettingValue, Shells};

use crate::edit::settings::ShellChoice;
use crate::overlay::Ctx;
use crate::strings::settings as text;
use crate::widgets::form::ButtonLook;

use super::lines::{Cell, Face, Line};
use super::values::Refused;
use super::{Id, Page, Place, SettingsPanel};

const PROFILES: &str = "shells.profiles";
const DEFAULT: &str = "shells.default_profile";

/// Where the setting `name` of profile `index` is among the values shown.
pub(super) fn key(index: usize, name: &str) -> String {
    format!("{PROFILES}.{index}.{name}")
}

/// What `change` asks for besides when it names a profile: the default profile follows the name,
/// which no other profile may have.
pub(super) fn renamed(shells: &Shells, change: &Change) -> Result<Option<Change>, Refused> {
    let Change::EditProfile { was, key, value: Some(SettingValue::Text(name)) } = change else {
        return Ok(None);
    };
    if key != "name" {
        return Ok(None);
    }
    if shells.profiles.iter().any(|other| other.name == *name && other.name != was.name) {
        return Err(text::NAME_TAKEN.into());
    }
    let is_default = shells.default_profile.as_ref() == Some(&was.name);
    Ok(is_default.then(|| default_is(shells, Some(name.clone()))))
}

/// Makes `name` the default profile, if the default is still the one of `shells`.
fn default_is(shells: &Shells, name: Option<String>) -> Change {
    Change::Replace {
        key: DEFAULT.to_owned(),
        was: shells.default_profile.clone().map(SettingValue::Text),
        value: name.map(SettingValue::Text),
    }
}

/// The name of `profile`, after its icon.
fn label_of(profile: &Profile) -> String {
    match &profile.icon {
        Some(icon) => format!("{icon} {}", profile.name),
        None => profile.name.clone(),
    }
}

/// `wanted`, or with a number after it when a profile has that name.
fn free_name(shells: &Shells, wanted: &str) -> String {
    let is_free = |name: &String| shells.profiles.iter().all(|profile| profile.name != *name);
    let numbered = (2..).map(|number: u32| format!("{wanted} {number}"));
    std::iter::once(wanted.to_owned()).chain(numbered).find(is_free).unwrap_or_default()
}

impl SettingsPanel {
    /// The found shells that no profile runs.
    fn found(&self) -> impl Iterator<Item = &ShellChoice> {
        let profiles = &self.settings.shells.profiles;
        self.installed.shells.iter().filter(|shell| {
            !profiles.iter().any(|p| p.command == shell.command && p.args == shell.args)
        })
    }

    /// The choices of the default profile: the login shell, the user's profiles, the found
    /// shells.
    pub(super) fn default_items(&self, place: Place) -> Vec<Cell> {
        let shells = &self.settings.shells;
        let default = shells.default_profile.as_deref();
        let login = (text::LOGIN_SHELL.to_owned(), default.is_none());
        let own = shells.profiles.iter().map(|p| (label_of(p), default == Some(&*p.name)));
        let found = self.found().map(|s| (text::DETECTED.replace(text::A, &s.name), false));
        let items = std::iter::once(login).chain(own).chain(found).enumerate();
        items
            .map(|(at, (label, is_chosen))| {
                Cell::new(Id::Pick(place, at), Face::Item { label, colors: None, is_chosen })
            })
            .collect()
    }

    /// Item `at` of [`Self::default_items`] was chosen; a found shell becomes a profile.
    pub(super) fn pick_profile(&mut self, place: Place, at: usize, ctx: &mut Ctx<'_>) {
        let Some(at) = at.checked_sub(1) else {
            return self.change(place, vec![Change::reset(DEFAULT)], ctx);
        };
        let shells = &self.settings.shells;
        let (mut changes, name) = match shells.profiles.get(at) {
            Some(profile) => (Vec::new(), profile.name.clone()),
            None => match self.found().nth(at - shells.profiles.len()) {
                Some(shell) => {
                    let profile = self.added(shell);
                    let name = profile.name.clone();
                    (vec![Change::AddProfile(Box::new(profile))], name)
                }
                None => return,
            },
        };
        changes.push(Change::set(DEFAULT, SettingValue::Text(name)));
        self.change(place, changes, ctx);
    }

    /// A new profile that runs `shell`.
    fn added(&self, shell: &ShellChoice) -> Profile {
        let name = free_name(&self.settings.shells, &shell.name);
        let mut profile = Profile::new(name, &shell.command);
        profile.args.clone_from(&shell.args);
        profile
    }

    /// A button of the list of profiles.
    pub(super) fn profile_act(&mut self, id: Id, ctx: &mut Ctx<'_>) {
        // Where a refusal shows: the row of the list.
        let place = Place::PROFILES;
        match id {
            Id::EditProfile(index) => {
                self.show(Page::Profile(index));
                self.edit(Place::Profile(0));
            }
            Id::RemoveProfile(index) => {
                let shells = &self.settings.shells;
                let Some(profile) = shells.profiles.get(index).cloned() else { return };
                let is_default = shells.default_profile.as_ref() == Some(&profile.name);
                let default = is_default.then(|| default_is(shells, None));
                let removed = Change::RemoveProfile(Box::new(profile));
                let changes = std::iter::once(removed).chain(default).collect();
                self.change(place, changes, ctx);
                self.controls.ui.focused = Some(Id::AddProfile);
            }
            Id::AddShell(at) => {
                let added = self.found().nth(at).map(|shell| self.added(shell));
                if let Some(profile) = added {
                    self.change(place, vec![Change::AddProfile(Box::new(profile))], ctx);
                    self.controls.ui.focused = Some(Id::AddProfile);
                }
            }
            Id::AddProfile => {
                let index = self.settings.shells.profiles.len();
                let shell = self.installed.shells.first().cloned().unwrap_or_else(|| ShellChoice {
                    name: String::new(),
                    command: "sh".to_owned(),
                    args: Vec::new(),
                });
                let named = ShellChoice { name: text::NEW_PROFILE.to_owned(), ..shell };
                let profile = self.added(&named);
                self.change(place, vec![Change::AddProfile(Box::new(profile))], ctx);
                self.show(Page::Profile(index));
                self.edit(Place::Profile(0));
            }
            _ => {}
        }
    }

    /// The rows of the profiles and of what can be added.
    pub(super) fn profile_lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        for (at, profile) in self.settings.shells.profiles.iter().enumerate() {
            let remove = Id::RemoveProfile(at);
            lines.push(Line::Row {
                label: label_of(profile),
                help: profile.command.clone(),
                error: None,
                cells: vec![
                    Cell::button(Id::EditProfile(at), text::EDIT, ButtonLook::Plain),
                    self.sure_button(remove, text::REMOVE, text::REMOVE_SURE),
                ],
            });
        }
        let mut cells = vec![Cell::button(Id::AddProfile, text::NEW_PROFILE, ButtonLook::Plain)];
        cells.extend(self.found().enumerate().map(|(at, shell)| {
            let label = text::ADD_SHELL.replace(text::A, &shell.name);
            Cell::button(Id::AddShell(at), &label, ButtonLook::Plain)
        }));
        lines.push(Line::Cells(cells));
        lines
    }
}
