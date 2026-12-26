//! The startup recipe of the new-project dialog (`FR-PROJ-007`, `docs/09` §3): the presets
//! *None*, *One terminal* and *Front + back*, then each session's name, profile, root (a button
//! that cycles through the directories) and startup command, *Remove*, and *+ Add session*.

use std::path::{Path, PathBuf};

use ferrum_project::{MAX_TEXT_BYTES, Recipe};
use ferrum_render::Rect;

use crate::draw::Canvas;
use crate::edit::{DraftArrangement, DraftSession};
use crate::strings;
use crate::text_input::{Cap, TextInput};
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Cells, Element, Focus, Look, Rows};

use super::Frame;

/// The presets and their labels.
const PRESETS: [(Preset, &str); 3] = [
    (Preset::None, strings::PRESET_NONE),
    (Preset::One, strings::PRESET_ONE),
    (Preset::FrontBack, strings::PRESET_FRONT_BACK),
];
/// Equal-width cells of a session row before *Remove*: name, profile, root and command.
const COLUMNS: u32 = 4;

/// A preset (`docs/09` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Preset {
    None,
    One,
    FrontBack,
}

/// A text column of a session row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Column {
    Name,
    Profile,
    Command,
}

/// What can be clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RecipeId {
    Preset(Preset),
    Field(usize, Column),
    Root(usize),
    Remove(usize),
    AddSession,
}

#[derive(Debug, Clone)]
struct Row {
    name: TextInput,
    profile: TextInput,
    root: u16,
    command: TextInput,
}

impl Row {
    fn new(name: &str, root: u16, name_chars: usize) -> Self {
        Self {
            name: TextInput::new(name, name_chars),
            profile: TextInput::new("", usize::from(ferrum_config::MaxNameChars::MAX)),
            root,
            command: TextInput::with_cap("", Cap::Bytes(MAX_TEXT_BYTES)),
        }
    }
}

/// The recipe being edited.
#[derive(Debug)]
pub(super) struct RecipeEditor {
    preset: Preset,
    /// Rows the presets take: one, or one each where they do not fit beside each other.
    preset_rows: usize,
    /// Longest name of a session.
    name_chars: usize,
    rows: Vec<Row>,
}

impl RecipeEditor {
    /// An empty recipe, whose sessions have names of at most `name_chars` characters.
    pub(super) fn new(name_chars: usize) -> Self {
        Self { preset: Preset::None, preset_rows: 1, name_chars, rows: Vec::new() }
    }

    /// Applies a preset over `roots`.
    pub(super) fn set_preset(&mut self, preset: Preset, roots: &[PathBuf]) {
        self.preset = preset;
        let first = roots.first().map_or(Path::new(""), PathBuf::as_path);
        let recipe = match preset {
            Preset::None => None,
            Preset::One => Some(Recipe::one_terminal(first)),
            Preset::FrontBack => Recipe::front_and_back(roots),
        };
        let sessions = recipe.map(|r| r.sessions).unwrap_or_default();
        self.rows = sessions.iter().map(|s| Row::new(&s.name, s.root, self.name_chars)).collect();
    }

    /// The rows, as a draft.
    pub(super) fn draft(&self) -> (Vec<DraftSession>, DraftArrangement) {
        let sessions = self
            .rows
            .iter()
            .map(|row| DraftSession {
                name: row.name.text().trim().to_owned(),
                profile: row.profile.text().trim().to_owned(),
                root: row.root,
                command: row.command.text().trim().to_owned(),
            })
            .collect();
        let arrangement = if self.preset == Preset::FrontBack {
            DraftArrangement::SideBySide
        } else {
            DraftArrangement::Single
        };
        (sessions, arrangement)
    }

    /// Whether every session has a name.
    pub(super) fn is_ready(&self) -> bool {
        self.rows.iter().all(|row| !row.name.text().trim().is_empty())
    }

    /// The input of row `index`'s `column`.
    pub(super) fn input(&mut self, index: usize, column: Column) -> Option<&mut TextInput> {
        let row = self.rows.get_mut(index)?;
        Some(match column {
            Column::Name => &mut row.name,
            Column::Profile => &mut row.profile,
            Column::Command => &mut row.command,
        })
    }

    /// Keeps every session's root among `count` roots.
    pub(super) fn clamp_roots(&mut self, count: usize) {
        let last = u16::try_from(count.saturating_sub(1)).unwrap_or(u16::MAX);
        self.rows.iter_mut().for_each(|row| row.root = row.root.min(last));
    }

    /// Places the presets in rows `width` wide, `label` of it for the dialog's label.
    pub(super) fn fit(&mut self, frame: &Frame<'_>, (width, label): (u32, u32)) {
        let used = PRESETS.iter().fold(label, |sum, (_, text)| {
            sum.saturating_add(frame.step(1)).saturating_add(frame.button_width(text))
        });
        self.preset_rows = if used > width { PRESETS.len() } else { 1 };
    }

    /// Rows this editor takes: the presets, the sessions, *+ Add session*.
    pub(super) fn row_count(&self) -> usize {
        self.rows.len().saturating_add(self.preset_rows).saturating_add(1)
    }

    /// Lays out the rows into `elements`, each id wrapped by `wrap`; returns the cell left of
    /// the presets for the dialog's label.
    pub(super) fn layout<Id>(
        &self,
        (frame, label): (&Frame<'_>, u32),
        rows: &mut Rows,
        (elements, wrap): (&mut Vec<Element<Id>>, impl Fn(RecipeId) -> Id),
    ) -> Rect {
        let gap = frame.step(1);
        let mut cells = Cells::new(rows.next_row(), gap);
        let label_rect = cells.take(label);
        for (at, (preset, text)) in PRESETS.into_iter().enumerate() {
            if at > 0 && self.preset_rows > 1 {
                cells = Cells::new(rows.next_row(), gap);
                let _below_the_label = cells.take(label);
            }
            let rect = cells.take(frame.button_width(text));
            elements.push(Element::Control { rect, id: wrap(RecipeId::Preset(preset)) });
        }
        let remove = frame.button_width(strings::REMOVE);
        for index in 0..self.rows.len() {
            let cells = Cells::new(rows.next_row(), gap);
            elements.extend(
                session_row(cells, index, remove)
                    .map(|(rect, id)| Element::Control { rect, id: wrap(id) }),
            );
        }
        let mut cells = Cells::new(rows.next_row(), gap);
        let add = cells.take(frame.button_width(strings::ADD_SESSION));
        elements.push(Element::Control { rect: add, id: wrap(RecipeId::AddSession) });
        label_rect
    }

    /// A click (or `Enter`/`Space`) on a button; `roots` are the dialog's directories.
    pub(super) fn click(&mut self, id: RecipeId, roots: &[PathBuf]) {
        match id {
            RecipeId::Preset(preset) => self.set_preset(preset, roots),
            RecipeId::Root(index) => {
                let count = u16::try_from(roots.len().max(1)).unwrap_or(u16::MAX);
                if let Some(row) = self.rows.get_mut(index) {
                    row.root = row.root.saturating_add(1) % count;
                }
            }
            RecipeId::Remove(index) if index < self.rows.len() => {
                let _removed = self.rows.remove(index);
            }
            RecipeId::AddSession => {
                let name = roots.first().map(|r| ferrum_project::suggest_name(r));
                self.rows.push(Row::new(&name.unwrap_or_default(), 0, self.name_chars));
            }
            RecipeId::Field(..) | RecipeId::Remove(_) => {}
        }
    }

    /// Paints control `id` at `rect` looking `look` (a button) or with `focus` (a field);
    /// `root_names` are the directories' short names.
    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_, '_>,
        (rect, id): (Rect, RecipeId),
        (look, focus): (Look, Focus),
        root_names: &[String],
    ) {
        match id {
            RecipeId::Preset(preset) => {
                // The preset in use is selected; the pointer's look applies over it.
                let base = if preset == self.preset { ButtonLook::Selected } else { look.base };
                let look = Look { base, ..look };
                let label = PRESETS.iter().find(|(p, _)| *p == preset).map_or("", |(_, l)| *l);
                form::button(canvas, rect, label, look);
            }
            RecipeId::Field(index, column) => {
                self.paint_field(canvas, rect, (index, column), focus);
            }
            RecipeId::Root(index) => {
                let root = self.rows.get(index).map_or(0, |row| usize::from(row.root));
                let name = root_names.get(root).map_or("", String::as_str);
                form::button(canvas, rect, name, look);
            }
            RecipeId::Remove(_) => form::button(canvas, rect, strings::REMOVE, look),
            RecipeId::AddSession => form::button(canvas, rect, strings::ADD_SESSION, look),
        }
    }

    fn paint_field(
        &self,
        canvas: &mut Canvas<'_, '_>,
        rect: Rect,
        at: (usize, Column),
        focus: Focus,
    ) {
        let Some(row) = self.rows.get(at.0) else { return };
        let (input, hint) = match at.1 {
            Column::Name => (&row.name, strings::HINT_SESSION),
            Column::Profile => (&row.profile, strings::HINT_PROFILE),
            Column::Command => (&row.command, strings::HINT_COMMAND),
        };
        form::input(canvas, rect, input, focus);
        if input.text().is_empty() && focus == Focus::Blurred {
            let x = rect.x.saturating_add(canvas.scale.px(tokens::SPACING * 2));
            canvas.text(hint, x, rect, form::body(canvas.theme.chrome.tertiary));
        }
    }
}

/// The controls of session row `index`: name, profile, root, command ([`COLUMNS`] equal
/// widths) and *Remove* (`remove` wide).
fn session_row(mut cells: Cells, index: usize, remove: u32) -> [(Rect, RecipeId); 5] {
    let gap = cells.gap();
    let field =
        cells.rest().width.saturating_sub(remove.saturating_add(gap.saturating_mul(COLUMNS)))
            / COLUMNS;
    [
        (cells.take(field), RecipeId::Field(index, Column::Name)),
        (cells.take(field), RecipeId::Field(index, Column::Profile)),
        (cells.take(field), RecipeId::Root(index)),
        (cells.take(field), RecipeId::Field(index, Column::Command)),
        (cells.take(remove), RecipeId::Remove(index)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_fill_the_sessions_and_their_arrangement() {
        let roots = [PathBuf::from("/w/front"), PathBuf::from("/w/back")];
        let mut recipe = RecipeEditor::new(64);
        recipe.set_preset(Preset::FrontBack, &roots);
        let (sessions, arrangement) = recipe.draft();
        let names: Vec<_> = sessions.iter().map(|s| (s.name.as_str(), s.root)).collect();
        assert_eq!(names, [("front", 0), ("back", 1)]);
        assert_eq!(arrangement, DraftArrangement::SideBySide);
        recipe.click(RecipeId::Root(1), &roots);
        assert_eq!(recipe.draft().0[1].root, 0, "the root button cycles");
        recipe.clamp_roots(1);
        recipe.set_preset(Preset::One, &roots);
        assert_eq!(
            recipe.draft(),
            (
                vec![DraftSession {
                    name: "front".into(),
                    profile: String::new(),
                    root: 0,
                    command: String::new()
                }],
                DraftArrangement::Single
            )
        );
        recipe.click(RecipeId::AddSession, &roots);
        recipe.click(RecipeId::Remove(0), &roots);
        assert_eq!(recipe.draft().0.len(), 1);
        recipe.set_preset(Preset::None, &roots);
        assert!(recipe.draft().0.is_empty() && recipe.is_ready());
    }
}
