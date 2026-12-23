//! Placing an image at the cursor.

use super::signed;
use crate::core::Core;
use crate::events::EventSink;
use crate::image::{Ground, Hold, Page, Picture, Placement};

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
    pub(super) fn show_sixel(&mut self, ground: Ground, picture: Picture) -> (u32, Picture) {
        let key = self.add_image(&picture, (0, 0));
        let is_fixed = self.modes.contains(crate::modes::Mode::SIXEL_DISPLAY);
        let (at, motion) = if is_fixed {
            (Some((0, 0)), Motion::Stay)
        } else {
            (None, Motion::ToRow(picture.end_y))
        };
        let spot = Spot::on_cells(picture.original, picture.shown);
        self.show(key, &Spot { at, ground, motion, ..spot });
        (key, picture)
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
        let first = signed(usize::try_from(self.scrollback.pushed_lines()).unwrap_or(usize::MAX));
        // Rows of the primary screen that scrolled off a region at its top are in the history.
        let region = self.screen().region;
        let margin = if region.contains(y) { region.top() } else { 0 };
        let is_kept = page == Page::Primary && margin == 0;
        let cut = if is_kept { 0 } else { (signed(margin) - covered.top).max(0) };
        let skip = u16::try_from(cut).unwrap_or(u16::MAX);
        let placement = Placement {
            image: key,
            line: u64::try_from(first + covered.top + cut).unwrap_or(0),
            col: u16::try_from(x).unwrap_or(u16::MAX),
            cols,
            rows: covered.rows.saturating_sub(skip),
            skip,
            offset: spot.offset,
            size: spot.size,
            cell,
            source: spot.source,
            z: spot.z,
            hold: spot.hold,
            id: spot.id,
        };
        self.cursor_after(x, (cols, covered.rows), spot.motion);
        if placement.rows > 0 {
            self.add_placement(page, placement, spot.ground);
        }
        self.images_changed();
    }

    /// An image on cells hides the older ones it covers; they are dropped, so a program that draws
    /// a film does not fill the memory.
    // shortcut: one it covers in part stays, and shows through the transparent pixels of the new
    // one; cut it into the parts left when a program needs that.
    fn add_placement(&mut self, page: Page, placement: Placement, ground: Ground) {
        let Some(images) = self.images.as_deref_mut() else { return };
        if placement.hold == Hold::Cells && ground == Ground::Background {
            images.page(page).retain(|old| old.hold == Hold::Line || !placement.contains(old));
        }
        images.place(page, placement);
        self.screen_mut().grid.damage_mut().mark_all();
    }

    /// Covers rows from `y` on without moving anything; those below the screen are cut.
    fn cover_page(&mut self, (x, y): (usize, usize), size: (u16, u16), spot: &Spot) -> Covered {
        if spot.hold == Hold::Line {
            return Covered { top: signed(y), rows: size.1 };
        }
        let last = self.screen().grid.lines().min(y + usize::from(size.1));
        for row in y..last {
            self.cover_row(row, (x, size.0), spot.ground);
        }
        Covered { top: signed(y), rows: u16::try_from(last - y).unwrap_or(u16::MAX) }
    }

    /// Covers rows from the cursor down, which scrolls the screen as a line feed on each row does.
    fn cover_scrolling(&mut self, x: usize, (cols, rows): (u16, u16), spot: &Spot) -> Covered {
        let mut top = signed(self.screen().cursor.y);
        for row in 1..=rows {
            let y = self.screen().cursor.y;
            if spot.hold == Hold::Cells {
                self.cover_row(y, (x, cols), spot.ground);
            }
            if row < rows && !self.row_down(&mut top) {
                return Covered { top, rows: row };
            }
        }
        Covered { top, rows }
    }

    /// One row down; false at the bottom of the screen outside the scroll region. A scroll moves
    /// the row `top` up.
    fn row_down(&mut self, top: &mut i64) -> bool {
        let screen = self.screen();
        let (y, bottom) = (screen.cursor.y, screen.region.bottom());
        if y != bottom && y + 1 >= screen.grid.lines() {
            return false;
        }
        self.index();
        if y == bottom {
            *top -= 1;
        }
        true
    }

    /// Marks the cells of row `y` that an image covers.
    fn cover_row(&mut self, y: usize, (x, cols): (usize, u16), ground: Ground) {
        let grid = &mut self.screen_mut().grid;
        let to = (x + usize::from(cols)).min(grid.cols());
        if ground == Ground::Background {
            let blank = self.screen().cursor.pen.blank();
            self.screen_mut().grid.erase_cells(y, x, to, blank);
        }
        let Some(row) = self.screen_mut().grid.row_mut(y) else { return };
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
