//! Files that could not be used and were set aside (`docs/02` §10, `docs/09` §12 "Config corrupt →
//! notification with *Open backup folder*"): the settings and shortcuts as this process read them,
//! and those the daemon tells of. The status bar shows it until the folder is opened.

use std::path::{Path, PathBuf};

use ferrum_proto::DaemonMessage;

use super::App;
use crate::ipc::{DeskChore, Shown};

/// The backups made of unusable files.
#[derive(Debug, Default)]
pub(super) struct SetAside {
    backups: Vec<PathBuf>,
    /// How many of them, from the first, the user went to see.
    seen: usize,
}

impl SetAside {
    pub(super) fn new(backups: Vec<PathBuf>) -> Self {
        Self { backups, seen: 0 }
    }

    /// Whether there is one the user did not go to see.
    pub(super) fn has_news(&self) -> bool {
        self.seen < self.backups.len()
    }

    /// Notes the backup the daemon tells of, which it does again at each connection.
    fn note(&mut self, backup: &Path) {
        if !self.backups.iter().any(|known| known == backup) {
            self.backups.push(backup.to_path_buf());
        }
    }

    /// The folders of the backups not seen yet, once each; they are seen now.
    fn take_folders(&mut self) -> Vec<PathBuf> {
        let unseen = self.backups.iter().skip(self.seen);
        let mut folders: Vec<PathBuf> =
            unseen.filter_map(|backup| backup.parent()).map(Path::to_path_buf).collect();
        folders.sort();
        folders.dedup();
        self.seen = self.backups.len();
        folders
    }
}

impl App {
    pub(super) fn set_aside_message(&mut self, message: &DaemonMessage) {
        if let DaemonMessage::FileSetAside { backup, .. } = message {
            self.set_aside.note(Path::new(backup.as_str()));
        }
    }

    /// *Open backup folder*.
    pub(super) fn open_backups(&mut self) {
        for folder in self.set_aside.take_folders() {
            if !self.ipc.desk(DeskChore::Show(Shown::Folder(folder))) {
                self.launch_failed();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_folder_opens_once_and_a_backup_is_news_once() {
        let mut files = SetAside::new(vec!["/c/a.bad".into(), "/c/b.bad".into()]);
        files.note(Path::new("/d/p.bad"));
        assert!(files.has_news());
        assert_eq!(files.take_folders(), [PathBuf::from("/c"), PathBuf::from("/d")]);
        files.note(Path::new("/d/p.bad"));
        assert!(!files.has_news(), "told again at the next connection");
        assert_eq!(files.take_folders(), Vec::<PathBuf>::new());
    }
}
