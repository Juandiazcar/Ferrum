//! PNG images (`f=100` of the kitty graphics protocol, and iTerm2's `File=`): the first frame, 8
//! bits a channel. An image that is not interlaced is read row by row; an interlaced one needs a
//! whole frame, so its size has a lower limit.

use std::io::{BufRead, ErrorKind};

use ::png::{
    BitDepth, ColorType, Decoder, DecodingError, InterlaceInfo, Limits, Reader, Transformations,
    expand_interlaced_row,
};

use super::room::{ImageRoom, Reserved};
use super::{ImageError, Pixel, checked_size, index};
use crate::limits::MAX_PNG_CHUNK_BYTES;

mod chunks;

use chunks::{Chunks, Header};

/// The file, inflated already when it was compressed once more.
pub(super) type File = Box<dyn BufRead + Send>;

/// Reads the rows of a PNG image.
pub(super) struct PngRows {
    reader: Reader<Chunks<File>>,
    color: ColorType,
    size: (u32, u32),
    frame: Option<Frame>,
    _held: Reserved,
}

/// An interlaced image, whole: its rows come in seven passes.
struct Frame {
    pixels: Vec<u8>,
    is_whole: bool,
    /// Bytes of it already handed out.
    read: usize,
}

/// A PNG file whose header was not read yet.
pub(super) struct PngFile(Chunks<File>);

fn error_of(error: &DecodingError) -> ImageError {
    match error {
        DecodingError::LimitsExceeded => ImageError::TooLarge,
        DecodingError::IoError(error) => super::read_error(error),
        _ => ImageError::Invalid,
    }
}

/// `None` when the decoder ended its step before it had `result`.
fn within_step<T>(result: Result<T, DecodingError>) -> Result<Option<T>, ImageError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(DecodingError::IoError(error)) if error.kind() == ErrorKind::WouldBlock => Ok(None),
        Err(error) => Err(error_of(&error)),
    }
}

impl PngFile {
    pub(super) fn new(file: File) -> Self {
        Self(Chunks::new(file))
    }

    /// Reads up to the pixels, in one step or more: true once it is there.
    pub(super) fn open(&mut self) -> Result<bool, ImageError> {
        let opened = within_step(self.0.open().map_err(DecodingError::IoError))?;
        Ok(opened.is_some())
    }
}

impl PngRows {
    /// Checks the size an open file declares and takes the memory for it from `room`.
    pub(super) fn new(PngFile(chunks): PngFile, room: &ImageRoom) -> Result<Self, ImageError> {
        let header = chunks.header().ok_or(ImageError::Invalid)?;
        let size = checked_size(header.size.0, header.size.1)?;
        let samples = memory::samples(header).ok_or(ImageError::Invalid)?;
        let mut held = room.reserve(memory::decoder(header)).ok_or(ImageError::NoRoom)?;
        let mut decoder = Decoder::new_with_limits(chunks, Limits { bytes: MAX_PNG_CHUNK_BYTES });
        decoder.set_transformations(Transformations::normalize_to_color8());
        let reader = decoder.read_info().map_err(|error| error_of(&error))?;
        let (color, depth) = reader.output_color_type();
        if depth != BitDepth::Eight || color.samples() != samples {
            return Err(ImageError::Invalid);
        }
        let frame = if reader.info().interlaced {
            let bytes = index(size.0) * index(size.1) * samples;
            if !held.grow(bytes) {
                return Err(ImageError::NoRoom);
            }
            Some(Frame { pixels: vec![0; bytes], is_whole: false, read: 0 })
        } else {
            None
        };
        Ok(Self { reader, color, size, frame, _held: held })
    }

    pub(super) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The next row; `None` when the step ends before it.
    pub(super) fn next(&mut self) -> Result<Option<impl Iterator<Item = Pixel>>, ImageError> {
        let samples = self.color.samples();
        let stride = index(self.size.0) * samples;
        let row = if let Some(frame) = &mut self.frame {
            if !frame.is_whole {
                frame.is_whole = read_pass_row(&mut self.reader, &mut frame.pixels, stride)?;
                return Ok(None);
            }
            let from = frame.read;
            frame.read += stride;
            frame.pixels.get(from..frame.read).ok_or(ImageError::Truncated)?
        } else {
            let Some(row) = within_step(self.reader.next_row())? else { return Ok(None) };
            row.ok_or(ImageError::Truncated)?.data()
        };
        Ok(Some(row.chunks_exact(samples).map(|pixel| match *pixel {
            [red, green, blue, alpha] => [red, green, blue, alpha],
            [red, green, blue] => [red, green, blue, u8::MAX],
            [gray, alpha] => [gray, gray, gray, alpha],
            [gray] => [gray, gray, gray, u8::MAX],
            _ => [0; 4],
        })))
    }
}

/// Reads one row of one of the passes into the frame; true after the last one.
fn read_pass_row(
    reader: &mut Reader<Chunks<File>>,
    frame: &mut [u8],
    stride: usize,
) -> Result<bool, ImageError> {
    let samples = reader.output_color_type().0.samples();
    let Some(row) = within_step(reader.next_interlaced_row())? else { return Ok(false) };
    let Some(row) = row else { return Ok(true) };
    let InterlaceInfo::Adam7(pass) = *row.interlace() else { return Err(ImageError::Invalid) };
    let bits = u8::try_from(samples * 8).unwrap_or(u8::MAX);
    expand_interlaced_row(frame, stride, row.data(), &pass, bits);
    Ok(false)
}

/// What the PNG library allocates for an image, so that it can be reserved before.
/// `tests/alloc_images.rs` holds it against what it really takes.
mod memory {
    use super::{Header, index};

    /// The state of the inflater, the palette and small things.
    const STATE_BYTES: usize = 40 * 1_024;
    /// The buffer of unfiltered rows: it starts with at most this,
    const FIRST_BYTES: usize = 128 * 1_024;
    /// and at most so many rows,
    const FIRST_ROWS: u32 = 128;
    /// moves its rows down when these many were read and [`FIRST_BYTES`] too,
    const READ_ROWS: usize = 4;
    /// and has the window of the inflater and the bytes of one call on top.
    const AHEAD_BYTES: usize = 40 * 1_024;

    /// Samples of a pixel after they were expanded to 8 bits each.
    pub(super) fn samples(header: Header) -> Option<usize> {
        let alpha = usize::from(header.has_alphas);
        match header.color {
            0 => Some(1 + alpha),
            2 | 3 => Some(3 + alpha),
            4 => Some(2),
            6 => Some(4),
            _ => None,
        }
    }

    /// Bytes for reading the rows of an image, without the frame of an interlaced one.
    pub(super) fn decoder(header: Header) -> usize {
        let sent = match header.color {
            2 => 3,
            4 => 2,
            6 => 4,
            _ => 1,
        };
        let row = index(header.size.0).saturating_mul(sent * usize::from(header.depth));
        let row = row.div_ceil(8).saturating_add(1);
        let first = row.saturating_mul(index(header.size.1.min(FIRST_ROWS)));
        let full = FIRST_BYTES.max(row.saturating_mul(READ_ROWS));
        let full = full.saturating_add(AHEAD_BYTES).saturating_add(row);
        let mut buffer = first.next_multiple_of(256).min(FIRST_BYTES);
        let mut smaller = 0;
        // It holds no more than the image, and grows to twice its size: while it is copied, both.
        let all = row.saturating_mul(index(header.size.1)).saturating_add(AHEAD_BYTES);
        while buffer < full.min(all) {
            smaller = buffer;
            buffer = buffer.saturating_mul(2);
        }
        let out = index(header.size.0).saturating_mul(4);
        let buffers = buffer.saturating_add(smaller);
        buffers.saturating_add(out).saturating_add(row).saturating_add(STATE_BYTES)
    }

    #[test]
    fn a_buffer_that_grows_is_counted_beside_its_copy() {
        let header = Header { size: (2_000, 2_000), depth: 8, color: 6, has_alphas: false };
        assert!(decoder(header) >= (128 + 256) * 1_024, "128 KiB copied to 256 KiB");
    }
}
