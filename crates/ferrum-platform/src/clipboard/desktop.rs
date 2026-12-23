//! macOS and Windows: the clipboard through `arboard`, which answers every call at once.

use super::{Board, Clipboard, Content, Image, Images, has_board};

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

    fn content(&mut self, board: Board, images: Images) -> Content {
        if !has_board(board) {
            return Content::Empty;
        }
        let Some(clipboard) = self.open() else { return Content::Failed };
        match clipboard.get().text().map_err(|error| without(&error)) {
            Ok(text) => return Content::Text(text),
            Err(Content::Empty) if images == Images::Accepted => {}
            Err(content) => return content,
        }
        match clipboard.get().image() {
            Ok(image) => Content::Image(Image {
                width: image.width,
                height: image.height,
                rgba: image.bytes.into_owned(),
            }),
            Err(error) => without(&error),
        }
    }
}

impl Clipboard for SystemClipboard {
    fn read(&mut self, _token: u64, board: Board, images: Images) -> Option<Content> {
        Some(self.content(board, images))
    }

    fn write(&mut self, board: Board, text: &str) -> bool {
        if !has_board(board) {
            return true; // no primary selection here (`docs/11` §5): nothing to do
        }
        let Some(clipboard) = self.open() else { return false };
        match clipboard.set().text(text) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(%error, "the clipboard could not be written");
                false
            }
        }
    }
}

/// What a read that gave no content means: only "not available" is a clipboard with nothing in
/// the format asked for.
fn without(error: &arboard::Error) -> Content {
    if matches!(error, arboard::Error::ContentNotAvailable) {
        return Content::Empty;
    }
    tracing::warn!(%error, "the clipboard could not be read");
    Content::Failed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clipboard that another program holds is not an empty one: the user is told.
    #[test]
    fn only_content_that_is_not_there_is_an_empty_clipboard() {
        assert_eq!(without(&arboard::Error::ContentNotAvailable), Content::Empty);
        for error in [
            arboard::Error::ClipboardOccupied,
            arboard::Error::ClipboardNotSupported,
            arboard::Error::ConversionFailure,
            arboard::Error::Unknown { description: "timed out".into() },
        ] {
            assert_eq!(without(&error), Content::Failed, "{error}");
        }
    }
}
