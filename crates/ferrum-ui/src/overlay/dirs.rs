//! A project's directory list as the dialogs edit it (`docs/09` §3: "directories list
//! (add/remove/reorder)"): each directory with its branch when it is a git repository (or *not
//! a folder*, *not usable*), *Up*, *Down* and *Remove*; below it *Choose folder(s)…* (the
//! native picker, ADR 0025) and a path field with *Add*, the in-app fallback (`docs/14` Q-06).
//! Paths stay `PathBuf`s as the OS gave them; one the daemon cannot store (not UTF-8, longer
//! than `ferrum-project`'s cap) is marked and keeps *Create* disabled. And the *Add directory*
//! dialog of a project's menu, which is that list and *Add*.

use std::path::{Path, PathBuf};

use ferrum_project::MAX_TEXT_BYTES;
use ferrum_proto::ProjectId;
use ferrum_render::Rect;

use crate::action::Action;
use crate::draw::{Canvas, TextSize, TextStyleSpec};
use crate::edit::{DirInfo, PickPurpose, ProjectEdit};
use crate::geometry::Point;
use crate::input::KeyEvent;
use crate::strings;
use crate::text_input::{Cap, TextInput, TextOutcome};
use crate::tokens;
use crate::widgets::form::{self, ButtonLook, Cells, Element, Focus, Rows};

use super::controls::{Controls, KeyUse, Scroll};
use super::sheet::Sheet;
use super::{Ctx, Frame, Reply};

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
    /// The path field was clicked: give it the keyboard.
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
    /// The folder picker gave no answer: the path field's hint says to type the path.
    picker_failed: bool,
    /// The left edge of the rows (the paths are painted there).
    left: u32,
}

impl Default for DirList {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            path: TextInput::with_cap("", Cap::Bytes(MAX_TEXT_BYTES)),
            picker_failed: false,
            left: 0,
        }
    }
}

impl DirList {
    pub(super) fn path_input(&mut self) -> &mut TextInput {
        &mut self.path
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

    /// A click (or `Enter`/`Space`) on `id`; `purpose` is what *Choose folder(s)…* picks for.
    pub(super) fn click(&mut self, id: DirId, purpose: PickPurpose, ctx: &mut Ctx<'_>) -> DirClick {
        let last = self.entries.len().saturating_sub(1);
        match id {
            DirId::Up(index) if index > 0 && index <= last => self.entries.swap(index, index - 1),
            DirId::Down(index) if index < last => self.entries.swap(index, index + 1),
            DirId::Remove(index) if index <= last && !self.entries.is_empty() => {
                let _removed = self.entries.remove(index);
            }
            DirId::Choose => {
                self.picker_failed = false;
                ctx.out.push(Action::PickFolders(purpose));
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
        (look, focus): (ButtonLook, Focus),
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
                    let hint =
                        if self.picker_failed { strings::PICK_FAILED } else { strings::HINT_PATH };
                    let x = rect.x.saturating_add(canvas.scale.px(tokens::SPACING * 2));
                    canvas.text(hint, x, rect, form::body(chrome.tertiary));
                }
            }
            DirId::Add => form::button(canvas, rect, strings::ADD, look),
        }
    }

    /// The path and its branch, left of its *Up* button at `up`.
    fn paint_entry(&self, canvas: &mut Canvas<'_, '_>, up: Rect, index: usize) {
        let Some(entry) = self.entries.get(index) else { return };
        let chrome = canvas.theme.chrome;
        let row = Rect { x: self.left, width: up.x.saturating_sub(self.left), ..up };
        let advance = canvas.text(&entry.shown, row.x, row, form::body(chrome.text));
        let (note, color) = match &entry.info {
            DirInfo::Directory(Some(branch)) => (branch.as_str(), chrome.muted),
            DirInfo::NotADirectory => (strings::NOT_A_FOLDER, chrome.danger),
            DirInfo::NotUsable => (strings::NOT_USABLE, chrome.danger),
            DirInfo::Directory(None) | DirInfo::Unknown => ("", chrome.muted),
        };
        let x = row.x.saturating_add(advance).saturating_add(canvas.scale.px(tokens::SPACING * 2));
        let style = TextStyleSpec { size: TextSize::Small, weight: tokens::WEIGHT_BODY, color };
        canvas.text(note, x, row, style);
    }
}

/// What can be clicked or focused in the add-directory dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Id {
    Dir(DirId),
    Cancel,
    Add,
}

fn is_input(id: Id) -> bool {
    id == Id::Dir(DirId::Path)
}

/// The *Add directory* dialog of a project.
#[derive(Debug)]
pub(crate) struct AddDirectory {
    pub(super) project: ProjectId,
    roots: Vec<String>,
    pub(super) dirs: DirList,
    pub(super) rect: Rect,
    controls: Controls<Id>,
    scroll: Scroll,
}

impl AddDirectory {
    /// The dialog of `project`, whose roots are `roots`; the path field has the keyboard.
    pub(crate) fn new(project: ProjectId, roots: Vec<String>) -> Self {
        let mut controls = Controls::default();
        controls.ui.focused = Some(Id::Dir(DirId::Path));
        Self {
            project,
            roots,
            dirs: DirList::default(),
            rect: Rect::default(),
            controls,
            scroll: Scroll::default(),
        }
    }

    pub(super) fn focused_input(&mut self) -> Option<&mut TextInput> {
        is_input(self.controls.ui.focused?).then(|| self.dirs.path_input())
    }

    pub(super) fn layout(&mut self, frame: &Frame<'_>) {
        let body_rows = self.dirs.entries.len().saturating_add(CONTROL_ROWS);
        let sheet = Sheet::new(frame, body_rows, frame.step(16));
        self.rect = sheet.rect;
        let mut body = Vec::new();
        self.dirs.layout(frame, &mut sheet.rows(), (&mut body, Id::Dir));
        let focused = self
            .controls
            .ui
            .focused
            .and_then(|id| body.iter().find(|e| e.id() == Some(id)).map(Element::rect));
        self.scroll.apply(&mut body, (sheet.body, sheet.content), focused);
        let mut elements = vec![sheet.title(strings::DIALOG_ADD_DIRECTORY)];
        elements.extend(body);
        elements.extend(sheet.buttons(frame, (Id::Cancel, Id::Add), strings::ADD));
        self.controls.elements = elements;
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

    fn activate(&mut self, id: Id, ctx: &mut Ctx<'_>) -> Reply {
        match id {
            Id::Dir(dir) => {
                let _click = self.dirs.click(dir, PickPurpose::AddDirectory(self.project), ctx);
                Reply::Keep
            }
            Id::Cancel => Reply::Close,
            Id::Add => self.finish(ctx),
        }
    }

    /// The picker gave no answer: the path field takes the keyboard.
    pub(super) fn picker_failed(&mut self) {
        self.dirs.picker_failed();
        self.controls.ui.focused = Some(Id::Dir(DirId::Path));
    }

    fn finish(&mut self, ctx: &mut Ctx<'_>) -> Reply {
        if !self.dirs.is_ready() {
            return Reply::Keep;
        }
        let mut roots: Vec<PathBuf> = self.roots.iter().map(PathBuf::from).collect();
        let new: Vec<PathBuf> =
            self.dirs.paths().into_iter().filter(|p| !roots.contains(p)).collect();
        roots.extend(new);
        ctx.out.push(Action::EditProject(self.project, ProjectEdit::SetRoots(roots)));
        Reply::Close
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        match self.controls.key(event, is_input) {
            KeyUse::Close => return Reply::Close,
            KeyUse::Activate => {
                return self.controls.ui.focused.map_or(Reply::Keep, |id| self.activate(id, ctx));
            }
            KeyUse::Moved => return Reply::Keep,
            KeyUse::Other => {}
        }
        let Some(input) = self.focused_input() else { return Reply::Keep };
        match input.handle_key(event, ctx.platform) {
            TextOutcome::Submit if self.dirs.path_input().text().trim().is_empty() => {
                self.finish(ctx)
            }
            TextOutcome::Submit => {
                self.dirs.submit_path(ctx);
                Reply::Keep
            }
            TextOutcome::Cancel => Reply::Close,
            TextOutcome::Copy(text) => {
                ctx.out.push(Action::CopyText(text));
                Reply::Keep
            }
            _ => Reply::Keep,
        }
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        form::panel(canvas, self.rect);
        let chrome = canvas.theme.chrome;
        for element in &self.controls.elements {
            match element {
                Element::Label { rect, text, style } => {
                    canvas.text(
                        text,
                        rect.x,
                        *rect,
                        TextStyleSpec { color: chrome.text, ..*style },
                    );
                }
                Element::Control { rect, id: Id::Dir(dir) } => {
                    let id = Id::Dir(*dir);
                    let states =
                        (self.controls.look(id, ButtonLook::Plain), self.controls.focus_of(id));
                    self.dirs.paint(canvas, (*rect, *dir), states);
                }
                Element::Control { rect, id: Id::Cancel } => {
                    let look = self.controls.look(Id::Cancel, ButtonLook::Plain);
                    form::button(canvas, *rect, strings::CANCEL, look);
                }
                Element::Control { rect, id: Id::Add } => {
                    let base = if self.dirs.is_ready() {
                        ButtonLook::Primary
                    } else {
                        ButtonLook::Disabled
                    };
                    form::button(canvas, *rect, strings::ADD, self.controls.look(Id::Add, base));
                }
            }
        }
        self.controls.paint_ring(canvas, is_input);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Key, Modifiers, NamedKey};
    use crate::layout::Platform;
    use ferrum_proto::Uuid;

    fn dialog() -> AddDirectory {
        AddDirectory::new(ProjectId(Uuid::from_u128(5)), vec!["/w/a".into()])
    }

    fn key(
        dialog: &mut AddDirectory,
        key: Key,
        modifiers: Modifiers,
        out: &mut Vec<Action>,
    ) -> Reply {
        dialog.key(&KeyEvent::press(key, modifiers), &mut Ctx { platform: Platform::Other, out })
    }

    #[test]
    fn every_control_is_reachable_by_keyboard_both_ways() {
        let mut out = Vec::new();
        let mut dialog = dialog();
        dialog
            .dirs
            .add(&[PathBuf::from("/w/b")], &mut Ctx { platform: Platform::Other, out: &mut out });
        let mut body = Vec::new();
        let mut rows = Rows::new(Rect::new(0, 0, 400, 400), 10, 1);
        dialog.dirs.layout(&crate::overlay::tests::frame(800), &mut rows, (&mut body, Id::Dir));
        body.extend([Id::Cancel, Id::Add].map(|id| Element::Control { rect: Rect::default(), id }));
        dialog.controls.elements = body;
        let mut seen = Vec::new();
        for _ in 0..7 {
            let _keep = key(&mut dialog, Key::Named(NamedKey::Tab), Modifiers::NONE, &mut out);
            seen.push(dialog.controls.ui.focused.unwrap());
        }
        let expected = [
            Id::Dir(DirId::Add),
            Id::Cancel,
            Id::Add,
            Id::Dir(DirId::Up(0)),
            Id::Dir(DirId::Down(0)),
            Id::Dir(DirId::Remove(0)),
            Id::Dir(DirId::Choose),
        ];
        assert_eq!(seen, expected, "from the path field, in layout order, wrapping");
        let _keep = key(&mut dialog, Key::Named(NamedKey::Enter), Modifiers::NONE, &mut out);
        let picked = Action::PickFolders(PickPurpose::AddDirectory(dialog.project));
        assert_eq!(out.last(), Some(&picked), "Enter acts on Choose folder(s)");
        let _keep = key(&mut dialog, Key::Named(NamedKey::Tab), Modifiers::SHIFT, &mut out);
        assert_eq!(
            dialog.controls.ui.focused,
            Some(Id::Dir(DirId::Remove(0))),
            "Shift+Tab goes back"
        );
        let _keep = key(&mut dialog, Key::Char(' '), Modifiers::NONE, &mut out);
        assert!(dialog.dirs.entries.is_empty(), "Space acts on Remove");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_is_marked_and_blocks_add() {
        use std::os::unix::ffi::OsStrExt as _;
        let mut out = Vec::new();
        let mut dialog = dialog();
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(b"/w/\xff"));
        dialog.dirs.add(
            std::slice::from_ref(&path),
            &mut Ctx { platform: Platform::Other, out: &mut out },
        );
        assert_eq!(out, [Action::InspectPaths(vec![path.clone()])], "kept as the OS gave it");
        dialog.dirs.inspected(&path, &DirInfo::Directory(None));
        assert_eq!(dialog.dirs.entries[0].info, DirInfo::NotUsable);
        assert!(!dialog.dirs.is_ready(), "the daemon could not store it: Add stays disabled");
    }

    #[test]
    fn the_path_field_takes_bytes_up_to_the_models_cap() {
        let mut list = DirList::default();
        list.path_input().paste(&"é".repeat(MAX_TEXT_BYTES));
        assert_eq!(list.path_input().text().len(), MAX_TEXT_BYTES, "bytes, not characters");
    }
}
