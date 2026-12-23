//! Exports and imports in the window (`FR-DATA-002`, `FR-DATA-003`): opening their dialogs and
//! handing them the outcomes; an outcome whose dialog was closed is a notice in the status bar.

use std::path::PathBuf;

use ferrum_project::transfer::TransferOutcome;

use super::{Notice, WindowView};
use crate::action::Action;
use crate::overlay::{Export, Import, Overlay, Reply};
use crate::strings::transfer::ARCHIVE_NAME;

impl WindowView {
    /// Sets the user's home directory, where the export dialog suggests the archive goes.
    pub fn set_home(&mut self, home: PathBuf) {
        self.home = home;
    }

    /// Opens the export dialog, suggesting an archive in the home directory.
    pub fn open_export(&mut self) {
        let path = self.home.join(ARCHIVE_NAME);
        self.open(Overlay::Export(Box::new(Export::new(&path, self.protocol))));
    }

    /// Opens the import dialog.
    pub fn open_import(&mut self) {
        self.open(Overlay::Import(Box::new(Import::new(self.protocol))));
    }

    /// How the last [`Action::Transfer`] went.
    pub fn transfer_finished(&mut self, outcome: &TransferOutcome, out: &mut Vec<Action>) {
        if matches!(
            (&self.layers.overlay, outcome),
            (Some(Overlay::Import(_)), _) | (Some(Overlay::Export(_)), TransferOutcome::Failed(_))
        ) {
            let _open = self.with_overlay(out, |overlay, ctx| {
                match (overlay, outcome) {
                    (Overlay::Import(dialog), outcome) => dialog.finished(outcome, ctx),
                    (Overlay::Export(dialog), TransferOutcome::Failed(why)) => dialog.failed(*why),
                    _ => {}
                }
                Reply::Keep
            });
            return;
        }
        match outcome {
            TransferOutcome::Exported { files } => {
                if matches!(self.layers.overlay, Some(Overlay::Export(_))) {
                    self.close_overlay();
                }
                self.notify(&Notice::Exported(*files));
            }
            TransferOutcome::Imported { parts, .. } => {
                self.notify(&Notice::Imported(parts.clone()));
            }
            TransferOutcome::Failed(why) => self.notify(&Notice::TransferFailed(*why)),
            TransferOutcome::Opened(_) | TransferOutcome::Discarded => return,
        }
        out.push(Action::Redraw);
    }
}

#[cfg(test)]
mod tests {
    use ferrum_project::transfer::{Part, TransferFailure};

    use super::super::sidebar_tests::{key, window};
    use super::*;
    use crate::edit::TransferRequest;
    use crate::input::{Key, KeyEvent, Modifiers, NamedKey};
    use crate::model::Model;
    use crate::{Command, strings};

    fn finish(view: &mut WindowView, outcome: &TransferOutcome) {
        view.transfer_finished(outcome, &mut Vec::new());
    }

    /// The commands open the dialogs; an outcome goes to its dialog, or to the status bar.
    #[test]
    fn outcomes_reach_the_dialog_or_the_status_bar() {
        let mut view = window(Model::default());
        let home = std::env::temp_dir();
        view.set_home(home.clone());
        let press = |named| KeyEvent::press(Key::Named(named), Modifiers::NONE);
        assert!(view.sidebar_command(Command::ExportData, &mut Vec::new()));
        let asked = key(&mut view, press(NamedKey::Enter));
        assert!(
            matches!(
                asked.first(),
                Some(Action::Transfer(TransferRequest::Export { path, .. }))
                    if *path == home.join(ARCHIVE_NAME)
            ),
            "{asked:?}"
        );
        finish(&mut view, &TransferOutcome::Failed(TransferFailure::Exists));
        assert!(matches!(view.layers.overlay, Some(Overlay::Export(_))), "asks again");
        finish(&mut view, &TransferOutcome::Exported { files: 3 });
        assert!(view.layers.overlay.is_none());
        assert_eq!(view.notice.as_deref(), Some("Exported 3 files."));

        assert!(view.sidebar_command(Command::ImportData, &mut Vec::new()));
        finish(&mut view, &TransferOutcome::Failed(TransferFailure::BadArchive));
        assert!(matches!(view.layers.overlay, Some(Overlay::Import(_))));
        let _closed = key(&mut view, press(NamedKey::Escape));
        assert!(view.layers.overlay.is_none());
        let parts = vec![Part::Projects];
        let outcome =
            TransferOutcome::Imported { parts, skipped_shortcuts: 0, backups: Vec::new() };
        finish(&mut view, &outcome);
        assert_eq!(view.notice.as_deref(), Some(strings::transfer::IMPORTED), "no settings came");
    }
}
