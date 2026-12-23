//! Decoding one image in steps.

use std::io::{Cursor, Read};

use flate2::read::ZlibDecoder;

use super::png::PngRows;
use super::raw::{RawFormat, RawRows};
use super::scale::Scaler;
use super::sixel::{Measure, SixelRows, SixelShape};
use super::{ImageError, Picture};
use crate::limits::MAX_IMAGE_BYTES;

/// Bytes inflated in one step.
const INFLATE_STEP_BYTES: usize = 64 * 1_024;

/// Whether the data of an image is compressed as a whole (`o=z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packing {
    /// It is not.
    Plain,
    /// With zlib (RFC 1950).
    Zlib,
}

/// An image as a program sent it.
#[derive(Clone, PartialEq, Eq)]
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
        bytes: Vec<u8>,
    },
    /// A PNG file.
    Png {
        /// Whether `bytes` is compressed once more.
        packing: Packing,
        /// The file.
        bytes: Vec<u8>,
    },
    /// Sixel data.
    Sixel {
        /// What the parameters of the sequence say.
        shape: SixelShape,
        /// The data after the `q`.
        bytes: Vec<u8>,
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
    /// A PNG file being inflated.
    Inflate {
        from: ZlibDecoder<Cursor<Vec<u8>>>,
        file: Vec<u8>,
    },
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

/// Reads the next row of pixels (a sixel image: at most the next six).
fn read_rows(mut rows: Rows, mut scaler: Scaler) -> Result<Step, ImageError> {
    match &mut rows {
        Rows::Raw(raw) => scaler.push(raw.next()?),
        Rows::Png(png) => scaler.push(png.next()?),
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
    max_bytes: usize,
}

impl std::fmt::Debug for ImageJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageJob").field("max_bytes", &self.max_bytes).finish_non_exhaustive()
    }
}

impl ImageJob {
    /// A job that decodes `source` into at most `max_bytes` of pixels, scaling it down to fit.
    pub fn new(source: ImageSource, max_bytes: usize) -> Self {
        Self { stage: Stage::Start(source), max_bytes }
    }

    /// Does a small part of the work: a row of pixels, or a block of compressed data. `None` while
    /// there is more to do.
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

    fn advance(&self, stage: Stage) -> Result<Step, ImageError> {
        match stage {
            Stage::Start(source) => self.start(source).map(Step::More),
            Stage::Inflate { mut from, mut file } => {
                let mut part = from.by_ref().take(INFLATE_STEP_BYTES as u64);
                let read = part.read_to_end(&mut file).map_err(|_| ImageError::Invalid)?;
                if file.len() > MAX_IMAGE_BYTES {
                    return Err(ImageError::TooLarge);
                }
                let more = read == INFLATE_STEP_BYTES;
                Ok(Step::More(if more { Stage::Inflate { from, file } } else { self.png(file)? }))
            }
            Stage::Measure(mut measure) => Ok(Step::More(match measure.step()? {
                Some(rows) => {
                    let scaler = Scaler::new(rows.size(), self.max_bytes);
                    Stage::Rows { rows: Rows::Sixel(rows), scaler }
                }
                None => Stage::Measure(measure),
            })),
            Stage::Rows { rows, scaler } => read_rows(rows, scaler),
            Stage::Done => Err(ImageError::Abandoned),
        }
    }

    fn start(&self, source: ImageSource) -> Result<Stage, ImageError> {
        match source {
            ImageSource::Raw { format, size, packing, bytes } => {
                let bytes = Cursor::new(bytes);
                let bytes: Box<dyn Read + Send> = match packing {
                    Packing::Plain => Box::new(bytes),
                    Packing::Zlib => Box::new(ZlibDecoder::new(bytes)),
                };
                let rows = Rows::Raw(RawRows::new(bytes, format, size)?);
                Ok(Stage::Rows { rows, scaler: Scaler::new(size, self.max_bytes) })
            }
            ImageSource::Png { packing: Packing::Plain, bytes } => self.png(bytes),
            ImageSource::Png { packing: Packing::Zlib, bytes } => {
                let from = ZlibDecoder::new(Cursor::new(bytes));
                Ok(Stage::Inflate { from, file: Vec::new() })
            }
            ImageSource::Sixel { shape, bytes } => Ok(Stage::Measure(Measure::new(shape, bytes))),
        }
    }

    fn png(&self, file: Vec<u8>) -> Result<Stage, ImageError> {
        let rows = PngRows::new(file)?;
        let scaler = Scaler::new(rows.size(), self.max_bytes);
        Ok(Stage::Rows { rows: Rows::Png(Box::new(rows)), scaler })
    }
}
