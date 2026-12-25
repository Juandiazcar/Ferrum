//! Placing an image at the cursor.

use super::{line_number, signed};
use crate::cell::Attrs;
use crate::core::Core;
use crate::events::EventSink;
use crate::image::{Area, Ground, Hold, Page, Picture, Placement};
use crate::limits::MAX_HOLES;

/// Where the cursor goes, and so whether the screen scrolls to make room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Motion {
    /// To the row and column of the image's last pixel, right of it.
    After,
    /// Nowhere: the image is cut at the bottom of the screen.
    Stay,
    /// To the row of this pixel of the image, in the column it started at.
    ToRow(u32),
}

/// What of an image is shown, and how.
#[derive(Debug, Clone, Copy)]
pub(super) struct Spot {
    /// The cell of its corner; `None`: the cursor's.
    pub(super) at: Option<(usize, usize)>,
    pub(super) offset: (u16, u16),
    /// Its size in screen pixels.
    pub(super) size: (u32, u32),
    /// The columns and rows it takes, when the program says so.
    pub(super) area: Option<(u16, u16)>,
    pub(super) source: [u32; 4],
    pub(super) z: i32,
    pub(super) hold: Hold,
    /// The program's id for the placement.
    pub(super) id: u32,
    pub(super) ground: Ground,
    pub(super) motion: Motion,
}

impl Spot {
    /// All of an image of `original` pixels, `size` on the screen, on the cells from the cursor.
    pub(super) fn on_cells(original: (u32, u32), size: (u32, u32)) -> Self {
        Self {
            at: None,
            offset: (0, 0),
            size,
            area: None,
            source: [0, 0, original.0, original.1],
            z: 0,
            hold: Hold::Cells,
            id: 0,
            ground: Ground::Background,
            motion: Motion::After,
        }
    }
}

/// Cells of `cell` pixels that `pixels` cover: at least one.
fn cells(offset: u16, pixels: u32, cell: u16) -> u16 {
    let pixels = u32::from(offset).saturating_add(pixels);
    u16::try_from(pixels.div_ceil(u32::from(cell.max(1)))).unwrap_or(u16::MAX).max(1)
}

/// The rows an image got.
struct Covered {
    /// Screen row of its first row; negative when it scrolled off the top.
    top: i64,
    rows: u16,
}

impl<S: EventSink> Core<S> {
    /// Sixel data (VT340 manual, *Sixel scrolling*): with scrolling, the image starts at the
    /// cursor, the screen scrolls when it reaches the bottom margin, and the cursor ends on the row
    /// of the last band; without it (DECSDM), it starts at the top left corner, is cut at the
    /// bottom of the screen, and the cursor stays.
    pub(super) fn show_sixel(
        &mut self,
        ground: Ground,
        picture: Picture,
    ) -> Option<(u32, Picture)> {
        let key = self.add_image(&picture, (0, 0)).ok()?;
        let is_fixed = self.modes.contains(crate::modes::Mode::SIXEL_DISPLAY);
        let (at, motion) = if is_fixed {
            (Some((0, 0)), Motion::Stay)
        } else {
            (None, Motion::ToRow(picture.end_y))
        };
        let spot = Spot::on_cells(picture.original, picture.shown);
        self.show(key, &Spot { at, ground, motion, ..spot });
        Some((key, picture))
    }

    /// Places image `key` and moves the cursor.
    pub(super) fn show(&mut self, key: u32, spot: &Spot) {
        let cell = self.cell_size;
        let cols = cells(spot.offset.0, spot.size.0, cell.0);
        let rows = cells(spot.offset.1, spot.size.1, cell.1);
        let (cols, rows) = spot.area.unwrap_or((cols, rows));
        let cursor = self.screen().cursor;
        let (x, y) = spot.at.unwrap_or((cursor.x, cursor.y));
        let covered = match spot.motion {
            Motion::Stay => self.cover_page((x, y), (cols, rows), spot),
            _ => self.cover_scrolling(x, (cols, rows), spot),
        };
        let page = self.page();
        let first = line_number(self.first_line());
        let cut = self.lost_rows(page, y, covered.top);
        let skip = u16::try_from(cut).unwrap_or(u16::MAX);
        let placement = Placement {
            image: key,
            line: u64::try_from(first + covered.top + cut).unwrap_or(0),
            col: u16::try_from(x).unwrap_or(u16::MAX),
            cols,
            rows: covered.rows.saturating_sub(skip),
            skip: (0, skip),
            offset: spot.offset,
            size: spot.size,
            cell,
            source: spot.source,
            z: spot.z,
            hold: spot.hold,
            id: spot.id,
            serial: 0,
        };
        self.cursor_after(x, (cols, covered.rows), spot.motion);
        self.put(page, placement);
        self.images_changed();
    }

    /// Adds `placement`, whose space was made by who asked for it.
    fn put(&mut self, page: Page, placement: Placement) {
        let Some(images) = self.settled_images().filter(|_| placement.rows > 0) else { return };
        if images.place(page, placement).is_err() {
            tracing::debug!("a place of an image without room was discarded");
        }
        self.screen_mut().grid.damage_mut().mark_all();
    }

    /// Rows of an image placed at row `y` that scrolled away, when its first one is at `top` now.
    /// Those of the primary screen that left a region at its top are in the history.
    fn lost_rows(&self, page: Page, y: usize, top: i64) -> i64 {
        let region = self.screen().region;
        let margin = if region.contains(y) { region.top() } else { 0 };
        let is_kept = page == Page::Primary && margin == 0;
        if is_kept { 0 } else { (signed(margin) - top).max(0) }
    }

    /// Cuts the older images on cells where a new one goes, on rows `from..to` of the screen. One
    /// with a background replaces them. Through a transparent one they still show, but not where
    /// their cells were erased or written over: the marks of the new one would bring them back.
    fn cut_older(&mut self, (from, to): (usize, usize), cols: (usize, u16), ground: Ground) {
        let first = self.first_line();
        let line = |row| first.saturating_add(u64::try_from(row).unwrap_or(0));
        let col = u16::try_from(cols.0).unwrap_or(u16::MAX);
        let area = Area { lines: line(from)..line(to), cols: col..col.saturating_add(cols.1) };
        let page = self.page();
        if !self.settled_images().is_some_and(|images| images.has_cells(page, &area)) {
            return;
        }
        let holes = match ground {
            Ground::Background => Some(vec![area]),
            Ground::Text => self.unmarked(&area),
        };
        if let Some((images, holes)) = self.images.as_deref_mut().zip(holes)
            && !holes.is_empty()
        {
            images.cut(page, &holes, ground);
        }
    }

    /// The cells of `area` that show no image, as areas from the top down, side by side on the same
    /// lines; `None` when they are more than [`MAX_HOLES`]. Reads every cell once.
    fn unmarked(&self, area: &Area) -> Option<Vec<Area>> {
        let first = self.first_line();
        let mut holes: Vec<Area> = Vec::new();
        // Where the areas on the last lines start.
        let mut last = 0;
        for line in area.lines.clone() {
            let row = usize::try_from(line.checked_sub(first)?).ok()?;
            let row = self.screen().grid.row(row)?;
            let next = holes.len();
            for (col, cell) in
                area.cols.clone().zip(row.cells().iter().skip(area.cols.start.into()))
            {
                if cell.attrs().contains(Attrs::IMAGE) {
                    continue;
                }
                if let Some(hole) = holes.get_mut(next..).and_then(<[Area]>::last_mut)
                    && hole.cols.end == col
                {
                    hole.cols.end += 1;
                } else if holes.len() < MAX_HOLES {
                    holes.push(Area { lines: line..line + 1, cols: col..col + 1 });
                } else {
                    return None;
                }
            }
            let (above, new) = holes.split_at_mut_checked(next)?;
            let above = above.get_mut(last..).unwrap_or_default();
            let is_same = above.iter().map(|hole| &hole.cols).eq(new.iter().map(|hole| &hole.cols));
            if is_same && above.iter().all(|hole| hole.lines.end == line) {
                for hole in above {
                    hole.lines.end = line + 1;
                }
                holes.truncate(next);
            } else {
                last = next;
            }
        }
        Some(holes)
    }

    /// Covers rows from `y` on without moving anything; those below the screen are cut.
    fn cover_page(&mut self, (x, y): (usize, usize), size: (u16, u16), spot: &Spot) -> Covered {
        if spot.hold == Hold::Line {
            return Covered { top: signed(y), rows: size.1 };
        }
        let last = self.screen().grid.lines().min(y + usize::from(size.1));
        self.cut_older((y, last), (x, size.0), spot.ground);
        for row in y..last {
            self.cover_row(row, (x, size.0), spot.ground);
        }
        Covered { top: signed(y), rows: u16::try_from(last - y).unwrap_or(u16::MAX) }
    }

    /// Covers rows from the cursor down. The screen scrolls when they reach the bottom of its
    /// region, a whole region at a time at most; outside of the region they are cut at the bottom
    /// of the screen. The cursor ends on the last one.
    fn cover_scrolling(&mut self, x: usize, (cols, rows): (u16, u16), spot: &Spot) -> Covered {
        let (y, region) = (self.screen().cursor.y, self.screen().region);
        let can_scroll = y <= region.bottom();
        let last = if can_scroll { region.bottom() } else { self.screen().grid.lines() - 1 };
        let mut left = usize::from(rows);
        let (mut row, mut scrolled) = (y, 0);
        if spot.hold == Hold::Cells {
            self.cut_older((y, last.min(y + left - 1) + 1), (x, cols), spot.ground);
        }
        loop {
            let count = left.min(last + 1 - row);
            if spot.hold == Hold::Cells {
                (row..row + count).for_each(|row| self.cover_row(row, (x, cols), spot.ground));
            }
            left -= count;
            let by = left.min(region.height());
            if by == 0 || !can_scroll {
                self.screen_mut().cursor.y = row + count - 1;
                break;
            }
            self.scroll_up(by);
            self.charge(by);
            scrolled += by;
            row = last + 1 - by;
        }
        let rows = rows - u16::try_from(left).unwrap_or(rows);
        Covered { top: signed(y) - signed(scrolled), rows }
    }

    /// Marks the cells of row `y` that an image covers.
    fn cover_row(&mut self, y: usize, (x, cols): (usize, u16), ground: Ground) {
        let grid = &mut self.screen_mut().grid;
        let to = (x + usize::from(cols)).min(grid.cols());
        if ground == Ground::Background {
            let blank = self.screen().cursor.pen.blank();
            self.screen_mut().grid.erase_cells(y, x, to, blank);
        }
        let Some(mut row) = self.screen_mut().grid.row_mut(y) else { return };
        for col in x..to {
            if let Some(cell) = row.get_mut(col) {
                cell.mark_image();
            }
        }
    }

    fn cursor_after(&mut self, x: usize, (cols, rows): (u16, u16), motion: Motion) {
        let screen = self.screen_mut();
        let last = screen.grid.cols().saturating_sub(1);
        match motion {
            Motion::Stay => return,
            Motion::After if x + usize::from(cols) > last => {
                self.carriage_return();
                self.index();
            }
            Motion::After => screen.cursor.x = x + usize::from(cols),
            Motion::ToRow(pixel) => {
                let row = usize::try_from(pixel / u32::from(self.cell_size.1)).unwrap_or(0);
                let now = usize::from(rows).saturating_sub(1);
                let lines = self.screen().grid.lines();
                for _ in 0..row.saturating_sub(now).min(lines) {
                    self.index();
                }
                let cursor = &mut self.screen_mut().cursor;
                cursor.y = cursor.y.saturating_sub(now.saturating_sub(row));
            }
        }
        self.screen_mut().cursor.wrap_pending = false;
    }
}
