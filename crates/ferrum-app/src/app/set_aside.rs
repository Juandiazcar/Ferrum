//! Files that could not be used and were set aside (`docs/02` §10, `docs/09` §12 "Config corrupt →
//! notification with *Open backup folder*"): the settings and shortcuts as this process read them,
//! and those the daemon tells of. The window names them until the user opens the folder or
//! dismisses the notification. The same one tells of the sessions whose history can no longer be
//! kept on disk (`docs/02` §10 "user notified once"), until it is dismissed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ferrum_proto::{DaemonMessage, SessionEvent};
use ferrum_ui::model::SetAsideFile;

use super::App;
use crate::ipc::{DeskChore, Shown};

/// An unusable file and the backup made of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Backup {
    pub(super) path: PathBuf,
    pub(super) backup: PathBuf,
}

/// The unusable files, and the sessions without history on disk.
#[derive(Debug, Default)]
pub(super) struct SetAside {
    files: Vec<Backup>,
    /// How many of them, from the first, the user has seen.
    seen: usize,
    /// The names of the sessions the user has not dismissed.
    unspilled: Vec<String>,
}

impl SetAside {
    pub(super) fn new(files: Vec<Backup>) -> Self {
        Self { files, ..Self::default() }
    }

    /// The files the user has not seen yet, as the window names them (for display only: lossy
    /// where a path is not UTF-8).
    pub(super) fn news(&self) -> Vec<SetAsideFile> {
        let name = |path: &Path| path.file_name().unwrap_or(path.as_os_str()).to_owned();
        let shown = |file: &Backup| SetAsideFile {
            path: file.path.display().to_string(),
            backup: name(&file.backup).to_string_lossy().into_owned(),
        };
        self.files.iter().skip(self.seen).map(shown).collect()
    }

    /// The names of the sessions whose history is no longer kept on disk.
    pub(super) fn unspilled(&self) -> Vec<String> {
        self.unspilled.clone()
    }

    /// Notes a file the daemon tells of, which it does again at each connection.
    fn note(&mut self, file: Backup) {
        if !self.files.contains(&file) {
            self.files.push(file);
        }
    }

    /// The user has seen it all.
    pub(super) fn dismiss(&mut self) {
        self.seen = self.files.len();
        self.unspilled.clear();
    }

    /// The folders of the backups not seen yet, else of all, once each; they are seen now.
    fn take_folders(&mut self) -> Vec<PathBuf> {
        let first = if self.seen < self.files.len() { self.seen } else { 0 };
        let backups = self.files.iter().skip(first).filter_map(|file| file.backup.parent());
        let mut folders = BTreeSet::new(); // not collected, which compiles a sort for the paths
        folders.extend(backups.map(Path::to_path_buf));
        self.seen = self.files.len();
        folders.into_iter().collect()
    }
}

impl App {
    pub(super) fn set_aside_message(&mut self, message: &DaemonMessage) {
        match message {
            DaemonMessage::FileSetAside { path, backup } => {
                let (path, backup) = (path.as_str().into(), backup.as_str().into());
                self.set_aside.note(Backup { path, backup });
            }
            DaemonMessage::SessionEvent { session_id, event: SessionEvent::SpillDisabled } => {
                self.set_aside.unspilled.extend(self.state.session_name(*session_id));
            }
            _ => {}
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

    fn file(path: &str) -> Backup {
        Backup { path: path.into(), backup: format!("{path}.bad").into() }
    }

    #[test]
    fn a_file_is_news_until_it_is_seen_and_its_folder_opens_whenever_asked() {
        let mut files = SetAside::new(vec![file("/c/a"), file("/c/b")]);
        files.note(file("/d/p"));
        let news = files.news();
        let names: Vec<_> = news.iter().map(|f| (f.path.as_str(), f.backup.as_str())).collect();
        assert_eq!(names, [("/c/a", "a.bad"), ("/c/b", "b.bad"), ("/d/p", "p.bad")]);
        assert_eq!(files.take_folders(), [PathBuf::from("/c"), PathBuf::from("/d")]);
        files.note(file("/d/p"));
        assert_eq!(files.news(), [], "told again at the next connection");
        assert_eq!(files.take_folders().len(), 2, "the command finds them again");
        files.note(file("/e/q"));
        assert_eq!(files.take_folders(), [PathBuf::from("/e")], "the new one only");
        files.note(file("/e/r"));
        files.unspilled.push("a session".to_owned());
        assert_eq!(files.take_folders(), [PathBuf::from("/e")]);
        assert_eq!(files.unspilled(), ["a session"], "the folder does not tell of it");
        files.dismiss();
        assert!(files.news().is_empty() && files.unspilled().is_empty());
    }
}
