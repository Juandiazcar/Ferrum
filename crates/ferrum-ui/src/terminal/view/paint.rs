//! Where the grid lies in the pane, and painting it: the rows with the composition, the hovered
//! link, the search matches and the images over them.

use std::hash::{BuildHasher as _, BuildHasherDefault, DefaultHasher};

use ferrum_render::{Frame, Glyphs, Grid, Overlay, Painter, Rect, Rgb, Target};

use super::TerminalView;
use super::find::{MatchRows, match_looks};
use crate::geometry::{Point, inset};
use crate::terminal::ViewportCache;
use crate::terminal::images::ImageRows;
use crate::terminal::link_rows::LinkRows;
use crate::terminal::preedit::PreeditRows;

/// What is known of the pixels in the window's buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    /// The buffer's age (0: unknown contents).
    pub age: u8,
    /// Something lies over the text of a pane, so the pixels there are not only the text's.
    pub is_covered: bool,
}

impl TerminalView {
    pub(super) fn grid(&self) -> Option<Grid> {
        let metrics = self.metrics?;
        let size = self.cache.as_ref().map_or(self.grid_size()?, ViewportCache::size);
        let area = inset(self.pane, self.padding.0, self.padding.1);
        Some(Grid {
            pane: self.pane,
            x: area.x,
            y: area.y,
            cols: size.cols,
            rows: size.rows,
            metrics,
            background: self.resolver.background(),
        })
    }

    /// The color of the padding and of the cells without their own.
    pub(crate) fn background(&self) -> Rgb {
        self.resolver.background()
    }

    /// The cell under `point`, clamped to the grid.
    pub(super) fn cell_at(&self, point: Point) -> Option<(u16, u16)> {
        let grid = self.grid()?;
        if !point.is_in(self.pane) {
            return None;
        }
        let col = point.x.saturating_sub(grid.x) / grid.metrics.width.max(1);
        let row = point.y.saturating_sub(grid.y) / grid.metrics.height.max(1);
        let col = u16::try_from(col).unwrap_or(u16::MAX).min(grid.cols.saturating_sub(1));
        let row = u16::try_from(row).unwrap_or(u16::MAX).min(grid.rows.saturating_sub(1));
        Some((col, row))
    }

    /// Paints the pane into `target`, which holds `held`, and returns the damaged rectangles.
    pub fn paint<'p>(
        &'p mut self,
        glyphs: &mut Glyphs,
        target: &mut Target<'_>,
        held: Held,
    ) -> &'p [Rect] {
        let Some(grid) = self.grid() else { return &[] };
        let Some(cache) = self.cache.as_ref() else {
            self.painter = Painter::new();
            let look = (self.pane, self.resolver.background());
            if !self
                .blank
                .record(held.age, BuildHasherDefault::<DefaultHasher>::default().hash_one(look))
            {
                return &[];
            }
            target.fill(self.pane, self.resolver.background());
            return std::slice::from_ref(&self.pane);
        };
        self.blank.clear();
        let overlay = Overlay { cursor: self.cursor(cache), selection: self.painted_selection() };
        let underlined = self.underlined();
        let looks = match_looks(&self.resolver, self.chrome.match_tint.get());
        let marks = self.find.marks(self.select.top, cache.offset(), looks);
        let (first, cell) = (self.view_start(), (grid.metrics.width, grid.metrics.height));
        let rows = PreeditRows::new(cache, &self.preedit, &mut self.preedit_row);
        let rows = LinkRows::new(&rows, underlined, &mut self.link_rows);
        let rows = MatchRows { inner: &rows, marks };
        let (images, fade) = (&self.images, self.resolver.fade());
        let rows = ImageRows { inner: &rows, images, first, cell, cols: grid.cols, fade };
        let (buffer_age, is_covered) = (held.age, held.is_covered);
        let frame = Frame { grid, rows: &rows, overlay, buffer_age, is_covered };
        self.painter.paint(glyphs, target, &frame)
    }

    /// The frame just painted had no damage and was not presented: buffer ages do not count it.
    pub fn drop_last(&mut self) {
        self.painter.drop_last();
        self.blank.drop_last();
    }
}

/// The cell rectangle of `grid` at (`col`, `row`).
pub(super) trait CellRect {
    fn cell(&self, col: u16, row: u16) -> Rect;
}

impl CellRect for Grid {
    fn cell(&self, col: u16, row: u16) -> Rect {
        let (width, height) = (self.metrics.width, self.metrics.height);
        Rect::new(
            self.x.saturating_add(u32::from(col).saturating_mul(width)),
            self.y.saturating_add(u32::from(row).saturating_mul(height)),
            width,
            height,
        )
    }
}
