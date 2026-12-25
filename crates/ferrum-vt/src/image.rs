//! Inline images: the kitty graphics protocol, sixel and iTerm2's `File=` (FR-TERM-012, 013, 009).
//!
//! Images are untrusted input (`docs/10` §3 item 8). A picture is decoded by an [`ImageJob`], which
//! its owner runs in short steps where it blocks nobody. Everything an image takes, from its first
//! byte to its last pixel, is part of one [`ImageRoom`] and reserved there before it is allocated;
//! the pixels go row by row through a box filter ([`scale`]), so a picture is scaled down to what
//! is left of the room, however large the image is.

mod bytes;
mod job;
mod kitty;
mod placement;
mod png;
mod raw;
mod records;
mod room;
mod scale;
mod sixel;
mod store;

pub use bytes::ImageBytes;
pub use job::{ImageJob, ImageSource, Packing};
pub use placement::{Hold, Placement};
pub use raw::RawFormat;
pub use room::{Album, ImageRoom};
pub use sixel::SixelShape;

pub(crate) use bytes::NoRoom;
pub(crate) use kitty::{Action, Command};
pub(crate) use placement::{Area, DEFAULT_CELL, Scrolled};
pub(crate) use records::Records;
pub(crate) use room::Reserved;
pub(crate) use store::{Image, Images, Page, Pending, Request};

/// Bytes of one pixel of a [`Picture`].
pub const PIXEL_BYTES: usize = 4;

/// A pixel: red, green, blue, alpha, the colors multiplied by the alpha.
pub(crate) type Pixel = [u8; PIXEL_BYTES];

/// A decoded image.
pub struct Picture {
    /// Columns of `pixels`: the image's own, or fewer when it was scaled down to fit.
    pub width: u32,
    /// Rows of `pixels`.
    pub height: u32,
    /// The size the program sent, in its own pixels. Source rectangles refer to it.
    pub original: (u32, u32),
    /// The size it is shown at by default, in screen pixels: `original`, but for a sixel image
    /// whose pixels are not square.
    pub shown: (u32, u32),
    /// The screen row where a sixel image left the active position; `shown.1` for the others.
    pub end_y: u32,
    /// Whether every pixel is opaque.
    pub is_opaque: bool,
    /// The pixels, row by row: red, green, blue and alpha, the colors multiplied by the alpha.
    pub pixels: Vec<u8>,
    /// Their part of the room.
    pub(crate) held: Reserved,
}

impl std::fmt::Debug for Picture {
    /// Without the pixels: they are what a program shows (`docs/10` §5).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Picture")
            .field("size", &(self.width, self.height))
            .field("original", &self.original)
            .finish_non_exhaustive()
    }
}

/// Why an image is not shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ImageError {
    /// A side is 0, or the data does not follow its format.
    #[error("the image data is not valid")]
    Invalid,
    /// It is larger than `MAX_IMAGE_SIDE`, `MAX_IMAGE_PIXELS` or the work allowed.
    #[error("the image is too large")]
    TooLarge,
    /// The data ends before the last pixel.
    #[error("the image data is too short")]
    Truncated,
    /// The images on their way leave no room for it (`ImageRoom`).
    #[error("there is no room for the image")]
    NoRoom,
    /// Its owner gave up on it (too slow, or the session ended).
    #[error("the image was abandoned")]
    Abandoned,
}

/// What is under the parts of an image that nothing was drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ground {
    /// The background color: the image replaces the text in its cells.
    Background,
    /// The text that was there.
    Text,
}

/// `(width, height)` if an image may have that size.
pub(crate) fn checked_size(width: u32, height: u32) -> Result<(u32, u32), ImageError> {
    use crate::limits::{MAX_IMAGE_PIXELS, MAX_IMAGE_SIDE};
    if width == 0 || height == 0 {
        return Err(ImageError::Invalid);
    }
    let pixels = u64::from(width) * u64::from(height);
    if width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE || pixels > MAX_IMAGE_PIXELS {
        return Err(ImageError::TooLarge);
    }
    Ok((width, height))
}

/// What a failure to read the data of an image means.
pub(crate) fn read_error(error: &std::io::Error) -> ImageError {
    match error.kind() {
        std::io::ErrorKind::UnexpectedEof => ImageError::Truncated,
        _ => ImageError::Invalid,
    }
}

/// A `u32` count or coordinate as an index.
pub(crate) fn index(value: u32) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests;
