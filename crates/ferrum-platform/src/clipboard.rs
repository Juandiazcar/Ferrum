//! The system clipboard (`docs/11` §2 and §4: `arboard`), behind the [`Clipboard`] trait so the
//! UI's logic is tested with a fake. Text both ways; images are read (`FR-UI-011`: a pasted
//! image is saved as a PNG, [`crate::clips`]). The primary selection exists on Linux only
//! (`docs/11` §5): elsewhere writing it does nothing and reading it finds nothing.
//!
//! Every call may block (on X11 the owner of the selection is asked and answers over the X
//! connection), so the UI makes them on its IPC thread, never on the main thread
//! (`docs/05` §5). The connection is opened on first use: a session that never copies never
//! pays for it.

/// Which clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Board {
    /// The clipboard (copy and paste).
    Clipboard,
    /// The primary selection (Linux: the selection, pasted with the middle button).
    Primary,
}

/// An image as 8-bit RGBA rows, top to bottom.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Image({}x{})", self.width, self.height) // pixels are user data
    }
}

/// What a clipboard holds.
#[derive(Clone, PartialEq, Eq)]
pub enum Content {
    /// Text.
    Text(String),
    /// An image and no text.
    Image(Image),
    /// Nothing usable (empty, another format, or the clipboard could not be read).
    Empty,
}

impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) => write!(f, "Text({} bytes)", text.len()), // user data
            Self::Image(image) => image.fmt(f),
            Self::Empty => f.write_str("Empty"),
        }
    }
}

/// Whether reading a clipboard may return an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Images {
    /// Text first, then an image.
    Accepted,
    /// Text only.
    Refused,
}

/// A clipboard.
pub trait Clipboard: Send {
    /// What `board` holds: its text, else (when `images` accepts them) its image.
    fn read(&mut self, board: Board, images: Images) -> Content;
    /// Puts `text` on `board`; `false` when it could not.
    fn write(&mut self, board: Board, text: &str) -> bool;
}

/// The system clipboard through `arboard`.
#[derive(Default)]
pub struct SystemClipboard {
    inner: Option<arboard::Clipboard>,
}

impl std::fmt::Debug for SystemClipboard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SystemClipboard").field("open", &self.inner.is_some()).finish()
    }
}

impl SystemClipboard {
    /// The connection, opened on first use.
    fn open(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.inner.is_none() {
            match arboard::Clipboard::new() {
                Ok(clipboard) => self.inner = Some(clipboard),
                Err(error) => tracing::warn!(%error, "the clipboard is not available"),
            }
        }
        self.inner.as_mut()
    }
}

impl Clipboard for SystemClipboard {
    fn read(&mut self, board: Board, images: Images) -> Content {
        if !has_board(board) {
            return Content::Empty;
        }
        let Some(clipboard) = self.open() else { return Content::Empty };
        if let Ok(text) = platform::get(clipboard, board).text() {
            return Content::Text(text);
        }
        if images == Images::Refused {
            return Content::Empty;
        }
        match platform::get(clipboard, board).image() {
            Ok(image) => Content::Image(Image {
                width: image.width,
                height: image.height,
                rgba: image.bytes.into_owned(),
            }),
            Err(_) => Content::Empty, // no text and no image: nothing to paste
        }
    }

    fn write(&mut self, board: Board, text: &str) -> bool {
        if !has_board(board) {
            return true; // no primary selection here (`docs/11` §5): nothing to do
        }
        let Some(clipboard) = self.open() else { return false };
        match platform::set(clipboard, board).text(text) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "the clipboard could not be written");
                false
            }
        }
    }
}

/// Whether this platform has `board` (`docs/11` §5: the primary selection is Linux's).
pub const fn has_board(board: Board) -> bool {
    matches!(board, Board::Clipboard) || cfg!(all(unix, not(target_os = "macos")))
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use arboard::{GetExtLinux as _, LinuxClipboardKind, SetExtLinux as _};

    use super::Board;

    fn kind(board: Board) -> LinuxClipboardKind {
        match board {
            Board::Clipboard => LinuxClipboardKind::Clipboard,
            Board::Primary => LinuxClipboardKind::Primary,
        }
    }

    pub(super) fn get(clipboard: &mut arboard::Clipboard, board: Board) -> arboard::Get<'_> {
        clipboard.get().clipboard(kind(board))
    }

    pub(super) fn set(clipboard: &mut arboard::Clipboard, board: Board) -> arboard::Set<'_> {
        clipboard.set().clipboard(kind(board))
    }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
mod platform {
    use super::Board;

    pub(super) fn get(clipboard: &mut arboard::Clipboard, _board: Board) -> arboard::Get<'_> {
        clipboard.get()
    }

    pub(super) fn set(clipboard: &mut arboard::Clipboard, _board: Board) -> arboard::Set<'_> {
        clipboard.set()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_primary_selection_is_linux_only_and_debug_shows_no_content() {
        assert!(has_board(Board::Clipboard));
        assert_eq!(has_board(Board::Primary), cfg!(all(unix, not(target_os = "macos"))));
        let text = format!("{:?}", Content::Text("secret".into()));
        assert!(!text.contains("secret"));
        let image = Image { width: 2, height: 1, rgba: vec![0; 8] };
        assert_eq!(format!("{:?}", Content::Image(image)), "Image(2x1)");
    }
}
