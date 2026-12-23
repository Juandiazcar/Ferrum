//! The *Export* dialog (`FR-DATA-002`, `docs/09` §8: "Export `.ferrum` (choose contents)"): where
//! the archive goes, what it holds, and whether the terminal history is in it (`docs/10` §4).

use std::path::{Path, PathBuf};

use ferrum_project::MAX_TEXT_BYTES;
use ferrum_project::transfer::{Part, TransferFailure};

use crate::action::Action;
use crate::draw::Canvas;
use crate::edit::{PickPurpose, TransferRequest};
use crate::geometry::Point;
use crate::input::KeyEvent;
use crate::strings::{self, transfer as text};
use crate::text_input::{Cap, InputId, TextInput};
use crate::widgets::form::ButtonLook;

use super::page::{Ask, Button, Page, Row};
use super::{Ctx, Frame, Protocol, Reply};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Id {
    Path,
    Browse,
    Part(Part),
    Cancel,
    Export,
}

/// The contents offered, with their names.
const PARTS: [(Part, &str); 4] = [
    (Part::Settings, text::SETTINGS_AND_KEYS),
    (Part::Themes, text::THEMES),
    (Part::Projects, text::PROJECTS_AND_LAYOUTS),
    (Part::Scrollback, text::TERMINAL_HISTORY),
];

/// What the dialog is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Asking; what went wrong the last time.
    Asking(Option<&'static str>),
    /// The archive is being written.
    Exporting,
}

/// The *Export* dialog.
#[derive(Debug)]
pub(crate) struct Export {
    path: TextInput,
    parts: Vec<Part>,
    protocol: Protocol,
    state: State,
    pub(super) page: Page<Id>,
}

impl Export {
    /// A dialog that suggests `path` and everything but the history.
    pub(crate) fn new(path: &Path, protocol: Protocol) -> Self {
        let mut parts = vec![Part::Settings, Part::Themes];
        parts.extend((protocol == Protocol::Transfers).then_some(Part::Projects));
        Self {
            path: TextInput::with_cap(
                path.to_str().unwrap_or_default(),
                Cap::Bytes(MAX_TEXT_BYTES),
            ),
            parts,
            protocol,
            state: State::Asking(None),
            page: Page::focused(Id::Path),
        }
    }

    /// Whether `part` can be chosen now: the daemon writes the projects and histories, and a
    /// history goes with its project.
    fn is_offered(&self, part: Part) -> bool {
        match part {
            Part::Settings | Part::Themes => true,
            Part::Projects => self.protocol == Protocol::Transfers,
            Part::Scrollback => self.parts.contains(&Part::Projects),
        }
    }

    fn target(&self) -> PathBuf {
        PathBuf::from(self.path.text().trim())
    }

    fn is_ready(&self) -> bool {
        self.state != State::Exporting && !self.parts.is_empty() && self.target().is_absolute()
    }

    pub(super) fn layout(&mut self, frame: &Frame<'_>) {
        let (rows, export) =
            (self.rows(), if self.is_ready() { ButtonLook::Primary } else { ButtonLook::Disabled });
        let footer = vec![
            Button::new(Id::Cancel, strings::CANCEL, ButtonLook::Plain),
            Button::new(Id::Export, text::EXPORT, export),
        ];
        self.page.layout(frame, (text::EXPORT_DATA, rows), footer);
    }

    fn rows(&self) -> Vec<Row<Id>> {
        let browse = Button::new(Id::Browse, text::BROWSE, ButtonLook::Plain);
        let mut rows = vec![
            Row::Text(text::EXPORT_TO.to_owned()),
            Row::Field(Id::Path, browse),
            Row::Text(text::CONTENTS.to_owned()),
        ];
        rows.extend(PARTS.map(|(part, name)| {
            let (template, look) = if self.parts.contains(&part) {
                (text::CHOSEN, ButtonLook::Selected)
            } else if self.is_offered(part) {
                (text::NOT_CHOSEN, ButtonLook::Plain)
            } else if self.protocol == Protocol::Transfers {
                (text::NOT_CHOSEN, ButtonLook::Disabled)
            } else {
                (text::CONTENT_NEEDS_DAEMON, ButtonLook::Disabled)
            };
            let label = template.replace(strings::NAME, name);
            Row::Buttons(vec![Button::new(Id::Part(part), &label, look)])
        }));
        let has_history = self.parts.contains(&Part::Scrollback);
        let history = if has_history { text::HISTORY_INCLUDED } else { text::HISTORY_LEFT_OUT };
        rows.push(Row::Text(history.to_owned()));
        match self.state {
            State::Asking(None) => {}
            State::Asking(Some(problem)) => rows.push(Row::Text(problem.to_owned())),
            State::Exporting => rows.push(Row::Text(text::EXPORTING.to_owned())),
        }
        rows
    }

    pub(super) fn click(&mut self, point: Point, ctx: &mut Ctx<'_>) -> Reply {
        let ask = self.page.click(point);
        self.answer(ask, ctx)
    }

    pub(super) fn key(&mut self, event: &KeyEvent<'_>, ctx: &mut Ctx<'_>) -> Reply {
        let input = self.page.field().map(|_| &mut self.path);
        let ask = self.page.key(event, input, ctx);
        self.answer(ask, ctx)
    }

    fn answer(&mut self, ask: Ask<Id>, ctx: &mut Ctx<'_>) -> Reply {
        match ask {
            Ask::None => {}
            Ask::Close | Ask::Act(Id::Cancel) => {
                if self.state == State::Exporting {
                    ctx.out.push(Action::Transfer(TransferRequest::Cancel));
                }
                return Reply::Close;
            }
            // The helper that would open the picker is writing the archive.
            Ask::Act(Id::Browse) if self.state == State::Exporting => {}
            Ask::Act(Id::Browse) => {
                let purpose = PickPurpose::ExportFolder(self.path.id());
                ctx.out.push(Action::PickFolders(purpose));
            }
            Ask::Act(Id::Part(part)) => self.toggle(part),
            Ask::Act(Id::Export | Id::Path) | Ask::Submit(_) => {
                if self.is_ready() {
                    self.state = State::Exporting;
                    let request =
                        TransferRequest::Export { path: self.target(), parts: self.parts.clone() };
                    ctx.out.push(Action::Transfer(request));
                }
            }
        }
        Reply::Keep
    }

    fn toggle(&mut self, part: Part) {
        if self.state == State::Exporting || !self.is_offered(part) {
            return;
        }
        if self.parts.contains(&part) {
            self.parts.retain(|known| *known != part);
            if part == Part::Projects {
                self.parts.retain(|known| *known != Part::Scrollback);
            }
        } else {
            self.parts.push(part);
        }
    }

    pub(super) fn input(&mut self) -> Option<&mut TextInput> {
        self.page.field().map(|_| &mut self.path)
    }

    /// The folder chosen: the archive keeps its name in it. One chosen once the export runs is
    /// too late.
    pub(super) fn picked(&mut self, asked: InputId, paths: &[PathBuf]) {
        if self.state == State::Exporting || self.path.id() != asked {
            return;
        }
        let Some(folder) = paths.first() else { return };
        let target = self.target();
        let name = target.file_name().unwrap_or_else(|| text::ARCHIVE_NAME.as_ref());
        match folder.join(name).to_str() {
            Some(path) => self.path = TextInput::with_cap(path, Cap::Bytes(MAX_TEXT_BYTES)),
            None => self.state = State::Asking(Some(strings::NOT_USABLE)),
        }
    }

    pub(super) fn picker_failed(&mut self, asked: InputId) {
        if self.state == State::Exporting || self.path.id() != asked {
            return;
        }
        self.state = State::Asking(Some(strings::PICK_FAILED));
        self.page.controls.ui.focused = Some(Id::Path);
    }

    /// The export did not happen.
    pub(crate) fn failed(&mut self, failure: TransferFailure) {
        self.state = State::Asking(Some(text::failure(failure)));
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_, '_>) {
        self.page.paint(canvas, |id| (id == Id::Path).then_some(&self.path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{Key, Modifiers, NamedKey};
    use crate::layout::Platform;
    use crate::overlay::tests::frame;

    const TARGET: &str = if cfg!(windows) { r"C:\u\all.ferrum" } else { "/u/all.ferrum" };

    fn dialog(protocol: Protocol) -> Export {
        let mut dialog = Export::new(Path::new(TARGET), protocol);
        dialog.layout(&frame(900));
        dialog
    }

    /// Presses `keys` one after the other, laid out after each as the window does.
    fn press(dialog: &mut Export, keys: &[Key]) -> (Reply, Vec<Action>) {
        let (mut out, mut reply) = (Vec::new(), Reply::Keep);
        for key in keys {
            let event = KeyEvent::press(*key, Modifiers::NONE);
            reply = dialog.key(&event, &mut Ctx { platform: Platform::Other, out: &mut out });
            dialog.layout(&frame(900));
        }
        (reply, out)
    }

    const TAB: Key = Key::Named(NamedKey::Tab);
    const ENTER: Key = Key::Named(NamedKey::Enter);

    #[test]
    fn the_keyboard_alone_chooses_the_contents_and_exports() {
        let mut dialog = dialog(Protocol::Transfers);
        assert!(dialog.page.shown().contains(text::HISTORY_LEFT_OUT), "docs/10 §4: it says so");
        // Path, Browse, Settings (off), Themes, Projects, History (on), Cancel, Export.
        let space = Key::Char(' ');
        let keys = [TAB, TAB, space, TAB, TAB, TAB, space, TAB, TAB, ENTER];
        let (reply, out) = press(&mut dialog, &keys);
        assert!(matches!(reply, Reply::Keep), "open until it is done");
        let parts = vec![Part::Themes, Part::Projects, Part::Scrollback];
        let request = TransferRequest::Export { path: TARGET.into(), parts };
        assert_eq!(out, [Action::Transfer(request)]);
        assert!(!dialog.page.shown().contains(text::HISTORY_LEFT_OUT));
        assert!(dialog.page.shown().contains(text::EXPORTING));
        assert_eq!(press(&mut dialog, &[ENTER]).1, [], "once");
        dialog.failed(TransferFailure::Exists);
        dialog.layout(&frame(900));
        assert!(dialog.page.shown().contains(text::failure(TransferFailure::Exists)));
        assert_eq!(press(&mut dialog, &[ENTER]).1.len(), 1, "again");
    }

    #[test]
    fn escape_closes_and_stops_an_export_under_way() {
        let escape = [Key::Named(NamedKey::Escape)];
        let mut asking = dialog(Protocol::Transfers);
        let (reply, out) = press(&mut asking, &escape);
        assert!(matches!(reply, Reply::Close));
        assert_eq!(out, []);
        let mut running = dialog(Protocol::Transfers);
        let _started = press(&mut running, &[ENTER]);
        let (reply, out) = press(&mut running, &escape);
        assert!(matches!(reply, Reply::Close));
        assert_eq!(out, [Action::Transfer(TransferRequest::Cancel)]);
    }

    /// Browse, or the answer of a picker opened before, must not make a running export look over:
    /// it could not be cancelled any more.
    #[test]
    fn a_folder_picker_does_not_touch_an_export_under_way() {
        let mut dialog = dialog(Protocol::Transfers);
        let _started = press(&mut dialog, &[ENTER]);
        assert_eq!(press(&mut dialog, &[TAB, ENTER]).1, [], "no picker");
        let input = dialog.path.id();
        dialog.picker_failed(input);
        dialog.picked(input, &[PathBuf::from(TARGET).parent().unwrap().join("in")]);
        assert_eq!(dialog.target(), Path::new(TARGET));
        let (_, out) = press(&mut dialog, &[Key::Named(NamedKey::Escape)]);
        assert_eq!(out, [Action::Transfer(TransferRequest::Cancel)]);
    }

    #[test]
    fn an_older_daemon_exports_the_settings_only() {
        let mut dialog = dialog(Protocol::Projects);
        for part in [Part::Projects, Part::Scrollback] {
            let button = dialog.page.button(Id::Part(part)).unwrap();
            assert_eq!(button.look, ButtonLook::Disabled);
            assert!(button.label.contains(strings::NEEDS_NEWER_DAEMON));
            dialog.toggle(part);
        }
        assert_eq!(dialog.parts, [Part::Settings, Part::Themes]);
    }

    #[test]
    fn nothing_to_export_or_nowhere_to_is_not_exported() {
        let mut dialog = dialog(Protocol::Transfers);
        for part in [Part::Settings, Part::Themes, Part::Projects] {
            dialog.toggle(part);
        }
        assert_eq!(press(&mut dialog, &[ENTER]).1, []);
        dialog.toggle(Part::Themes);
        dialog.path = TextInput::with_cap("relative", Cap::Bytes(MAX_TEXT_BYTES));
        assert_eq!(press(&mut dialog, &[ENTER]).1, []);
        let folder = PathBuf::from(TARGET).parent().unwrap().join("in");
        let gone = TextInput::new("", 1).id();
        dialog.picked(gone, &["/other".into()]);
        dialog.picker_failed(gone);
        assert_eq!(dialog.state, State::Asking(None), "the answer to a dialog closed before");
        assert!(!dialog.path.text().contains("other"));
        dialog.picked(dialog.path.id(), std::slice::from_ref(&folder));
        assert_eq!(dialog.target(), folder.join("relative"), "its name in the folder");
    }
}
