//! PNG images (`f=100` of the kitty graphics protocol, and iTerm2's `File=`): the first frame, 8
//! bits a channel. An image that is not interlaced is read row by row; an interlaced one needs a
//! whole frame, so its size has a lower limit.

use std::io::Cursor;

use ::png::{BitDepth, ColorType, Decoder, DecodingError, Limits, Reader, Transformations};

use super::{ImageError, Pixel, checked_size, index};
use crate::limits::{MAX_IMAGE_BYTES, MAX_PNG_CHUNK_BYTES};

/// Reads the rows of a PNG image.
pub(super) struct PngRows {
    reader: Reader<Cursor<Vec<u8>>>,
    color: ColorType,
    size: (u32, u32),
    /// An interlaced image, whole, and the bytes of it already read.
    frame: Option<(Vec<u8>, usize)>,
}

fn error_of(error: &DecodingError) -> ImageError {
    match error {
        DecodingError::LimitsExceeded => ImageError::TooLarge,
        DecodingError::IoError(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
            ImageError::Truncated
        }
        _ => ImageError::Invalid,
    }
}

impl PngRows {
    /// Reads the header of `bytes` and checks the size it declares.
    pub(super) fn new(bytes: Vec<u8>) -> Result<Self, ImageError> {
        let limits = Limits { bytes: MAX_PNG_CHUNK_BYTES };
        let mut decoder = Decoder::new_with_limits(Cursor::new(bytes), limits);
        decoder.set_ignore_text_chunk(true);
        decoder.set_ignore_iccp_chunk(true);
        decoder.set_transformations(Transformations::normalize_to_color8());
        let header = decoder.read_header_info().map_err(|error| error_of(&error))?;
        let size = checked_size(header.width, header.height)?;
        let is_interlaced = header.interlaced;
        let reader = decoder.read_info().map_err(|error| error_of(&error))?;
        let (color, depth) = reader.output_color_type();
        if depth != BitDepth::Eight {
            return Err(ImageError::Invalid);
        }
        let mut rows = Self { reader, color, size, frame: None };
        if is_interlaced {
            rows.read_frame()?;
        }
        Ok(rows)
    }

    pub(super) fn size(&self) -> (u32, u32) {
        self.size
    }

    fn read_frame(&mut self) -> Result<(), ImageError> {
        let bytes = self.reader.output_buffer_size().ok_or(ImageError::TooLarge)?;
        if bytes > MAX_IMAGE_BYTES {
            return Err(ImageError::TooLarge);
        }
        let mut frame = vec![0; bytes];
        self.reader.next_frame(&mut frame).map_err(|error| error_of(&error))?;
        self.frame = Some((frame, 0));
        Ok(())
    }

    /// The next row.
    pub(super) fn next(&mut self) -> Result<impl Iterator<Item = Pixel> + '_, ImageError> {
        let samples = self.color.samples();
        let row = if let Some((frame, read)) = &mut self.frame {
            let from = *read;
            *read += index(self.size.0) * samples;
            frame.get(from..*read).ok_or(ImageError::Truncated)?
        } else {
            let row = self.reader.next_row().map_err(|error| error_of(&error))?;
            row.ok_or(ImageError::Truncated)?.data()
        };
        Ok(row.chunks_exact(samples).map(|pixel| match *pixel {
            [red, green, blue, alpha] => [red, green, blue, alpha],
            [red, green, blue] => [red, green, blue, u8::MAX],
            [gray, alpha] => [gray, gray, gray, alpha],
            [gray] => [gray, gray, gray, u8::MAX],
            _ => [0; 4],
        }))
    }
}
