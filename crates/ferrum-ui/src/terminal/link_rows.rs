//! The underline of a link (Ctrl/Cmd held or picked by keyboard, `docs/09` §5), on every row it
//! goes over.

use ferrum_render::{Cell, Row, Rows, Underline};

use super::links::Place;

/// Rows with a link underlined, written into a copy of its rows so the painter's row hashes repaint
/// them as it changes.
pub(crate) struct LinkRows<'a, R: Rows + ?Sized> {
    inner: &'a R,
    first: u16,
    cols: usize,
    cells: &'a [Cell],
}

impl<'a, R: Rows + ?Sized> LinkRows<'a, R> {
    /// `inner` with the cells from the first to the last of `underlined`, when it is some.
    pub(crate) fn new(
        inner: &'a R,
        underlined: Option<(Place, Place)>,
        scratch: &'a mut Vec<Cell>,
    ) -> Self {
        scratch.clear();
        let Some((start, end)) = underlined else {
            return Self { inner, first: 0, cols: 0, cells: &[] };
        };
        let mut cols = 0;
        for y in start.0..=end.0 {
            let Some(base) = inner.row(y) else { break };
            cols = base.cells.len();
            let from = scratch.len();
            scratch.extend_from_slice(base.cells);
            for (col, cell) in (0..).zip(scratch.iter_mut().skip(from)) {
                if (start..=end).contains(&(y, col)) {
                    cell.underline = Underline::Single;
                    cell.underline_color = cell.fg;
                }
            }
        }
        Self { inner, first: start.0, cols, cells: scratch }
    }
}

impl<R: Rows + ?Sized> Rows for LinkRows<'_, R> {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        let row = self.inner.row(y)?;
        let underlined = y.checked_sub(self.first).and_then(|at| {
            let from = usize::from(at) * self.cols;
            self.cells.get(from..from + self.cols).filter(|cells| !cells.is_empty())
        });
        Some(Row { cells: underlined.unwrap_or(row.cells), clusters: row.clusters })
    }
}

#[cfg(test)]
mod tests {
    use ferrum_render::Rgb;

    use super::*;

    struct Blank(Vec<Cell>);

    impl Rows for Blank {
        fn row(&self, y: u16) -> Option<Row<'_>> {
            (y < 4).then_some(Row { cells: &self.0, clusters: "" })
        }
    }

    #[test]
    fn a_link_is_underlined_on_every_row_it_goes_over() {
        let inner = Blank(vec![Cell::blank(Rgb::BLACK, Rgb::BLACK); 3]);
        let underlined = |span| {
            let mut scratch = Vec::new();
            let rows = LinkRows::new(&inner, span, &mut scratch);
            assert!(rows.row(4).is_none());
            let row = |y| -> String {
                let cells = rows.row(y).unwrap().cells.iter();
                cells.map(|c| if c.underline == Underline::Single { '_' } else { '.' }).collect()
            };
            [row(0), row(1), row(2), row(3)]
        };
        assert_eq!(underlined(Some(((0, 2), (2, 0)))), [".._", "___", "_..", "..."]);
        assert_eq!(underlined(Some(((1, 1), (1, 1)))), ["...", "._.", "...", "..."]);
        assert_eq!(underlined(None), ["..."; 4]);
    }
}
