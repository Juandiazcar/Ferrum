//! The sidebar's and the dialogs' actions as protocol messages (`docs/09` §2–3). A daemon older
//! than protocol 1.3 gets the 1.0 messages that do the same: `CreateProject` for a new project
//! (then its color and icon), one *Scratch* project reused by every quick terminal (`docs/09`
//! §2), `CreateSession` to open a project. What it cannot do at all (*Remove*, *Duplicate
//! layout*, *Add directory*) the menu shows disabled with the reason (`ferrum-ui`). Paths reach
//! the protocol only as UTF-8 (`docs/11` §4: never lossily): another path is refused here.

use std::path::PathBuf;
use std::time::Instant;

use ferrum_project::transfer::TransferOutcome;
use ferrum_proto::{
    Arrangement, ClientMessage, List, NewProject, ProjectChange, ProjectId, RecipeEntry,
    RecipeSpec, Rgb, Text,
};
use ferrum_ui::edit::settings::SettingsNews;
use ferrum_ui::edit::{DraftArrangement, PickPurpose, ProjectDraft, ProjectEdit};
use ferrum_ui::{Action, Notice, strings};

use super::Awaiting;
use super::limits::Starts;
use crate::app::App;
use crate::pick::{Picked, Task};

/// The protocol form of a color.
pub(super) fn rgb(color: ferrum_render::Rgb) -> Rgb {
    let [_, r, g, b] = color.pixel().to_be_bytes();
    Rgb { r, g, b }
}

fn optional(text: &str) -> Option<Text> {
    (!text.is_empty()).then(|| Text::new(text))
}

/// `paths` as protocol texts; `None` when one is not UTF-8 (the dialogs never let one through).
pub(super) fn path_texts(paths: &[PathBuf]) -> Option<List<Text>> {
    let texts: Option<Vec<Text>> = paths.iter().map(|path| path.to_str().map(Text::new)).collect();
    // The model caps roots far below the list cap; past it the list is refused.
    List::new(texts?).ok()
}

/// The protocol form of a draft (`docs/09` §3), as request `request`.
pub(super) fn new_project(draft: &ProjectDraft, request: u64) -> Option<NewProject> {
    let entry = |s: &ferrum_ui::edit::DraftSession| RecipeEntry {
        name: Text::new(&s.name),
        profile: optional(&s.profile),
        root: s.root,
        command: optional(&s.command),
    };
    let arrangement = match draft.arrangement {
        DraftArrangement::SideBySide => Arrangement::SideBySide,
        DraftArrangement::Single => Arrangement::Single,
    };
    let sessions = List::new(draft.recipe.iter().map(entry).collect()).ok()?;
    let recipe = (!draft.recipe.is_empty()).then_some(RecipeSpec { sessions, arrangement });
    Some(NewProject {
        request,
        name: Text::new(&draft.name),
        roots: path_texts(&draft.roots)?,
        color: rgb(draft.color),
        icon: draft.icon.as_deref().map(Text::new),
        recipe,
    })
}

impl App {
    /// Runs an action of the sidebar or its dialogs; returns the others.
    pub(in crate::app) fn project_action(&mut self, action: Action) -> Option<Action> {
        match action {
            Action::RenameSession { session, name } => {
                self.send(&ClientMessage::RenameSession {
                    session_id: session,
                    name: Text::new(name),
                });
            }
            Action::CloseSession(session_id) => {
                self.send(&ClientMessage::CloseSession { session_id });
            }
            Action::RestartSession(session_id) => {
                self.send(&ClientMessage::Restart { session_id });
            }
            Action::EditProfile(session) => self.edit_profile(session),
            Action::MoveSession { session, project, index } => {
                let message =
                    ClientMessage::MoveSession { session_id: session, project_id: project, index };
                self.send(&message);
            }
            Action::ReorderProject { project, index } => {
                self.send(&ClientMessage::ReorderProject { project_id: project, index });
            }
            Action::EditProject(project, edit) => self.edit_project(project, edit),
            Action::CreateProject(draft) => self.create_project(&draft),
            Action::QuickTerminal => self.quick_terminal(),
            Action::PickFolders(purpose) => self.pick(purpose),
            Action::Transfer(request) => self.transfer(request),
            Action::InspectPaths(paths) => self.ipc.inspect(paths),
            Action::StartTimer(delay) => self.pending.tooltip_at = Some(Instant::now() + delay),
            other => return Some(other),
        }
        None
    }

    fn create_project(&mut self, draft: &ProjectDraft) {
        if self.is_projects_daemon() {
            let request = self.starting(Starts::One);
            if let Some(spec) = new_project(draft, request) {
                self.send(&ClientMessage::NewProject(spec));
            } else {
                tracing::warn!("a new project's directory is not UTF-8; refused");
            }
            return;
        }
        let Some(roots) = path_texts(&draft.roots) else {
            return tracing::warn!("a new project's directory is not UTF-8; refused");
        };
        self.wait_for(Awaiting::Project {
            name: draft.name.clone(),
            color: Some(rgb(draft.color)),
            icon: draft.icon.clone(),
        });
        self.send(&ClientMessage::CreateProject { name: Text::new(&draft.name), roots });
    }

    fn edit_project(&mut self, project_id: ProjectId, edit: ProjectEdit) {
        let change = |change| ClientMessage::UpdateProject { project_id, change };
        let newer = self.is_projects_daemon();
        match edit {
            ProjectEdit::Rename(name) => self.send(&change(ProjectChange::Rename(Text::new(name)))),
            ProjectEdit::Recolor(color) => self.send(&change(ProjectChange::Recolor(rgb(color)))),
            ProjectEdit::SetIcon(icon) => {
                self.send(&change(ProjectChange::SetIcon(icon.map(Text::new))));
            }
            ProjectEdit::AddRoots(new) if newer => self.add_roots(project_id, new),
            ProjectEdit::NewSessionIn(root) => self.create_session(project_id, root),
            ProjectEdit::NewSession => {
                self.create_session(project_id, self.new_session_root(project_id));
            }
            ProjectEdit::DuplicateLayout(name) if newer => {
                let request = self.starting(Starts::Copy(self.state.project_ids().count()));
                let name = Text::new(name);
                self.send(&ClientMessage::DuplicateLayout { project_id, name, request });
            }
            ProjectEdit::CloseAllSessions => {
                let sessions = self.state.sessions_of(project_id).to_vec();
                for session_id in sessions {
                    self.send(&ClientMessage::CloseSession { session_id });
                }
            }
            ProjectEdit::Remove if newer => self.send(&ClientMessage::RemoveProject { project_id }),
            ProjectEdit::Show => {
                self.go_to_chosen(project_id, |app| app.show_project(project_id));
            }
            _ => tracing::warn!("the running daemon is too old for this action (protocol 1.3)"),
        }
    }

    /// `new` after the roots the project has now: another window may have changed them since the
    /// dialog opened.
    fn add_roots(&mut self, project_id: ProjectId, new: Vec<PathBuf>) {
        let mut roots: Vec<PathBuf> =
            self.state.roots_of(project_id).iter().map(PathBuf::from).collect();
        let before = roots.len();
        for path in new {
            if !roots.contains(&path) {
                roots.push(path);
            }
        }
        let most = self.limits().max_roots.get();
        if roots.len() > before.max(usize::from(most)) {
            return self.notify(&Notice::TooManyFolders(most));
        }
        let Some(roots) = path_texts(&roots) else {
            return tracing::warn!("a directory is not UTF-8; refused");
        };
        let change = ProjectChange::SetRoots(roots);
        self.send(&ClientMessage::UpdateProject { project_id, change });
    }

    /// A quick terminal in the synthetic Scratch project, rooted at the home directory
    /// (`docs/09` §2): the daemon finds or makes the project; an older one is given the
    /// session in the project named *Scratch*, made once.
    pub(in crate::app) fn quick_terminal(&mut self) {
        let home =
            std::env::home_dir().or_else(|| std::env::current_dir().ok()).unwrap_or_default();
        let Some(root) = home.to_str().map(Text::new) else {
            return tracing::warn!("the home directory is not UTF-8: no quick terminal");
        };
        let name = Text::new(strings::SCRATCH);
        if self.is_projects_daemon() {
            let request = self.starting(Starts::One);
            return self.send(&ClientMessage::QuickTerminal { name, root, request });
        }
        if let Some(scratch) = self.state.project_named(strings::SCRATCH) {
            return self.create_session(scratch, 0);
        }
        let roots = List::new(vec![root]).unwrap_or_default();
        let awaiting =
            Awaiting::Project { name: strings::SCRATCH.to_owned(), color: None, icon: None };
        self.wait_for(awaiting);
        self.send(&ClientMessage::CreateProject { name, roots });
    }

    /// Starts the picker helper for `purpose` (ADR 0025); while one runs, the dialog is
    /// told to use its path field.
    fn pick(&mut self, purpose: PickPurpose) {
        if self.pending.pick.is_some() {
            return self.picker_failed(purpose);
        }
        let token = self.next_id();
        self.pending.pick = Some((token, purpose));
        let task = match purpose {
            PickPurpose::ImportArchive(_) => Task::Archive,
            PickPurpose::ThemeFile(_) => Task::Theme,
            PickPurpose::KeysFile(_) => Task::Keys,
            _ => Task::Folders,
        };
        self.ipc.start_helper(token, task);
    }

    /// The helper answered (or could not).
    pub(in crate::app) fn picked(&mut self, token: u64, picked: Picked) {
        if let Picked::Installed(installed) = picked {
            return self.settings_news(&SettingsNews::Installed(installed));
        }
        if self.update_answered(token, &picked) {
            return;
        }
        let mut is_asked = false;
        self.each_window(&mut |app| {
            is_asked |= app.transfer_answered(token, &picked) || app.picked_here(token, &picked);
        });
        // The window that imported them is closed.
        if !is_asked && matches!(picked, Picked::Transferred(TransferOutcome::Imported { .. })) {
            self.reload_settings();
        }
    }

    /// The picker of the window in hand answered; `false` when `token` is not its picker's.
    fn picked_here(&mut self, token: u64, picked: &Picked) -> bool {
        let Some((_, purpose)) = self.pending.pick.take_if(|(known, _)| *known == token) else {
            return false;
        };
        match picked {
            Picked::Paths(paths) => {
                if let Some(window) = &mut self.window {
                    window.view.folders_picked(purpose, paths, &mut self.actions);
                    window.window.request_redraw();
                }
            }
            Picked::NoUpdater
            | Picked::Failed
            | Picked::Transferred(_)
            | Picked::Installed(_)
            | Picked::Update(_) => {
                self.picker_failed(purpose);
            }
        }
        true
    }

    fn picker_failed(&mut self, purpose: PickPurpose) {
        if let Some(window) = &mut self.window {
            window.view.picker_failed(purpose, &mut self.actions);
            window.window.request_redraw();
        }
    }
}
