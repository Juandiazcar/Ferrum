//! Scaling an image down while it is decoded, with a box filter: every output pixel is the average
//! of the input pixels it covers. The input is never held whole.

use super::room::{ImageRoom, PICTURE_RECORD, Reserved};
use super::{ImageError, PIXEL_BYTES, Picture, Pixel, index};

/// Most value a channel takes.
const OPAQUE: u8 = u8::MAX;
/// Bytes of the sums for one output pixel of a row.
const SUM_BYTES: usize = PIXEL_BYTES * size_of::<u32>();

/// Takes the rows of an image and builds its [`Picture`].
#[derive(Debug)]
pub(super) struct Scaler {
    source: (u32, u32),
    out: (u32, u32),
    /// Input rows taken.
    taken: u32,
    /// Sums of the output row in progress, one per channel; empty when nothing is scaled.
    sums: Vec<u32>,
    /// Input rows in `sums`.
    rows: u32,
    is_opaque: bool,
    pixels: Vec<u8>,
    held: Reserved,
}

/// The largest size with the shape of `source`, not above it, of at most `max_bytes`.
fn fit(source: (u32, u32), max_bytes: usize) -> (u32, u32) {
    let max_pixels = u64::try_from(max_bytes / PIXEL_BYTES).unwrap_or(u64::MAX).max(1);
    let (width, height) = (u64::from(source.0), u64::from(source.1));
    if width * height <= max_pixels {
        return source;
    }
    // width * k by height * k covers max_pixels when k² = max_pixels / (width * height).
    let out_width = (max_pixels * width / height).isqrt().clamp(1, width.min(max_pixels));
    let out_height = (max_pixels / out_width).min(out_width * height / width).clamp(1, height);
    let side = |value: u64| u32::try_from(value).unwrap_or(1);
    (side(out_width), side(out_height))
}

/// The first input pixel of output pixel `at`.
fn start(at: u32, source: u32, out: u32) -> u32 {
    let start = u64::from(at) * u64::from(source) / u64::from(out.max(1));
    u32::try_from(start).unwrap_or(source)
}

impl Scaler {
    /// A scaler for an image of `source` pixels (each side at least 1): as large as `room` has
    /// space for.
    pub(super) fn new(source: (u32, u32), room: &ImageRoom) -> Result<Self, ImageError> {
        let whole = index(source.0) * index(source.1) * PIXEL_BYTES;
        let mut held = room.reserve_picture(whole).ok_or(ImageError::NoRoom)?;
        let given = held.bytes().saturating_sub(PICTURE_RECORD);
        let mut out = source;
        let mut sums = Vec::new();
        if given < whole {
            // The sums take a part too; a row that is shorter for it needs less of them.
            let widest = index(fit(source, given).0) * SUM_BYTES;
            out = fit(source, given.saturating_sub(widest));
            sums = vec![0; index(out.0) * PIXEL_BYTES];
        }
        let pixels = index(out.0) * index(out.1) * PIXEL_BYTES;
        held.shrink_to(PICTURE_RECORD + pixels + size_of_val(sums.as_slice()));
        let pixels = Vec::with_capacity(pixels);
        Ok(Self { source, out, taken: 0, sums, rows: 0, is_opaque: true, pixels, held })
    }

    /// Whether every row came.
    pub(super) fn is_complete(&self) -> bool {
        self.taken == self.source.1
    }

    /// Takes the next row: one pixel per input column, the colors not multiplied by the alpha.
    pub(super) fn push(&mut self, row: impl Iterator<Item = Pixel>) {
        if self.is_complete() {
            return;
        }
        self.taken += 1;
        let mut is_opaque = self.is_opaque;
        let row = row.take(index(self.source.0)).map(|[red, green, blue, alpha]| {
            is_opaque &= alpha == OPAQUE;
            let part = |color| multiply(color, alpha);
            [part(red), part(green), part(blue), alpha]
        });
        if self.sums.is_empty() {
            self.pixels.extend(row.flatten());
        } else {
            add_row(&mut self.sums, row, (self.source.0, self.out.0));
            self.rows += 1;
        }
        self.is_opaque = is_opaque;
        self.close_row();
    }

    /// Writes the output row in progress when its last input row came.
    fn close_row(&mut self) {
        let written = self.pixels.len() / (index(self.out.0) * PIXEL_BYTES).max(1);
        let next = u32::try_from(written).unwrap_or(u32::MAX).saturating_add(1);
        if self.sums.is_empty() || self.taken != start(next, self.source.1, self.out.1) {
            return;
        }
        for (x, sums) in (0..self.out.0).zip(self.sums.as_chunks_mut::<PIXEL_BYTES>().0) {
            let columns =
                start(x + 1, self.source.0, self.out.0) - start(x, self.source.0, self.out.0);
            let count = columns.saturating_mul(self.rows).max(1);
            for sum in sums {
                let average = (*sum + count / 2) / count;
                self.pixels.push(u8::try_from(average).unwrap_or(OPAQUE));
                *sum = 0;
            }
        }
        self.rows = 0;
    }

    /// The picture, once every row came.
    pub(super) fn finish(mut self) -> Result<Picture, ImageError> {
        if !self.is_complete() {
            return Err(ImageError::Truncated);
        }
        self.held.shrink_to(PICTURE_RECORD + self.pixels.capacity()); // the sums go
        Ok(Picture {
            width: self.out.0,
            height: self.out.1,
            original: self.source,
            shown: self.source,
            end_y: self.source.1,
            is_opaque: self.is_opaque,
            pixels: self.pixels,
            held: self.held,
        })
    }
}

/// `color * alpha / 255`, rounded.
fn multiply(color: u8, alpha: u8) -> u8 {
    let opaque = u16::from(OPAQUE);
    let product = u16::from(color) * u16::from(alpha) + opaque / 2;
    u8::try_from(product / opaque).unwrap_or(OPAQUE)
}

/// Adds a row of `source` pixels to the sums of the `out` pixels that cover them.
fn add_row(sums: &mut [u32], mut row: impl Iterator<Item = Pixel>, (source, out): (u32, u32)) {
    let mut from = 0;
    for (x, sums) in (0..out).zip(sums.as_chunks_mut::<PIXEL_BYTES>().0) {
        let to = start(x + 1, source, out);
        for pixel in row.by_ref().take(index(to - from)) {
            for (sum, channel) in sums.iter_mut().zip(pixel) {
                *sum = sum.saturating_add(u32::from(channel));
            }
        }
        from = to;
    }
}
