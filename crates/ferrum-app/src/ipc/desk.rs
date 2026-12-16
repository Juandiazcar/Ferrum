//! The IPC thread's chores of WP-11 (`docs/05` §5: what may block stays off the main thread):
//! reading and writing the clipboard (`ferrum_platform::clipboard`; on X11 a read waits for the
//! selection's owner), saving a pasted image as a clip and removing old clips
//! (`ferrum_platform::clips`, `FR-UI-011`), and starting the link opener or the editor
//! (`ferrum_platform::launch`, `FR-TERM-016`).

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::SystemTime;

use ferrum_platform::clipboard::{Board, Clipboard, Content, Images};
use ferrum_platform::clips;
use ferrum_platform::launch::Launcher;

use crate::app::UserEvent;

/// Chores waiting for the IPC thread. Reason: each is one user gesture (a paste, a copy, a
/// click on a link); more than this many queued means the thread is stuck on a clipboard owner
/// that does not answer, and the newest are dropped with a warning instead of piling up.
pub(crate) const MAX_DESK_CHORES: usize = 64;

/// A chore for the IPC thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DeskChore {
    /// Read `board` for request `token`; an image is saved in `clips` when given.
    Read {
        /// The main thread's number for the read.
        token: u64,
        /// Which clipboard.
        board: Board,
        /// Where a pasted image goes (`None`: images are not pasted).
        clips: Option<PathBuf>,
    },
    /// Put `text` on `board`.
    Write {
        /// Which clipboard.
        board: Board,
        /// The text.
        text: String,
    },
    /// Open a URL with the platform's opener.
    Open(String),
    /// Run a program (the editor command template, filled).
    Run(Vec<OsString>),
    /// Remove the clips of a directory older than a day.
    Sweep(PathBuf),
}

/// What a clipboard read gave.
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Pasted {
    /// Text.
    Text(String),
    /// An image, saved at this path.
    Image(PathBuf),
    /// Nothing to paste.
    Nothing,
    /// The clipboard could not be read, or the image not saved.
    Failed,
}

impl std::fmt::Debug for Pasted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) => write!(f, "Text({} bytes)", text.len()), // user data
            Self::Image(_) => f.write_str("Image"),
            Self::Nothing => f.write_str("Nothing"),
            Self::Failed => f.write_str("Failed"),
        }
    }
}

/// The clipboard and the launcher, owned by the IPC thread.
pub(crate) struct Desk {
    pub(crate) clipboard: Box<dyn Clipboard>,
    pub(crate) launcher: Launcher,
}

impl Desk {
    /// Does `chore`; the event for the main thread, if it waits for one.
    pub(crate) fn run(&mut self, chore: DeskChore) -> Option<UserEvent> {
        self.launcher.reap();
        match chore {
            DeskChore::Read { token, board, clips } => Some(self.read(token, board, clips)),
            DeskChore::Write { board, text } => {
                (!self.clipboard.write(board, &text)).then_some(UserEvent::ClipboardFailed)
            }
            DeskChore::Open(url) => {
                if let Err(error) = self.launcher.open_url(&url) {
                    tracing::warn!(kind = ?error.kind(), "a link could not be opened");
                }
                None
            }
            DeskChore::Run(command) => {
                let (program, rest) = command.split_first()?;
                let rest: Vec<&std::ffi::OsStr> = rest.iter().map(OsString::as_os_str).collect();
                if let Err(error) = self.launcher.run(program, &rest) {
                    tracing::warn!(kind = ?error.kind(), "the editor could not be started");
                }
                None
            }
            DeskChore::Sweep(dir) => {
                let next = clips::remove_old(&dir, SystemTime::now(), clips::CLIP_MAX_AGE);
                Some(UserEvent::ClipsSwept(next))
            }
        }
    }

    fn read(&mut self, token: u64, board: Board, clips: Option<PathBuf>) -> UserEvent {
        let images = if clips.is_some() { Images::Accepted } else { Images::Refused };
        let (pasted, next_sweep) = match (self.clipboard.read(board, images), clips) {
            (Content::Text(text), _) => (Pasted::Text(text), None),
            (Content::Image(image), Some(dir)) => {
                let now = SystemTime::now();
                match clips::save(&dir, &image, now) {
                    Ok(path) => {
                        (Pasted::Image(path), clips::remove_old(&dir, now, clips::CLIP_MAX_AGE))
                    }
                    Err(error) => {
                        tracing::warn!(kind = ?error.kind(), "a pasted image could not be saved");
                        (Pasted::Failed, None)
                    }
                }
            }
            (Content::Image(_) | Content::Empty, _) => (Pasted::Nothing, None),
        };
        UserEvent::Pasted { token, pasted, next_sweep }
    }
}

#[cfg(test)]
mod tests {
    use ferrum_platform::clipboard::Image;

    use super::*;

    /// What a fake clipboard was given.
    type Written = std::sync::Arc<std::sync::Mutex<Vec<(Board, String)>>>;

    /// A clipboard holding `content`, recording what is written.
    struct Fake {
        content: Content,
        written: Written,
    }

    impl Clipboard for Fake {
        fn read(&mut self, _board: Board, images: Images) -> Content {
            match (&self.content, images) {
                (Content::Image(_), Images::Refused) => Content::Empty,
                (content, _) => content.clone(),
            }
        }

        fn write(&mut self, board: Board, text: &str) -> bool {
            self.written.lock().unwrap().push((board, text.to_owned()));
            true
        }
    }

    fn desk(content: Content) -> (Desk, Written) {
        let written = std::sync::Arc::default();
        let fake = Fake { content, written: std::sync::Arc::clone(&written) };
        (Desk { clipboard: Box::new(fake), launcher: Launcher::default() }, written)
    }

    /// `AC-UI-02`: a pasted image is saved as a clip and its path comes back to be pasted.
    #[test]
    fn an_image_is_saved_and_its_path_pasted_and_text_comes_as_text() {
        let dir = std::env::temp_dir().join(format!("ferrum-desk-{}", std::process::id()));
        let image = Image { width: 1, height: 1, rgba: vec![9, 9, 9, 255] };
        let (mut images, _) = desk(Content::Image(image));
        let read = DeskChore::Read { token: 3, board: Board::Clipboard, clips: Some(dir.clone()) };
        let Some(UserEvent::Pasted { token: 3, pasted: Pasted::Image(path), next_sweep }) =
            images.run(read)
        else {
            panic!("an image path");
        };
        assert!(path.starts_with(&dir) && path.exists() && next_sweep.is_some());
        let refused = DeskChore::Read { token: 4, board: Board::Clipboard, clips: None };
        let event = images.run(refused);
        assert!(matches!(event, Some(UserEvent::Pasted { pasted: Pasted::Nothing, .. })));
        let (mut text, written) = desk(Content::Text("ls".into()));
        let read = DeskChore::Read { token: 5, board: Board::Primary, clips: None };
        assert!(
            matches!(text.run(read), Some(UserEvent::Pasted { pasted: Pasted::Text(t), .. }) if t == "ls")
        );
        assert!(text.run(DeskChore::Write { board: Board::Primary, text: "x".into() }).is_none());
        assert_eq!(*written.lock().unwrap(), [(Board::Primary, "x".to_owned())]);
        let swept = images.run(DeskChore::Sweep(dir.clone()));
        assert!(matches!(swept, Some(UserEvent::ClipsSwept(Some(_)))), "the clip is kept a day");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
