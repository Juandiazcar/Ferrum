//! Rows kept in the protocol's row encoding (`docs/03` §2: viewport caches hold "encoded rows
//! only"): the screen rows of a session, re-encoded from the daemon's messages with their
//! hyperlinks (a row with links has its own link table, capped (`row_uris`), so a row's URIs go
//! with it and nothing grows with the output; rows without links have none), and decoded into
//! render cells only while visible. Storing a row reuses its buffers, so a frame allocates nothing
//! once the rows have their size.

use ferrum_proto::{CellRef, LinkTable, ProtoError, RowCells, decode_row, encode_row};

use super::row_uris::RowUris;

/// Encoded rows of a fixed count; an empty row is blank.
#[derive(Debug, Default)]
pub(crate) struct EncodedRows {
    cols: u16,
    rows: Vec<Vec<u8>>,
    /// The hyperlinks of each row that has some (kept once made, so storing reuses it).
    links: Vec<Option<Box<LinkTable>>>,
    /// Whether each row is soft-wrapped into the next one.
    wrapped: Vec<bool>,
    /// Where a row's links are encoded first; empty between two stores.
    scratch: LinkTable,
    /// The URIs of the row being stored.
    known: RowUris,
}

impl EncodedRows {
    /// Resizes to `rows` rows of `cols` columns, every row blank.
    pub(crate) fn reset(&mut self, cols: u16, rows: u16) {
        self.cols = cols;
        self.rows.resize_with(usize::from(rows), Vec::new);
        self.rows.iter_mut().for_each(Vec::clear);
        self.links.resize_with(usize::from(rows), || None);
        self.links.iter_mut().flatten().for_each(|table| table.clear());
        self.wrapped.clear();
        self.wrapped.resize(usize::from(rows), false);
    }

    /// Replaces row `y` with `cells` (ignored outside the rows).
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row; the row is blank then.
    pub(crate) fn store(&mut self, y: u16, cells: RowCells<'_>) -> Result<(), ProtoError> {
        let at = usize::from(y);
        let (Some(out), Some(links), Some(wrapped)) =
            (self.rows.get_mut(at), self.links.get_mut(at), self.wrapped.get_mut(at))
        else {
            return Ok(());
        };
        *wrapped = cells.is_wrapped();
        out.clear();
        if let Some(table) = links {
            table.clear();
        }
        self.known.clear();
        let mut malformed = Ok(());
        let refs = cells.map_while(|cell| match cell {
            Ok(cell) => {
                let mut style = cell.style;
                style.link = style.link.filter(|uri| self.known.place(uri).is_some());
                Some(CellRef { text: cell.text, width: cell.width, style })
            }
            Err(error) => {
                malformed = Err(error);
                None
            }
        });
        let encoded = encode_row(self.cols, refs, out, &mut self.scratch);
        if !self.scratch.is_empty() {
            std::mem::swap(&mut **links.get_or_insert_with(Box::default), &mut self.scratch);
            self.scratch.clear();
        }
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
            self.links.rotate_left(lines);
            self.wrapped.rotate_left(lines);
            self.rows.iter_mut().skip(count - lines).for_each(Vec::clear);
        } else {
            self.rows.rotate_right(lines);
            self.links.rotate_right(lines);
            self.wrapped.rotate_right(lines);
            self.rows.iter_mut().take(lines).for_each(Vec::clear);
        }
    }

    /// The cells of row `y`; `None` for a blank row or one outside the rows.
    pub(crate) fn row(&self, y: u16) -> Option<Result<RowCells<'_>, ProtoError>> {
        let bytes = self.rows.get(usize::from(y)).filter(|bytes| !bytes.is_empty())?;
        let links = self.links.get(usize::from(y))?.as_deref().unwrap_or(&self.scratch);
        let is_wrapped = self.wrapped.get(usize::from(y)).copied().unwrap_or_default();
        Some(decode_row(bytes, links).map(|row| if is_wrapped { row.wrapped() } else { row }))
    }

    /// Heap bytes held.
    pub(crate) fn heap_bytes(&self) -> usize {
        let rows: usize = self.rows.iter().map(Vec::capacity).sum();
        let links: usize =
            self.links.iter().flatten().map(|t| size_of::<LinkTable>() + t.as_bytes().len()).sum();
        rows + links
            + self.rows.capacity() * size_of::<Vec<u8>>()
            + self.links.capacity() * size_of::<Option<Box<LinkTable>>>()
            + self.wrapped.capacity()
    }
}

#[cfg(test)]
mod tests {
    use ferrum_proto::{CellWidth, RowBlock, Style};

    use super::*;

    fn text(rows: &EncodedRows, y: u16) -> String {
        rows.row(y).map_or_else(String::new, |cells| {
            cells.unwrap().map(|cell| cell.unwrap().text.to_owned()).collect()
        })
    }

    #[test]
    fn rows_round_trip_and_shift_with_their_links() {
        let mut block = RowBlock::new();
        let link = Style { link: Some("https://example.test"), ..Style::default() };
        let cell = |text| CellRef { text, width: CellWidth::Single, style: link };
        block.push_wrapped_row(0, 4, [cell("a"), cell("b")]).unwrap();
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
        assert_eq!(first.style.link, Some("https://example.test"));
        let wraps = |rows: &EncodedRows, y| rows.row(y).unwrap().unwrap().is_wrapped();
        assert_eq!((wraps(&rows, 0), wraps(&rows, 1)), (true, false));
        rows.shift(1);
        assert!(!wraps(&rows, 0), "the mark moved with its row");
        let moved = rows.row(0).unwrap().unwrap().next().unwrap().unwrap();
        assert_eq!(moved.style.link, Some("https://example.test"), "the link moved with its row");
        assert_eq!((text(&rows, 0), text(&rows, 2)), ("c".into(), String::new()));
        rows.shift(-2);
        assert_eq!((text(&rows, 0), text(&rows, 2)), (String::new(), "c".into()));
        assert!(rows.row(9).is_none());
    }

    /// Finding 13: a row of different long links keeps a capped table.
    #[test]
    fn the_links_of_a_row_are_capped() {
        let uris: Vec<String> = (0..100).map(|i| format!("{i}:{}", "u".repeat(4_000))).collect();
        let cells = uris.iter().map(|uri| CellRef {
            text: "x",
            width: CellWidth::Single,
            style: Style { link: Some(uri), ..Style::default() },
        });
        let mut block = RowBlock::new();
        block.push_row(0, 100, cells).unwrap();
        let mut rows = EncodedRows::default();
        rows.reset(100, 1);
        let (y, cells) = block.rows().next().unwrap().unwrap();
        rows.store(y, cells).unwrap();
        assert!(rows.heap_bytes() < 32 * 1_024, "{}", rows.heap_bytes());
        assert_eq!(text(&rows, 0).len(), 100, "the text stays");
    }
}
