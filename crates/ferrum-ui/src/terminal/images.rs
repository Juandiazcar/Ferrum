//! The images of a session as its pane shows them (`docs/01` FR-TERM-012, 013 and 009): the places
//! the daemon last sent and the pixels got so far, which are shown once they are all there. Only
//! images that are placed are held, and nothing is allocated before the first.

use ferrum_proto::{ImageHold, ImagePlacement};
use ferrum_render::{Highlight, ImageLayer, ImageStrip, Picture, Row, Rows};

/// Bytes of a pixel.
const PIXEL: usize = 4;

/// The images of one pane.
#[derive(Debug, Default)]
pub(crate) struct Images {
    /// The numbering of the lines of the placements: with another one they are not shown.
    numbering: u32,
    placements: Vec<ImagePlacement>,
    held: Vec<Held>,
}

/// The pixels of an image, as far as they came.
#[derive(Debug)]
struct Held {
    image: u32,
    size: (u32, u32),
    original: (u32, u32),
    pixels: Vec<u8>,
}

/// Pixels of an image from the daemon (`DaemonMessage::ImageData`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Piece<'a> {
    pub(crate) image: u32,
    pub(crate) size: (u32, u32),
    pub(crate) original: (u32, u32),
    pub(crate) offset: u32,
    pub(crate) bytes: &'a [u8],
}

/// Whether an image can be shown after a piece of it came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Progress {
    /// All of it is there.
    Complete,
    /// More of it is to come, or it will not be shown.
    Incomplete,
}

impl Held {
    /// The bytes all of it takes.
    fn full(&self) -> usize {
        bytes_of(self.size).unwrap_or(0)
    }
}

fn bytes_of((width, height): (u32, u32)) -> Option<usize> {
    let pixels = usize::try_from(width).ok()?.checked_mul(usize::try_from(height).ok()?)?;
    pixels.checked_mul(PIXEL)
}

impl Images {
    /// Replaces the placements; the pixels of images no longer placed are freed.
    pub(crate) fn place(&mut self, numbering: u32, placements: &[ImagePlacement]) {
        self.numbering = numbering;
        self.placements.clear();
        self.placements.extend_from_slice(placements);
        // One that was refused is asked for again: it may be there, or have room, now.
        self.held.retain(|h| h.full() > 0 && placements.iter().any(|p| p.image == h.image));
    }

    /// Bytes its pixels take, those to come included.
    pub(crate) fn bytes(&self) -> usize {
        self.held.iter().map(Held::full).sum()
    }

    /// The image to ask for next, the one on top first, and how many of its bytes are there.
    pub(crate) fn wanted(&self) -> Option<(u32, u32)> {
        self.placements.iter().rev().find_map(|placement| {
            let held = self.held.iter().find(|held| held.image == placement.image);
            let got = held.map_or(0, |held| held.pixels.len());
            let is_missing = held.is_none_or(|held| got < held.full());
            is_missing.then_some((placement.image, u32::try_from(got).ok()?))
        })
    }

    /// Takes a piece. An image the daemon does not hold any more, or that would take more than
    /// `room` bytes, is not shown (and not asked for until the placements change).
    pub(crate) fn add(&mut self, piece: Piece<'_>, room: usize) -> Progress {
        let Piece { image, mut size, original, offset, bytes } = piece;
        if self.placements.iter().all(|placement| placement.image != image) {
            return Progress::Incomplete; // removed meanwhile
        }
        if offset == 0 {
            self.held.retain(|held| held.image != image);
            let full = bytes_of(size).filter(|&full| full <= room && !bytes.is_empty());
            if full.is_none() {
                size = (0, 0);
            }
            let pixels = Vec::with_capacity(full.unwrap_or(0));
            self.held.push(Held { image, size, original, pixels });
        }
        let Some(held) = self.held.iter_mut().find(|held| held.image == image) else {
            return Progress::Incomplete;
        };
        let is_next = usize::try_from(offset) == Ok(held.pixels.len()) && !bytes.is_empty();
        if held.size != size || !is_next {
            (held.size, held.pixels) = ((0, 0), Vec::new()); // the daemon dropped it meanwhile
            return Progress::Incomplete;
        }
        let left = held.full().saturating_sub(held.pixels.len());
        held.pixels.extend_from_slice(bytes.get(..left).unwrap_or(bytes));
        if left > 0 && held.pixels.len() == held.full() {
            Progress::Complete
        } else {
            Progress::Incomplete
        }
    }
}

/// Rows with the images on them.
pub(crate) struct ImageRows<'a, R: ?Sized> {
    pub(crate) inner: &'a R,
    pub(crate) images: &'a Images,
    /// The numbering and the line of row 0.
    pub(crate) first: Option<(u32, u64)>,
    /// Width and height of a cell.
    pub(crate) cell: (u32, u32),
}

impl<R: Rows + ?Sized> Rows for ImageRows<'_, R> {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        self.inner.row(y)
    }

    fn highlights(&self, y: u16, out: &mut Vec<Highlight>) {
        self.inner.highlights(y, out);
    }

    fn images(&self, y: u16, draw: &mut dyn FnMut(&ImageStrip, Picture<'_>)) {
        let Images { numbering, placements, held } = self.images;
        let Some((_, first)) = self.first.filter(|(now, _)| now == numbering) else { return };
        let line = first.saturating_add(u64::from(y));
        for placement in placements {
            let row = line.checked_sub(placement.line).and_then(|row| u16::try_from(row).ok());
            let Some(row) = row.filter(|&row| row < placement.rows) else { continue };
            let held = held.iter().find(|held| held.image == placement.image);
            let Some(held) = held.filter(|h| h.full() > 0 && h.pixels.len() == h.full()) else {
                continue;
            };
            let picture =
                Picture { pixels: &held.pixels, size: held.size, original: held.original };
            draw(&strip(placement, row, self.cell), picture);
        }
    }
}

/// Row `row` of `placement`, for cells of `cell` pixels: an image keeps its cells when they change
/// their size.
fn strip(placement: &ImagePlacement, row: u16, cell: (u32, u32)) -> ImageStrip {
    let scaled = |length: u32, to: u32, from: u16| {
        u64::from(length) * u64::from(to) / u64::from(from.max(1))
    };
    let (across, down) = ((cell.0, placement.cell.0), (cell.1, placement.cell.1));
    let signed = |length: u64| i64::try_from(length).unwrap_or(i64::MAX);
    let side = |length: u64| u32::try_from(length).unwrap_or(u32::MAX);
    let rows_above = u64::from(placement.skip) + u64::from(row);
    let (inset_x, inset_y) = placement.offset;
    ImageStrip {
        image: placement.image,
        left: signed(
            u64::from(placement.col) * u64::from(cell.0)
                + scaled(u32::from(inset_x), across.0, across.1),
        ),
        top: signed(rows_above * u64::from(cell.1))
            - signed(scaled(u32::from(inset_y), down.0, down.1)),
        size: (
            side(scaled(placement.size.0, across.0, across.1)),
            side(scaled(placement.size.1, down.0, down.1)),
        ),
        source: placement.source,
        columns: (placement.col, placement.col.saturating_add(placement.cols)),
        layer: match (placement.hold, placement.z) {
            (ImageHold::Cells, _) => ImageLayer::ImageCells,
            (_, z) if z < i32::MIN / 2 => ImageLayer::Backdrop,
            (_, z) if z < 0 => ImageLayer::UnderText,
            _ => ImageLayer::OverText,
        },
    }
}

#[cfg(test)]
mod tests;
