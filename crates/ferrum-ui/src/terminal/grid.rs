//! A block of decoded rows: one grid of [`Cell`]s plus one string per row for its grapheme
//! clusters and the row's OSC 8 hyperlinks (`FR-TERM-016`: the runs of cells that share a URI,
//! each distinct URI stored once and capped, `row_uris`). Writing a row decodes into the existing
//! buffers, so a frame allocates nothing once the grid exists (unless a row's clusters outgrow its
//! string).

use ferrum_proto::{Attrs, CellWidth as ProtoWidth, ProtoError, RowCells};
use ferrum_render::{Cell, CellText, CellWidth, Row};

use super::colors::{Look, Resolver};
use super::row_uris::RowUris;

/// Decoded rows of a fixed size.
#[derive(Debug, Default)]
pub(crate) struct RowGrid {
    cols: u16,
    rows: u16,
    cells: Vec<Cell>,
    clusters: Vec<String>,
    /// The hyperlinks of each row that has had some (kept once made, so writing reuses them).
    links: Vec<Option<Box<RowLinks>>>,
    /// Whether each row is soft-wrapped into the next one.
    wrapped: Vec<bool>,
    /// The URIs of the row being written.
    known: RowUris,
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

    /// Columns `col..=last` link to `uri`, which `known` places in the row's string: they extend
    /// the last run when they continue it.
    fn add(&mut self, (col, last): (u16, u16), uri: &str, known: &mut RowUris) {
        let Some((from, to)) = known.place(uri) else { return };
        if to > self.uris.len() {
            self.uris.push_str(uri);
        }
        match self.runs.last_mut() {
            Some(run) if run.1.saturating_add(1) == col && (run.2, run.3) == (from, to) => {
                run.1 = last;
            }
            _ => self.runs.push((col, last, from, to)),
        }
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
        self.wrapped.clear();
        self.wrapped.resize(usize::from(rows), false);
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
            self.wrapped.rotate_left(lines);
            self.wrapped.iter_mut().skip(rows - lines).for_each(|wrapped| *wrapped = false);
            if let Some(cells) = self.cells.get_mut(kept..) {
                cells.fill(blank);
            }
            self.clusters.iter_mut().skip(rows - lines).for_each(String::clear);
            self.links.iter_mut().skip(rows - lines).flatten().for_each(|links| links.clear());
        } else {
            self.cells.copy_within(..kept, lines * cols);
            self.clusters.rotate_right(lines);
            self.links.rotate_right(lines);
            self.wrapped.rotate_right(lines);
            self.wrapped.iter_mut().take(lines).for_each(|wrapped| *wrapped = false);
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
        self.clear_row(y, resolver);
        self.known.clear();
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
        if let Some(wrapped) = self.wrapped.get_mut(y) {
            *wrapped = cells.is_wrapped();
        }
        for cell in cells {
            let cell = cell?;
            let wide = cell.width == ProtoWidth::Double;
            if let Some(uri) = cell.style.link {
                let last = cell.col.saturating_add(u16::from(wide));
                let links = links.get_or_insert_with(Box::default);
                links.add((cell.col, last), uri, &mut self.known);
            }
            let look = resolver.look(&cell.style);
            let has_image = cell.style.attrs.contains(Attrs::IMAGE);
            let text = cell_text(cell.text, clusters);
            let cell_of = Cell { has_image, ..decoded(text, &look, wide) };
            put(row, usize::from(cell.col), cell_of, blank);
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
        if let Some(wrapped) = self.wrapped.get_mut(usize::from(y)) {
            *wrapped = false;
        }
    }

    /// The OSC 8 hyperlink at column `col` of row `y`: its URI, first and last columns.
    pub(crate) fn link(&self, y: u16, col: u16) -> Option<(&str, u16, u16)> {
        let links = self.links.get(usize::from(y))?.as_deref()?;
        let &(first, last, from, to) =
            links.runs.iter().find(|run| (run.0..=run.1).contains(&col))?;
        Some((links.uris.get(from..to)?, first, last))
    }

    /// Whether row `y` is soft-wrapped into the next one.
    pub(crate) fn is_wrapped(&self, y: u16) -> bool {
        self.wrapped.get(usize::from(y)).copied().unwrap_or_default()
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
            + self.wrapped.capacity()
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
        has_image: false,
    }
}

/// Writes `cell` at column `col` of `row`, and the spacer after it when it is wide.
fn put(row: &mut [Cell], col: usize, cell: Cell, blank: Cell) {
    let wide = cell.width == CellWidth::Wide;
    let Cell { bg, has_image, .. } = cell;
    if let Some(slot) = row.get_mut(col) {
        *slot = cell;
    }
    if wide && let Some(spacer) = row.get_mut(col + 1) {
        *spacer = Cell { width: CellWidth::Spacer, bg, has_image, ..blank };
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

#[cfg(test)]
mod tests {
    use ferrum_proto::{CellRef, RowBlock, Style};

    use super::*;
    use crate::terminal::colors::BoldIsBright;

    fn grid_of(uris: &[String], cols: u16) -> RowGrid {
        let theme = crate::Theme::ferrum_dark().unwrap();
        let resolver = Resolver::new(theme.terminal, BoldIsBright::Off);
        let mut grid = RowGrid::default();
        grid.reset(cols, 1, &resolver);
        let mut block = RowBlock::new();
        let cells = (0..usize::from(cols)).map(|col| CellRef {
            text: "x",
            width: ProtoWidth::Single,
            style: Style { link: Some(&uris[col % uris.len()]), ..Style::default() },
        });
        block.push_row(0, cols, cells).unwrap();
        for row in block.rows() {
            let (y, cells) = row.unwrap();
            grid.write(y, cells, &resolver).unwrap();
        }
        grid
    }

    /// An image that lets the text under it show (sixel, `P2=1`) is on cells with text.
    #[test]
    fn cells_with_text_say_that_an_image_is_on_them() {
        let resolver =
            Resolver::new(crate::Theme::ferrum_dark().unwrap().terminal, BoldIsBright::Off);
        let mut grid = RowGrid::default();
        grid.reset(4, 1, &resolver);
        let marked = Style { attrs: Attrs::IMAGE, ..Style::default() };
        let cell = |text, width, style| CellRef { text, width, style };
        let cells = [
            cell("a", ProtoWidth::Single, marked),
            cell("漢", ProtoWidth::Double, marked),
            cell("b", ProtoWidth::Single, Style::default()),
        ];
        let mut block = RowBlock::new();
        block.push_row(0, 4, cells).unwrap();
        for row in block.rows() {
            grid.write(0, row.unwrap().1, &resolver).unwrap();
        }
        let cells = grid.row(0).unwrap().cells;
        assert_eq!([0, 1, 2, 3].map(|col| cells[col].has_image), [true, true, true, false]);
        assert_eq!(cells[0].text, CellText::Char('a'));
    }

    /// Finding 13: a row costs each distinct URI once, and at most the cap of them.
    #[test]
    fn alternating_links_are_stored_once_and_capped() {
        let long = |c: char| format!("https://x.test/{}", c.to_string().repeat(4_000));
        let grid = grid_of(&[long('a'), long('b')], 200);
        assert_eq!(grid.link(0, 0), Some((long('a').as_str(), 0, 0)));
        assert_eq!(grid.link(0, 199), Some((long('b').as_str(), 199, 199)));
        let bytes = |grid: &RowGrid| grid.links[0].as_ref().unwrap().uris.len();
        assert!(bytes(&grid) < 10_000, "each once: {}", bytes(&grid));
        let many: Vec<String> = (0..200).map(|i| format!("{i}{}", long('c'))).collect();
        let grid = grid_of(&many, 200);
        assert!(bytes(&grid) <= 16 * 1_024, "capped: {}", bytes(&grid));
        assert!(grid.link(0, 0).is_some());
        assert_eq!(grid.link(0, 199), None, "past the cap: plain text");
    }
}
