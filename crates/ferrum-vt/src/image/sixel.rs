//! Sixel graphics (FR-TERM-013), as the VT330/VT340 Programmer Reference Manual, chapter 14
//! (<https://vt100.net/docs/vt3xx-gp/chapter14.html>), describes the data after the `q`.
//!
//! A character is six pixels, one above the other, in the color selected before it. The data says
//! its size only by drawing (its raster attributes may declare one), so it is read twice: once for
//! the size ([`Measure`]) and once for the pixels ([`SixelRows`]), one band of six rows at a time.
//! Every image has color registers of its own, which start as the VT340's sixteen colors.

use super::bytes::ImageBytes;
use super::room::{ImageRoom, Reserved};
use super::scale::Scaler;
use super::{ImageError, PIXEL_BYTES, Pixel, checked_size, index};
use crate::limits::{MAX_IMAGE_SIDE, MAX_SIXEL_WORK, SIXEL_COLORS};

mod color;
mod token;

use color::Palette;
use token::{Token, Tokens};

/// Rows of a band.
const BAND_ROWS: u32 = 6;
/// Bytes of data read in one step, but for the last token.
const STEP_BYTES: usize = 8 * 1_024;
/// Pixels painted in one step before it ends early.
const STEP_PIXELS: u64 = 1_000_000;

/// The shape of the pixels, `vertical` to `horizontal`: the macro parameter of the sequence (P1),
/// until raster attributes replace it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SixelShape {
    vertical: u32,
    horizontal: u32,
}

impl SixelShape {
    /// The shape that P1 selects (manual, table 14-1).
    pub fn from_macro(parameter: u16) -> Self {
        let vertical = match parameter {
            2 => 5,
            3 | 4 => 3,
            7..=9 => 1,
            _ => 2,
        };
        Self { vertical, horizontal: 1 }
    }

    /// `rows` of pixels in square screen pixels.
    fn stretch(self, rows: u32) -> u32 {
        let rows = u64::from(rows) * u64::from(self.vertical);
        let rows = rows.div_ceil(u64::from(self.horizontal.max(1)));
        u32::try_from(rows).unwrap_or(u32::MAX)
    }
}

/// The first reading: how large the image is.
pub(super) struct Measure {
    tokens: Tokens,
    shape: SixelShape,
    /// The size of the raster attributes.
    declared: (u32, u32),
    x: u32,
    /// The first row of the band.
    y: u32,
    painted: (u32, u32),
    work: u64,
}

impl Measure {
    pub(super) fn new(shape: SixelShape, bytes: ImageBytes) -> Self {
        let tokens = Tokens::new(bytes);
        Self { tokens, shape, declared: (0, 0), x: 0, y: 0, painted: (0, 0), work: 0 }
    }

    /// Reads some of the data; true once all of it was read.
    pub(super) fn step(&mut self) -> Result<bool, ImageError> {
        let end = self.tokens.position().saturating_add(STEP_BYTES);
        while self.tokens.position() < end {
            let Some(token) = self.tokens.next() else { return Ok(true) };
            match token {
                Token::Pixels { bits, count } => self.paint(bits, count)?,
                Token::Raster { vertical, horizontal, size } => {
                    if vertical > 0 && horizontal > 0 {
                        self.shape = SixelShape { vertical, horizontal };
                    }
                    self.declared = size;
                }
                Token::Return => self.x = 0,
                Token::NextBand => {
                    self.x = 0;
                    self.y = self.y.saturating_add(BAND_ROWS);
                }
                Token::Select(_) | Token::Define(..) | Token::Nothing => {}
            }
        }
        Ok(false)
    }

    fn paint(&mut self, bits: u8, count: u32) -> Result<(), ImageError> {
        self.x = self.x.saturating_add(count);
        let rows = bits.bit_width();
        if rows == 0 {
            return Ok(());
        }
        self.work += u64::from(count) * u64::from(bits.count_ones());
        self.painted = (self.painted.0.max(self.x), self.painted.1.max(self.y + rows));
        let is_too_large = self.painted.0 > MAX_IMAGE_SIDE || self.painted.1 > MAX_IMAGE_SIDE;
        if is_too_large || self.work > MAX_SIXEL_WORK {
            return Err(ImageError::TooLarge);
        }
        Ok(())
    }

    /// The second reading, with a band out of `room`.
    pub(super) fn finish(mut self, room: &ImageRoom) -> Result<SixelRows, ImageError> {
        let (width, height) = self.painted;
        let (width, height) = (width.max(self.declared.0), height.max(self.declared.1));
        let size = checked_size(width, height)?;
        // The height on the screen has the same limit.
        checked_size(width, self.shape.stretch(height))?;
        self.tokens.rewind();
        let band = index(width) * index(BAND_ROWS);
        let held = room.reserve(band * PIXEL_BYTES).ok_or(ImageError::NoRoom)?;
        Ok(SixelRows {
            tokens: self.tokens,
            shape: self.shape,
            size,
            end_y: self.y,
            palette: Palette::default(),
            color: 0,
            x: 0,
            band: vec![[0; 4]; band],
            _held: held,
        })
    }
}

/// The second reading: the pixels, band by band.
pub(super) struct SixelRows {
    tokens: Tokens,
    shape: SixelShape,
    size: (u32, u32),
    /// The first row of the last band.
    end_y: u32,
    palette: Palette,
    /// The register selected.
    color: usize,
    x: usize,
    /// The pixels of the band being read; the ones nothing was painted on are transparent.
    band: Vec<Pixel>,
    _held: Reserved,
}

impl SixelRows {
    pub(super) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The size on the screen and the screen row of the active position at the end.
    pub(super) fn shown(&self) -> ((u32, u32), u32) {
        ((self.size.0, self.shape.stretch(self.size.1)), self.shape.stretch(self.end_y))
    }

    /// Reads some of the data; the band goes to `scaler` when it is complete.
    pub(super) fn step(&mut self, scaler: &mut Scaler) {
        let mut painted = 0;
        let end = self.tokens.position().saturating_add(STEP_BYTES);
        while self.tokens.position() < end {
            match self.tokens.next() {
                Some(Token::Pixels { bits, count }) => {
                    painted += u64::from(count);
                    self.paint(bits, index(count));
                    if painted > STEP_PIXELS {
                        return;
                    }
                }
                Some(Token::Select(register)) => self.color = register % SIXEL_COLORS,
                Some(Token::Define(register, color)) => {
                    self.color = register % SIXEL_COLORS;
                    self.palette.define(self.color, color);
                }
                Some(Token::Return) => self.x = 0,
                Some(Token::Raster { .. } | Token::Nothing) => {}
                // After the end of the data, the rows the raster attributes declared follow.
                Some(Token::NextBand) | None => {
                    self.x = 0;
                    self.close_band(scaler);
                    return;
                }
            }
        }
    }

    fn paint(&mut self, bits: u8, count: usize) {
        let width = index(self.size.0);
        let (from, to) = (self.x.min(width), self.x.saturating_add(count).min(width));
        self.x = to;
        let color = self.palette.get(self.color);
        for (row, pixels) in self.band.chunks_exact_mut(width.max(1)).enumerate() {
            if bits >> row & 1 == 1
                && let Some(pixels) = pixels.get_mut(from..to)
            {
                pixels.fill(color);
            }
        }
    }

    fn close_band(&mut self, scaler: &mut Scaler) {
        for row in self.band.chunks_exact(index(self.size.0).max(1)) {
            scaler.push(row.iter().copied());
        }
        self.band.fill([0; 4]);
    }
}
