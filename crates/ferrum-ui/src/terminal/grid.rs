//! A block of decoded rows: one grid of [`Cell`]s plus one string per row for its grapheme
//! clusters. Writing a row decodes into the existing buffers, so a frame allocates nothing once
//! the grid exists (unless a row's clusters outgrow its string).

use ferrum_proto::{CellWidth as ProtoWidth, ProtoError, RowCells};
use ferrum_render::{Cell, CellText, CellWidth, Row};

use super::colors::Resolver;

/// Decoded rows of a fixed size.
#[derive(Debug, Default)]
pub(crate) struct RowGrid {
    cols: u16,
    rows: u16,
    cells: Vec<Cell>,
    clusters: Vec<String>,
}

impl RowGrid {
    /// Resizes to `cols`×`rows`, every row blank.
    pub(crate) fn reset(&mut self, cols: u16, rows: u16, resolver: &Resolver) {
        (self.cols, self.rows) = (cols, rows);
        self.cells.clear();
        self.cells.resize(usize::from(cols) * usize::from(rows), blank(resolver));
        self.clusters.resize_with(usize::from(rows), String::new);
        self.clusters.iter_mut().for_each(String::clear);
    }

    /// Moves the rows by `delta` (positive: toward row 0); rows brought in are blank.
    pub(crate) fn shift(&mut self, delta: i64, resolver: &Resolver) {
        let (rows, cols) = (usize::from(self.rows), usize::from(self.cols));
        if delta == 0 || rows == 0 {
            return;
        }
        let lines = usize::try_from(delta.unsigned_abs()).unwrap_or(usize::MAX).min(rows);
        let kept = (rows - lines) * cols;
        let blank = blank(resolver);
        if delta > 0 {
            self.cells.copy_within(lines * cols.., 0);
            self.clusters.rotate_left(lines);
            if let Some(cells) = self.cells.get_mut(kept..) {
                cells.fill(blank);
            }
            self.clusters.iter_mut().skip(rows - lines).for_each(String::clear);
        } else {
            self.cells.copy_within(..kept, lines * cols);
            self.clusters.rotate_right(lines);
            if let Some(cells) = self.cells.get_mut(..lines * cols) {
                cells.fill(blank);
            }
            self.clusters.iter_mut().take(lines).for_each(String::clear);
        }
    }

    /// Replaces row `y` (ignored outside the grid).
    pub(crate) fn write(
        &mut self,
        y: u16,
        cells: RowCells<'_>,
        resolver: &Resolver,
    ) -> Result<(), ProtoError> {
        if y >= self.rows {
            return Ok(());
        }
        let cols = usize::from(self.cols);
        let start = usize::from(y) * cols;
        let blank = blank(resolver);
        let (Some(row), Some(clusters)) =
            (self.cells.get_mut(start..start + cols), self.clusters.get_mut(usize::from(y)))
        else {
            return Ok(());
        };
        row.fill(blank);
        clusters.clear();
        for cell in cells {
            let cell = cell?;
            let look = resolver.look(&cell.style);
            let wide = cell.width == ProtoWidth::Double;
            let col = usize::from(cell.col);
            let text = cell_text(cell.text, clusters);
            if let Some(slot) = row.get_mut(col) {
                *slot = Cell {
                    text,
                    fg: look.fg,
                    bg: look.bg,
                    underline_color: look.underline_color,
                    style: look.style,
                    underline: look.underline,
                    strokes: look.strokes,
                    width: if wide { CellWidth::Wide } else { CellWidth::Single },
                };
            }
            if wide && let Some(spacer) = row.get_mut(col + 1) {
                *spacer = Cell { width: CellWidth::Spacer, bg: look.bg, ..blank };
            }
        }
        Ok(())
    }

    /// Blanks row `y` (ignored outside the grid).
    pub(crate) fn clear_row(&mut self, y: u16, resolver: &Resolver) {
        let cols = usize::from(self.cols);
        let start = usize::from(y) * cols;
        if let Some(row) = self.cells.get_mut(start..start + cols) {
            row.fill(blank(resolver));
        }
        if let Some(clusters) = self.clusters.get_mut(usize::from(y)) {
            clusters.clear();
        }
    }

    /// Heap bytes held (cells and cluster strings).
    pub(crate) fn heap_bytes(&self) -> usize {
        let clusters: usize = self.clusters.iter().map(String::capacity).sum();
        self.cells.capacity() * size_of::<Cell>()
            + self.clusters.capacity() * size_of::<String>()
            + clusters
    }

    /// Row `y`.
    pub(crate) fn row(&self, y: u16) -> Option<Row<'_>> {
        let cols = usize::from(self.cols);
        let start = usize::from(y).checked_mul(cols)?;
        let cells = self.cells.get(start..start.checked_add(cols)?)?;
        let clusters = self.clusters.get(usize::from(y))?;
        Some(Row { cells, clusters })
    }
}

/// The cell text of `text`: a single character, or a cluster appended to the row's string.
fn cell_text(text: &str, clusters: &mut String) -> CellText {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (None | Some(' '), None) => CellText::Empty,
        (Some(ch), None) => CellText::Char(ch),
        _ => {
            let start = u32::try_from(clusters.len()).unwrap_or(u32::MAX);
            let len = u32::try_from(text.len()).unwrap_or(0);
            clusters.push_str(text);
            CellText::Cluster { start, len }
        }
    }
}

pub(crate) fn blank(resolver: &Resolver) -> Cell {
    Cell::blank(resolver.foreground(), resolver.background())
}
