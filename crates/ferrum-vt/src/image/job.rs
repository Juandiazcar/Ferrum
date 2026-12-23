//! Decoding one image in steps.

use std::io::{BufRead, BufReader};

use flate2::bufread::ZlibDecoder;

use super::bytes::{ImageBytes, Paced};
use super::png::{PngFile, PngRows};
use super::raw::{RawFormat, RawRows};
use super::room::{ImageRoom, Reserved};
use super::scale::Scaler;
use super::sixel::{Measure, SixelRows, SixelShape};
use super::{ImageError, Picture};

/// Bytes inflated ahead of the decoder.
const INFLATED_BYTES: usize = 8 * 1_024;
/// Bytes of the inflater with its window, and of what it inflated.
const INFLATER_BYTES: usize = 48 * 1_024 + INFLATED_BYTES;

/// Whether the data of an image is compressed as a whole (`o=z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    /// It is not.
    Plain,
    /// With zlib (RFC 1950).
    Zlib,
}

/// An image as a program sent it.
pub enum ImageSource {
    /// Pixels.
    Raw {
        /// How they are written.
        format: RawFormat,
        /// The size the program declared.
        size: (u32, u32),
        /// Whether `bytes` is compressed.
        packing: Packing,
        /// The pixels, row by row.
        bytes: ImageBytes,
    },
    /// A PNG file.
    Png {
        /// Whether `bytes` is compressed once more.
        packing: Packing,
        /// The file.
        bytes: ImageBytes,
    },
    /// Sixel data.
    Sixel {
        /// What the parameters of the sequence say.
        shape: SixelShape,
        /// The data after the `q`.
        bytes: ImageBytes,
    },
}

impl std::fmt::Debug for ImageSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (name, bytes) = match self {
            Self::Raw { bytes, .. } => ("Raw", bytes),
            Self::Png { bytes, .. } => ("Png", bytes),
            Self::Sixel { bytes, .. } => ("Sixel", bytes),
        };
        write!(f, "{name}({} bytes)", bytes.len())
    }
}

enum Rows {
    Raw(RawRows),
    Png(Box<PngRows>),
    Sixel(SixelRows),
}

enum Stage {
    Start(ImageSource),
    /// A PNG file being read up to its pixels.
    Png(PngFile),
    /// Sixel data being read for its size, which nothing declares.
    Measure(Measure),
    Rows {
        rows: Rows,
        scaler: Scaler,
    },
    /// The result was handed out.
    Done,
}

enum Step {
    More(Stage),
    Done(Picture),
}

/// Reads the next row of pixels (a sixel image: at most the next six), or a part of it.
fn read_rows(mut rows: Rows, mut scaler: Scaler) -> Result<Step, ImageError> {
    match &mut rows {
        Rows::Raw(raw) => {
            if let Some(row) = raw.next()? {
                scaler.push(row);
            }
        }
        Rows::Png(png) => {
            if let Some(row) = png.next()? {
                scaler.push(row);
            }
        }
        Rows::Sixel(sixel) => sixel.step(&mut scaler),
    }
    if !scaler.is_complete() {
        return Ok(Step::More(Stage::Rows { rows, scaler }));
    }
    let mut picture = scaler.finish()?;
    if let Rows::Sixel(sixel) = rows {
        (picture.shown, picture.end_y) = sixel.shown();
    }
    Ok(Step::Done(picture))
}

/// The decoding of one image, run with [`step`](Self::step) until it gives a result. Dropping it
/// cancels it.
pub struct ImageJob {
    stage: Stage,
    room: ImageRoom,
    /// What the inflater takes.
    inflater: Reserved,
}

impl std::fmt::Debug for ImageJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageJob").field("room", &self.room).finish_non_exhaustive()
    }
}

impl ImageJob {
    /// A job that decodes `source` into what `room` has left, scaling it down to fit.
    pub fn new(source: ImageSource, room: &ImageRoom) -> Self {
        Self { stage: Stage::Start(source), room: room.clone(), inflater: room.nothing() }
    }

    /// Does a small part of the work: a row of pixels, or a block of the data. `None` while there
    /// is more to do.
    pub fn step(&mut self) -> Option<Result<Picture, ImageError>> {
        let stage = std::mem::replace(&mut self.stage, Stage::Done);
        match self.advance(stage) {
            Ok(Step::More(stage)) => {
                self.stage = stage;
                None
            }
            Ok(Step::Done(picture)) => Some(Ok(picture)),
            Err(error) => Some(Err(error)),
        }
    }

    /// Runs the job to its end.
    pub fn run(mut self) -> Result<Picture, ImageError> {
        loop {
            if let Some(result) = self.step() {
                return result;
            }
        }
    }

    fn advance(&mut self, stage: Stage) -> Result<Step, ImageError> {
        match stage {
            Stage::Start(source) => self.start(source).map(Step::More),
            Stage::Png(mut file) => {
                if !file.open()? {
                    return Ok(Step::More(Stage::Png(file)));
                }
                let rows = PngRows::new(file, &self.room)?;
                let size = rows.size();
                self.rows(Rows::Png(Box::new(rows)), size)
            }
            Stage::Measure(mut measure) => {
                if !measure.step()? {
                    return Ok(Step::More(Stage::Measure(measure)));
                }
                let rows = measure.finish(&self.room)?;
                let size = rows.size();
                self.rows(Rows::Sixel(rows), size)
            }
            Stage::Rows { rows, scaler } => read_rows(rows, scaler),
            Stage::Done => Err(ImageError::Abandoned),
        }
    }

    /// The rows of an image of `size`, with a picture for them.
    fn rows(&self, rows: Rows, size: (u32, u32)) -> Result<Step, ImageError> {
        let scaler = Scaler::new(size, &self.room)?;
        Ok(Step::More(Stage::Rows { rows, scaler }))
    }

    fn start(&mut self, source: ImageSource) -> Result<Stage, ImageError> {
        match source {
            ImageSource::Raw { format, size, packing, bytes } => {
                let bytes = self.unpacked(packing, bytes)?;
                let rows = RawRows::new(bytes, format, size, &self.room)?;
                let scaler = Scaler::new(size, &self.room)?;
                Ok(Stage::Rows { rows: Rows::Raw(rows), scaler })
            }
            ImageSource::Png { packing, bytes } => {
                Ok(Stage::Png(PngFile::new(self.unpacked(packing, bytes)?)))
            }
            ImageSource::Sixel { shape, bytes } => Ok(Stage::Measure(Measure::new(shape, bytes))),
        }
    }

    /// Reads `bytes`, inflated when they are compressed: they are never held inflated.
    fn unpacked(
        &mut self,
        packing: Packing,
        bytes: ImageBytes,
    ) -> Result<Box<dyn BufRead + Send>, ImageError> {
        if packing == Packing::Plain {
            return Ok(Box::new(bytes.reader()));
        }
        if !self.inflater.grow(INFLATER_BYTES) {
            return Err(ImageError::NoRoom);
        }
        let inflated = BufReader::with_capacity(INFLATED_BYTES, ZlibDecoder::new(bytes.reader()));
        Ok(Box::new(Paced::new(inflated)))
    }
}
