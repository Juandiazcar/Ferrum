//! The cell painter: paints a terminal grid into the target and reports what changed.
//!
//! Every row carries a content hash (cells, cluster text, the highlights, images,
//! cursor and selection on it). A row
//! is painted when its hash differs from the one of the frame whose pixels the buffer holds,
//! which is the buffer's age (`softbuffer`'s `Buffer::age`, ADR 0025): age 0 (contents undefined),
//! an age older than the history, or a new layout repaints everything, padding included, so the
//! first frame touches every pixel. When the text scrolled, the rows that stay are moved in the
//! buffer and only the new ones painted: a glyph never leaves its row, so the pixels of a row are
//! the same anywhere. The rows that differ from the frame on screen are returned as
//! rectangles for `present_with_damage` (`docs/02` §6). Painting allocates nothing once the
//! glyphs on screen are cached (`docs/03` §3 rule 8).

mod cell;
mod history;
mod image;
mod ligature;
mod overlay;
mod row;

use std::hash::{Hash, Hasher};

pub use cell::{Cell, CellText, CellWidth, Highlight, Row, Rows, Strokes};
pub use history::MAX_BUFFER_AGE;
pub use image::{Fade, ImageLayer, ImageStrip, Picture};
pub use overlay::{Cursor, CursorShape, Overlay, Selection, SelectionKind};
use rustc_hash::FxHasher;

use crate::color::Rgb;
use crate::font::CellMetrics;
use crate::glyph::Glyphs;
use crate::target::{Rect, Target};
use history::{History, Pixels};

/// Where the grid of one pane goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Grid {
    /// The pane: the grid plus its padding. Nothing is drawn outside.
    pub pane: Rect,
    /// Left edge of the first column.
    pub x: u32,
    /// Top edge of the first row.
    pub y: u32,
    /// Columns.
    pub cols: u16,
    /// Rows.
    pub rows: u16,
    /// Cell geometry.
    pub metrics: CellMetrics,
    /// Color of the padding and of cells past the end of a row.
    pub background: Rgb,
}

impl Grid {
    /// The pixels of cell (`col`, `row`); saturated at the end of the coordinate space, where
    /// nothing is drawn (it is outside every target).
    pub(crate) fn cell_rect(&self, col: u16, row: u16) -> Rect {
        let (width, height) = (self.metrics.width, self.metrics.height);
        let x = self.x.saturating_add(u32::from(col).saturating_mul(width));
        let y = self.y.saturating_add(u32::from(row).saturating_mul(height));
        Rect::new(x, y, width, height)
    }

    /// The pixels of row `row`.
    pub(crate) fn row_rect(&self, row: u16) -> Rect {
        let cell = self.cell_rect(0, row);
        Rect { width: u32::from(self.cols).saturating_mul(self.metrics.width), ..cell }
    }

    /// The pixels of every cell.
    fn area(&self) -> Rect {
        let height = u32::from(self.rows).saturating_mul(self.metrics.height);
        Rect { height, ..self.row_rect(0) }
    }
}

/// One frame of one pane.
#[derive(Debug)]
pub struct Frame<'a, R: Rows + ?Sized> {
    /// Geometry.
    pub grid: Grid,
    /// The rows of the viewport.
    pub rows: &'a R,
    /// Cursor and selection.
    pub overlay: Overlay,
    /// The target buffer's age: 0 when its contents are undefined, `n` when it holds the frame
    /// painted `n` frames ago.
    pub buffer_age: u8,
    /// Where something else is painted over the rows: the pixels of a row there are not moved with it.
    pub covered: Rect,
}

/// What a frame is painted with: when it changes, every pixel is repainted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layout {
    grid: Grid,
    target: (u32, u32),
    /// [`Glyphs::generation`]: new fonts or antialiasing draw other pixels for the same cells.
    glyphs: u64,
}

/// Paints panes; one per pane, called once for every frame presented.
#[derive(Debug, Default)]
pub struct Painter {
    history: History,
    layout: Option<Layout>,
    damage: Vec<Rect>,
    colors: Vec<(Rgb, Rgb)>,
    /// The highlights of the row being painted.
    highlights: Vec<Highlight>,
}

impl Painter {
    /// A painter that has painted nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Paints `frame` into `target` and returns the rectangles that changed.
    pub fn paint<R: Rows + ?Sized>(
        &mut self,
        glyphs: &mut Glyphs,
        target: &mut Target<'_>,
        frame: &Frame<'_, R>,
    ) -> &[Rect] {
        let grid = frame.grid;
        let clip = grid.pane.intersect(&grid.area()).intersect(&target.bounds());
        self.damage.clear();
        let full = self.prepare(target, frame, glyphs.generation());
        if full {
            fill_padding(target, &grid);
            self.damage.push(grid.pane.intersect(&target.bounds()));
        }
        self.hash_rows(frame);
        let age = (!full).then_some(frame.buffer_age);
        let shift = self.history.shift(age);
        let is_covered = |row| !grid.row_rect(row).intersect(&frame.covered).is_empty();
        let (colors, highlights) = (&mut self.colors, &mut self.highlights);
        let mut cx = row::Context { glyphs, target, grid: &grid, clip, colors, highlights };
        for index in 0..grid.rows {
            // A row is read before the one that moves into its place is written.
            let y = if shift < 0 { grid.rows - 1 - index } else { index };
            match self.history.pixels(age, usize::from(y), shift) {
                Pixels::Shown => continue,
                Pixels::Held => {}
                Pixels::At(from) if !is_covered(from) && move_row(&mut cx, from, y) => {}
                Pixels::At(_) | Pixels::Nowhere => {
                    cx.highlights.clear();
                    frame.rows.highlights(y, cx.highlights);
                    row::paint_row(&mut cx, y, frame.rows, &frame.overlay);
                }
            }
            if !full {
                push_damage(&mut self.damage, grid.row_rect(y).intersect(&clip));
            }
        }
        self.history.finish();
        &self.damage
    }

    /// Gives the history the hash of every row of `frame`.
    fn hash_rows<R: Rows + ?Sized>(&mut self, frame: &Frame<'_, R>) {
        for y in 0..frame.grid.rows {
            self.highlights.clear();
            frame.rows.highlights(y, &mut self.highlights);
            self.history.record(usize::from(y), row_hash(frame, y, &self.highlights));
        }
    }

    /// The frame just painted had no damage and was not presented: buffer ages do not count it.
    pub fn drop_last(&mut self) {
        self.history.drop_last();
    }

    /// Starts a frame: a new layout, or a buffer that holds no frame of this layout, means a full
    /// repaint.
    fn prepare<R: Rows + ?Sized>(
        &mut self,
        target: &Target<'_>,
        frame: &Frame<'_, R>,
        glyphs: u64,
    ) -> bool {
        self.history.begin();
        let layout = Layout { grid: frame.grid, target: (target.width(), target.height()), glyphs };
        if self.layout != Some(layout) {
            self.layout = Some(layout);
            self.history.reset(usize::from(frame.grid.rows));
        }
        self.history.frame(frame.buffer_age).is_none()
    }
}

/// The content hash of row `y`: what it shows and what is drawn over it.
fn row_hash<R: Rows + ?Sized>(frame: &Frame<'_, R>, y: u16, highlights: &[Highlight]) -> u64 {
    let (overlay, cols) = (&frame.overlay, frame.grid.cols);
    let mut hasher = FxHasher::default();
    if let Some(row) = frame.rows.row(y) {
        let cells = row.cells.get(..usize::from(cols)).unwrap_or(row.cells);
        Hash::hash_slice(cells, &mut hasher);
        row.clusters.hash(&mut hasher);
    }
    highlights.hash(&mut hasher);
    frame.rows.images(y, &mut |strip, picture| (strip, picture.fade).hash(&mut hasher));
    overlay.cursor.filter(|cursor| cursor.row == y).hash(&mut hasher);
    if let Some(selection) = overlay.selection
        && let Some(columns) = selection.columns(y, cols)
    {
        (columns, selection.bg, selection.fg).hash(&mut hasher);
    }
    hasher.finish()
}

/// Fills the pane outside the grid with the background.
fn fill_padding(target: &mut Target<'_>, grid: &Grid) {
    let pane = grid.pane.intersect(&target.bounds());
    let area = grid.area().intersect(&pane);
    let above = Rect { height: area.y.saturating_sub(pane.y), ..pane };
    let below =
        Rect::new(pane.x, area.bottom(), pane.width, pane.bottom().saturating_sub(area.bottom()));
    let left = Rect::new(pane.x, area.y, area.x.saturating_sub(pane.x), area.height);
    let right =
        Rect::new(area.right(), area.y, pane.right().saturating_sub(area.right()), area.height);
    for rect in [above, below, left, right] {
        target.fill(rect, grid.background);
    }
}

/// Moves the pixels of row `from` to row `to`; `false`, and nothing done, when one is cut off.
fn move_row(cx: &mut row::Context<'_, '_>, from: u16, to: u16) -> bool {
    let (source, place) = (cx.grid.row_rect(from), cx.grid.row_rect(to));
    if [source, place].iter().any(|rect| rect.intersect(&cx.clip) != *rect) {
        return false;
    }
    for (from, to) in (source.y..source.bottom()).zip(place.y..) {
        cx.target.copy_line(from, to..to.saturating_add(1), (source.x, source.width));
    }
    true
}

/// Adds a dirty row, merged with the previous one when they touch.
fn push_damage(damage: &mut Vec<Rect>, rect: Rect) {
    if rect.is_empty() {
        return;
    }
    if let Some(last) = damage.last_mut()
        && last.x == rect.x
        && last.width == rect.width
        && (last.bottom() == rect.y || rect.bottom() == last.y)
    {
        *last = last.union(&rect);
        return;
    }
    damage.push(rect);
}

#[cfg(test)]
mod tests;
