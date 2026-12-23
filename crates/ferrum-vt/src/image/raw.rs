//! Pixels sent as they are, `f=24` and `f=32` of the kitty graphics protocol (*RGB and RGBA data*),
//! compressed or not.

use std::io::{BufRead, ErrorKind};

use super::room::{ImageRoom, Reserved};
use super::{ImageError, Pixel, checked_size, index, read_error};

/// How the pixels of a raw image are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawFormat {
    /// Red, green, blue.
    Rgb,
    /// Red, green, blue, alpha.
    Rgba,
}

impl RawFormat {
    const fn bytes(self) -> usize {
        match self {
            Self::Rgb => 3,
            Self::Rgba => 4,
        }
    }
}

/// Reads the rows of a raw image, inflating them as they are needed: a compressed image is never
/// held inflated.
pub(super) struct RawRows {
    bytes: Box<dyn BufRead + Send>,
    format: RawFormat,
    row: Vec<u8>,
    /// Bytes of `row` read.
    filled: usize,
    _held: Reserved,
}

impl RawRows {
    /// `size` was declared by the program.
    pub(super) fn new(
        bytes: Box<dyn BufRead + Send>,
        format: RawFormat,
        (width, height): (u32, u32),
        room: &ImageRoom,
    ) -> Result<Self, ImageError> {
        let (width, _) = checked_size(width, height)?;
        let row = index(width) * format.bytes();
        let held = room.reserve(row).ok_or(ImageError::NoRoom)?;
        Ok(Self { bytes, format, row: vec![0; row], filled: 0, _held: held })
    }

    /// The next row; `None` when the step ends before it.
    pub(super) fn next(&mut self) -> Result<Option<impl Iterator<Item = Pixel>>, ImageError> {
        while let Some(rest) = self.row.get_mut(self.filled..).filter(|rest| !rest.is_empty()) {
            match self.bytes.read(rest) {
                Ok(0) => return Err(ImageError::Truncated),
                Ok(read) => self.filled += read,
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(None),
                Err(error) => return Err(read_error(&error)),
            }
        }
        self.filled = 0;
        Ok(Some(self.row.chunks_exact(self.format.bytes()).map(|pixel| match *pixel {
            [red, green, blue, alpha] => [red, green, blue, alpha],
            [red, green, blue] => [red, green, blue, u8::MAX],
            _ => [0; 4],
        })))
    }
}
