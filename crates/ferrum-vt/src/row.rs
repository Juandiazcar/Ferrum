//! One grid row: its cells and its line flags (`docs/02` §3.1).

use ferrum_scrollback::LineFlags;

use crate::cell::Cell;

/// What a grid keeps for a row beside its cells: the flags reflow and shell integration need, and
/// what is known of the cells.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Line {
    /// Which row of the grid's cells it has.
    pub(crate) slot: usize,
    flags: LineFlags,
    /// INVARIANT: every cell from `used` on is a default blank, so blanking or scanning the row
    /// only has to look at the first `used` cells. Any access that may write a cell raises it.
    used: usize,
    /// The style words every cell of `..used` has when they are all plain ASCII cells in one
    /// style (a row of printed text), `None` once anything else was written. It lets the
    /// scrollback encoder skip the per-cell checks of such a row.
    ascii_style: Option<StyleWords>,
}

/// The `(fg, bg, attrs)` words of a cell style.
pub(crate) type StyleWords = (u32, u32, u16);

/// The style words of a default blank.
pub(crate) const DEFAULT_WORDS: StyleWords = (0, 0, 0);

impl Line {
    /// The line of a row of default blanks.
    pub(crate) fn blank(slot: usize) -> Self {
        Self { slot, flags: LineFlags::NONE, used: 0, ascii_style: Some(DEFAULT_WORDS) }
    }

    /// Any cell before `end` may have been written.
    fn wrote_to(&mut self, end: usize) {
        self.used = self.used.max(end);
        self.ascii_style = None;
    }
}

/// A row of a grid.
#[derive(Debug, Clone, Copy)]
pub struct Row<'a> {
    cells: &'a [Cell],
    line: &'a Line,
}

impl PartialEq for Row<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.line.flags == other.line.flags && self.cells == other.cells
    }
}

impl Eq for Row<'_> {}

impl<'a> Row<'a> {
    pub(crate) fn new(cells: &'a [Cell], line: &'a Line) -> Self {
        Self { cells, line }
    }

    /// The cells.
    pub fn cells(self) -> &'a [Cell] {
        self.cells
    }

    /// The cell at `col`.
    pub fn get(self, col: usize) -> Option<&'a Cell> {
        self.cells.get(col)
    }

    /// Width in cells.
    pub fn len(self) -> usize {
        self.cells.len()
    }

    /// True for a row of no cells.
    pub fn is_empty(self) -> bool {
        self.cells.is_empty()
    }

    /// The line flags.
    pub fn flags(self) -> LineFlags {
        self.line.flags
    }

    /// True when the row continues on the next one (soft wrap).
    pub fn is_wrapped(self) -> bool {
        self.line.flags.contains(LineFlags::WRAPPED)
    }

    /// The style words shared by every cell of the written part of the row when they are all
    /// plain ASCII cells, with the length of that part.
    pub(crate) fn ascii_style(self) -> Option<(StyleWords, usize)> {
        self.line.ascii_style.map(|style| (style, self.line.used))
    }

    /// Number of cells up to and including the last one that is not a default blank.
    pub fn used_len(self) -> usize {
        let written = self.cells.get(..self.line.used).unwrap_or_default();
        written.iter().rposition(|cell| !cell.is_default_blank()).map_or(0, |last| last + 1)
    }
}

/// A row of a grid, mutable.
#[derive(Debug)]
pub struct RowMut<'a> {
    cells: &'a mut [Cell],
    line: &'a mut Line,
}

impl<'a> RowMut<'a> {
    pub(crate) fn new(cells: &'a mut [Cell], line: &'a mut Line) -> Self {
        Self { cells, line }
    }

    /// The row to read.
    pub fn as_row(&self) -> Row<'_> {
        Row { cells: self.cells, line: self.line }
    }

    /// The cells, mutable.
    pub fn cells_mut(&mut self) -> &mut [Cell] {
        self.line.used = self.cells.len();
        self.line.ascii_style = None;
        self.cells
    }

    /// The cell at `col`, for as long as the grid is borrowed.
    pub fn into_cell(self, col: usize) -> Option<&'a mut Cell> {
        self.line.wrote_to(col.saturating_add(1).min(self.cells.len()));
        self.cells.get_mut(col)
    }

    /// The cell at `col`, mutable.
    pub fn get_mut(&mut self, col: usize) -> Option<&mut Cell> {
        self.line.wrote_to(col.saturating_add(1).min(self.cells.len()));
        self.cells.get_mut(col)
    }

    /// Replaces the line flags.
    pub fn set_flags(&mut self, flags: LineFlags) {
        self.line.flags = flags;
    }

    /// Sets one flag.
    pub fn insert_flag(&mut self, flag: LineFlags) {
        self.line.flags = self.line.flags.union(flag);
    }

    /// Clears one flag.
    pub fn remove_flag(&mut self, flag: LineFlags) {
        let bits = self.line.flags.bits() & !flag.bits();
        // INVARIANT: clearing bits of a valid flag set leaves a valid flag set.
        self.line.flags = LineFlags::from_bits(bits).unwrap_or(self.line.flags);
    }

    /// Fills `from..to` (clamped to the row) with `cell`.
    pub fn fill(&mut self, from: usize, to: usize, cell: Cell) {
        let to = to.min(self.cells.len());
        if let Some(span) = self.cells.get_mut(from..to) {
            span.fill(cell);
            self.line.ascii_style = None;
            if !cell.is_default_blank() {
                self.line.used = self.line.used.max(to);
            }
        }
    }

    /// Blanks the whole row and clears its flags.
    pub fn clear(&mut self, blank: Cell) {
        self.line.flags = LineFlags::NONE;
        if blank.is_default_blank() {
            // perf: only the cells that were written are blanked (bench vt_parse/ascii_8mib).
            if let Some(written) = self.cells.get_mut(..self.line.used) {
                written.fill(blank);
            }
            self.line.used = 0;
            self.line.ascii_style = Some(DEFAULT_WORDS);
        } else {
            self.cells.fill(blank);
            self.line.used = self.cells.len();
            self.line.ascii_style = None;
        }
    }

    /// Writes printable ASCII `bytes` from column `x` in the style `words` (`fg`, `bg`, `attrs`).
    /// The caller has checked that the text fits in the row.
    pub(crate) fn write_ascii(&mut self, x: usize, bytes: &[u8], words: StyleWords) {
        let end = x + bytes.len();
        let Some(span) = self.cells.get_mut(x..end) else { return };
        // Uniform stays so when the text joins the cells before it in the same style; blanks
        // left in a gap have the default style.
        let joins = match self.line.ascii_style {
            Some(_) if self.line.used == 0 => x == 0 || words == DEFAULT_WORDS,
            Some(style) => style == words && (x <= self.line.used || words == DEFAULT_WORDS),
            None => false,
        };
        self.line.ascii_style = joins.then_some(words);
        for (cell, &byte) in span.iter_mut().zip(bytes) {
            *cell = Cell::styled(char::from(byte), words.0, words.1, words.2);
        }
        self.line.used = self.line.used.max(end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_clamps_and_clear_resets_flags() {
        let (mut cells, mut line) = (vec![Cell::default(); 4], Line::blank(0));
        let mut row = RowMut::new(&mut cells, &mut line);
        let mut x = Cell::default();
        x.set_scalar('x');
        row.fill(2, 99, x);
        assert_eq!(row.as_row().used_len(), 4);
        row.insert_flag(LineFlags::WRAPPED);
        assert!(row.as_row().is_wrapped());
        row.clear(Cell::default());
        assert_eq!((row.as_row().used_len(), row.as_row().is_wrapped()), (0, false));
    }

    #[test]
    fn every_write_path_is_seen_by_clear_and_used_len() {
        let mut x = Cell::default();
        x.set_scalar('x');
        let writes: [fn(&mut RowMut<'_>, Cell); 4] = [
            |row, _| row.write_ascii(5, b"ab", (0, 0, 0)),
            |row, x| row.get_mut(6).into_iter().for_each(|cell| *cell = x),
            |row, x| row.fill(2, 4, x),
            |row, x| row.cells_mut().iter_mut().last().into_iter().for_each(|cell| *cell = x),
        ];
        for write in writes {
            let (mut cells, mut line) = (vec![Cell::default(); 8], Line::blank(0));
            let mut row = RowMut::new(&mut cells, &mut line);
            write(&mut row, x);
            assert!(row.as_row().used_len() > 0);
            row.clear(Cell::default());
            assert!(row.as_row().cells().iter().all(Cell::is_default_blank));
            assert_eq!(row.as_row().used_len(), 0);
        }
    }

    /// Else the history gives the whole row the style of its text.
    #[test]
    fn a_fill_ends_the_one_style_of_a_printed_row() {
        for filler in [Cell::default(), Cell::styled('x', 1, 0, 0)] {
            let (mut cells, mut line) = (vec![Cell::default(); 4], Line::blank(0));
            let mut row = RowMut::new(&mut cells, &mut line);
            row.write_ascii(0, b"abcd", (7, 0, 0));
            assert_eq!(row.as_row().ascii_style(), Some(((7, 0, 0), 4)));
            row.fill(1, 2, filler);
            assert_eq!(row.as_row().ascii_style(), None);
        }
    }

    #[test]
    fn flags_are_set_and_cleared_independently() {
        let (mut cells, mut line) = (vec![Cell::default(); 1], Line::blank(0));
        let mut row = RowMut::new(&mut cells, &mut line);
        row.insert_flag(LineFlags::WRAPPED);
        row.insert_flag(LineFlags::PROMPT_MARK);
        row.remove_flag(LineFlags::WRAPPED);
        assert_eq!(row.as_row().flags(), LineFlags::PROMPT_MARK);
    }
}
