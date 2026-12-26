//! A project's directory list as the dialogs edit it (`docs/09` §3: "directories list
//! (add/remove/reorder)"): each directory with its branch when it is a git repository (or *not
//! a folder*, *not usable*), *Up*, *Down* and *Remove*; below it *Choose folder(s)…* (the
//! native picker, ADR 0025) and a path field with *Add*, the in-app fallback (`docs/14` Q-06).
//! Paths stay `PathBuf`s as the OS gave them; one the daemon cannot store (not UTF-8, longer
//! than `ferrum-project`'s cap) is marked and keeps *Create* disabled. The *Add directory* dialog
//! is in `add_directory.rs`.

use std::path::{Path, PathBuf};

use ferrum_project::MAX_TEXT_BYTES;
use ferrum_render::Rect;

use crate::action::Action;
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::edit::{DirInfo, PickPurpose};
use crate::strings;
use crate::text_input::{Cap, InputId, TextInput};
use crate::tokens;
use crate::widgets::form::{self, Cells, Element, Focus, Look, Rows};

use super::{Ctx, Frame};

/// Rows of the list besides its directories: the picker button with the path field.
pub(super) const CONTROL_ROWS: usize = 1;

/// What can be clicked or focused in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DirId {
    Up(usize),
    Down(usize),
    Remove(usize),
    Choose,
    Path,
    Add,
}

/// What a click in the list asks of its dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DirClick {
    /// Handled by the list.
    Done,
    /// Give the path field the keyboard: it was clicked, or the control pressed is gone.
    FocusPath,
}

/// One directory.
#[derive(Debug)]
pub(super) struct DirEntry {
    pub(super) path: PathBuf,
    /// The path as shown (lossy only for display).
    shown: String,
    pub(super) info: DirInfo,
}

/// Whether the daemon can store `path` (`ferrum-project`: UTF-8, at most `MAX_TEXT_BYTES`).
pub(super) fn is_storable(path: &Path) -> bool {
    path.to_str().is_some_and(|text| text.len() <= MAX_TEXT_BYTES)
}

/// The directories and the path field.
#[derive(Debug)]
pub(super) struct DirList {
    pub(super) entries: Vec<DirEntry>,
    path: TextInput,
    /// Which list this is, for the answer of the folder picker.
    id: InputId,
    /// The folder picker gave no answer: the path field's hint says to type the path.
    picker_failed: bool,
    /// The left edge of the rows (the paths are painted there).
    left: u32,
}

impl Default for DirList {
    fn default() -> Self {
        let path = TextInput::with_cap("", Cap::Bytes(MAX_TEXT_BYTES));
        Self { entries: Vec::new(), id: path.id(), path, picker_failed: false, left: 0 }
    }
}

impl DirList {
    pub(super) fn path_input(&mut self) -> &mut TextInput {
        &mut self.path
    }

    /// Whether the folder picker was asked for this list.
    pub(super) fn is_for(&self, input: InputId) -> bool {
        self.id == input
    }

    /// The directories, in order.
    pub(super) fn paths(&self) -> Vec<PathBuf> {
        self.entries.iter().map(|entry| entry.path.clone()).collect()
    }

    /// Whether there is a directory and every entry is a usable one.
    pub(super) fn is_ready(&self) -> bool {
        !self.entries.is_empty()
            && self.entries.iter().all(|entry| {
                matches!(entry.info, DirInfo::Directory(_)) && is_storable(&entry.path)
            })
    }

    /// Adds `paths` not listed yet and asks what they name.
    pub(super) fn add(&mut self, paths: &[PathBuf], ctx: &mut Ctx<'_>) {
        let mut new = Vec::new();
        for path in paths {
            let known = |p: &PathBuf| self.entries.iter().any(|e| e.path == *p) || new.contains(p);
            if !path.as_os_str().is_empty() && !known(path) {
                new.push(path.clone());
            }
        }
        if new.is_empty() {
            return;
        }
        self.entries.extend(new.iter().map(|path| {
            let shown = path.to_string_lossy().into_owned();
            let info = if is_storable(path) { DirInfo::Unknown } else { DirInfo::NotUsable };
            DirEntry { path: path.clone(), shown, info }
        }));
        ctx.out.push(Action::InspectPaths(new));
    }

    pub(super) fn inspected(&mut self, path: &Path, info: &DirInfo) {
        for entry in self.entries.iter_mut().filter(|entry| entry.path == path) {
            entry.info = if is_storable(path) { info.clone() } else { DirInfo::NotUsable };
        }
    }

    /// The folder picker gave no answer (ADR 0025 decision 3: the path field is the fallback).
    pub(super) fn picker_failed(&mut self) {
        self.picker_failed = true;
    }

    /// Enter in the path field: the typed path is added.
    pub(super) fn submit_path(&mut self, ctx: &mut Ctx<'_>) {
        let typed = PathBuf::from(self.path.text().trim());
        self.add(&[typed], ctx);
        self.path = TextInput::with_cap("", Cap::Bytes(MAX_TEXT_BYTES));
    }

    /// Lays out the rows into `elements`, each id wrapped by `wrap`.
    pub(super) fn layout<Id>(
        &mut self,
        frame: &Frame<'_>,
        rows: &mut Rows,
        (elements, wrap): (&mut Vec<Element<Id>>, impl Fn(DirId) -> Id),
    ) {
        let gap = frame.step(1);
        let small =
            [strings::MOVE_UP, strings::MOVE_DOWN, strings::REMOVE].map(|l| frame.button_width(l));
        let buttons = small.iter().fold(0_u32, |sum, w| sum.saturating_add(*w).saturating_add(gap));
        for index in 0..self.entries.len() {
            let mut cells = Cells::new(rows.next_row(), gap);
            self.left = cells.rest().x;
            let _path = cells.take(cells.rest().width.saturating_sub(buttons));
            for (width, id) in
                small.iter().zip([DirId::Up(index), DirId::Down(index), DirId::Remove(index)])
            {
                elements.push(Element::Control { rect: cells.take(*width), id: wrap(id) });
            }
        }
        let mut cells = Cells::new(rows.next_row(), gap);
        self.left = cells.rest().x;
        let choose = cells.take(frame.button_width(strings::CHOOSE_FOLDERS));
        elements.push(Element::Control { rect: choose, id: wrap(DirId::Choose) });
        let add = frame.button_width(strings::ADD);
        let field = cells.take(cells.rest().width.saturating_sub(add.saturating_add(gap)));
        elements.push(Element::Control { rect: field, id: wrap(DirId::Path) });
        elements.push(Element::Control { rect: cells.take(add), id: wrap(DirId::Add) });
    }

    /// A click (or `Enter`/`Space`) on `id`.
    pub(super) fn click(&mut self, id: DirId, ctx: &mut Ctx<'_>) -> DirClick {
        let last = self.entries.len().saturating_sub(1);
        match id {
            DirId::Up(index) if index > 0 && index <= last => self.entries.swap(index, index - 1),
            DirId::Down(index) if index < last => self.entries.swap(index, index + 1),
            DirId::Remove(index) if index <= last && !self.entries.is_empty() => {
                let _removed = self.entries.remove(index);
                if index == last {
                    return DirClick::FocusPath;
                }
            }
            DirId::Choose => {
                self.picker_failed = false;
                ctx.out.push(Action::PickFolders(PickPurpose::Folders(self.id)));
            }
            DirId::Path => return DirClick::FocusPath,
            DirId::Add => self.submit_path(ctx),
            _ => {}
        }
        DirClick::Done
    }

    /// Paints control `id` at `rect` looking `look` (a button) or with `focus` (the field).
    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_, '_>,
        (rect, id): (Rect, DirId),
        (look, focus): (Look, Focus),
    ) {
        let chrome = canvas.theme.chrome;
        match id {
            DirId::Up(index) => {
                self.paint_entry(canvas, rect, index);
                form::button(canvas, rect, strings::MOVE_UP, look);
            }
            DirId::Down(_) => form::button(canvas, rect, strings::MOVE_DOWN, look),
            DirId::Remove(_) => form::button(canvas, rect, strings::REMOVE, look),
            DirId::Choose => form::button(canvas, rect, strings::CHOOSE_FOLDERS, look),
            DirId::Path => {
                form::input(canvas, rect, &self.path, focus);
                if self.path.text().is_empty() && (focus == Focus::Blurred || self.picker_failed) {
                    let hint = if self.picker_failed {
                        strings::HINT_PICK_FAILED
                    } else {
                        strings::HINT_PATH
                    };
                    let x = rect.x.saturating_add(canvas.scale.px(tokens::SPACING * 2));
                    canvas.text(hint, x, rect, form::body(chrome.tertiary));
                }
            }
            DirId::Add => form::button(canvas, rect, strings::ADD, look),
        }
    }

    /// The room of a directory, left of its *Up* button at `up`.
    pub(super) fn entry_row(&self, up: Rect) -> Rect {
        Rect { x: self.left, width: up.x.saturating_sub(self.left), ..up }
    }

    /// The path and its branch, left of its *Up* button at `up`.
    fn paint_entry(&self, canvas: &mut Canvas<'_, '_>, up: Rect, index: usize) {
        let Some(entry) = self.entries.get(index) else { return };
        let chrome = canvas.theme.chrome;
        let row = self.entry_row(up);
        let (note, color) = match &entry.info {
            DirInfo::Directory(Some(branch)) => (branch.as_str(), chrome.muted),
            DirInfo::NotADirectory => (strings::NOT_A_FOLDER, chrome.danger),
            DirInfo::NotUsable => (strings::NOT_USABLE, chrome.danger),
            DirInfo::Directory(None) | DirInfo::Unknown => ("", chrome.muted),
        };
        let widths = (
            canvas.text.width(&entry.shown, TextSize::Body),
            canvas.text.width(note, TextSize::Small),
        );
        let (path, beside) = entry_cells(row, widths, canvas.scale.px(tokens::SPACING * 2));
        canvas.text(&entry.shown, path.x, path, form::body(chrome.text));
        let style = TextStyleSpec { size: TextSize::Small, weight: tokens::WEIGHT_BODY, color };
        canvas.text(note, beside.x, beside, style);
    }
}

/// Where a path and its note go in `row`, `gap` apart, for texts that wide: a path too long
/// for both is cut, down to a third of the row, for the note says why *Create* is off.
pub(super) fn entry_cells(row: Rect, (path, note): (u32, u32), gap: u32) -> (Rect, Rect) {
    let note = if note == 0 { 0 } else { note.saturating_add(gap) };
    let mut cells = Cells::new(row, gap);
    let path = cells.take(path.min(row.width.saturating_sub(note).max(row.width / 3)));
    (path, cells.rest())
}
