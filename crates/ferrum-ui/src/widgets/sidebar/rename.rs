//! Renaming in place (`FR-UI-002`, `docs/09` §2: double-click or `F2`): the row's name becomes
//! a text input; Enter or a click elsewhere keeps the new name, Escape keeps the old one. An
//! unchanged name asks nothing; an empty session name goes back to the default name; an empty
//! project name is not a name.

use ferrum_proto::{ProjectId, SessionId};

use crate::action::Action;
use crate::edit::ProjectEdit;
use crate::input::KeyEvent;
use crate::layout::Platform;
use crate::model::Model;
use crate::text_input::{TextInput, TextOutcome};

use super::{Sidebar, SidebarRow};

/// What is being renamed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum RenameTarget {
    /// A project.
    Project(ProjectId),
    /// A session.
    Session(SessionId),
}

/// A rename in progress: the target, its name before, and the input.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct Rename {
    pub(super) target: RenameTarget,
    before: String,
    pub(super) input: TextInput,
}

impl Sidebar {
    /// Starts renaming `row` (a project header or a session item) with names of at most
    /// `max_chars` characters; `false` for other rows.
    pub fn start_rename(&mut self, model: &Model, row: SidebarRow, max_chars: usize) -> bool {
        let (target, name) = match row {
            SidebarRow::Project(index) => match model.projects.get(index) {
                Some(p) => (RenameTarget::Project(p.id), p.name.as_str()),
                None => return false,
            },
            SidebarRow::Session(project, session) => {
                match model.projects.get(project).and_then(|p| p.sessions.get(session)) {
                    Some(s) => (RenameTarget::Session(s.id), s.name.as_str()),
                    None => return false,
                }
            }
            SidebarRow::Header | SidebarRow::NewProject | SidebarRow::Settings => return false,
        };
        let input = TextInput::new(name, max_chars);
        self.rename = Some(Rename { target, before: name.to_owned(), input });
        true
    }

    /// Starts renaming the session `id` (`F2`, the *Rename session* command), expanding its
    /// project so the row shows.
    pub fn rename_session(&mut self, model: &Model, id: SessionId, max_chars: usize) -> bool {
        let Some((project, _)) = model.session(id) else { return false };
        let Some(entry) = model.projects.get(project) else { return false };
        self.collapsed.retain(|collapsed| *collapsed != entry.id);
        let index = entry.sessions.iter().position(|s| s.id == id).unwrap_or_default();
        self.start_rename(model, SidebarRow::Session(project, index), max_chars)
    }

    /// Abandons the rename of a session: its number may come again for another one.
    pub(crate) fn drop_session_rename(&mut self) {
        self.rename.take_if(|rename| matches!(rename.target, RenameTarget::Session(_)));
    }

    /// The rename in progress.
    pub(crate) fn renaming(&self) -> Option<(RenameTarget, &TextInput)> {
        self.rename.as_ref().map(|rename| (rename.target, &rename.input))
    }

    /// The input of the rename in progress (IME).
    pub(crate) fn rename_input(&mut self) -> Option<&mut TextInput> {
        self.rename.as_mut().map(|rename| &mut rename.input)
    }

    /// A key while renaming: edits, keeps (Enter) or abandons (Escape) the name. Returns what
    /// the input did.
    pub fn rename_key(
        &mut self,
        event: &KeyEvent<'_>,
        platform: Platform,
        out: &mut Vec<Action>,
    ) -> TextOutcome {
        let Some(rename) = self.rename.as_mut() else { return TextOutcome::Ignored };
        let outcome = rename.input.handle_key(event, platform);
        match &outcome {
            TextOutcome::Submit => self.finish_rename(out),
            TextOutcome::Cancel => self.rename = None,
            TextOutcome::PasteRequested(input) => out.push(Action::PasteText(*input)),
            TextOutcome::Copy(text) => out.push(Action::CopyText(text.clone())),
            _ => {}
        }
        outcome
    }

    /// Ends the rename in progress, asking for the new name when it changed.
    pub fn finish_rename(&mut self, out: &mut Vec<Action>) {
        let Some(rename) = self.rename.take() else { return };
        let name = rename.input.text().trim().to_owned();
        if name == rename.before {
            return;
        }
        match rename.target {
            RenameTarget::Session(session) => out.push(Action::RenameSession { session, name }),
            RenameTarget::Project(project) if !name.is_empty() => {
                out.push(Action::EditProject(project, ProjectEdit::Rename(name)));
            }
            RenameTarget::Project(_) => {}
        }
    }
}
