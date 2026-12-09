//! The IME composition (`FR-UI-016`) drawn over the cursor row: the viewport's rows with the
//! composed characters written into a copy of that row, underlined, so the painter's row hashes
//! repaint it as it changes and when it ends.

use ferrum_render::{Cell, CellText, CellWidth, Row, Rows, Underline};
use unicode_width::UnicodeWidthChar;

use super::viewport::ViewportCache;

/// The viewport's rows with the IME composition written over the cursor row, underlined, so
/// the painter's row hashes repaint it as it changes and when it ends.
pub(crate) struct PreeditRows<'a> {
    cache: &'a ViewportCache,
    cursor_row: Option<u16>,
    row: &'a [Cell],
    clusters: &'a str,
}

impl<'a> PreeditRows<'a> {
    pub(crate) fn new(
        cache: &'a ViewportCache,
        preedit: &'a str,
        scratch: &'a mut Vec<Cell>,
    ) -> Self {
        let cursor = cache.cursor().filter(|_| !preedit.is_empty());
        let base = cursor.and_then(|cursor| cache.row(cursor.row));
        let (Some(cursor), Some(base)) = (cursor, base) else {
            return Self { cache, cursor_row: None, row: &[], clusters: "" };
        };
        scratch.clear();
        scratch.extend_from_slice(base.cells);
        let mut col = usize::from(cursor.col);
        for ch in preedit.chars() {
            let wide = UnicodeWidthChar::width(ch) == Some(2);
            let Some(cell) = scratch.get_mut(col) else { break };
            cell.text = CellText::Char(ch);
            cell.width = if wide { CellWidth::Wide } else { CellWidth::Single };
            cell.underline = Underline::Single;
            cell.underline_color = cell.fg;
            let under = *cell;
            col += 1;
            if wide && let Some(spacer) = scratch.get_mut(col) {
                *spacer = Cell { text: CellText::Empty, width: CellWidth::Spacer, ..under };
                col += 1;
            }
        }
        Self { cache, cursor_row: Some(cursor.row), row: scratch, clusters: base.clusters }
    }
}

impl Rows for PreeditRows<'_> {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        if Some(y) == self.cursor_row {
            return Some(Row { cells: self.row, clusters: self.clusters });
        }
        self.cache.row(y)
    }
}
