//! The new-project dialog (`FR-PROJ-002`, `docs/09` §3): the name (prefilled from the first
//! folder until the user types one), the directories with their branches, the color (swatches or
//! `#rrggbb`), the icon and the optional startup recipe. *Create* asks the daemon to create and
//! open the project, once every field is valid (`ferrum-project`'s rules: a non-blank name,
//! usable directories, one icon glyph). `Tab`/`Shift+Tab` walk every control, the arrow keys
//! the swatches, `Enter`/`Space` act on a button, `Enter` in a field creates (or adds the typed
//! path), `Esc` cancels. The body scrolls when the window is too short.

use std::path::PathBuf;

use ferrum_config::ProjectLimits;
use ferrum_render::{Rect, Rgb};

use crate::Notice;
use crate::action::Action;
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::edit::{DirInfo, ProjectDraft};
use crate::geometry::Point;
use crate::input::{Key, KeyEvent, KeyState, NamedKey};
use crate::strings;
use crate::text_input::{TextInput, TextOutcome};
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Cells, Element, Mark, Rows, Step};

use super::controls::{Controls, KeyUse, Scroll};
use super::dirs::{CONTROL_ROWS, DirClick, DirId, DirList};
use super::picker::{HEX_CHARS, IconField, hex_of, icon_input, icon_of, parse_hex};
use super::recipe::{RecipeEditor, RecipeId};
use super::sheet::Sheet;
use super::{Ctx, Frame, Reply, SWATCHES};

/// Body rows besides the directories and the recipe: name, the directories' label, the
/// swatches, the `#rrggbb` field and the icon.
const FIXED_ROWS: usize = 5;

/// What can be clicked or focused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Id {
    Name,
    Dir(DirId),
    Swatch(usize),
    Hex,
    Icon,
    Recipe(RecipeId),
    Cancel,
    Create,
}

fn is_input(id: Id) -> bool {
    matches!(
        id,
        Id::Name | Id::Hex | Id::Icon | Id::Dir(DirId::Path) | Id::Recipe(RecipeId::Field(..))
    )
}

/// The dialog.
#[derive(Debug)]
pub(crate) struct NewProjectDialog {
    name: TextInput,
    limits: ProjectLimits,
    name_typed: bool,
    pub(super) dirs: DirList,
    color: Rgb,
    swatches: [Rgb; SWATCHES],
    hex: TextInput,
    icon: TextInput,
    recipe: RecipeEditor,
    /// The directories' short names (the recipe's root buttons), as of the last layout.
    root_names: Vec<String>,
    pub(super) rect: Rect,
    controls: Controls<Id>,
    scroll: Scroll,
}

impl NewProjectDialog {
    /// An empty dialog; projects get `color` unless another is chosen. The name has the keyboard.
    pub(crate) fn new(color: Rgb, limits: ProjectLimits) -> Self {
        let name_chars = usize::from(limits.max_name_chars.get());
        let mut controls = Controls::default();
        controls.ui.focused = Some(Id::Name);
        Self {
            name: TextInput::new("", name_chars),
            limits,
            name_typed: false,
            dirs: DirList::default(),
            color,
            swatches: [Rgb::BLACK; SWATCHES],
            hex: TextInput::new(&hex_of(color), HEX_CHARS),
            icon: icon_input(""),
            recipe: RecipeEditor::new(name_chars),
            root_names: Vec::new(),
            rect: Rect::default(),
            controls,
            scroll: Scroll::default(),
        }
    }

    /// Adds directories (picked, dropped or typed); the name follows the first one until typed.
    pub(crate) fn add_paths(&mut self, paths: &[PathBuf], ctx: &mut Ctx<'_>) {
        self.dirs.add(paths, ctx);
        self.name_from_first();
    }

    /// Asks for the folder picker, as *Choose folder(s)…* does.
    pub(crate) fn choose_folders(&mut self, ctx: &mut Ctx<'_>) {
        let _done = self.dirs.click(DirId::Choose, ctx);
    }

    /// The picker gave no answer: the path field takes the keyboard.
    pub(super) fn picker_failed(&mut self) {
        self.dirs.picker_failed();
        self.controls.ui.focused = Some(Id::Dir(DirId::Path));
    }

    fn name_from_first(&mut self) {
        if self.name_typed {
            return;
        }
        let first =
            self.dirs.entries.first().map(|entry| ferrum_project::suggest_name(&entry.path));
        let chars = usize::from(self.limits.max_name_chars.get());
        self.name = TextInput::new(&first.unwrap_or_default(), chars);
    }

    pub(super) fn inspected(&mut self, path: &std::path::Path, info: &DirInfo) {
        self.dirs.inspected(path, info);
    }

    pub(super) fn focused_input(&mut self) -> Option<&mut TextInput> {
        match self.controls.ui.focused? {
            Id::Name => Some(&mut self.name),
            Id::Dir(DirId::Path) => Some(self.dirs.path_input()),
            Id::Hex => Some(&mut self.hex),
            Id::Icon => Some(&mut self.icon),
            Id::Recipe(RecipeId::Field(index, column)) => self.recipe.input(index, column),
            _ => None,
        }
    }

    fn is_ready(&self) -> bool {
        !self.name.text().trim().is_empty()
            && self.dirs.is_ready()
            && self.recipe.is_ready()
            && icon_of(&self.icon) != IconField::Invalid
            && parse_hex(self.hex.text()).is_some()
    }

    pub(super) fn layout(&mut self, frame: &Frame<'_>) {
        self.swatches = frame.swatches;
        self.recipe.clamp_roots(self.dirs.entries.len());
        self.root_names =
            self.dirs.entries.iter().map(|e| ferrum_project::suggest_name(&e.path)).collect();
        let width = Sheet::new(frame, 0, 0).body.width;
        self.recipe.fit(frame, (width, frame.button_width(strings::FIELD_RECIPE)));
        let body_rows = FIXED_ROWS
            .saturating_add(self.dirs.entries.len())
            .saturating_add(CONTROL_ROWS)
            .saturating_add(self.recipe.row_count());
        let sheet = Sheet::new(frame, body_rows, frame.step(8));
        self.rect = sheet.rect;
        let mut body = Vec::new();
        self.layout_body(frame, &mut sheet.rows(), &mut body);
        let title = sheet.title(strings::DIALOG_NEW_PROJECT);
        let footer = sheet.buttons(frame, (Id::Cancel, Id::Create), strings::CREATE).into();
        self.controls.place((&mut self.scroll, &sheet), title, (body, footer));
    }

    fn layout_body(&mut self, frame: &Frame<'_>, rows: &mut Rows, body: &mut Vec<Element<Id>>) {
        let label = frame.button_width(strings::FIELD_RECIPE);
        labeled(body, rows.next_row(), (strings::FIELD_NAME, label), Id::Name);
        let mut cells = Cells::new(rows.next_row(), 0);
        label_in(body, cells.take(label), strings::FIELD_DIRECTORIES);
        self.dirs.layout(frame, rows, (body, Id::Dir));
        let mut cells = Cells::new(rows.next_row(), frame.step(1));
        label_in(body, cells.take(label), strings::FIELD_COLOR);
        let swatches = cells.split(SWATCHES, frame.row).enumerate();
        body.extend(swatches.map(|(at, rect)| Element::Control { rect, id: Id::Swatch(at) }));
        labeled(body, rows.next_row(), ("", label), Id::Hex);
        labeled(body, rows.next_row(), (strings::FIELD_ICON, label), Id::Icon);
        let recipe_label = self.recipe.layout((frame, label), rows, (body, Id::Recipe));
        label_in(body, recipe_label, strings::FIELD_RECIPE);
    }

    pub(super) fn hover(&mut self, point: Point) -> bool {
        self.controls.hover(point)
    }

    pub(super) fn release(&mut self) -> bool {
        self.controls.release()
    }

    pub(super) fn wheel(&mut self, pixels: i32, point: Point) -> bool {
        self.scroll.wheel(pixels, point)
    }

    pub(super) fn click(&mut self, point: Point, ctx: &mut Ctx<'_>) -> Reply {
        match self.controls.press(point) {
            Some(id) => self.activate(id, ctx),
            None => Reply::Keep,
        }
    }

    /// A click on `id`, or `Enter`/`Space` on it.
    fn activate(&mut self, id: Id, ctx: &mut Ctx<'_>) -> Reply {
        match id {
            Id::Dir(dir) => {
                if self.dirs.click(dir, ctx) == DirClick::FocusPath {
                    self.controls.ui.focused = Some(Id::Dir(DirId::Path));
                }
                self.name_from_first();
            }
            Id::Recipe(RecipeId::Field(..)) | Id::Name | Id::Hex | Id::Icon => {}
            Id::Recipe(other) => {
                let roots = self.dirs.paths();
                self.recipe.click(other, &roots);
                if matches!(other, RecipeId::Remove(_)) {
                    // The removed row's controls are gone: the keyboard goes to *Add session*.
                    self.controls.ui.focused = Some(Id::Recipe(RecipeId::AddSession));
                }
            }
            Id::Swatch(index) => {
                if let Some(&color) = self.swatches.get(index) {
                    self.color = color;
                    self.hex = TextInput::new(&hex_of(color), HEX_CHARS);
                }
            }
            Id::Cancel => return Reply::Close,
            Id::Create => return self.create(ctx),
        }
        Reply::Keep
    }

    /// What to say when the daemon would refuse the project, with `recipe` sessions in its recipe.
    fn over_limit(&self, recipe: usize) -> Option<Notice> {
        let ProjectLimits { max_roots, max_sessions, max_recipe_sessions, .. } = self.limits;
        let is_over = |count: usize, most: u16| count > usize::from(most);
        if is_over(self.dirs.entries.len(), max_roots.get()) {
            Some(Notice::TooManyFolders(max_roots.get()))
        } else if is_over(recipe, max_recipe_sessions.get()) {
            Some(Notice::RecipeTooLong(max_recipe_sessions.get()))
        } else if is_over(recipe, max_sessions.get()) {
            Some(Notice::RecipeTooLong(max_sessions.get())) // it is the project that is not made
        } else {
            None
        }
    }

    fn create(&mut self, ctx: &mut Ctx<'_>) -> Reply {
        if !self.is_ready() {
            return Reply::Keep;
        }
        let (recipe, arrangement) = self.recipe.draft();
        if let Some(notice) = self.over_limit(recipe.len()) {
            return Reply::Refuse(notice); // with what was typed
        }
        ctx.out.push(Action::CreateProject(ProjectDraft {
            name: self.name.text().trim().to_owned(),
            roots: self.dirs.paths(),
            color: self.color,
            icon: icon_of(&self.icon).icon(),
            recipe,
            arrangement,
        }));
        Reply::Close
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        if event.state != KeyState::Released {
            let step = match event.key {
                Key::Named(NamedKey::Right) => Some(Step::Forward),
                Key::Named(NamedKey::Left) => Some(Step::Backward),
                _ => None,
            };
            if let Some(step) = step
                && self.controls.step_among(step, |id| matches!(id, Id::Swatch(_)))
            {
                return Reply::Keep;
            }
        }
        match self.controls.key(event, is_input) {
            KeyUse::Close => return Reply::Close,
            KeyUse::Activate => {
                return self.controls.ui.focused.map_or(Reply::Keep, |id| self.activate(id, ctx));
            }
            KeyUse::Moved => return Reply::Keep,
            KeyUse::Other => {}
        }
        let focused = self.controls.ui.focused;
        let platform = ctx.platform;
        let Some(input) = self.focused_input() else { return Reply::Keep };
        match input.handle_key(event, platform) {
            TextOutcome::Submit
                if focused == Some(Id::Dir(DirId::Path))
                    && !self.dirs.path_input().text().trim().is_empty() =>
            {
                self.dirs.submit_path(ctx);
                self.name_from_first();
            }
            TextOutcome::Submit => return self.create(ctx),
            TextOutcome::Cancel => return Reply::Close,
            TextOutcome::Changed => self.typed(),
            TextOutcome::PasteRequested(input) => ctx.out.push(Action::PasteText(input)),
            TextOutcome::Copy(text) => ctx.out.push(Action::CopyText(text)),
            _ => {}
        }
        Reply::Keep
    }

    /// The text of the focused field changed: a name typed stays, a color typed shows.
    pub(super) fn typed(&mut self) {
        match self.controls.ui.focused {
            Some(Id::Name) => self.name_typed = true,
            Some(Id::Hex) => {
                if let Some(color) = parse_hex(self.hex.text()) {
                    self.color = color;
                }
            }
            _ => {}
        }
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        form::panel(canvas, self.rect);
        for element in &self.controls.elements {
            match element {
                Element::Label { rect, text, style } => {
                    let chrome = canvas.theme.chrome;
                    let color =
                        if style.size == TextSize::Title { chrome.text } else { chrome.muted };
                    canvas.text(text, rect.x, *rect, TextStyleSpec { color, ..*style });
                }
                Element::Control { rect, id } => self.paint_control(canvas, *rect, *id),
            }
        }
        self.controls.paint_ring(canvas, is_input);
    }

    fn paint_control(&self, canvas: &mut Canvas<'_, '_>, rect: Rect, id: Id) {
        let (look, focus) = (self.controls.look(id, ButtonLook::Plain), self.controls.focus_of(id));
        match id {
            Id::Name => form::input(canvas, rect, &self.name, focus),
            Id::Hex => {
                form::input(canvas, rect, &self.hex, focus);
                hint(canvas, rect, &self.hex, strings::HINT_COLOR);
            }
            Id::Icon => {
                form::input(canvas, rect, &self.icon, focus);
                hint(canvas, rect, &self.icon, strings::HINT_ICON);
            }
            Id::Dir(dir) => self.dirs.paint(canvas, (rect, dir), (look, focus)),
            Id::Recipe(recipe) => {
                self.recipe.paint(canvas, (rect, recipe), (look, focus), &self.root_names);
            }
            Id::Swatch(index) => {
                let color = self.swatches.get(index).copied().unwrap_or(Rgb::BLACK);
                let ui = &self.controls.ui;
                let mark = if color == self.color {
                    Mark::Chosen
                } else if ui.hovered == Some(id) || ui.pressed == Some(id) {
                    Mark::Hovered
                } else {
                    Mark::Plain
                };
                form::swatch(canvas, rect, color, mark);
            }
            Id::Cancel => form::button(canvas, rect, strings::CANCEL, look),
            Id::Create => {
                let base = if self.is_ready() { ButtonLook::Primary } else { ButtonLook::Disabled };
                form::button(canvas, rect, strings::CREATE, self.controls.look(id, base));
            }
        }
    }
}

fn hint(canvas: &mut Canvas<'_, '_>, rect: Rect, input: &TextInput, text: &str) {
    if input.text().is_empty() {
        let x = rect.x.saturating_add(canvas.scale.px(tokens::SPACING * 2));
        canvas.text(text, x, rect, form::body(canvas.theme.chrome.tertiary));
    }
}

fn label_in(elements: &mut Vec<Element<Id>>, rect: Rect, text: &str) {
    let style =
        TextStyleSpec { size: TextSize::Body, weight: tokens::WEIGHT_LABEL, color: Rgb::BLACK };
    elements.push(Element::Label { rect, text: text.to_owned(), style });
}

/// A row of a label and a field.
fn labeled(elements: &mut Vec<Element<Id>>, row: Rect, (text, width): (&str, u32), id: Id) {
    let mut cells = Cells::new(row, 0);
    label_in(elements, cells.take(width), text);
    elements.push(Element::Control { rect: cells.rest(), id });
}

#[cfg(test)]
#[path = "new_project/tests.rs"]
mod tests;
