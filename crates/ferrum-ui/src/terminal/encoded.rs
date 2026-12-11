//! Rows kept in the protocol's row encoding (`docs/03` §2: viewport caches hold "encoded rows
//! only"): the screen rows of a session, re-encoded from the daemon's messages without their
//! hyperlinks (the painter draws none), and decoded into render cells only while visible.
//! Storing a row reuses its buffer, so a frame allocates nothing once the rows have their size.

use ferrum_proto::{CellRef, LinkTable, ProtoError, RowCells, Style, decode_row, encode_row};

/// Encoded rows of a fixed count; an empty row is blank.
#[derive(Debug, Default)]
pub(crate) struct EncodedRows {
    cols: u16,
    rows: Vec<Vec<u8>>,
    /// Always empty: rows are stored without hyperlinks.
    links: LinkTable,
}

impl EncodedRows {
    /// Resizes to `rows` rows of `cols` columns, every row blank.
    pub(crate) fn reset(&mut self, cols: u16, rows: u16) {
        self.cols = cols;
        self.rows.resize_with(usize::from(rows), Vec::new);
        self.rows.iter_mut().for_each(Vec::clear);
    }

    /// Replaces row `y` with `cells` (ignored outside the rows).
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row; the row is blank then.
    pub(crate) fn store(&mut self, y: u16, cells: RowCells<'_>) -> Result<(), ProtoError> {
        let Some(out) = self.rows.get_mut(usize::from(y)) else { return Ok(()) };
        out.clear();
        let mut malformed = Ok(());
        let refs = cells.map_while(|cell| match cell {
            Ok(cell) => {
                let style = Style { link: None, ..cell.style };
                Some(CellRef { text: cell.text, width: cell.width, style })
            }
            Err(error) => {
                malformed = Err(error);
                None
            }
        });
        let encoded = encode_row(self.cols, refs, out, &mut self.links);
        if encoded.is_err() || malformed.is_err() {
            out.clear();
        }
        encoded.and(malformed)
    }

    /// Moves the rows by `delta` (positive: toward row 0); rows brought in are blank.
    pub(crate) fn shift(&mut self, delta: i64) {
        let count = self.rows.len();
        let lines = usize::try_from(delta.unsigned_abs()).unwrap_or(usize::MAX).min(count);
        if delta > 0 {
            self.rows.rotate_left(lines);
            self.rows.iter_mut().skip(count - lines).for_each(Vec::clear);
        } else {
            self.rows.rotate_right(lines);
            self.rows.iter_mut().take(lines).for_each(Vec::clear);
        }
    }

    /// The cells of row `y`; `None` for a blank row or one outside the rows.
    pub(crate) fn row(&self, y: u16) -> Option<Result<RowCells<'_>, ProtoError>> {
        let bytes = self.rows.get(usize::from(y)).filter(|bytes| !bytes.is_empty())?;
        Some(decode_row(bytes, &self.links))
    }

    /// Heap bytes held.
    pub(crate) fn heap_bytes(&self) -> usize {
        let rows: usize = self.rows.iter().map(Vec::capacity).sum();
        rows + self.rows.capacity() * size_of::<Vec<u8>>()
    }
}

#[cfg(test)]
mod tests {
    use ferrum_proto::{CellWidth, RowBlock};

    use super::*;

    fn text(rows: &EncodedRows, y: u16) -> String {
        rows.row(y).map_or_else(String::new, |cells| {
            cells.unwrap().map(|cell| cell.unwrap().text.to_owned()).collect()
        })
    }

    #[test]
    fn rows_round_trip_shift_and_drop_their_links() {
        let mut block = RowBlock::new();
        let link = Style { link: Some("https://example.test"), ..Style::default() };
        let cell = |text| CellRef { text, width: CellWidth::Single, style: link };
        block.push_row(0, 4, [cell("a"), cell("b")]).unwrap();
        block.push_row(1, 4, [cell("c")]).unwrap();
        let mut rows = EncodedRows::default();
        rows.reset(4, 3);
        for row in block.rows() {
            let (y, cells) = row.unwrap();
            rows.store(y, cells).unwrap();
        }
        assert_eq!(
            (text(&rows, 0), text(&rows, 1), text(&rows, 2)),
            ("ab".into(), "c".into(), String::new())
        );
        let first = rows.row(0).unwrap().unwrap().next().unwrap().unwrap();
        assert_eq!(first.style.link, None);
        rows.shift(1);
        assert_eq!((text(&rows, 0), text(&rows, 2)), ("c".into(), String::new()));
        rows.shift(-2);
        assert_eq!((text(&rows, 0), text(&rows, 2)), (String::new(), "c".into()));
        assert!(rows.row(9).is_none());
    }
}
