//! A client's selection in one session (`FR-TERM-014`, protocol 1.4). The daemon holds it, in the
//! terminal's stable line numbers (`ferrum_vt::Point`), so it stays on its text while output
//! scrolls; the client gets the cells to paint (`DaemonMessage::Selection`) in the line
//! coordinates of the frame sent just before them, and the text to copy (`SelectionText`). The
//! points a client sends are stable lines too, counted from the `ScreenTop` of the frame it
//! shows, which may be older than the terminal: a click lands on the text the user saw.
//!
//! A double-click selects a word (the `terminal.word_characters` setting) and a triple-click a
//! logical line; dragging after either extends by whole words or lines. A logical line may be
//! wrapped over the whole history: past [`MAX_INLINE_WALK_ROWS`] the worker finds its ends
//! ([`Walk`]). A selection ends when the screen it was made on is left (the alternate screen) or
//! the terminal is resized (a reflow renumbers the lines).

use ferrum_proto::{SelectionKind, SelectionShape, SelectionSpan, StablePoint};
use ferrum_vt::{Mode, Point, Selection, SelectionKind as VtKind};

use crate::encode::Term;
use crate::worker::CancelOnDrop;

/// Rows of a logical line walked on the I/O thread, for a click or each step of a drag: as many
/// as an inline reflow rewraps (`server/lend.rs`), a small part of a frame interval, since a
/// row is only decoded here.
const MAX_INLINE_WALK_ROWS: u64 = 1_000;

/// The logical line under a point is longer than [`MAX_INLINE_WALK_ROWS`]: the worker walks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LongLine;

/// The worker is finding the ends of a long logical line for a view's selection: to start it when
/// the view has none, else to extend it. Dropping it cancels the job.
#[derive(Debug)]
pub(crate) struct Walk {
    pub(crate) job: CancelOnDrop,
    /// The point whose line is being found.
    pub(crate) at: Point,
    /// Where the drag went meanwhile (the latest point), extended to when the walk ends.
    pub(crate) next: Option<Point>,
}

impl Walk {
    /// A walk for the line under `at`.
    pub(crate) fn new(at: Point) -> Self {
        Self { job: CancelOnDrop::default(), at, next: None }
    }
}

/// Which screen a selection was made on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    Main,
    Alternate,
}

fn screen_of(term: &Term) -> Screen {
    if term.modes().contains(Mode::ALT_SCREEN) { Screen::Alternate } else { Screen::Main }
}

/// The selection of one view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Selected {
    selection: Selection,
    /// The first word or line clicked: dragging keeps it whole.
    origin: (Point, Point),
    screen: Screen,
}

impl Selected {
    /// A selection started at `at` with `kind`.
    pub(crate) fn start(
        term: &Term,
        at: Point,
        kind: SelectionKind,
        word_chars: &str,
    ) -> Result<Self, LongLine> {
        let selection = match kind {
            SelectionKind::Word => term.select_word(at, word_chars),
            SelectionKind::Line => line_at(term, at)?,
            SelectionKind::Block => Selection::new(VtKind::Block, at),
            _ => Selection::new(VtKind::Simple, at),
        };
        Ok(Self::of(term, selection))
    }

    /// The word or line `selection`, as clicked.
    pub(crate) fn of(term: &Term, selection: Selection) -> Self {
        Self { selection, origin: selection.range(), screen: screen_of(term) }
    }

    /// Moves the end to `at`: by cells, or by whole words or lines for those kinds.
    pub(crate) fn extend(
        &mut self,
        term: &Term,
        at: Point,
        word_chars: &str,
    ) -> Result<(), LongLine> {
        match self.selection.kind() {
            VtKind::Word => self.extend_over(at, &term.select_word(at, word_chars)),
            VtKind::Line => self.extend_over(at, &line_at(term, at)?),
            _ => self.selection.update(at),
        }
        Ok(())
    }

    /// Extends to `unit`, the whole word or line under `at`.
    pub(crate) fn extend_over(&mut self, at: Point, unit: &Selection) {
        let ((first, last), unit) = (self.origin, unit.range());
        let kind = self.selection.kind();
        self.selection = if at < first {
            Selection::between(kind, last, unit.0)
        } else {
            Selection::between(kind, first, unit.1)
        };
    }

    /// The selection, while it is still on the screen it was made on.
    pub(crate) fn current(&self, term: &Term) -> Option<&Selection> {
        (screen_of(term) == self.screen).then_some(&self.selection)
    }

    /// The cells to paint, in protocol coordinates; `None` once the screen changed.
    pub(crate) fn span(&self, term: &Term) -> Option<SelectionSpan> {
        let selection = self.current(term)?;
        let (start, end) = selection.range();
        let last_col = term.size().cols().saturating_sub(1);
        let (start_col, end_col, shape) = match selection.kind() {
            VtKind::Line => (0, last_col, SelectionShape::Linear),
            VtKind::Block => {
                let (left, right) = (start.col.min(end.col), start.col.max(end.col));
                (left, right, SelectionShape::Block)
            }
            _ => (start.col, end.col, SelectionShape::Linear),
        };
        Some(SelectionSpan {
            start: to_proto(term, start.line, start_col),
            end: to_proto(term, end.line, end_col),
            shape,
        })
    }
}

fn line_at(term: &Term, at: Point) -> Result<Selection, LongLine> {
    term.select_logical_line(at, MAX_INLINE_WALK_ROWS).ok_or(LongLine)
}

/// A client's point on the lines and columns the terminal has: a client may name any `u64`, and
/// the line it saw may have left the history since.
pub(crate) fn point_in(term: &Term, at: StablePoint) -> Point {
    let size = term.size();
    let last = term.screen_line(size.rows().saturating_sub(1));
    let first = term.scrollback().dropped_lines().min(last);
    Point {
        line: at.line.clamp(first, last),
        col: usize::from(at.col).min(size.cols().saturating_sub(1)),
    }
}

/// A stable line and a column in protocol coordinates (saturating).
fn to_proto(term: &Term, line: u64, col: usize) -> ferrum_proto::Point {
    let top = i128::from(term.screen_line(0));
    let relative = i128::from(line) - top;
    let line = i32::try_from(relative).unwrap_or(if relative < 0 { i32::MIN } else { i32::MAX });
    ferrum_proto::Point { line, col: u16::try_from(col).unwrap_or(u16::MAX) }
}

#[cfg(test)]
mod tests {
    use ferrum_scrollback::{Scrollback, ScrollbackConfig};
    use ferrum_vt::Size;

    use super::*;
    use crate::session::sink::Sink;

    const WORDS: &str = "-_.~/:@";

    fn term(text: &[u8]) -> Term {
        let config = ScrollbackConfig::default();
        let mut term = Term::new(Size::new(20, 3), Scrollback::new(config), Sink::default());
        term.parse(text);
        term
    }

    /// The point a client sends for column `col` of row `row` of the screen whose top is `top`.
    fn on(term: &Term, top: u64, (row, col): (u64, u16)) -> Point {
        point_in(term, StablePoint { numbering: 0, line: top + row, col })
    }

    /// The same for the screen as it is now.
    fn at(term: &Term, row: u64, col: u16) -> Point {
        on(term, term.screen_line(0), (row, col))
    }

    const fn cell(line: i32, col: u16) -> ferrum_proto::Point {
        ferrum_proto::Point { line, col }
    }

    fn linear(start: (i32, u16), end: (i32, u16)) -> SelectionSpan {
        SelectionSpan {
            start: cell(start.0, start.1),
            end: cell(end.0, end.1),
            shape: SelectionShape::Linear,
        }
    }

    #[test]
    fn a_selection_stays_on_its_text_while_output_scrolls() {
        let mut term = term(b"one\r\ntwo\r\nthree");
        let start = at(&term, 1, 0);
        let mut selected = Selected::start(&term, start, SelectionKind::Simple, WORDS).unwrap();
        selected.extend(&term, at(&term, 2, 2), WORDS).unwrap();
        assert_eq!(selected.span(&term), Some(linear((1, 0), (2, 2))));
        term.parse(b"\r\nfour\r\nfive");
        assert_eq!(selected.span(&term), Some(linear((-1, 0), (0, 2))), "two lines up");
        let text = term.selection_text(selected.current(&term).unwrap());
        assert_eq!(text, "two\nthr");
    }

    /// A-05: a client that shows a frame older than the output that scrolled since selects the
    /// text it shows, not the text now at those rows.
    #[test]
    fn a_lagging_client_selects_the_text_of_the_frame_it_saw() {
        let mut term = term(b"one\r\ntwo\r\nthree");
        let seen = term.screen_line(0);
        term.parse(b"\r\nfour\r\nfive");
        let start = on(&term, seen, (1, 0));
        let mut selected = Selected::start(&term, start, SelectionKind::Simple, "").unwrap();
        selected.extend(&term, on(&term, seen, (1, 2)), "").unwrap();
        assert_eq!(term.selection_text(selected.current(&term).unwrap()), "two");
        let now = Selected::start(&term, at(&term, 1, 0), SelectionKind::Line, "").unwrap();
        assert_eq!(term.selection_text(now.current(&term).unwrap()), "four");
    }

    #[test]
    fn words_and_lines_extend_whole_in_both_directions() {
        let term = term(b"alpha beta gamma");
        let start = at(&term, 0, 7);
        let mut word = Selected::start(&term, start, SelectionKind::Word, WORDS).unwrap();
        assert_eq!(word.span(&term), Some(linear((0, 6), (0, 9))));
        word.extend(&term, at(&term, 0, 12), WORDS).unwrap();
        assert_eq!(word.span(&term), Some(linear((0, 6), (0, 15))));
        word.extend(&term, at(&term, 0, 1), WORDS).unwrap();
        assert_eq!(word.span(&term), Some(linear((0, 0), (0, 9))), "back over alpha");
        let line = Selected::start(&term, start, SelectionKind::Line, WORDS).unwrap();
        assert_eq!(line.span(&term), Some(linear((0, 0), (0, 19))));
    }

    #[test]
    fn a_block_is_a_rectangle_and_ends_when_the_screen_changes() {
        let mut term = term(b"abcdef\r\nghijkl");
        let start = at(&term, 1, 4);
        let mut block = Selected::start(&term, start, SelectionKind::Block, WORDS).unwrap();
        block.extend(&term, at(&term, 0, 1), WORDS).unwrap();
        let span = block.span(&term).unwrap();
        let corners = (cell(0, 1), cell(1, 4), SelectionShape::Block);
        assert_eq!((span.start, span.end, span.shape), corners);
        assert_eq!(term.selection_text(block.current(&term).unwrap()), "bcde\nhijk");
        term.parse(b"\x1b[?1049h");
        assert_eq!(block.span(&term), None, "the alternate screen has other text");
    }

    /// Any line and column a client names is brought onto those the terminal has.
    #[test]
    fn points_of_a_client_are_held_to_the_lines_there_are() {
        let config = ScrollbackConfig::new(1_000, 1_024).unwrap();
        let mut term = Term::new(Size::new(20, 3), Scrollback::new(config), Sink::default());
        for _ in 0..5_000 {
            term.parse(b"line\r\n");
        }
        let first = term.scrollback().dropped_lines();
        assert!(first > 0, "old lines were dropped");
        let far = |line, col| point_in(&term, StablePoint { numbering: 0, line, col });
        assert_eq!(far(0, 3), Point { line: first, col: 3 });
        assert_eq!(far(u64::MAX, u16::MAX), Point { line: term.screen_line(2), col: 19 });
    }

    /// A line longer than the I/O thread walks is refused, never selected cut.
    #[test]
    fn a_long_logical_line_is_left_to_the_worker() {
        let mut term = term(b"short\r\n");
        term.parse(&vec![b'x'; 20 * 2_000]);
        let end = at(&term, 2, 0);
        assert_eq!(Selected::start(&term, end, SelectionKind::Line, ""), Err(LongLine));
        let top = Point { line: 0, col: 0 };
        let mut line = Selected::start(&term, top, SelectionKind::Line, "").unwrap();
        assert_eq!(line.extend(&term, end, ""), Err(LongLine));
        assert_eq!(line.selection.range().1.line, 0, "unchanged until the worker answers");
    }
}
