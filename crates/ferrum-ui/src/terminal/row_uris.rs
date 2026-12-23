//! The distinct hyperlink URIs of one row, within a cap: hostile output can give every cell of a
//! row a different long link, or alternate between a few.

/// Most bytes of distinct URIs kept for one row: four of the longest ones `ferrum-vt` accepts
/// (4 096 bytes), far more than a row of real links needs. Cells whose link does not fit show as
/// plain text, so a 200 × 55 screen keeps at most 0.9 MB of URIs whatever a program prints.
pub(crate) const MAX_ROW_URI_BYTES: usize = 16 * 1_024;

/// Which URIs of a row were taken and where they are in the row's string. A message holds each
/// distinct URI once (`ferrum_proto::LinkTable`), so its address there identifies it and no text
/// is compared.
#[derive(Debug, Default)]
pub(crate) struct RowUris {
    taken: Vec<(usize, usize, usize)>,
    end: usize,
}

impl RowUris {
    /// Forgets the row (the addresses are good for one row of one message).
    pub(crate) fn clear(&mut self) {
        self.taken.clear();
        self.end = 0;
    }

    /// The byte range of `uri` in the row's string, at its end when it is new; `None` when it
    /// does not fit.
    pub(crate) fn place(&mut self, uri: &str) -> Option<(usize, usize)> {
        let address = uri.as_ptr().addr();
        if let Some(&(_, from, to)) = self.taken.iter().find(|taken| taken.0 == address) {
            return Some((from, to));
        }
        let (from, to) = (self.end, self.end.saturating_add(uri.len()));
        if to > MAX_ROW_URI_BYTES {
            return None;
        }
        self.taken.push((address, from, to));
        self.end = to;
        Some((from, to))
    }
}
