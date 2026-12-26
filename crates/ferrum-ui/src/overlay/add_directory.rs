//! The *Add directory* dialog of a project's menu (`docs/09` §2): the directory list of
//! `dirs.rs` and *Add*, which asks for the new directories after the roots of the project.

use ferrum_proto::ProjectId;
use ferrum_render::Rect;

use crate::action::Action;
use crate::draw::{Canvas, TextStyleSpec};
use crate::edit::ProjectEdit;
use crate::geometry::Point;
use crate::input::KeyEvent;
use crate::strings;
use crate::text_input::{TextInput, TextOutcome};
use crate::widgets::form::{self, ButtonLook, Element};

use super::controls::{Controls, KeyUse, Scroll};
use super::dirs::{CONTROL_ROWS, DirClick, DirId, DirList};
use super::sheet::Sheet;
use super::{Ctx, Frame, Reply};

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
    project: ProjectId,
    pub(super) dirs: DirList,
    pub(super) rect: Rect,
    controls: Controls<Id>,
    scroll: Scroll,
}

impl AddDirectory {
    /// The dialog of `project`; the path field has the keyboard.
    pub(crate) fn new(project: ProjectId) -> Self {
        let mut controls = Controls::default();
        controls.ui.focused = Some(Id::Dir(DirId::Path));
        Self {
            project,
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
                if self.dirs.click(dir, ctx) == DirClick::FocusPath {
                    self.controls.ui.focused = Some(Id::Dir(DirId::Path));
                }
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
        let edit = ProjectEdit::AddRoots(self.dirs.paths());
        ctx.out.push(Action::EditProject(self.project, edit));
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
            TextOutcome::PasteRequested(input) => {
                ctx.out.push(Action::PasteText(input));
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
#[path = "add_directory/tests.rs"]
mod tests;
