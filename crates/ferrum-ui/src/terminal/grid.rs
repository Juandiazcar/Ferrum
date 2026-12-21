//! A block of decoded rows: one grid of [`Cell`]s plus one string per row for its grapheme
//! clusters and the row's OSC 8 hyperlinks (`FR-TERM-016`: the runs of cells that share a URI). Writing a row decodes into the existing buffers, so a frame allocates nothing once
//! the grid exists (unless a row's clusters outgrow its string).

use ferrum_proto::{CellWidth as ProtoWidth, ProtoError, RowCells};
use ferrum_render::{Cell, CellText, CellWidth, Row};

use super::colors::{Look, Resolver};

/// Decoded rows of a fixed size.
#[derive(Debug, Default)]
pub(crate) struct RowGrid {
    cols: u16,
    rows: u16,
    cells: Vec<Cell>,
    clusters: Vec<String>,
    /// The hyperlinks of each row that has had some (kept once made, so writing reuses them).
    links: Vec<Option<Box<RowLinks>>>,
}

/// The hyperlinks of one row: runs of columns (first, last) and the byte range of their URI.
#[derive(Debug, Default)]
struct RowLinks {
    runs: Vec<(u16, u16, usize, usize)>,
    uris: String,
}

impl RowLinks {
    fn clear(&mut self) {
        self.runs.clear();
        self.uris.clear();
    }

    /// Column `col` links to `uri`: it extends the last run when it continues it.
    fn add(&mut self, col: u16, last: u16, uri: &str) {
        if let Some(run) = self.runs.last_mut()
            && run.1.saturating_add(1) == col
            && self.uris.get(run.2..run.3) == Some(uri)
        {
            run.1 = last;
            return;
        }
        let start = self.uris.len();
        self.uris.push_str(uri);
        self.runs.push((col, last, start, self.uris.len()));
    }
}

impl RowGrid {
    /// Resizes to `cols`×`rows`, every row blank.
    pub(crate) fn reset(&mut self, cols: u16, rows: u16, resolver: &Resolver) {
        (self.cols, self.rows) = (cols, rows);
        self.cells.clear();
        self.cells.resize(usize::from(cols) * usize::from(rows), blank(resolver));
        self.clusters.resize_with(usize::from(rows), String::new);
        self.clusters.iter_mut().for_each(String::clear);
        self.links.resize_with(usize::from(rows), || None);
        self.links.iter_mut().flatten().for_each(|links| links.clear());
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
            self.links.rotate_left(lines);
            if let Some(cells) = self.cells.get_mut(kept..) {
                cells.fill(blank);
            }
            self.clusters.iter_mut().skip(rows - lines).for_each(String::clear);
            self.links.iter_mut().skip(rows - lines).flatten().for_each(|links| links.clear());
        } else {
            self.cells.copy_within(..kept, lines * cols);
            self.clusters.rotate_right(lines);
            self.links.rotate_right(lines);
            if let Some(cells) = self.cells.get_mut(..lines * cols) {
                cells.fill(blank);
            }
            self.clusters.iter_mut().take(lines).for_each(String::clear);
            self.links.iter_mut().take(lines).flatten().for_each(|links| links.clear());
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
        let (cols, blank) = (usize::from(self.cols), blank(resolver));
        let start = usize::from(y) * cols;
        let y = usize::from(y);
        let (Some(row), Some(clusters), Some(links)) = (
            self.cells.get_mut(start..start + cols),
            self.clusters.get_mut(y),
            self.links.get_mut(y),
        ) else {
            return Ok(());
        };
        row.fill(blank);
        clusters.clear();
        if let Some(links) = links {
            links.clear();
        }
        for cell in cells {
            let cell = cell?;
            let wide = cell.width == ProtoWidth::Double;
            if let Some(uri) = cell.style.link {
                let last = cell.col.saturating_add(u16::from(wide));
                links.get_or_insert_with(Box::default).add(cell.col, last, uri);
            }
            let look = resolver.look(&cell.style);
            let text = cell_text(cell.text, clusters);
            put(row, usize::from(cell.col), decoded(text, &look, wide), blank);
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
        if let Some(Some(links)) = self.links.get_mut(usize::from(y)) {
            links.clear();
        }
    }

    /// The OSC 8 hyperlink at column `col` of row `y`: its URI, first and last columns.
    pub(crate) fn link(&self, y: u16, col: u16) -> Option<(&str, u16, u16)> {
        let links = self.links.get(usize::from(y))?.as_deref()?;
        let &(first, last, from, to) =
            links.runs.iter().find(|run| (run.0..=run.1).contains(&col))?;
        Some((links.uris.get(from..to)?, first, last))
    }

    /// Heap bytes held (cells and cluster strings).
    pub(crate) fn heap_bytes(&self) -> usize {
        let clusters: usize = self.clusters.iter().map(String::capacity).sum();
        let links: usize = self
            .links
            .iter()
            .flatten()
            .map(|l| {
                let runs = l.runs.capacity() * size_of::<(u16, u16, usize, usize)>();
                size_of::<RowLinks>() + l.uris.capacity() + runs
            })
            .sum();
        self.cells.capacity() * size_of::<Cell>()
            + self.clusters.capacity() * size_of::<String>()
            + self.links.capacity() * size_of::<Option<Box<RowLinks>>>()
            + clusters
            + links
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

/// A decoded cell with `look` (a wide one takes two columns).
fn decoded(text: CellText, look: &Look, wide: bool) -> Cell {
    Cell {
        text,
        fg: look.fg,
        bg: look.bg,
        underline_color: look.underline_color,
        style: look.style,
        underline: look.underline,
        strokes: look.strokes,
        width: if wide { CellWidth::Wide } else { CellWidth::Single },
    }
}

/// Writes `cell` at column `col` of `row`, and the spacer after it when it is wide.
fn put(row: &mut [Cell], col: usize, cell: Cell, blank: Cell) {
    let wide = cell.width == CellWidth::Wide;
    let bg = cell.bg;
    if let Some(slot) = row.get_mut(col) {
        *slot = cell;
    }
    if wide && let Some(spacer) = row.get_mut(col + 1) {
        *spacer = Cell { width: CellWidth::Spacer, bg, ..blank };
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
