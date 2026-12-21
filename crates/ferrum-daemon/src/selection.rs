//! A client's selection in one session (`FR-TERM-014`, protocol 1.4). The daemon holds it, in the
//! terminal's stable line numbers (`ferrum_vt::Point`), so it stays on its text while output
//! scrolls; the client gets the cells to paint (`DaemonMessage::Selection`) in the line
//! coordinates of the frame sent just before them, and the text to copy (`SelectionText`). The
//! points a client sends are in the coordinates of the last frame it got, which may be older
//! than the terminal (frames are coalesced, and skipped for a congested client): they are
//! converted with the top line of that frame (`View::screen_top`), not the terminal's own.
//!
//! A double-click selects a word (the `terminal.word_characters` setting) and a triple-click a
//! logical line; dragging after either extends by whole words or lines. A selection ends when
//! the screen it was made on is left (the alternate screen) or the terminal is resized (a reflow
//! renumbers the lines).

use ferrum_proto::{SelectionKind, SelectionShape, SelectionSpan};
use ferrum_vt::{Mode, Point, Selection, SelectionKind as VtKind};

use crate::encode::Term;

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
    /// A selection started at `at` (protocol coordinates of a frame whose top row is stable
    /// line `top`) with `kind`.
    pub(crate) fn start(
        (term, top): (&Term, u64),
        at: ferrum_proto::Point,
        kind: SelectionKind,
        word_chars: &str,
    ) -> Self {
        let point = to_stable(top, at);
        let selection = match kind {
            SelectionKind::Word => term.select_word(point, word_chars),
            SelectionKind::Line => term.select_logical_line(point),
            SelectionKind::Block => Selection::new(VtKind::Block, point),
            _ => Selection::new(VtKind::Simple, point),
        };
        Self { selection, origin: selection.range(), screen: screen_of(term) }
    }

    /// Moves the end to `at` (as in [`start`](Self::start)): by cells, or by whole words or
    /// lines for those kinds.
    pub(crate) fn extend(
        &mut self,
        (term, top): (&Term, u64),
        at: ferrum_proto::Point,
        word_chars: &str,
    ) {
        let point = to_stable(top, at);
        let kind = self.selection.kind();
        let unit = match kind {
            VtKind::Word => term.select_word(point, word_chars).range(),
            VtKind::Line => term.select_logical_line(point).range(),
            _ => return self.selection.update(point),
        };
        let (first, last) = self.origin;
        self.selection = if point < first {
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

/// A protocol point (line 0 is the top screen row, stable line `top`; negative lines are in the
/// history) as a stable line number; lines before the first one ever written are line 0.
fn to_stable(top: u64, at: ferrum_proto::Point) -> Point {
    let top = i64::try_from(top).unwrap_or(i64::MAX);
    let line = u64::try_from(top.saturating_add(i64::from(at.line))).unwrap_or(0);
    Point { line, col: usize::from(at.col) }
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

    const fn at(line: i32, col: u16) -> ferrum_proto::Point {
        ferrum_proto::Point { line, col }
    }

    fn linear(start: (i32, u16), end: (i32, u16)) -> SelectionSpan {
        SelectionSpan {
            start: at(start.0, start.1),
            end: at(end.0, end.1),
            shape: SelectionShape::Linear,
        }
    }

    #[test]
    fn a_selection_stays_on_its_text_while_output_scrolls() {
        let mut term = term(b"one\r\ntwo\r\nthree");
        let mut selected =
            Selected::start((&term, term.screen_line(0)), at(1, 0), SelectionKind::Simple, WORDS);
        selected.extend((&term, term.screen_line(0)), at(2, 2), WORDS);
        assert_eq!(selected.span(&term), Some(linear((1, 0), (2, 2))));
        term.parse(b"\r\nfour\r\nfive");
        assert_eq!(selected.span(&term), Some(linear((-1, 0), (0, 2))), "two lines up");
        let text = term.selection_text(selected.current(&term).unwrap());
        assert_eq!(text, "two\nthr");
    }

    /// A-05: a client that got its last frame before more output scrolled selects the text it
    /// showed, not the text now at those rows.
    #[test]
    fn a_lagging_client_selects_the_text_of_the_frame_it_saw() {
        let mut term = term(b"one\r\ntwo\r\nthree");
        let seen_top = term.screen_line(0);
        term.parse(b"\r\nfour\r\nfive");
        let mut selected = Selected::start((&term, seen_top), at(1, 0), SelectionKind::Simple, "");
        selected.extend((&term, seen_top), at(1, 2), "");
        assert_eq!(term.selection_text(selected.current(&term).unwrap()), "two");
        let now = Selected::start((&term, term.screen_line(0)), at(1, 0), SelectionKind::Line, "");
        assert_eq!(term.selection_text(now.current(&term).unwrap()), "four");
    }

    #[test]
    fn words_and_lines_extend_whole_in_both_directions() {
        let term = term(b"alpha beta gamma");
        let mut word =
            Selected::start((&term, term.screen_line(0)), at(0, 7), SelectionKind::Word, WORDS);
        assert_eq!(word.span(&term), Some(linear((0, 6), (0, 9))));
        word.extend((&term, term.screen_line(0)), at(0, 12), WORDS);
        assert_eq!(word.span(&term), Some(linear((0, 6), (0, 15))));
        word.extend((&term, term.screen_line(0)), at(0, 1), WORDS);
        assert_eq!(word.span(&term), Some(linear((0, 0), (0, 9))), "back over alpha");
        let line =
            Selected::start((&term, term.screen_line(0)), at(0, 3), SelectionKind::Line, WORDS);
        assert_eq!(line.span(&term), Some(linear((0, 0), (0, 19))));
    }

    #[test]
    fn a_block_is_a_rectangle_and_ends_when_the_screen_changes() {
        let mut term = term(b"abcdef\r\nghijkl");
        let mut block =
            Selected::start((&term, term.screen_line(0)), at(1, 4), SelectionKind::Block, WORDS);
        block.extend((&term, term.screen_line(0)), at(0, 1), WORDS);
        let span = block.span(&term).unwrap();
        assert_eq!((span.start, span.end, span.shape), (at(0, 1), at(1, 4), SelectionShape::Block));
        assert_eq!(term.selection_text(block.current(&term).unwrap()), "bcde\nhijk");
        term.parse(b"\x1b[?1049h");
        assert_eq!(block.span(&term), None, "the alternate screen has other text");
    }

    #[test]
    fn far_points_saturate() {
        let term = term(b"x");
        let selected = Selected::start(
            (&term, term.screen_line(0)),
            at(i32::MIN, u16::MAX),
            SelectionKind::Simple,
            "",
        );
        let span = selected.span(&term).unwrap();
        assert_eq!(span.start, at(0, u16::MAX), "clamped to the first line");
    }
}
