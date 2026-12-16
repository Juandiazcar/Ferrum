//! The system clipboard (`docs/11` §2 and §4), behind the [`Clipboard`] trait so the UI's logic
//! is tested with a fake. Text both ways; images are read (`FR-UI-011`: a pasted image is saved
//! as a PNG, [`crate::clips`]). The primary selection exists on Linux only (`docs/11` §5):
//! elsewhere writing it does nothing and reading it finds nothing.
//!
//! - macOS and Windows: `arboard`; every call answers at once.
//! - Linux (`docs/14` Q-50): whoever copied answers each paste, so [`SystemClipboard`] is a
//!   connection of its own to the X server (`x11rb`) or the Wayland compositor (the data-control
//!   protocols) that is served by events: the UI's IPC thread waits for [`Clipboard::watch`]
//!   beside the daemon's socket and calls [`Clipboard::advance`], with no thread and no polling.
//!   A read is pending until the other program answered, at most [`READ_TIMEOUT`].
//!
//! The connection is opened on first use: a session that never copies never pays for it. Opening
//! it may block for the display server, so the UI makes every call on its IPC thread, never on the
//! main thread (`docs/05` §5).

use std::time::{Duration, Instant};

use crate::ipc::Watch;

#[cfg(not(target_os = "linux"))]
mod desktop;
#[cfg(any(target_os = "linux", test))]
mod format;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "linux", test))]
mod wayland;
#[cfg(any(target_os = "linux", test))]
mod x11;

#[cfg(not(target_os = "linux"))]
pub use desktop::SystemClipboard;
#[cfg(target_os = "linux")]
pub use linux::SystemClipboard;

/// How long a read waits for the program that owns the clipboard (Linux). Reason: a user who
/// pasted does not wait longer, and a large image arrives in well under a second.
pub const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// Most bytes the reads in progress hold together (Linux). Reason: a screenshot of a 64 MP screen
/// fits compressed; a hostile owner that never stops writing does not fill the memory. A paste is
/// refused far below it (`terminal.paste_limit_mb`), with its size.
pub const MAX_READ_BYTES: usize = 64 << 20;
/// Most reads waiting for their owners at once (Linux). Reason: each is one paste, answered in
/// milliseconds; more are answered [`Content::Failed`] at once.
pub const MAX_READS: usize = 8;
/// Most transfers of a copied text to other programs at once (Linux). Reason: programs paste one
/// at a time; more are refused, so a program that asks and never reads costs little.
pub const MAX_SENDS: usize = 16;
/// How long a program may take to read the next part of a copied text (Linux). Reason: past it
/// the program is stopped or gone, and the transfer is dropped.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(10);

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
    /// An image and no text, as the bytes of the PNG file its owner gave, not checked
    /// ([`crate::clips::save_png`] does).
    Png(Vec<u8>),
    /// Nothing usable: it is empty or holds another format.
    Empty,
    /// It could not be read (held by another program, not reachable, or not convertible).
    Failed,
}

impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) => write!(f, "Text({} bytes)", text.len()), // user data
            Self::Image(image) => image.fmt(f),
            Self::Png(png) => write!(f, "Png({} bytes)", png.len()),
            Self::Empty => f.write_str("Empty"),
            Self::Failed => f.write_str("Failed"),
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

/// A finished read: its token and what it gave.
pub type Finished = (u64, Content);

/// A clipboard. One that needs its caller to wait for other programs (Linux) also answers
/// [`watch`](Self::watch), [`deadline`](Self::deadline) and [`advance`](Self::advance).
pub trait Clipboard: Send {
    /// Reads what `board` holds: its text, else (when `images` accepts them) its image. `None`
    /// when the answer comes later, from [`advance`](Self::advance) with `token`.
    fn read(&mut self, token: u64, board: Board, images: Images) -> Option<Content>;
    /// Puts `text` on `board`; `false` when it could not.
    fn write(&mut self, board: Board, text: &str) -> bool;
    /// What to wait for, while there is something to serve.
    fn watch(&self) -> Option<Watch<'_>> {
        None
    }
    /// When to call [`advance`](Self::advance) at the latest; only while a transfer is going on.
    fn deadline(&self) -> Option<Instant> {
        None
    }
    /// Serves the other programs and returns the reads that finished, without blocking. Call it
    /// before each wait for [`watch`](Self::watch) or [`deadline`](Self::deadline): a call to the
    /// other methods may leave work for it that the watch does not show.
    fn advance(&mut self) -> Vec<Finished> {
        Vec::new()
    }
}

/// Whether this platform has `board` (`docs/11` §5: the primary selection is Linux's).
pub const fn has_board(board: Board) -> bool {
    matches!(board, Board::Clipboard) || cfg!(target_os = "linux")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_primary_selection_is_linux_only_and_debug_shows_no_content() {
        assert!(has_board(Board::Clipboard));
        assert_eq!(has_board(Board::Primary), cfg!(target_os = "linux"));
        let text = format!("{:?}", Content::Text("secret".into()));
        assert!(!text.contains("secret"));
        assert_eq!(format!("{:?}", Content::Png(b"secret".to_vec())), "Png(6 bytes)");
        let image = Image { width: 2, height: 1, rgba: vec![0; 8] };
        assert_eq!(format!("{:?}", Content::Image(image)), "Image(2x1)");
    }
}
