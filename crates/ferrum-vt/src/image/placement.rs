//! Where an image is shown.

use std::ops::Range;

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
    /// The image: the number [`Terminal::image_decoded`](crate::Terminal::image_decoded) gave it.
    pub image: u32,
    /// The number of the line its first visible row is on (`Terminal::screen_line`).
    pub line: u64,
    /// Its first column.
    pub col: u16,
    /// Columns it covers; those beyond the edge of the screen are not shown.
    pub cols: u16,
    /// Rows it covers and shows.
    pub rows: u16,
    /// Columns cut off its left and rows cut off its top.
    pub skip: (u16, u16),
    /// Pixels between the corner of its first cell, before it was cut, and the picture.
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
    /// Its age: a newer one has a higher number.
    pub(crate) serial: u64,
}

const _: () = assert!(size_of::<Placement>() == 72, "`MAX_PLACEMENTS` says how large it is");

/// Cells of lines `lines` and columns `cols`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Area {
    pub(crate) lines: Range<u64>,
    pub(crate) cols: Range<u16>,
}

impl Area {
    pub(crate) fn is_empty(&self) -> bool {
        self.lines.is_empty() || self.cols.is_empty()
    }

    /// The cells of both.
    pub(crate) fn overlap(&self, other: &Self) -> Self {
        let lines = self.lines.start.max(other.lines.start)..self.lines.end.min(other.lines.end);
        let cols = self.cols.start.max(other.cols.start)..self.cols.end.min(other.cols.end);
        Self { lines, cols }
    }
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

impl Scrolled {
    /// Adds rows that scrolled after these, when it was the same rows the same way; false when they
    /// have to be moved by on their own.
    pub(crate) fn extend(&mut self, next: &Self) -> bool {
        let is_same = (self.top, self.bottom, self.into_history)
            == (next.top, next.bottom, next.into_history)
            && self.by.signum() == next.by.signum()
            && self.after == next.before;
        if is_same {
            self.by = self.by.saturating_add(next.by);
            self.after = next.after;
        }
        is_same
    }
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
        self.skip.1 = self.skip.1.saturating_add(cut);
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

    /// Whether it hangs on cells, some of them in `area`.
    pub(crate) fn is_on_cells(&self, area: &Area) -> bool {
        self.hold == Hold::Cells && !self.area().overlap(area).is_empty()
    }

    /// The cells it covers.
    pub(crate) fn area(&self) -> Area {
        Area { lines: self.line..self.end(), cols: self.col..self.col.saturating_add(self.cols) }
    }

    /// The part of it in `area`, if any.
    fn part(&self, area: &Area) -> Option<Self> {
        let Area { lines, cols } = self.area().overlap(area);
        let count = |from: u64, to: u64| u16::try_from(to.checked_sub(from)?).ok();
        let mut part = self.clone();
        part.line = lines.start;
        part.rows = count(lines.start, lines.end).filter(|&rows| rows > 0)?;
        part.col = cols.start;
        part.cols = cols.end.checked_sub(cols.start).filter(|&cols| cols > 0)?;
        part.skip.0 = part.skip.0.saturating_add(cols.start - self.col);
        part.skip.1 = part.skip.1.saturating_add(count(self.line, lines.start)?);
        Some(part)
    }

    /// Hands what is left of it without the cells of `holes` to `each`, in rows from the top. The
    /// holes are in order: those on the same lines are side by side, the others below them.
    pub(crate) fn outside(&self, holes: &[Area], each: &mut dyn FnMut(Self)) {
        let all = self.area();
        let mut beside = |lines: Range<u64>, cols: Range<u16>| {
            if let Some(part) = self.part(&Area { lines, cols }) {
                each(part);
            }
        };
        // The lines being cut and the first column of them that no hole was looked at for.
        let (mut lines, mut col) = (all.lines.start..all.lines.start, all.cols.end);
        for hole in holes.iter().map(|hole| hole.overlap(&all)).filter(|hole| !hole.is_empty()) {
            if hole.lines != lines {
                beside(lines.clone(), col..all.cols.end);
                beside(lines.end..hole.lines.start, all.cols.clone());
                (lines, col) = (hole.lines.clone(), all.cols.start);
            }
            beside(lines.clone(), col..hole.cols.start);
            col = hole.cols.end;
        }
        beside(lines.clone(), col..all.cols.end);
        beside(lines.end..all.lines.end, all.cols);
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
            skip: (0, 0),
            offset: (0, 0),
            size: (20, 20),
            cell: DEFAULT_CELL,
            source: [0, 0, 20, 20],
            z: 0,
            hold,
            id: 0,
            serial: 0,
        }
    }

    /// Scrolls by `by` in rows 2..=5 of a screen whose first line is 100.
    fn scrolled(row: u64, rows: u16, by: i64, hold: Hold) -> Option<(u64, u16, u16)> {
        let mut placement = placement(100 + row, rows, hold);
        let region =
            Scrolled { top: 2, bottom: 5, by, before: 100, after: 100, into_history: false };
        let stays = placement.scroll(&region) == Fate::Stays;
        stays.then_some((placement.line - 100, placement.rows, placement.skip.1))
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
    fn a_cut_leaves_every_cell_outside_of_the_holes_once() {
        let mut placement = placement(10, 6, Hold::Cells);
        (placement.col, placement.cols) = (3, 7);
        let hole = |lines, cols| Area { lines, cols };
        // Before it, across its left edge, two on one line, across its right edge, below it.
        let holes = [
            hole(8..9, 0..20),
            hole(9..11, 0..4),
            hole(12..13, 4..5),
            hole(12..13, 6..9),
            hole(14..15, 9..12),
            hole(17..18, 0..20),
        ];
        let mut parts = Vec::new();
        placement.outside(&holes, &mut |part| parts.push(part));
        for (line, col) in (8..18).flat_map(|line| (0..12).map(move |col| (line, col))) {
            let has = |area: &Area| area.lines.contains(&line) && area.cols.contains(&col);
            let expected = has(&placement.area()) && !holes.iter().any(has);
            let found = parts.iter().filter(|part| has(&part.area())).count();
            assert_eq!(found, usize::from(expected), "line {line}, column {col}");
        }
        for part in &parts {
            let cut = (part.col - 3, u16::try_from(part.line - 10).unwrap());
            assert_eq!(part.skip, cut, "each shows its own part of the picture");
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
