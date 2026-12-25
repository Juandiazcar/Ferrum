//! Search over a session's history and screen (FR-TERM-015), run on the worker over immutable
//! handles while the session keeps running (`docs/02` §5): a [`HistorySnapshot`] of the
//! scrollback and a copy of the screen rows, taken when the search starts.
//!
//! Rows soft-wrapped into each other (`LineFlags::WRAPPED`) are joined into one logical line
//! before matching, so a match that crosses a wrap is found; every match is mapped back to the
//! cells it covers. Rows are read one at a time through one decode cursor. A logical line is
//! matched in windows of at most 64 KiB (`docs/03` §3 rule 4: memory is bounded whatever the
//! input): consecutive windows overlap by 4 KiB, so only a match longer than the overlap that
//! crosses a window edge can be missed or cut; each window also keeps a few bytes of text before
//! it, so `^`, `\b` and `\B` see the real neighbors at its start. A regular expression is compiled
//! on the worker with bounded program and DFA sizes. The search keeps the newest
//! [`MAX_LIST_ITEMS`] matches, the ones nearest to the live screen.
//!
//! Between its steps, a few milliseconds at most, a search asks its caller whether to stop
//! (`docs/05` §5): the worker does the other work that waits meanwhile, and the search goes on
//! where it was.

mod stepped;

use std::collections::VecDeque;
use std::ops::Range;

use ferrum_proto::{MAX_LIST_ITEMS, Point, SearchMatch, SearchOptions};
use ferrum_scrollback::{CaseMode, HistorySnapshot, LineCursor, LineFlags, LiteralMatcher};
use ferrum_vt::{CellFlags, EventSink, Mode, Terminal};

use self::stepped::Stepped;
use crate::encode::clamp_u16;

/// Bytes of the longest UTF-8 scalar.
const UTF8_MAX_BYTES: usize = 4;
/// Most text of one logical line matched at once: 64 rows of the widest grid (1 024 columns) in
/// 4-byte scalars would be 256 KiB; a quarter of that keeps the search's memory far below one
/// session's allowance (`docs/03` §2) while normal lines (a few rows) fit whole.
const WINDOW_BYTES: usize = 64 * 1_024;
/// The part of a window kept from its end at the start of the next: longer than any literal the UI
/// takes (1 KiB).
const OVERLAP_BYTES: usize = 4 * 1_024;
/// Comparisons of a literal's scalars in one step: a few milliseconds.
const LITERAL_STEP: usize = 1_024 * 1_024;
/// Text kept before a window's first byte for the assertions that look back (`\b`, `\B`,
/// `^`): one scalar is enough, four cover any cluster's first scalar.
const CONTEXT_BYTES: usize = 4 * UTF8_MAX_BYTES;
/// Largest compiled regular expression and lazy DFA cache: 1 MiB each keeps a search far within
/// the daemon's 2 MB reserve (`docs/03` §2); an expression that needs more is refused.
const REGEX_SIZE_LIMIT: usize = 1_024 * 1_024;
const REGEX_DFA_SIZE_LIMIT: usize = 1_024 * 1_024;
/// Largest product of an expression's size and the length of a text that `regex` looks through in
/// one step: up to here one look took 11 ms at most. It covers a full window for plain words, and
/// lines of 1 500 bytes for one with several `\w`; past it the text is matched byte by byte.
const REGEX_LOOK: usize = 64 * 1_024 * 1_024;

/// How a query matches text.
pub enum Matcher {
    /// A literal, with the case toggle.
    Literal(LiteralMatcher),
    /// A regular expression (Unicode case folding when case-insensitive).
    Regex {
        /// Matches in one step what is short for its size, faster.
        whole: regex::Regex,
        /// Matches the rest.
        stepped: Stepped,
    },
}

impl Matcher {
    /// The matcher for a query; `None` for an invalid or too large regular expression.
    pub fn new(query: &str, options: SearchOptions) -> Option<Self> {
        if !options.is_regex {
            let case =
                if options.is_case_sensitive { CaseMode::Sensitive } else { CaseMode::Insensitive };
            return Some(Self::Literal(LiteralMatcher::new(query, case)));
        }
        let whole = regex::RegexBuilder::new(query)
            .case_insensitive(!options.is_case_sensitive)
            .size_limit(REGEX_SIZE_LIMIT)
            .dfa_size_limit(REGEX_DFA_SIZE_LIMIT)
            .build()
            .ok()?;
        let stepped = Stepped::new(query, options, REGEX_SIZE_LIMIT)?;
        Some(Self::Regex { whole, stepped })
    }

    /// Adds the non-empty matches in `text` that start at or after byte `from` to `out`; the text
    /// before `from` is context for the assertions only. Returns once `stop` says so, which is
    /// asked at every step: one match or one byte for an expression ([`REGEX_LOOK`]),
    /// [`LITERAL_STEP`] comparisons for a literal.
    fn find_from(
        &self,
        text: &str,
        from: usize,
        out: &mut Vec<Range<usize>>,
        stop: &mut dyn FnMut() -> bool,
    ) {
        let mut scratch = None;
        let mut at = from;
        while at < text.len() && !stop() {
            let found = match self {
                Self::Literal(literal) => {
                    let starts = (LITERAL_STEP / literal.len().max(1)).max(1);
                    let end = text.ceil_char_boundary(at.saturating_add(starts));
                    at = literal.find_starting(text, at..end, out);
                    continue;
                }
                Self::Regex { whole, stepped }
                    if stepped.size().saturating_mul(text.len()) <= REGEX_LOOK =>
                {
                    whole.find_at(text, at).map(|found| found.range())
                }
                Self::Regex { stepped, .. } => {
                    let scratch = scratch.get_or_insert_with(|| stepped.scratch());
                    stepped.find_at(text, at, scratch, stop)
                }
            };
            let Some(found) = found else { return };
            at = found.end;
            if found.is_empty() {
                at = text.ceil_char_boundary(at.saturating_add(1)); // moves on by one scalar
            } else {
                out.push(found);
            }
        }
    }
}

/// The result of a search.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The matches, oldest first: the newest [`MAX_LIST_ITEMS`] at most.
    pub matches: VecDeque<SearchMatch>,
    /// Older matches exist than the ones returned.
    pub is_truncated: bool,
}

/// One screen row as text: its clusters back to back and the column of each.
#[derive(Debug, Default)]
struct ScreenRow {
    text: String,
    starts: Vec<(usize, u16)>,
    wrapped: bool,
}

/// What a search reads: the history at one moment and a copy of the screen.
pub struct SearchInput {
    history: HistorySnapshot,
    /// History rows searched.
    history_lines: usize,
    screen: Vec<ScreenRow>,
    cols: usize,
}

impl SearchInput {
    /// Takes the history handles and copies the screen of `term` (a few KiB). On the alternate
    /// screen only the screen is searched: the history does not scroll into view there.
    pub fn of<S: EventSink>(term: &Terminal<S>) -> Self {
        let grid = term.grid();
        let mut utf8 = [0; UTF8_MAX_BYTES];
        let screen = (0..grid.lines())
            .map(|y| {
                let mut row = ScreenRow::default();
                let Some(cells) = grid.row(y) else { return row };
                for (col, cell) in cells.cells().iter().take(cells.used_len()).enumerate() {
                    if !cell.flags().contains(CellFlags::SPACER) {
                        row.starts.push((row.text.len(), clamp_u16(col)));
                        row.text.push_str(grid.cell_text(cell, &mut utf8));
                    }
                }
                row.wrapped = cells.is_wrapped();
                row
            })
            .collect();
        let is_alternate = term.modes().contains(Mode::ALT_SCREEN);
        let history_lines = if is_alternate { 0 } else { term.scrollback().len() };
        Self { history: term.scrollback().snapshot(), history_lines, screen, cols: grid.cols() }
    }
}

/// One logical line being assembled: its text and, per cluster, where it starts in the text and
/// which cell it is.
#[derive(Default)]
struct Logical {
    text: String,
    cells: Vec<(usize, Point)>,
    ranges: Vec<Range<usize>>,
    /// Bytes before this are context from the previous window, already searched.
    from: usize,
}

impl Logical {
    fn push(&mut self, cluster: &str, at: Point) {
        self.cells.push((self.text.len(), at));
        self.text.push_str(cluster);
    }

    /// The cell holding byte `offset`, and the cell after the one holding byte `end - 1`.
    fn span(&self, range: &Range<usize>) -> Option<SearchMatch> {
        let index = |offset: usize| self.cells.partition_point(|(start, _)| *start <= offset);
        let first = self.cells.get(index(range.start).checked_sub(1)?)?.1;
        let last = self.cells.get(index(range.end.checked_sub(1)?).checked_sub(1)?)?.1;
        Some(SearchMatch {
            start: first,
            end: Point { line: last.line, col: last.col.saturating_add(1) },
        })
    }

    /// Drops the text before cluster `keep` (a window moved on); the next search starts at
    /// byte `edge` of the old text.
    fn keep_from(&mut self, keep: usize, edge: usize) {
        let Some(&(cut, _)) = self.cells.get(keep) else {
            self.clear();
            return;
        };
        self.text.drain(..cut);
        self.cells.drain(..keep);
        for (start, _) in &mut self.cells {
            *start -= cut;
        }
        self.from = edge.saturating_sub(cut);
    }

    fn clear(&mut self) {
        self.text.clear();
        self.cells.clear();
        self.from = 0;
    }
}

/// The search in progress.
struct Search<'a> {
    matcher: &'a Matcher,
    stop: &'a mut dyn FnMut() -> bool,
    logical: Logical,
    found: Found,
}

impl Search<'_> {
    /// Matches the whole logical line and starts the next one.
    fn finish(&mut self) {
        self.match_until(usize::MAX);
        self.logical.clear();
    }

    /// When the window is full: matches it, reporting the matches that start before the overlap,
    /// and keeps the overlap for the next window.
    fn slide(&mut self) {
        if self.logical.text.len() < WINDOW_BYTES {
            return;
        }
        let cells = &self.logical.cells;
        let cut = self.logical.text.len() - OVERLAP_BYTES;
        let overlap = cells.partition_point(|(start, _)| *start < cut);
        let edge = cells.get(overlap).map_or(usize::MAX, |(start, _)| *start);
        let context =
            cells.partition_point(|(start, _)| *start < edge.saturating_sub(CONTEXT_BYTES));
        let end = self.match_until(edge);
        self.logical.keep_from(context, edge.max(end));
    }

    /// Reports the matches that start in this window and before byte `edge`; returns where the
    /// last of them ends.
    fn match_until(&mut self, edge: usize) -> usize {
        let mut ranges = std::mem::take(&mut self.logical.ranges);
        ranges.clear();
        let Logical { text, from, .. } = &self.logical;
        self.matcher.find_from(text, *from, &mut ranges, self.stop);
        let mut end = 0;
        for range in ranges.iter().filter(|range| range.start < edge) {
            end = range.end;
            let Some(found) = self.logical.span(range) else { continue };
            if self.found.matches.len() == MAX_LIST_ITEMS {
                self.found.matches.pop_front();
                self.found.is_truncated = true;
            }
            self.found.matches.push_back(found);
        }
        self.logical.ranges = ranges;
        end
    }
}

/// Searches the history (oldest first) and then the screen.
///
/// `stop` is asked between rows and between the steps in one; once it says so, the matches found so
/// far are returned.
pub fn search(input: &SearchInput, matcher: &Matcher, stop: &mut dyn FnMut() -> bool) -> Found {
    let mut search = Search { matcher, stop, logical: Logical::default(), found: Found::default() };
    let history = input.history_lines;
    let mut cursor = LineCursor::new();
    let top = -i64::try_from(history).unwrap_or(i64::MAX);
    for index in 0..history.saturating_add(input.screen.len()) {
        if (search.stop)() {
            break;
        }
        let line = top.saturating_add(i64::try_from(index).unwrap_or(i64::MAX));
        let line = i32::try_from(line).unwrap_or(i32::MIN);
        let wrapped = match index.checked_sub(history) {
            None => history_row(input, (index, line), &mut cursor, &mut search.logical),
            Some(y) => screen_row(input, y, line, &mut search.logical),
        };
        if wrapped {
            search.slide();
        } else {
            search.finish();
        }
    }
    search.finish();
    search.found
}

/// Appends history row `index`; returns whether it wraps into the next row.
fn history_row(
    input: &SearchInput,
    (index, line): (usize, i32),
    cursor: &mut LineCursor,
    logical: &mut Logical,
) -> bool {
    let Ok(Some(decoded)) = input.history.read_line(index, cursor) else { return false };
    let mut col = 0;
    for cluster in ferrum_vt::clusters(&decoded.text) {
        logical.push(cluster, Point { line, col });
        col = col.saturating_add(if ferrum_vt::cluster_width(cluster) > 1 { 2 } else { 1 });
    }
    let wrapped = decoded.flags.contains(LineFlags::WRAPPED);
    if wrapped {
        pad(logical, Point { line, col }, input.cols);
    }
    wrapped
}

/// Appends screen row `y`; returns whether it wraps into the next row.
fn screen_row(input: &SearchInput, y: usize, line: i32, logical: &mut Logical) -> bool {
    let Some(row) = input.screen.get(y) else { return false };
    let ends = row.starts.iter().skip(1).map(|(start, _)| *start).chain([row.text.len()]);
    let mut next = 0;
    for (&(start, col), end) in row.starts.iter().zip(ends) {
        logical.push(row.text.get(start..end).unwrap_or(" "), Point { line, col });
        next = col.saturating_add(1);
    }
    if row.wrapped {
        pad(logical, Point { line, col: next }, input.cols);
    }
    row.wrapped
}

/// A wrapped row's trailing blanks were trimmed; they are part of the logical line.
fn pad(logical: &mut Logical, from: Point, cols: usize) {
    for col in from.col..clamp_u16(cols) {
        logical.push(" ", Point { line: from.line, col });
    }
}

#[cfg(test)]
mod tests;
