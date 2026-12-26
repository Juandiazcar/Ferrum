//! The images of a session as its pane shows them (`docs/01` FR-TERM-012, 013 and 009): the places
//! the daemon last sent and the pixels got so far, which are shown once they are all there. Only
//! images that are placed are held, and nothing is allocated before the first. The places and the
//! records of the images are part of the window's memory for images as their pixels are
//! (`docs/03` §2).

use ferrum_proto::{ImageHold, ImagePlacement};
use ferrum_render::{Fade, Highlight, ImageLayer, ImageStrip, Picture, Row, Rows};

/// Bytes of a pixel.
const PIXEL: usize = 4;

/// How many times the images of a row may cover it: the lowest ones past that are not drawn.
/// Blending one layer over the reference window (`docs/03` §1) takes about 3 ms, so a frame keeps
/// its 16 ms however many images a program piles up (NFR-PERF-04).
const LAYERS: u32 = 4;
/// Images of a row looked at for that, the top ones: as many as a session has places for them.
const MOST_ON_ROW: usize = 1_024;

/// Bytes of a place and of the record of an image.
pub(crate) const PLACE: usize = size_of::<ImagePlacement>();
pub(crate) const RECORD: usize = size_of::<Held>();
const _: () = assert!(PLACE <= 72 && RECORD <= 64, "PROGRESS.md says how large they are");

/// The images of one pane.
#[derive(Debug, Default)]
pub(crate) struct Images {
    /// The numbering of the lines of the placements: with another one they are not shown.
    numbering: u32,
    /// From the bottom up.
    placements: Vec<ImagePlacement>,
    /// By number, with space for every image of `placements`.
    held: Vec<Held>,
}

/// The pixels of an image, as far as they came.
#[derive(Debug)]
struct Held {
    image: u32,
    size: (u32, u32),
    original: (u32, u32),
    pixels: Vec<u8>,
    /// All of its pixels came, and none lets show what is below.
    is_opaque: bool,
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

/// The images of `placements`, by number.
fn images_of(placements: &[ImagePlacement]) -> Vec<u32> {
    let mut images: Vec<u32> = placements.iter().map(|placement| placement.image).collect();
    images.sort_unstable();
    images.dedup();
    images
}

impl Images {
    /// Replaces the placements; the pixels of images no longer placed are freed, and those of the
    /// lowest ones when the pane would take more than `room` bytes with them. Placements that do
    /// not fit even so are not shown, the lowest ones first.
    pub(crate) fn place(&mut self, numbering: u32, placements: &[ImagePlacement], room: usize) {
        (self.numbering, self.placements) = (numbering, Vec::new());
        let mut shown = placements;
        let mut images = images_of(shown);
        // Records that move to a list of the right size are there twice for a moment.
        let known = self.held.capacity();
        let moving = if known == images.len() { 0 } else { known * RECORD };
        let mut needed = shown.len() * PLACE + images.len() * RECORD + moving;
        if needed > room {
            self.held = Vec::new(); // the places alone fill the room
            let most = room / (PLACE + RECORD);
            shown = shown.get(shown.len().saturating_sub(most)..).unwrap_or_default();
            images = images_of(shown);
            needed = room;
        }
        self.held.retain(|held| images.binary_search(&held.image).is_ok());
        self.ask_again();
        let mut pixels = self.pixels();
        for placement in shown {
            if pixels.saturating_add(needed) <= room {
                break;
            }
            if let Ok(at) = self.held.binary_search_by_key(&placement.image, |held| held.image) {
                pixels = pixels.saturating_sub(self.held.remove(at).full());
            }
        }
        if self.held.capacity() != images.len() {
            let mut held = Vec::with_capacity(images.len());
            held.append(&mut self.held);
            self.held = held;
        }
        self.placements = shown.to_vec();
    }

    /// Asks for the images that were refused again: they may be there, or have room, now.
    pub(crate) fn ask_again(&mut self) {
        self.held.retain(|held| held.full() > 0);
    }

    /// Bytes it takes, the pixels to come included.
    pub(crate) fn bytes(&self) -> usize {
        self.pixels() + self.places()
    }

    fn pixels(&self) -> usize {
        self.held.iter().map(Held::full).sum()
    }

    /// Bytes of the places and records alone.
    pub(crate) fn places(&self) -> usize {
        self.placements.capacity() * PLACE + self.held.capacity() * RECORD
    }

    /// Keeps what fits in `room` bytes, as [`Self::place`] does.
    // shortcut: places that do not fit come back with the next change of the session's images,
    // attach again when a window may have more than 1 024 of them
    pub(crate) fn keep_within(&mut self, room: usize) {
        let placements = std::mem::take(&mut self.placements);
        self.place(self.numbering, &placements, room);
    }

    /// The image to ask for next, the one on top first, and how many of its bytes are there.
    pub(crate) fn wanted(&self) -> Option<(u32, u32)> {
        self.placements.iter().rev().find_map(|placement| {
            let held = self.held(placement.image);
            let got = held.map_or(0, |held| held.pixels.len());
            let is_missing = held.is_none_or(|held| got < held.full());
            is_missing.then_some((placement.image, u32::try_from(got).ok()?))
        })
    }

    /// Takes a piece. An image the daemon does not hold any more, or that would take more than
    /// `room` bytes, is not shown (nor asked for until [`ask_again`](Self::ask_again)).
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
            let at = self.held.partition_point(|held| held.image < image);
            // `place` made the space for it.
            self.held.insert(at, Held { image, size, original, pixels, is_opaque: false });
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
            held.is_opaque = held.pixels.as_chunks().0.iter().all(|&[_, _, _, alpha]| alpha == 255);
            Progress::Complete
        } else {
            Progress::Incomplete
        }
    }

    fn held(&self, image: u32) -> Option<&Held> {
        let at = self.held.binary_search_by_key(&image, |held| held.image).ok()?;
        self.held.get(at)
    }

    /// The part of `placement` on `line` and its pixels, once they are all there.
    fn on_line(
        &self,
        placement: &ImagePlacement,
        line: u64,
        cell: (u32, u32),
    ) -> Option<(ImageStrip, &Held)> {
        let row = u16::try_from(line.checked_sub(placement.line)?).ok()?;
        let held = self.held(placement.image)?;
        let is_complete = held.full() > 0 && held.pixels.len() == held.full();
        let is_shown = row < placement.rows && is_complete;
        is_shown.then(|| (strip(placement, row, cell), held))
    }
}

/// Which images of a row are drawn, chosen from the top down.
struct Layers {
    /// Columns that may still be covered.
    left: u32,
    /// Columns nothing shows through: of the widest opaque image so far.
    // shortcut: two images side by side hide only what one of them hides, join them if a program
    // ever piles images up under a mosaic.
    hidden: (u16, u16),
}

impl Layers {
    /// Whether `strip`, whose columns end at `cols` at the latest, is drawn.
    fn takes(&mut self, strip: &ImageStrip, held: &Held, cell: (u32, u32), cols: u16) -> bool {
        let (from, to) = (strip.columns.0, strip.columns.1.min(cols));
        let is_hidden = self.hidden.0 <= from && to <= self.hidden.1;
        if from >= to || is_hidden {
            return false;
        }
        self.left = self.left.saturating_sub(u32::from(to - from));
        // One on cells shows on some of them only.
        if held.is_opaque && strip.layer != ImageLayer::ImageCells {
            let (first, last) = filled(strip, cell);
            let (first, last) = (first.max(from), last.min(to));
            if last.saturating_sub(first) > self.hidden.1 - self.hidden.0 {
                self.hidden = (first, last);
            }
        }
        true
    }
}

/// The columns whose cells the picture of `strip` fills, the first one and the one after the last.
fn filled(strip: &ImageStrip, (width, height): (u32, u32)) -> (u16, u16) {
    let bottom = strip.top.saturating_add(i64::from(height));
    if strip.top < 0 || bottom > i64::from(strip.size.1) {
        return (0, 0);
    }
    let width = i64::from(width.max(1));
    let right = strip.left.saturating_add(i64::from(strip.size.0));
    let first = strip.left.saturating_add(width - 1).div_euclid(width);
    let col = |col: i64| u16::try_from(col.max(0)).unwrap_or(u16::MAX);
    (col(first), col(right.div_euclid(width)))
}

/// Rows with the images on them.
pub(crate) struct ImageRows<'a, R: ?Sized> {
    pub(crate) inner: &'a R,
    pub(crate) images: &'a Images,
    /// The numbering and the line of row 0.
    pub(crate) first: Option<(u32, u64)>,
    /// Width and height of a cell.
    pub(crate) cell: (u32, u32),
    /// Columns of the view.
    pub(crate) cols: u16,
    /// How pale they are.
    pub(crate) fade: Option<Fade>,
}

impl<R: Rows + ?Sized> Rows for ImageRows<'_, R> {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        self.inner.row(y)
    }

    fn highlights(&self, y: u16, out: &mut Vec<Highlight>) {
        self.inner.highlights(y, out);
    }

    /// Chooses from the top down, so that what is drawn is what is seen, and draws from the bottom
    /// up.
    fn images(&self, y: u16, draw: &mut dyn FnMut(&ImageStrip, Picture<'_>)) {
        let Self { images, cell, cols, .. } = *self;
        let is_known = |(numbering, _): &(u32, u64)| *numbering == images.numbering;
        let Some((_, first)) = self.first.filter(is_known) else { return };
        let line = first.saturating_add(u64::from(y));
        let on_line = |at: usize| images.on_line(images.placements.get(at)?, line, cell);
        let mut layers = Layers { left: LAYERS * u32::from(cols), hidden: (0, 0) };
        let mut chosen = [false; MOST_ON_ROW];
        let top = images.placements.len();
        for (depth, chosen) in chosen.iter_mut().enumerate().take(top) {
            if layers.left == 0 {
                break;
            }
            let strip = on_line(top - 1 - depth);
            *chosen = strip.is_some_and(|(strip, held)| layers.takes(&strip, held, cell, cols));
        }
        let chosen = chosen.iter().take(top).enumerate().rev().filter(|(_, chosen)| **chosen);
        for (strip, held) in chosen.filter_map(|(depth, _)| on_line(top - 1 - depth)) {
            let Held { size, original, ref pixels, .. } = *held;
            draw(&strip, Picture { pixels, size, original, fade: self.fade });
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
    let cols_before = i64::from(placement.col) - i64::from(placement.skip.0);
    let rows_above = u64::from(placement.skip.1) + u64::from(row);
    let (inset_x, inset_y) = placement.offset;
    ImageStrip {
        image: placement.image,
        left: cols_before.saturating_mul(i64::from(cell.0))
            + signed(scaled(u32::from(inset_x), across.0, across.1)),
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
