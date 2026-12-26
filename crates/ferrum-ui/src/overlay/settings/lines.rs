//! What the page of the settings shows now, row by row, from the table and the values: the
//! section chosen, or everything that matches the search.

use ferrum_config::{SettingValue, Settings, SpillThresholdLines};
use ferrum_render::Rgb;
use ferrum_render::font::EMBEDDED_FAMILY;

use crate::edit::settings::{Installed, SettingsNews, THEME_PREVIEW};
use crate::keymap::chord;
use crate::strings::settings::{self as text, Group, Kind, Section, Setting};
use crate::strings::transfer;
use crate::widgets::form::ButtonLook;

use super::{Id, Page, Place, SettingsPanel};

/// How a control looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Face {
    Button(String, ButtonLook),
    /// A text field, its text while it is not edited.
    Field(String),
    /// An item of a list.
    Item {
        label: String,
        colors: Option<[Rgb; THEME_PREVIEW]>,
        is_chosen: bool,
    },
}

/// A control and how it looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Cell {
    pub(super) id: Id,
    pub(super) face: Face,
    /// Characters it has room for; `None` fits a button's label and gives a field the rest of
    /// the row.
    pub(super) chars: Option<u32>,
}

impl Cell {
    pub(super) fn new(id: Id, face: Face) -> Self {
        Self { id, face, chars: None }
    }

    pub(super) fn button(id: Id, label: &str, look: ButtonLook) -> Self {
        Self::new(id, Face::Button(label.to_owned(), look))
    }
}

/// A row of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Line {
    Heading(String),
    Note(String),
    /// A setting: its name and description on the left, its controls on the right.
    Row {
        label: String,
        help: String,
        error: Option<String>,
        cells: Vec<Cell>,
    },
    /// Controls over the whole width.
    Cells(Vec<Cell>),
}

/// Characters of a number's field: the largest, 1000000, with room for the caret.
const NUMBER_CHARS: u32 = 9;

/// The fonts that can be chosen: the embedded one, then the system's.
pub(super) fn fonts(installed: &Installed) -> impl Iterator<Item = &str> {
    let system = installed.fonts.iter().map(String::as_str);
    std::iter::once(EMBEDDED_FAMILY).chain(system.filter(|name| *name != EMBEDDED_FAMILY))
}

/// Whether every word of `query` is in one of `texts`, whatever the case.
fn matches(query: &str, texts: &[&str]) -> bool {
    let mut words = query.split_whitespace().map(str::to_lowercase);
    words.all(|word| texts.iter().any(|text| text.to_lowercase().contains(&word)))
}

impl SettingsPanel {
    /// The rows to show.
    pub(super) fn lines(&self) -> Vec<Line> {
        let query = self.search.text().trim();
        if !query.is_empty() {
            return self.found_lines(query);
        }
        let section = match self.page {
            Page::Section(section) => section,
            Page::Profile(index) => return self.profile_page(index),
            Page::Recipe(project) => return self.recipe_page(project),
        };
        let mut lines = Vec::new();
        if section == Section::Keybindings {
            lines.push(Line::Heading(text::SHORTCUTS.to_owned()));
            lines.push(Line::Note(text::SHORTCUTS_HELP.to_owned()));
            lines.extend(self.shortcut_lines(|_| true));
        }
        for (at, group) in text::GROUPS.iter().enumerate().filter(|(_, g)| g.section == section) {
            lines.push(Line::Heading(group.title.to_owned()));
            self.group_lines(at, group, |_| true, &mut lines);
        }
        lines
    }

    fn found_lines(&self, query: &str) -> Vec<Line> {
        let mut lines = Vec::new();
        for (at, group) in text::GROUPS.iter().enumerate() {
            let before = lines.len();
            let names = [group.section.title(), group.title];
            let heading = text::PLACE.replace(text::A, names[0]).replace(text::B, names[1]);
            lines.push(Line::Heading(heading));
            let is_shown = |setting: &Setting| {
                let [section, title] = names;
                matches(query, &[section, title, setting.label, setting.help, setting.key])
            };
            self.group_lines(at, group, is_shown, &mut lines);
            if lines.len() == before + 1 {
                lines.truncate(before);
            }
        }
        let title = Section::Keybindings.title();
        let ordered: Vec<_> = query.split_whitespace().map(chord::in_order).collect();
        let ordered = ordered.join(" ");
        let shortcuts = self.shortcut_lines(|name| matches(&ordered, &[title, name]));
        if !shortcuts.is_empty() {
            let heading = text::PLACE.replace(text::A, title).replace(text::B, text::SHORTCUTS);
            lines.push(Line::Heading(heading));
            lines.extend(shortcuts);
        }
        if lines.is_empty() {
            lines.push(Line::Note(text::NO_MATCH.to_owned()));
        }
        lines
    }

    fn profile_page(&self, index: usize) -> Vec<Line> {
        let profile = self.settings.shells.profiles.get(index);
        let name = profile.map(|profile| profile.name.clone()).unwrap_or_default();
        let back = Cell::button(Id::Back, text::BACK, ButtonLook::Plain);
        let mut lines = vec![Line::Cells(vec![back]), Line::Heading(name)];
        for (at, setting) in text::PROFILE.iter().enumerate() {
            self.setting_lines(Place::Profile(at), setting, &mut lines);
        }
        lines
    }

    fn group_lines(
        &self,
        group: usize,
        table: &Group,
        is_shown: impl Fn(&Setting) -> bool,
        lines: &mut Vec<Line>,
    ) {
        for (at, setting) in table.settings.iter().enumerate().filter(|(_, s)| is_shown(s)) {
            self.setting_lines(Place::Setting(group, at), setting, lines);
        }
    }

    /// The row of `setting`, then its list when it is open.
    pub(super) fn setting_lines(&self, place: Place, setting: &Setting, lines: &mut Vec<Line>) {
        let error = self.refused.as_ref().filter(|(refused, _)| *refused == place);
        let mut help = setting.help.to_owned();
        if setting.key == "terminal.scrollback_lines" {
            help = text::BOTH.replace(text::A, &help);
            help = help.replace(text::B, &scrollback_memory(&self.settings));
        }
        if setting.kind == Kind::Ligatures {
            help = help.replace(text::A, self.font());
        }
        let label = match setting.kind {
            Kind::Fixed(value) => {
                text::PLACE.replace(text::A, setting.label).replace(text::B, value)
            }
            _ => setting.label.to_owned(),
        };
        lines.push(Line::Row {
            label,
            help,
            error: error.map(|(_, why)| why.clone()),
            cells: self.cells(place, setting.kind),
        });
        match setting.kind {
            Kind::Theme => {
                let items = self.theme_items(place);
                lines.extend(items.into_iter().map(|cell| Line::Cells(vec![cell])));
            }
            Kind::Font | Kind::DefaultProfile if self.open_list == Some(place) => {
                let items = if setting.kind == Kind::Font {
                    self.font_items(place)
                } else {
                    self.default_items(place)
                };
                lines.extend(items.into_iter().map(|cell| Line::Cells(vec![cell])));
            }
            Kind::Profiles => lines.extend(self.profile_lines()),
            Kind::Recent => lines.extend(self.recent_lines()),
            Kind::Recipes => lines.extend(self.recipe_lines()),
            _ => {}
        }
    }

    /// The controls on the right of a setting.
    fn cells(&self, place: Place, kind: Kind) -> Vec<Cell> {
        let field = || Cell::new(Id::Field(place), Face::Field(self.shown(place)));
        let value = self.value(place);
        match kind {
            Kind::Toggle | Kind::Ligatures => {
                let is_on = value == Some(SettingValue::Bool(true))
                    || kind == Kind::Ligatures && self.has_ligatures();
                let label = if is_on { text::ON } else { text::OFF };
                vec![Cell::button(Id::Toggle(place), label, selected(is_on))]
            }
            Kind::Whole(..) | Kind::Decimal(..) => vec![
                Cell::button(Id::Step(place, -1), text::LESS, ButtonLook::Plain),
                Cell { chars: Some(NUMBER_CHARS), ..field() },
                Cell::button(Id::Step(place, 1), text::MORE, ButtonLook::Plain),
            ],
            Kind::Choice(choices) => self.choice_cells(place, choices),
            Kind::Text | Kind::OptionalText | Kind::Words | Kind::Pairs | Kind::Color => {
                vec![field()]
            }
            Kind::Font | Kind::DefaultProfile => vec![self.list_button(place)],
            Kind::Theme | Kind::Profiles | Kind::Recent | Kind::Recipes | Kind::Fixed(_) => {
                Vec::new()
            }
            Kind::Button(act) => {
                vec![self.sure_button(Id::Button(place), text::button_of(act), text::RESET_SURE)]
            }
            Kind::File(_, label) => vec![
                field(),
                Cell::button(Id::Browse(place), transfer::BROWSE, ButtonLook::Plain),
                self.sure_button(Id::Button(place), label, text::IMPORT_SURE),
            ],
        }
    }

    /// One button per choice, the one in force selected.
    fn choice_cells(&self, place: Place, choices: &[(&str, &str)]) -> Vec<Cell> {
        let value = self.value(place);
        let is_value =
            |name: &str| matches!(&value, Some(SettingValue::Text(value)) if value == name);
        let cell = |(at, (name, label)): (usize, &(&str, &str))| {
            Cell::button(Id::Choice(place, at), label, selected(is_value(name)))
        };
        choices.iter().enumerate().map(cell).collect()
    }

    /// The button that opens the list of `place` and says what is chosen.
    fn list_button(&self, place: Place) -> Cell {
        let mut label = self.shown(place);
        if label.is_empty() {
            text::LOGIN_SHELL.clone_into(&mut label);
        }
        let is_open = self.open_list == Some(place);
        Cell::button(Id::List(place), &label, selected(is_open))
    }

    fn theme_items(&self, place: Place) -> Vec<Cell> {
        let item = |(at, theme): (usize, &crate::edit::settings::ThemeChoice)| {
            let is_chosen = theme.name == self.settings.appearance.theme;
            let (label, colors) = (theme.name.clone(), Some(theme.colors));
            Cell::new(Id::Pick(place, at), Face::Item { label, colors, is_chosen })
        };
        self.themes.iter().enumerate().map(item).collect()
    }

    fn font_items(&self, place: Place) -> Vec<Cell> {
        let family = &self.settings.appearance.font_family;
        let item = |(at, name): (usize, &str)| {
            let face =
                Face::Item { label: name.to_owned(), colors: None, is_chosen: name == family };
            Cell::new(Id::Pick(place, at), face)
        };
        fonts(&self.installed).enumerate().map(item).collect()
    }
}

/// How much memory full scrollback takes (`docs/09` §8 "with live RAM estimate"), from the
/// measurements of `docs/03` §2: the chunk being written and the one being compressed, 0.086 MB
/// each, and 39 bytes for each older line kept in memory (0.35 MB for 9 000 lines). Lines past
/// `performance.spill_threshold_lines` are on disk.
fn scrollback_memory(settings: &Settings) -> String {
    const RECENT_BYTES: u64 = 172_000;
    const RECENT_LINES: u64 = SpillThresholdLines::MIN as u64;
    const LINE_BYTES: u64 = 39;
    const SESSIONS: u64 = 10;
    let lines = u64::from(settings.terminal.scrollback_lines.get());
    let lines = lines.min(settings.performance.spill_threshold_lines.get().into());
    let bytes = RECENT_BYTES + lines.saturating_sub(RECENT_LINES) * LINE_BYTES;
    let tenths = |bytes: u64| {
        let tenths = bytes.div_ceil(100_000);
        format!("{}.{}", tenths / 10, tenths % 10)
    };
    text::SCROLLBACK_MEMORY
        .replace(text::A, &tenths(bytes))
        .replace(text::B, &tenths(bytes * SESSIONS))
}

/// What `news` says, and whether it is a problem.
pub(super) fn news_text(news: &SettingsNews) -> Option<(String, bool)> {
    use ferrum_config::ThemeImportError as Error;
    let (text, is_problem) = match news {
        SettingsNews::Themes(_)
        | SettingsNews::Installed(_)
        | SettingsNews::Recent(_)
        | SettingsNews::Recipe(..) => return None,
        SettingsNews::DaemonTooOld => (text::DAEMON_TOO_OLD, true),
        SettingsNews::ThemesImported(names) => {
            let text = match names.as_slice() {
                [name] => text::THEME_IMPORTED.replace(text::A, name),
                names => text::THEMES_IMPORTED.replace(text::A, &names.len().to_string()),
            };
            return Some((text, false));
        }
        SettingsNews::KeysImported(0) => (text::KEYS_IMPORTED, false),
        SettingsNews::KeysImported(count) => {
            return Some((text::KEYS_LEFT_OUT.replace(text::A, &count.to_string()), true));
        }
        SettingsNews::KeysExported => (text::KEYS_EXPORTED, false),
        SettingsNews::DiagnosticsCopied => (text::DIAGNOSTICS_COPIED, false),
        SettingsNews::NotSaved => (text::NOT_SAVED, true),
        SettingsNews::ChangedElsewhere => (text::CHANGED_ELSEWHERE, true),
        SettingsNews::Unreadable => (text::FILE_UNREADABLE, true),
        SettingsNews::KeysInvalid => (text::KEYS_INVALID, true),
        SettingsNews::NotWritten => (text::NOT_WRITTEN, true),
        SettingsNews::NotOpened => (text::NOT_OPENED, true),
        SettingsNews::Update(news, wait) => {
            let (text, is_problem) = text::update_text(news);
            return Some((text + &text::next_check(*wait), is_problem));
        }
        SettingsNews::ThemeRefused(why) => {
            let why = match why {
                Error::Unsupported => text::THEME_UNSUPPORTED,
                Error::MissingColors => text::THEME_MISSING,
                Error::Light => text::THEME_LIGHT,
                _ => text::THEME_SYNTAX,
            };
            (why, true)
        }
    };
    Some((text.to_owned(), is_problem))
}

/// How a control that is on or off looks.
fn selected(is_on: bool) -> ButtonLook {
    if is_on { ButtonLook::Selected } else { ButtonLook::Plain }
}
