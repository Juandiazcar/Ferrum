//! Pixels sent as they are, `f=24` and `f=32` of the kitty graphics protocol (*RGB and RGBA data*),
//! compressed or not.

use std::io::{ErrorKind, Read};

use super::{ImageError, Pixel, checked_size, index};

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
    bytes: Box<dyn Read + Send>,
    format: RawFormat,
    row: Vec<u8>,
}

impl RawRows {
    /// `size` was declared by the program.
    pub(super) fn new(
        bytes: Box<dyn Read + Send>,
        format: RawFormat,
        (width, height): (u32, u32),
    ) -> Result<Self, ImageError> {
        let (width, _) = checked_size(width, height)?;
        Ok(Self { bytes, format, row: vec![0; index(width) * format.bytes()] })
    }

    /// The next row.
    pub(super) fn next(&mut self) -> Result<impl Iterator<Item = Pixel> + '_, ImageError> {
        self.bytes.read_exact(&mut self.row).map_err(|error| match error.kind() {
            ErrorKind::UnexpectedEof => ImageError::Truncated,
            _ => ImageError::Invalid,
        })?;
        Ok(self.row.chunks_exact(self.format.bytes()).map(|pixel| match *pixel {
            [red, green, blue, alpha] => [red, green, blue, alpha],
            [red, green, blue] => [red, green, blue, u8::MAX],
            _ => [0; 4],
        }))
    }
}
