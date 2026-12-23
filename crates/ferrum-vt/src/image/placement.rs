//! Where an image is shown.

/// Pixels of a cell until a client says how large its cells are: the VT340's.
pub(crate) const DEFAULT_CELL: (u16, u16) = (10, 20);

/// How an image hangs in the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// On its line, whatever the text does (the kitty graphics protocol): it scrolls with the
    /// line, and only the program or a clear of the screen removes it.
    Line,
    /// On its cells (sixel and iTerm2): it shows only where cells still have
    /// [`Attrs::IMAGE`](crate::Attrs::IMAGE), so text written over it and every erase remove that
    /// part of it, as on a terminal that keeps pixels in its page memory.
    Cells,
}

/// One appearance of an image. Its pixels are placed for the cell size it was placed with, and
/// scale with the cells after that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placement {
    /// The image ([`Terminal::image_ids`](crate::Terminal)).
    pub image: u32,
    /// The number of the line its first visible row is on (`Terminal::screen_line`).
    pub line: u64,
    /// Its first column.
    pub col: u16,
    /// Columns it covers; those beyond the edge of the screen are not shown.
    pub cols: u16,
    /// Rows it covers and shows.
    pub rows: u16,
    /// Rows cut off its top.
    pub skip: u16,
    /// Pixels between the corner of its first cell and the picture.
    pub offset: (u16, u16),
    /// Size of the picture in pixels, for cells of `cell` pixels.
    pub size: (u32, u32),
    /// Width and height of a cell in pixels when it was placed.
    pub cell: (u16, u16),
    /// The part of the image it shows: x, y, width and height in the pixels the program sent.
    pub source: [u32; 4],
    /// The stacking order: below 0 it is under the text, below `i32::MIN / 2` also under cells
    /// with a background color.
    pub z: i32,
    /// How it hangs in the terminal.
    pub hold: Hold,
    /// The program's id for it, 0 for none.
    pub(crate) id: u32,
}

/// Rows `top..=bottom` of the screen moved by `by` rows (negative: up).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Scrolled {
    pub(crate) top: i64,
    pub(crate) bottom: i64,
    pub(crate) by: i64,
    /// Line numbers of the first row of the screen before and after.
    pub(crate) before: i64,
    pub(crate) after: i64,
    /// Rows that leave the top go to the history, so an image above the top is part of it.
    pub(crate) into_history: bool,
}

/// Whether a placement stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fate {
    Stays,
    Goes,
}

impl Placement {
    /// The line after its last row.
    pub(crate) fn end(&self) -> u64 {
        self.line.saturating_add(u64::from(self.rows))
    }

    /// Moves it with the rows it is on. An image scrolls only when all of it is in the region,
    /// and is cut at the margins (kitty graphics protocol, *Interaction with other terminal
    /// actions*). One that hangs on cells which moved apart is gone.
    pub(crate) fn scroll(&mut self, scrolled: &Scrolled) -> Fate {
        let Scrolled { top, bottom, by, before, after, into_history } = *scrolled;
        let row = i64::try_from(self.line).unwrap_or(i64::MAX).saturating_sub(before);
        let end = row.saturating_add(i64::from(self.rows));
        if end <= 0 {
            return Fate::Stays; // in the history, which does not move
        }
        if row > bottom || end <= top {
            return self.move_to(after + row);
        }
        if end > bottom + 1 || (row < top && !into_history) {
            return match self.hold {
                Hold::Line => self.move_to(after + row),
                Hold::Cells => Fate::Goes,
            };
        }
        let (row, end) = (row + by, end + by);
        if !into_history && self.cut_top(top - row) == Fate::Goes {
            return Fate::Goes;
        }
        self.rows = self.rows.saturating_sub(rows_of(end - (bottom + 1)));
        if self.rows == 0 {
            return Fate::Goes;
        }
        self.move_to(after + if into_history { row } else { row.max(top) })
    }

    /// Cuts `rows` off its top (none if negative) without moving the rest.
    pub(crate) fn cut_top(&mut self, rows: i64) -> Fate {
        let cut = rows_of(rows);
        self.line = self.line.saturating_add(u64::from(cut));
        self.skip = self.skip.saturating_add(cut);
        self.rows = self.rows.saturating_sub(cut);
        if self.rows == 0 { Fate::Goes } else { Fate::Stays }
    }

    fn move_to(&mut self, line: i64) -> Fate {
        match u64::try_from(line) {
            Ok(line) => {
                self.line = line;
                Fate::Stays
            }
            // Before the first line there ever was.
            Err(_) => Fate::Goes,
        }
    }

    /// Whether it covers column `col` of line `line`.
    pub(crate) fn covers(&self, line: u64, col: u64) -> bool {
        self.covers_line(line) && self.covers_col(col)
    }

    /// Whether it covers a part of line `line`.
    pub(crate) fn covers_line(&self, line: u64) -> bool {
        (self.line..self.end()).contains(&line)
    }

    /// Whether it covers a part of column `col`.
    pub(crate) fn covers_col(&self, col: u64) -> bool {
        (u64::from(self.col)..u64::from(self.col) + u64::from(self.cols)).contains(&col)
    }

    /// Whether `other` lies inside it.
    pub(crate) fn contains(&self, other: &Self) -> bool {
        let right = |placement: &Self| u32::from(placement.col) + u32::from(placement.cols);
        (self.line..=self.end()).contains(&other.line)
            && other.end() <= self.end()
            && self.col <= other.col
            && right(other) <= right(self)
    }
}

/// A number of rows, 0 for a negative one.
fn rows_of(rows: i64) -> u16 {
    u16::try_from(rows.max(0)).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placement(line: u64, rows: u16, hold: Hold) -> Placement {
        Placement {
            image: 1,
            line,
            col: 0,
            cols: 2,
            rows,
            skip: 0,
            offset: (0, 0),
            size: (20, 20),
            cell: DEFAULT_CELL,
            source: [0, 0, 20, 20],
            z: 0,
            hold,
            id: 0,
        }
    }

    /// Scrolls by `by` in rows 2..=5 of a screen whose first line is 100.
    fn scrolled(row: u64, rows: u16, by: i64, hold: Hold) -> Option<(u64, u16, u16)> {
        let mut placement = placement(100 + row, rows, hold);
        let region =
            Scrolled { top: 2, bottom: 5, by, before: 100, after: 100, into_history: false };
        let stays = placement.scroll(&region) == Fate::Stays;
        stays.then_some((placement.line - 100, placement.rows, placement.skip))
    }

    #[test]
    fn an_image_in_the_region_moves_and_is_cut_at_its_margins() {
        for hold in [Hold::Line, Hold::Cells] {
            assert_eq!(scrolled(3, 2, -1, hold), Some((2, 2, 0)));
            assert_eq!(scrolled(3, 2, -2, hold), Some((2, 1, 1)), "cut at the top margin");
            assert_eq!(scrolled(3, 2, -3, hold), None);
            assert_eq!(scrolled(3, 2, 2, hold), Some((5, 1, 0)), "cut at the bottom margin");
            assert_eq!(scrolled(3, 2, 3, hold), None);
            assert_eq!(scrolled(0, 2, -1, hold), Some((0, 2, 0)), "above the region");
            assert_eq!(scrolled(6, 2, -1, hold), Some((6, 2, 0)), "below the region");
        }
    }

    #[test]
    fn an_image_partly_in_the_region_stays_or_goes_with_its_cells() {
        assert_eq!(scrolled(1, 2, -1, Hold::Line), Some((1, 2, 0)));
        assert_eq!(scrolled(5, 2, -1, Hold::Line), Some((5, 2, 0)));
        assert_eq!(scrolled(1, 2, -1, Hold::Cells), None);
    }

    #[test]
    fn an_image_that_scrolls_into_the_history_keeps_its_line() {
        let region =
            Scrolled { top: 0, bottom: 5, by: -1, before: 100, after: 101, into_history: true };
        for line in [99, 100, 104] {
            let mut placement = placement(line, 2, Hold::Line);
            assert_eq!(placement.scroll(&region), Fate::Stays);
            assert_eq!((placement.line, placement.rows), (line, 2));
        }
        let mut below = placement(106, 1, Hold::Line);
        assert_eq!(below.scroll(&region), Fate::Stays);
        assert_eq!(below.line, 107, "the row under the region stays where it is on the screen");
    }
}
