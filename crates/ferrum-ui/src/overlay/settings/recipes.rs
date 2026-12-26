//! The projects in the settings (`docs/09` §8 *Projects*): the ones opened last, and the startup
//! recipe of each (`FR-PROJ-007`), on a page of its own. The daemon has the recipes: one is read
//! when its page opens, and a change names the recipe it was made to, so what another window
//! changed meanwhile is shown instead of being overwritten.

use ferrum_config::SettingValue;
use ferrum_proto::{Arrangement, List, ProjectId, StoredRecipe, StoredStart, Text};

use crate::action::Action;
use crate::edit::ProjectEdit;
use crate::edit::settings::{RecipeEdit, SettingsRequest};
use crate::model::{Model, ProjectEntry};
use crate::overlay::Ctx;
use crate::strings::settings::{self as text, Section};
use crate::widgets::form::ButtonLook;

use super::lines::{Cell, Face, Line};
use super::values::Refused;
use super::{Id, Page, Place, SettingsPanel};

/// A project as far as the settings show it.
#[derive(Debug)]
struct Known {
    id: ProjectId,
    name: String,
    roots: Vec<String>,
}

impl Known {
    fn is(&self, entry: &ProjectEntry) -> bool {
        self.id == entry.id && self.name == entry.name && self.roots == entry.roots
    }
}

/// What the settings know of the projects.
#[derive(Debug, Default)]
pub(super) struct Projects {
    known: Vec<Known>,
    /// The projects opened last, the newest first.
    recent: Vec<ProjectId>,
    recipe: Shown,
    /// The projects of the requests the daemon did not answer yet.
    asked: Vec<ProjectId>,
}

/// The recipe on the page.
#[derive(Debug, Default)]
struct Shown {
    recipe: Option<StoredRecipe>,
    /// The daemon told it.
    is_read: bool,
}

impl SettingsPanel {
    /// Follows the projects of `model`.
    pub(in crate::overlay) fn follow(&mut self, model: &Model) {
        let known = &self.projects.known;
        let is_same = known.len() == model.projects.len()
            && known.iter().zip(&model.projects).all(|(known, entry)| known.is(entry));
        if !is_same {
            let known = |entry: &ProjectEntry| Known {
                id: entry.id,
                name: entry.name.clone(),
                roots: entry.roots.clone(),
            };
            self.projects.known = model.projects.iter().map(known).collect();
            self.controls.elements.clear(); // they stand for the old projects
        }
        if !model.is_connected {
            self.projects.asked.clear(); // no answer comes any more
        }
        if let Page::Recipe(id) = self.page
            && (!model.is_connected || self.known(id).is_none())
        {
            self.show(Page::Section(Section::Projects));
        }
    }

    fn known(&self, id: ProjectId) -> Option<&Known> {
        self.projects.known.iter().find(|project| project.id == id)
    }

    pub(super) fn set_recent(&mut self, recent: Vec<ProjectId>) {
        self.projects.recent = recent;
    }

    /// The daemon told the recipe of `project`, asked for or as it is after a change.
    pub(super) fn recipe_told(&mut self, project: ProjectId, recipe: Option<StoredRecipe>) {
        let asked = &mut self.projects.asked;
        if let Some(at) = asked.iter().position(|id| *id == project) {
            asked.remove(at);
        }
        // An answer to an older request does not take the newer one back.
        let is_last = !asked.contains(&project);
        let shown = &mut self.projects.recipe;
        if self.page != Page::Recipe(project)
            || !is_last
            || (shown.is_read && shown.recipe == recipe)
        {
            return;
        }
        let was_read = std::mem::replace(&mut shown.is_read, true);
        shown.recipe = recipe;
        // What is being edited or removed may be another session now.
        (self.editing, self.armed, self.refused) = (None, None, None);
        if was_read {
            self.news = Some((text::RECIPE_CHANGED.to_owned(), true));
        }
    }

    /// The running daemon cannot tell a recipe.
    pub(super) fn recipe_unknown(&mut self) {
        self.projects.asked.clear();
        if let Page::Recipe(_) = self.page {
            self.show(Page::Section(Section::Projects));
        }
    }

    fn starts(&self) -> &[StoredStart] {
        self.projects.recipe.recipe.as_ref().map_or(&[], |recipe| recipe.sessions.as_slice())
    }

    /// What field `row` of session `at` holds.
    pub(super) fn start_value(&self, at: usize, row: usize) -> Option<SettingValue> {
        let start = self.starts().get(at)?;
        let text = match row {
            0 => Some(&start.name),
            1 => start.profile.as_ref(),
            2 => start.subdir.as_ref(),
            _ => start.command.as_ref(),
        };
        text.map(|text| SettingValue::Text(text.as_str().to_owned()))
    }

    /// Whether session `at` can take the name `value`: the daemon refuses one over the limit that
    /// is longer than what it has.
    pub(super) fn checked_name(
        &self,
        at: usize,
        value: Option<&SettingValue>,
    ) -> Result<(), Refused> {
        let Some(SettingValue::Text(name)) = value else { return Ok(()) };
        let most = self.settings.projects.limits.max_name_chars.get();
        let had = self.starts().get(at).map_or(0, |start| start.name.as_str().chars().count());
        let is_within = name.chars().count() <= had.max(usize::from(most));
        let why = || Refused(text::NAME_TOO_LONG.replace(text::A, &most.to_string()));
        is_within.then_some(()).ok_or_else(why)
    }

    /// Stores `value` in field `row` of session `at`.
    pub(super) fn set_start(
        &mut self,
        (at, row): (usize, usize),
        value: Option<SettingValue>,
        ctx: &mut Ctx<'_>,
    ) {
        let value = match value {
            Some(SettingValue::Text(value)) => Some(Text::new(value)),
            _ => None,
        };
        self.edit_recipe(ctx, |starts, _| {
            let Some(start) = starts.get_mut(at) else { return };
            match row {
                0 => start.name = value.unwrap_or_default(),
                1 => start.profile = value,
                2 => start.subdir = value,
                _ => start.command = value,
            }
        });
    }

    /// Changes the recipe shown and asks the daemon to do the same.
    fn edit_recipe(
        &mut self,
        ctx: &mut Ctx<'_>,
        change: impl FnOnce(&mut Vec<StoredStart>, &mut Arrangement),
    ) {
        let Page::Recipe(project) = self.page else { return };
        let shown = &mut self.projects.recipe;
        if !shown.is_read {
            return;
        }
        let was = shown.recipe.clone();
        let (mut starts, mut arrangement) =
            was.as_ref().map_or((Vec::new(), Arrangement::Single), |recipe| {
                (recipe.sessions.as_slice().to_vec(), recipe.arrangement)
            });
        change(&mut starts, &mut arrangement);
        // The settings' limit keeps it far below the cap of a list.
        let sessions = List::new(starts).unwrap_or_default();
        let recipe =
            (!sessions.as_slice().is_empty()).then_some(StoredRecipe { sessions, arrangement });
        if recipe != was {
            shown.recipe.clone_from(&recipe);
            self.projects.asked.push(project);
            let edit = Box::new(RecipeEdit { project, was, recipe });
            ctx.out.push(Action::Settings(SettingsRequest::SetRecipe(edit)));
        }
    }

    /// A button of the projects or of a recipe.
    pub(super) fn recipe_act(&mut self, id: Id, ctx: &mut Ctx<'_>) {
        match id {
            Id::Recent(project) => {
                ctx.out.push(Action::EditProject(project, ProjectEdit::Show));
            }
            Id::EditRecipe(project) => {
                self.show(Page::Recipe(project));
                self.projects.recipe = Shown::default();
                self.projects.asked.push(project);
                self.controls.ui.focused = Some(Id::Back);
                ctx.out.push(Action::Settings(SettingsRequest::ReadRecipe(project)));
            }
            Id::Arrange(arrangement) => {
                self.edit_recipe(ctx, |_, arranged| *arranged = arrangement);
            }
            Id::NextRoot(at) => self.next_root(at, ctx),
            Id::RemoveStart(at) => {
                self.edit_recipe(ctx, |starts, _| {
                    if at < starts.len() {
                        starts.remove(at);
                    }
                });
                self.controls.ui.focused = Some(Id::AddStart);
            }
            Id::AddStart => self.add_start(ctx),
            _ => {}
        }
    }

    /// Session `at` starts in the next folder of the project.
    fn next_root(&mut self, at: usize, ctx: &mut Ctx<'_>) {
        let count = self.roots().len().max(1);
        self.edit_recipe(ctx, |starts, _| {
            if let Some(start) = starts.get_mut(at) {
                let next = (usize::from(start.root) + 1) % count;
                start.root = u16::try_from(next).unwrap_or_default();
            }
        });
    }

    /// One more session, in the first folder, its name ready to be written.
    fn add_start(&mut self, ctx: &mut Ctx<'_>) {
        let most = usize::from(self.settings.projects.limits.max_name_chars.get());
        let name = self.roots().first().map(|root| short(root)).unwrap_or_default();
        let name: String = name.chars().take(most).collect();
        let at = self.starts().len();
        let start = StoredStart {
            name: Text::new(name),
            profile: None,
            root: 0,
            subdir: None,
            command: None,
        };
        self.edit_recipe(ctx, |starts, _| starts.push(start));
        self.edit(Place::Start(at, 0));
    }

    /// The folders of the project whose recipe is shown.
    fn roots(&self) -> &[String] {
        let Page::Recipe(id) = self.page else { return &[] };
        self.known(id).map_or(&[], |project| &project.roots)
    }

    /// The projects opened last.
    pub(super) fn recent_lines(&self) -> Vec<Line> {
        let recent = self.projects.recent.iter().filter_map(|id| self.known(*id));
        let item = |project: &Known| {
            let face = Face::Item { label: project.name.clone(), colors: None, is_chosen: false };
            Line::Cells(vec![Cell::new(Id::Recent(project.id), face)])
        };
        or_none(recent.map(item).collect())
    }

    /// The projects, each with the button of its recipe.
    pub(super) fn recipe_lines(&self) -> Vec<Line> {
        let row = |project: &Known| Line::Row {
            label: project.name.clone(),
            help: project.roots.first().cloned().unwrap_or_default(),
            error: None,
            cells: vec![Cell::button(Id::EditRecipe(project.id), text::EDIT, ButtonLook::Plain)],
        };
        or_none(self.projects.known.iter().map(row).collect())
    }

    /// The page of the recipe of `project`.
    pub(super) fn recipe_page(&self, project: ProjectId) -> Vec<Line> {
        let name = self.known(project).map(|project| project.name.as_str()).unwrap_or_default();
        let back = Cell::button(Id::Back, text::BACK_TO_PROJECTS, ButtonLook::Plain);
        let mut lines = vec![
            Line::Cells(vec![back]),
            Line::Heading(text::RECIPE_OF.replace(text::A, name)),
            Line::Note(text::RECIPE_HELP.to_owned()),
        ];
        let Shown { recipe, is_read, .. } = &self.projects.recipe;
        if !is_read {
            lines.push(Line::Note(text::RECIPE_READING.to_owned()));
            return lines;
        }
        match recipe {
            Some(recipe) => lines.push(arrangement_row(recipe.arrangement)),
            None => lines.push(Line::Note(text::RECIPE_NONE.to_owned())),
        }
        for (at, start) in self.starts().iter().enumerate() {
            self.start_lines(at, start, &mut lines);
        }
        let most = self.settings.projects.limits.max_recipe_sessions.get();
        if self.starts().len() < usize::from(most) {
            let add = Cell::button(Id::AddStart, text::ADD_START, ButtonLook::Plain);
            lines.push(Line::Cells(vec![add]));
        }
        lines
    }

    fn start_lines(&self, at: usize, start: &StoredStart, lines: &mut Vec<Line>) {
        let number = at.saturating_add(1).to_string();
        lines.push(Line::Heading(text::START_NUMBER.replace(text::A, &number)));
        let root = self.roots().get(usize::from(start.root));
        let root = root.map(|root| short(root)).unwrap_or_default();
        for (row, setting) in text::START.iter().enumerate() {
            if setting.key == "recipe.subdir" {
                lines.push(Line::Row {
                    label: text::START_ROOT.to_owned(),
                    help: text::START_ROOT_HELP.to_owned(),
                    error: None,
                    cells: vec![Cell::button(Id::NextRoot(at), &root, ButtonLook::Plain)],
                });
            }
            self.setting_lines(Place::Start(at, row), setting, lines);
        }
        let id = Id::RemoveStart(at);
        let remove = self.sure_button(id, text::REMOVE_START, text::REMOVE_SURE);
        lines.push(Line::Cells(vec![remove]));
    }
}

/// `lines`, or that there is no project.
fn or_none(lines: Vec<Line>) -> Vec<Line> {
    if lines.is_empty() { vec![Line::Note(text::NO_RECENT.to_owned())] } else { lines }
}

/// The last part of the path of a folder.
fn short(root: &str) -> String {
    ferrum_project::suggest_name(std::path::Path::new(root))
}

fn arrangement_row(arrangement: Arrangement) -> Line {
    let cell = |(value, label): (Arrangement, &str)| {
        let look = if value == arrangement { ButtonLook::Selected } else { ButtonLook::Plain };
        Cell::button(Id::Arrange(value), label, look)
    };
    let choices =
        [(Arrangement::Single, text::ARRANGED_ONE), (Arrangement::SideBySide, text::ARRANGED_ALL)];
    Line::Row {
        label: text::ARRANGEMENT.to_owned(),
        help: text::ARRANGEMENT_HELP.to_owned(),
        error: None,
        cells: choices.map(cell).into(),
    }
}

#[cfg(test)]
pub(super) mod tests;
