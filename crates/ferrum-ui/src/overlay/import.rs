//! The *Import* dialog (`FR-DATA-003`, `docs/09` §8: "Import (merge/replace)"), step by step:
//! the archive's path; what it holds, *Merge* or *Replace*, and where the project folders that
//! are not on this computer are; for a replace, a confirmation that names what is lost, with
//! *Cancel* focused; and the result with the backups. Nothing changes before *Import*; closing
//! the dialog earlier drops what was unpacked, and later leaves the import running.

use std::path::{Path, PathBuf};

use ferrum_project::MAX_TEXT_BYTES;
use ferrum_project::transfer::{
    ImportMode, Part, Preview, RootMove, TransferFailure, TransferOutcome,
};

use crate::action::Action;
use crate::draw::Canvas;
use crate::edit::{DirInfo, PickPurpose, TransferRequest};
use crate::geometry::Point;
use crate::input::KeyEvent;
use crate::model::Model;
use crate::strings::{self, transfer as text};
use crate::text_input::{Cap, InputId, TextInput};
use crate::widgets::form::ButtonLook;

use super::page::{Ask, Button, Page, Row};
use super::{Ctx, Frame, Protocol, Reply};

mod contents;

use contents::{concerns, contents, count, done};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Id {
    Path,
    Browse,
    Mode(ImportMode),
    Root(usize),
    BrowseRoot(usize),
    Cancel,
    Main,
}

/// What the dialog is doing.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    /// Asking for the archive.
    Choose,
    /// It is being unpacked.
    Opening,
    /// What it holds.
    Review,
    /// The confirmation of a replace.
    Confirm,
    /// The import runs.
    Importing,
    /// It is done; what to say of it.
    Done(Vec<String>),
}

/// A folder of the archive that is not here, and where the user says it is.
#[derive(Debug)]
struct Root {
    from: String,
    to: TextInput,
    /// The path last asked about, and what it names.
    checked: Option<(PathBuf, DirInfo)>,
}

impl Root {
    /// A folder whose path this system can use is offered as it is: it can be made later.
    fn new(from: &str) -> Self {
        let to = if Path::new(from).is_absolute() { from } else { "" };
        Self { from: from.to_owned(), to: field(to), checked: None }
    }

    fn path(&self) -> PathBuf {
        PathBuf::from(self.to.text().trim())
    }

    /// What is wrong with the folder said, if anything.
    fn hint(&self) -> Option<&'static str> {
        let path = self.path();
        if !path.is_absolute() {
            return (!path.as_os_str().is_empty()).then_some(text::ROOT_NOT_ABSOLUTE);
        }
        let missing = (path, DirInfo::NotADirectory);
        (self.checked.as_ref() == Some(&missing)).then_some(text::ROOT_NOT_HERE)
    }
}

fn field(text: &str) -> TextInput {
    TextInput::with_cap(text, Cap::Bytes(MAX_TEXT_BYTES))
}

/// The *Import* dialog.
#[derive(Debug)]
pub(crate) struct Import {
    path: TextInput,
    step: Step,
    /// What went wrong the last time.
    problem: Option<&'static str>,
    preview: Preview,
    mode: ImportMode,
    roots: Vec<Root>,
    protocol: Protocol,
    pub(super) page: Page<Id>,
}

impl Import {
    pub(crate) fn new(protocol: Protocol) -> Self {
        Self {
            path: field(""),
            step: Step::Choose,
            problem: None,
            preview: Preview::default(),
            mode: ImportMode::Merge,
            roots: Vec::new(),
            protocol,
            page: Page::focused(Id::Path),
        }
    }

    fn has(&self, part: Part) -> bool {
        self.preview.parts.contains(&part)
    }

    /// Whether the main button does something now.
    fn is_ready(&self) -> bool {
        match self.step {
            Step::Choose => Path::new(self.path.text().trim()).is_absolute(),
            Step::Review => {
                self.can_take_projects() && self.roots.iter().all(|root| root.path().is_absolute())
            }
            Step::Confirm => true,
            Step::Opening | Step::Importing | Step::Done(_) => false,
        }
    }

    fn can_take_projects(&self) -> bool {
        self.protocol == Protocol::Transfers || !self.has(Part::Projects)
    }

    fn go(&mut self, step: Step, focused: Option<Id>) {
        self.step = step;
        self.problem = None;
        self.page.controls.ui.focused = focused;
    }

    pub(super) fn layout(&mut self, frame: &Frame<'_>, model: &Model) {
        let mut rows = match &self.step {
            Step::Choose => vec![
                Row::Text(text::IMPORT_FROM.to_owned()),
                Row::Field(Id::Path, Button::new(Id::Browse, text::BROWSE, ButtonLook::Plain)),
                Row::Text(text::OPEN_HINT.to_owned()),
            ],
            Step::Opening => vec![Row::Text(text::OPENING.to_owned())],
            Step::Review => self.review(),
            Step::Confirm => self.losses(model),
            Step::Importing => {
                vec![Row::Text(text::IMPORTING.into()), Row::Text(text::IMPORT_GOES_ON.into())]
            }
            Step::Done(lines) => lines.iter().cloned().map(Row::Text).collect(),
        };
        rows.extend(self.problem.map(|problem| Row::Text(problem.to_owned())));
        let title =
            if self.step == Step::Confirm { text::REPLACE_TITLE } else { text::IMPORT_DATA };
        self.page.layout(frame, (title, rows), self.footer());
    }

    fn footer(&self) -> Vec<Button<Id>> {
        let main = match self.step {
            Step::Choose => Some(text::OPEN),
            Step::Review => Some(text::IMPORT),
            Step::Confirm => Some(text::REPLACE),
            Step::Opening | Step::Importing | Step::Done(_) => None,
        };
        let is_over = matches!(self.step, Step::Importing | Step::Done(_));
        let cancel = if is_over { text::CLOSE } else { strings::CANCEL };
        let look = if self.is_ready() { ButtonLook::Primary } else { ButtonLook::Disabled };
        let mut footer = vec![Button::new(Id::Cancel, cancel, ButtonLook::Plain)];
        footer.extend(main.map(|label| Button::new(Id::Main, label, look)));
        footer
    }

    /// What the archive holds, how to take it, what that brings, and the folders to say.
    fn review(&self) -> Vec<Row<Id>> {
        let mut rows: Vec<Row<Id>> = contents(&self.preview).into_iter().map(Row::Text).collect();
        let mode = |mode, label| {
            let is_chosen = self.mode == mode;
            let look = if is_chosen { ButtonLook::Selected } else { ButtonLook::Plain };
            Button::new(Id::Mode(mode), label, look)
        };
        rows.push(Row::Buttons(vec![
            mode(ImportMode::Merge, text::MERGE),
            mode(ImportMode::Replace, text::REPLACE),
        ]));
        let (what, brings) = match self.mode {
            ImportMode::Merge => (text::MERGE_WHAT, &self.preview.merge),
            ImportMode::Replace => (text::REPLACE_WHAT, &self.preview.replace),
        };
        rows.push(Row::Text(what.to_owned()));
        rows.extend(concerns(brings).into_iter().map(Row::Text));
        if !self.can_take_projects() {
            rows.push(Row::Text(text::IMPORT_NEEDS_DAEMON.to_owned()));
            return rows;
        }
        if !self.roots.is_empty() {
            rows.push(Row::Text(text::ROOTS_MISSING.to_owned()));
        }
        for (index, root) in self.roots.iter().enumerate() {
            let browse = Button::new(Id::BrowseRoot(index), text::BROWSE, ButtonLook::Plain);
            rows.push(Row::Text(root.from.clone()));
            rows.push(Row::Field(Id::Root(index), browse));
            rows.extend(root.hint().map(|hint| Row::Text(hint.to_owned())));
        }
        rows
    }

    /// What a replace loses, by name.
    fn losses(&self, model: &Model) -> Vec<Row<Id>> {
        let mut lines = vec![text::REPLACE_WHY.to_owned()];
        if self.has(Part::Settings) {
            lines.push(text::LOSE_SETTINGS.to_owned());
        }
        if self.has(Part::Themes) {
            lines.push(text::LOSE_THEMES.to_owned());
        }
        if self.has(Part::Projects) && !model.projects.is_empty() {
            let names: Vec<&str> = model.projects.iter().map(|p| p.name.as_str()).collect();
            lines.push(text::LOSE_PROJECTS.replace(strings::NAME, &names.join(", ")));
            let sessions: usize = model.projects.iter().map(|project| project.sessions.len()).sum();
            if sessions > 0 {
                lines.push(count(text::LOSE_SESSIONS, sessions));
            }
        }
        lines.into_iter().map(Row::Text).collect()
    }

    pub(super) fn click(&mut self, point: Point, ctx: &mut Ctx<'_>) -> Reply {
        let ask = self.page.click(point);
        self.answer(ask, ctx)
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        let input = match self.page.field() {
            Some(Id::Root(index)) => self.roots.get_mut(index).map(|root| &mut root.to),
            Some(_) => Some(&mut self.path),
            None => None,
        };
        let ask = self.page.key(event, input, ctx);
        self.answer(ask, ctx)
    }

    fn answer(&mut self, ask: Ask<Id>, ctx: &mut Ctx<'_>) -> Reply {
        match ask {
            Ask::None => {}
            Ask::Close | Ask::Act(Id::Cancel) => return self.cancel(ctx),
            Ask::Act(Id::Browse) => {
                let purpose = PickPurpose::ImportArchive(self.path.id());
                ctx.out.push(Action::PickFolders(purpose));
            }
            Ask::Act(Id::BrowseRoot(index)) => {
                let input = self.roots.get(index).map(|root| root.to.id());
                let purpose = input.map(PickPurpose::ImportRoot);
                ctx.out.extend(purpose.map(Action::PickFolders));
            }
            Ask::Act(Id::Mode(mode)) => self.mode = mode,
            Ask::Act(Id::Main | Id::Path | Id::Root(_)) | Ask::Submit(_) => {
                if self.is_ready() {
                    self.proceed(ctx);
                }
            }
        }
        self.check_roots(ctx);
        Reply::Keep
    }

    /// The main button: the next step.
    fn proceed(&mut self, ctx: &mut Ctx<'_>) {
        match (&self.step, self.mode) {
            (Step::Choose, _) => {
                let path = PathBuf::from(self.path.text().trim());
                self.go(Step::Opening, None);
                ctx.out.push(Action::Transfer(TransferRequest::Open { path }));
            }
            (Step::Review, ImportMode::Replace) => self.go(Step::Confirm, Some(Id::Cancel)),
            (Step::Review | Step::Confirm, mode) => {
                let to = |root: &Root| RootMove {
                    from: root.from.clone(),
                    to: root.to.text().trim().to_owned(),
                };
                let roots = self.roots.iter().map(to).collect();
                self.go(Step::Importing, None);
                ctx.out.push(Action::Transfer(TransferRequest::Import { mode, roots }));
            }
            _ => {}
        }
    }

    /// *Cancel* and `Esc`: back from the confirmation, else out.
    fn cancel(&mut self, ctx: &mut Ctx<'_>) -> Reply {
        match self.step {
            Step::Confirm => {
                self.go(Step::Review, Some(Id::Mode(ImportMode::Replace)));
                return Reply::Keep;
            }
            Step::Opening | Step::Review => {
                ctx.out.push(Action::Transfer(TransferRequest::Cancel));
            }
            Step::Choose | Step::Importing | Step::Done(_) => {}
        }
        Reply::Close
    }

    /// Asks what the folders said name, once their field no longer has the keyboard.
    fn check_roots(&mut self, ctx: &mut Ctx<'_>) {
        let edited = self.page.field();
        let mut asked = Vec::new();
        for (index, root) in self.roots.iter_mut().enumerate() {
            let path = root.path();
            let is_known = root.checked.as_ref().is_some_and(|(known, _)| *known == path);
            if edited != Some(Id::Root(index)) && !is_known && path.is_absolute() {
                root.checked = Some((path.clone(), DirInfo::Unknown));
                asked.push(path);
            }
        }
        if !asked.is_empty() {
            ctx.out.push(Action::InspectPaths(asked));
        }
    }

    pub(super) fn inspected(&mut self, path: &Path, info: &DirInfo) {
        for (known, found) in self.roots.iter_mut().filter_map(|root| root.checked.as_mut()) {
            if known == path {
                found.clone_from(info);
            }
        }
    }

    pub(super) fn input(&mut self) -> Option<&mut TextInput> {
        match self.page.field()? {
            Id::Root(index) => self.roots.get_mut(index).map(|root| &mut root.to),
            _ => Some(&mut self.path),
        }
    }

    /// The input `asked`, if it is still shown.
    fn asked(&mut self, asked: InputId) -> Option<(Id, &mut TextInput)> {
        match self.step {
            Step::Choose => Some((Id::Path, &mut self.path)).filter(|(_, to)| to.id() == asked),
            Step::Review => {
                let mut roots = self.roots.iter_mut().enumerate();
                roots.find_map(|(n, r)| (r.to.id() == asked).then_some((Id::Root(n), &mut r.to)))
            }
            _ => None,
        }
    }

    /// The archive or folder chosen for the input `asked` (none: cancelled).
    pub(super) fn picked(&mut self, asked: InputId, paths: &[PathBuf], ctx: &mut Ctx<'_>) {
        let Some((path, (_, input))) = paths.first().zip(self.asked(asked)) else { return };
        let Some(path) = path.to_str() else {
            self.problem = Some(strings::NOT_USABLE);
            return;
        };
        *input = field(path);
        self.problem = None;
        self.check_roots(ctx);
    }

    pub(super) fn picker_failed(&mut self, asked: InputId) {
        let Some((id, _)) = self.asked(asked) else { return };
        self.problem = Some(strings::PICK_FAILED);
        self.page.controls.ui.focused = Some(id);
    }

    /// The archive was opened, the import is done, or it did not happen.
    pub(crate) fn finished(&mut self, outcome: &TransferOutcome, ctx: &mut Ctx<'_>) {
        match outcome {
            TransferOutcome::Opened(preview) => {
                self.roots = preview.missing_roots.iter().map(|root| Root::new(root)).collect();
                self.preview = preview.clone();
                self.go(Step::Review, Some(Id::Mode(ImportMode::Merge)));
                self.mode = ImportMode::Merge;
                self.check_roots(ctx);
            }
            TransferOutcome::Imported { parts, skipped_shortcuts, backups } => {
                let lines = done(parts, *skipped_shortcuts, backups);
                self.go(Step::Done(lines), Some(Id::Cancel));
            }
            TransferOutcome::Failed(failure) => {
                // The archive stays open when only the folders have to be said again or another
                // helper was running; anything else starts over.
                let is_kept = matches!(failure, TransferFailure::BadRoots | TransferFailure::Busy);
                if self.step == Step::Importing && is_kept {
                    self.go(Step::Review, Some(Id::Mode(self.mode)));
                } else {
                    self.go(Step::Choose, Some(Id::Path));
                }
                self.problem = Some(text::failure(*failure));
            }
            _ => {}
        }
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        self.page.paint(canvas, |id| match id {
            Id::Path => Some(&self.path),
            Id::Root(index) => self.roots.get(index).map(|root| &root.to),
            _ => None,
        });
    }
}

#[cfg(test)]
mod tests;
