//! The IPC thread's chores of WP-11 (`docs/05` §5: what may block stays off the main thread):
//! reading and writing the clipboard (`ferrum_platform::clipboard`; on Linux a read is pending until
//! the program that owns the clipboard answered, while the thread goes on), saving a pasted image as a clip
//! (`ferrum_platform::clips`, `FR-UI-011`), and starting the link opener or the editor
//! (`ferrum_platform::launch`, `FR-TERM-016`).

use std::ffi::OsString;
use std::io;
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use ferrum_platform::clipboard::{Board, Clipboard, Content, Images};
use ferrum_platform::clips;
use ferrum_platform::launch::Launcher;

use crate::app::UserEvent;
use ferrum_ui::edit::settings::SettingsNews;

/// Chores waiting for the IPC thread. Reason: each is one user gesture (a paste, a copy, a
/// click on a link); more than this many queued means the thread is stuck in one of them (a disk
/// or a display server that does not answer), and the newest are dropped with a warning instead of piling up.
pub(crate) const MAX_DESK_CHORES: usize = 64;

/// A chore for the IPC thread.
#[derive(Debug, Clone, PartialEq)]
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
    /// Open a file or folder; a folder that is not there yet is made.
    Show(Shown),
    /// Store or read settings, in the config directory.
    Settings(PathBuf, super::settings::SettingsChore),
    /// Run a program (the editor command template, filled).
    Run(Vec<OsString>),
}

/// What [`DeskChore::Show`] opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shown {
    /// A file.
    File(PathBuf),
    /// A folder of Ferrum's.
    Folder(PathBuf),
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
    launcher: Launcher,
    /// The reads waiting for the clipboard's owner, by token, and where their images go. Bounded
    /// by the clipboard, which answers at once past `clipboard::MAX_READS`.
    waiting: Vec<(u64, Option<PathBuf>)>,
    settings: super::settings::Queue,
}

impl Desk {
    /// The desk of `clipboard`.
    pub(crate) fn new(clipboard: Box<dyn Clipboard>) -> Self {
        let (waiting, settings) = (Vec::new(), super::settings::Queue::default());
        Self { clipboard, launcher: Launcher::default(), waiting, settings }
    }

    /// When to call [`Self::advance`] at the latest.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.clipboard.deadline().into_iter().chain(self.settings.deadline()).min()
    }

    /// Whether a change of the settings waits for another process.
    pub(crate) fn owes_settings(&self) -> bool {
        self.settings.deadline().is_some()
    }

    /// Serves the clipboard and stores the settings; the events of what finished.
    pub(crate) fn advance(&mut self) -> Vec<UserEvent> {
        let finished = self.clipboard.advance();
        let answer = |(token, content)| {
            let index = self.waiting.iter().position(|(waiting, _)| *waiting == token)?;
            let (_, clips) = self.waiting.swap_remove(index);
            Some(pasted(token, content, clips))
        };
        let pasted = finished.into_iter().filter_map(answer);
        let stored = self.settings.advance(Instant::now());
        pasted.chain(stored.into_iter().map(UserEvent::Settings)).collect()
    }

    /// Does `chore`; the events for the main thread.
    pub(crate) fn run(&mut self, chore: DeskChore) -> Vec<UserEvent> {
        self.launcher.reap();
        if let DeskChore::Settings(config, chore) = chore {
            let answers = self.settings.push(config, chore); // `advance` follows
            return answers.into_iter().map(UserEvent::Settings).collect();
        }
        self.run_one(chore).into_iter().collect()
    }

    fn run_one(&mut self, chore: DeskChore) -> Option<UserEvent> {
        match chore {
            DeskChore::Read { token, board, clips } => self.read(token, board, clips),
            DeskChore::Write { board, text } => {
                (!self.clipboard.write(board, &text)).then_some(UserEvent::ClipboardFailed)
            }
            DeskChore::Open(url) => {
                if let Err(error) = self.launcher.open_url(&url) {
                    tracing::warn!(kind = ?error.kind(), "a link could not be opened");
                    return Some(UserEvent::LaunchFailed);
                }
                None
            }
            DeskChore::Show(shown) => (!self.show(&shown)).then(|| {
                tracing::warn!("a file or folder of Ferrum could not be opened");
                UserEvent::Settings(SettingsNews::NotOpened.into())
            }),
            DeskChore::Settings(..) => None, // `run`
            DeskChore::Run(command) => {
                let (program, rest) = command.split_first()?;
                let rest: Vec<&std::ffi::OsStr> = rest.iter().map(OsString::as_os_str).collect();
                if let Err(error) = self.launcher.run(program, &rest) {
                    tracing::warn!(kind = ?error.kind(), "the editor could not be started");
                    return Some(UserEvent::LaunchFailed);
                }
                None
            }
        }
    }

    /// Whether the platform's opener started.
    fn show(&mut self, shown: &Shown) -> bool {
        let path = match shown {
            Shown::File(path) => path,
            Shown::Folder(path) => {
                if !path.is_dir() && std::fs::create_dir_all(path).is_err() {
                    return false;
                }
                path
            }
        };
        path.exists() && self.launcher.open_path(path).is_ok()
    }

    /// The answer to a read, unless it comes later ([`Self::advance`]).
    fn read(&mut self, token: u64, board: Board, clips: Option<PathBuf>) -> Option<UserEvent> {
        let images = if clips.is_some() { Images::Accepted } else { Images::Refused };
        if let Some(content) = self.clipboard.read(token, board, images) {
            return Some(pasted(token, content, clips));
        }
        self.waiting.push((token, clips));
        None
    }
}

/// The event for what the read `token` gave; an image is saved in `clips`.
fn pasted(token: u64, content: Content, clips: Option<PathBuf>) -> UserEvent {
    let now = SystemTime::now();
    let pasted = match (content, clips) {
        (Content::Text(text), _) => Pasted::Text(text),
        (Content::Image(image), Some(dir)) => saved(clips::save(&dir, &image, now)),
        (Content::Png(png), Some(dir)) => saved(clips::save_png(&dir, &png, now)),
        (Content::Failed, _) => Pasted::Failed,
        (Content::Image(_) | Content::Png(_) | Content::Empty, _) => Pasted::Nothing,
    };
    UserEvent::Pasted { token, pasted }
}

/// A clip saved, or not. The daemon removes it once it is a day old (`docs/09` §5).
fn saved(clip: io::Result<PathBuf>) -> Pasted {
    match clip {
        Ok(path) => Pasted::Image(path),
        Err(error) => {
            tracing::warn!(kind = ?error.kind(), "a pasted image could not be saved");
            Pasted::Failed
        }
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
        fn read(&mut self, _token: u64, _board: Board, images: Images) -> Option<Content> {
            Some(match (&self.content, images) {
                (Content::Image(_), Images::Refused) => Content::Empty,
                (content, _) => content.clone(),
            })
        }

        fn write(&mut self, board: Board, text: &str) -> bool {
            self.written.lock().unwrap().push((board, text.to_owned()));
            true
        }
    }

    fn desk(content: Content) -> (Desk, Written) {
        let written = std::sync::Arc::default();
        let fake = Fake { content, written: std::sync::Arc::clone(&written) };
        (Desk::new(Box::new(fake)), written)
    }

    /// `AC-UI-02`: a pasted image is saved as a clip and its path comes back to be pasted.
    #[test]
    fn an_image_is_saved_and_its_path_pasted_and_text_comes_as_text() {
        let dir = std::env::temp_dir().join(format!("ferrum-desk-{}", std::process::id()));
        let image = Image { width: 1, height: 1, rgba: vec![9, 9, 9, 255] };
        let (mut images, _) = desk(Content::Image(image));
        let read = DeskChore::Read { token: 3, board: Board::Clipboard, clips: Some(dir.clone()) };
        let Some(UserEvent::Pasted { token: 3, pasted: Pasted::Image(path) }) =
            images.run_one(read)
        else {
            panic!("an image path");
        };
        assert!(path.starts_with(&dir) && path.exists());
        let refused = DeskChore::Read { token: 4, board: Board::Clipboard, clips: None };
        let event = images.run_one(refused);
        assert!(matches!(event, Some(UserEvent::Pasted { pasted: Pasted::Nothing, .. })));
        let (mut failing, _) = desk(Content::Failed);
        let read = DeskChore::Read { token: 6, board: Board::Clipboard, clips: None };
        let event = failing.run_one(read);
        assert!(matches!(event, Some(UserEvent::Pasted { pasted: Pasted::Failed, .. })));
        let (mut text, written) = desk(Content::Text("ls".into()));
        let read = DeskChore::Read { token: 5, board: Board::Primary, clips: None };
        assert!(
            matches!(text.run_one(read), Some(UserEvent::Pasted { pasted: Pasted::Text(t), .. }) if t == "ls")
        );
        assert!(
            text.run_one(DeskChore::Write { board: Board::Primary, text: "x".into() }).is_none()
        );
        assert_eq!(*written.lock().unwrap(), [(Board::Primary, "x".to_owned())]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What another program gave as a PNG is saved as a clip; what is not one is a failure.
    #[test]
    fn a_png_of_another_program_is_saved_and_a_broken_one_fails() {
        let dir = std::env::temp_dir().join(format!("ferrum-desk-png-{}", std::process::id()));
        let source = Image { width: 1, height: 1, rgba: vec![9, 9, 9, 255] };
        let png = clips::save(&dir, &source, SystemTime::UNIX_EPOCH).unwrap();
        let png = std::fs::read(png).unwrap();
        let (mut good, _) = desk(Content::Png(png));
        let read = DeskChore::Read { token: 1, board: Board::Clipboard, clips: Some(dir.clone()) };
        let event = good.run_one(read.clone());
        assert!(
            matches!(event, Some(UserEvent::Pasted { pasted: Pasted::Image(path), .. }) if path.exists())
        );
        let (mut broken, _) = desk(Content::Png(b"not a png".to_vec()));
        let event = broken.run_one(read);
        assert!(matches!(event, Some(UserEvent::Pasted { pasted: Pasted::Failed, .. })));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Finding 18: an editor that does not start is not silent.
    #[test]
    fn an_editor_that_does_not_start_is_reported() {
        let (mut desk, _) = desk(Content::Empty);
        let missing = DeskChore::Run(vec!["ferrum-no-such-editor".into(), "x".into()]);
        assert!(matches!(desk.run_one(missing), Some(UserEvent::LaunchFailed)));
    }
}
