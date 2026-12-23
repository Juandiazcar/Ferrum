//! Reading text under a selection: words, lines and the text to copy (FR-TERM-014).
//!
//! History rows are decoded from the scrollback and screen rows are read from the grid; both are
//! turned into the same [`RowView`] so that the rules (word characters, soft-wrapped rows joined
//! without a newline, trailing blanks dropped) are written once.

use std::sync::atomic::{AtomicBool, Ordering};

use ferrum_scrollback::{LineCursor, LineFlags};

use crate::cell::CellFlags;
use crate::events::EventSink;
use crate::limits::MAX_UTF8_BYTES;
use crate::selection::{Point, Selection, SelectionKind};
use crate::terminal::Terminal;
use crate::width::{cluster_width, clusters};

/// One cluster of a row: where it starts and how wide it is.
struct Cluster {
    text: String,
    col: usize,
    width: usize,
}

/// A row as a list of clusters.
struct RowView {
    clusters: Vec<Cluster>,
    wrapped: bool,
}

impl RowView {
    fn from_text(text: &str, wrapped: bool) -> Self {
        let mut col = 0;
        let mut found: Vec<Cluster> = Vec::new();
        for piece in clusters(text) {
            let width = cluster_width(piece);
            if width == 0 {
                if let Some(previous) = found.last_mut() {
                    previous.text.push_str(piece);
                }
                continue;
            }
            found.push(Cluster { text: piece.to_owned(), col, width });
            col += width;
        }
        Self { clusters: found, wrapped }
    }

    /// The index of the cluster that covers display column `col`.
    fn cluster_at(&self, col: usize) -> Option<usize> {
        self.clusters.iter().position(|c| (c.col..c.col + c.width).contains(&col))
    }

    /// Whether cluster `index` belongs to a word: letters, digits and `word_chars`.
    fn is_word(&self, index: usize, word_chars: &str) -> bool {
        self.clusters.get(index).is_some_and(|c| {
            c.text.chars().next().is_some_and(|ch| ch.is_alphanumeric() || word_chars.contains(ch))
        })
    }

    /// The text of the clusters that overlap columns `from..=to`, without trailing blanks unless
    /// the row is soft-wrapped into the next one.
    fn slice(&self, from: usize, to: usize) -> String {
        let mut text: String = self
            .clusters
            .iter()
            .filter(|c| c.col + c.width > from && c.col <= to)
            .map(|c| c.text.as_str())
            .collect();
        if !self.wrapped {
            text.truncate(text.trim_end_matches(' ').len());
        }
        text
    }
}

impl<S: EventSink> Terminal<S> {
    /// The stable line number of screen row `y` (see [`Point`]).
    pub fn screen_line(&self, y: usize) -> u64 {
        self.core.scrollback.pushed_lines().saturating_add(u64::try_from(y).unwrap_or(u64::MAX))
    }

    fn row_view(&self, line: u64) -> Option<RowView> {
        let screen_top = self.core.scrollback.pushed_lines();
        if line >= screen_top {
            let y = usize::try_from(line - screen_top).ok()?;
            return self.screen_row_view(y);
        }
        let index =
            usize::try_from(line.checked_sub(self.core.scrollback.dropped_lines())?).ok()?;
        let mut cursor = LineCursor::new();
        // A line that cannot be read back (spill I/O failure) counts as missing: selecting and
        // copying never fail, the text is just shorter.
        let decoded = self.core.scrollback.read_line(index, &mut cursor).ok().flatten()?;
        Some(RowView::from_text(&decoded.text, decoded.flags.contains(LineFlags::WRAPPED)))
    }

    fn screen_row_view(&self, y: usize) -> Option<RowView> {
        let grid = &self.core.screen().grid;
        let row = grid.row(y)?;
        let mut text = String::new();
        for cell in row
            .cells()
            .iter()
            .filter(|c| !c.flags().intersects(CellFlags::SPACER | CellFlags::LEADING_SPACER))
        {
            let mut buffer = [0; MAX_UTF8_BYTES];
            text.push_str(grid.cell_text(cell, &mut buffer));
        }
        Some(RowView::from_text(&text, row.is_wrapped()))
    }

    /// The word under `at` (a run of word characters, or of other characters), as a selection.
    /// Word characters are letters, digits and the characters of `word_chars` (the
    /// `terminal.word_characters` setting, `docs/09` §8).
    pub fn select_word(&self, at: Point, word_chars: &str) -> Selection {
        let plain = Selection::new(SelectionKind::Word, at);
        let Some(view) = self.row_view(at.line) else { return plain };
        let Some(index) = view.cluster_at(at.col) else { return plain };
        let class = view.is_word(index, word_chars);
        let mut first = index;
        while first > 0 && view.is_word(first - 1, word_chars) == class {
            first -= 1;
        }
        let mut last = index;
        while last + 1 < view.clusters.len() && view.is_word(last + 1, word_chars) == class {
            last += 1;
        }
        let (Some(start), Some(end)) = (view.clusters.get(first), view.clusters.get(last)) else {
            return plain;
        };
        Selection::between(
            SelectionKind::Word,
            Point { line: at.line, col: start.col },
            Point { line: at.line, col: end.col + end.width - 1 },
        )
    }

    /// The whole logical line under `at` (all the rows soft-wrapped together), as a selection;
    /// `None` when finding its ends takes reading more than `max_reads` rows: it must then be
    /// walked from a [`copy_source`](Self::copy_source) on another thread. The rows are read through one
    /// cursor, so a history chunk is decompressed once per direction, not once per row.
    pub fn select_logical_line(&self, at: Point, max_reads: u64) -> Option<Selection> {
        let mut cursor = LineCursor::new();
        let mut left = max_reads;
        logical_line(at, self.size().cols(), |line| {
            left = left.checked_sub(1)?;
            Some(self.is_wrapped(line, &mut cursor))
        })
    }

    /// Whether row `line` is soft-wrapped into the next one; `None` when there is no such row (or
    /// it cannot be read back, as in [`row_view`](Self::row_view)).
    fn is_wrapped(&self, line: u64, cursor: &mut LineCursor) -> Option<bool> {
        let screen_top = self.core.scrollback.pushed_lines();
        if line >= screen_top {
            let y = usize::try_from(line - screen_top).ok()?;
            return self.core.screen().grid.row(y).map(crate::row::Row::is_wrapped);
        }
        let index =
            usize::try_from(line.checked_sub(self.core.scrollback.dropped_lines())?).ok()?;
        let decoded = self.core.scrollback.read_line(index, cursor).ok().flatten()?;
        Some(decoded.flags.contains(LineFlags::WRAPPED))
    }

    /// The text to copy for `selection`: rows are separated by a newline, except where a row is
    /// soft-wrapped into the next one; trailing blanks of a row are dropped.
    pub fn selection_text(&self, selection: &Selection) -> String {
        self.selection_text_within(selection, usize::MAX).text
    }

    /// [`selection_text`](Self::selection_text) cut to at most `max_bytes` (on a character
    /// boundary): rows past the cap are not read, so a selection over the whole history costs
    /// at most the cap.
    pub fn selection_text_within(&self, selection: &Selection, max_bytes: usize) -> Copied {
        self.copy_source()
            .text_within(selection, max_bytes, &AtomicBool::new(false))
            .unwrap_or_default()
    }

    /// What a copy reads, taken now so the copy itself can run on another thread while the
    /// terminal goes on (`docs/02` §5: the daemon's worker): the history's chunk handles and a
    /// copy of the screen rows.
    pub fn copy_source(&self) -> CopySource {
        let rows = self.size().rows();
        CopySource {
            history: self.core.scrollback.snapshot(),
            first_line: self.core.scrollback.dropped_lines(),
            screen_top: self.core.scrollback.pushed_lines(),
            screen: (0..rows).filter_map(|y| self.screen_row_view(y)).collect(),
            cols: self.size().cols(),
        }
    }
}

/// The logical line around `at`: rows joined while `wrapped` says that a row continues into the
/// next one (`Some(None)`: no such row). `None` when `wrapped` gives up.
fn logical_line(
    at: Point,
    cols: usize,
    mut wrapped: impl FnMut(u64) -> Option<Option<bool>>,
) -> Option<Selection> {
    let (mut first, mut last) = (at.line, at.line);
    while first > 0 && wrapped(first - 1)? == Some(true) {
        first -= 1;
    }
    let mut goes_on = wrapped(last)? == Some(true);
    while goes_on && let Some(next) = last.checked_add(1) {
        let Some(is_wrapped) = wrapped(next)? else { break };
        (last, goes_on) = (next, is_wrapped);
    }
    Some(Selection::between(
        SelectionKind::Line,
        Point { line: first, col: 0 },
        Point { line: last, col: cols.saturating_sub(1) },
    ))
}

/// The rows a copy reads ([`Terminal::copy_source`]).
pub struct CopySource {
    history: ferrum_scrollback::HistorySnapshot,
    /// The stable line of history line 0.
    first_line: u64,
    /// The stable line of screen row 0.
    screen_top: u64,
    screen: Vec<RowView>,
    cols: usize,
}

impl std::fmt::Debug for CopySource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CopySource").field("lines", &self.history.len()).finish_non_exhaustive()
    }
}

impl CopySource {
    /// The text of `selection`, as [`Terminal::selection_text_within`]. The rows are read in
    /// order through one cursor, so each history chunk is decompressed (or read from the spill
    /// file) once for the whole copy, not once per line. `None` when `cancel` was set meanwhile
    /// (it is looked at before each row).
    pub fn text_within(
        &self,
        selection: &Selection,
        max_bytes: usize,
        cancel: &AtomicBool,
    ) -> Option<Copied> {
        let (start, end) = selection.range();
        let mut cursor = LineCursor::new();
        let mut out = String::new();
        let mut joined = false;
        // Only lines that exist: a selection may name any `u64`.
        let first = start.line.max(self.first_line);
        let screen_rows = u64::try_from(self.screen.len()).unwrap_or(u64::MAX);
        let last = end.line.min(self.screen_top.saturating_add(screen_rows).saturating_sub(1));
        for line in first..=last {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let Some((from, to)) = selection.row_span(line, self.cols) else { continue };
            let Some((text, wrapped)) =
                self.with_row(line, &mut cursor, |view| (view.slice(from, to), view.wrapped))
            else {
                continue;
            };
            if line != first && !joined {
                out.push('\n');
            }
            out.push_str(&text);
            joined = wrapped && selection.kind() != SelectionKind::Block;
            if out.len() > max_bytes {
                let mut cut = max_bytes;
                while !out.is_char_boundary(cut) {
                    cut -= 1;
                }
                out.truncate(cut);
                return Some(Copied { text: out, is_truncated: true });
            }
        }
        Some(Copied { text: out, is_truncated: false })
    }

    /// The whole logical line under `at`, as [`Terminal::select_logical_line`] without its limit.
    /// `None` when `cancel` was set meanwhile.
    pub fn select_logical_line(&self, at: Point, cancel: &AtomicBool) -> Option<Selection> {
        let mut cursor = LineCursor::new();
        logical_line(at, self.cols, |line| {
            (!cancel.load(Ordering::Relaxed)).then(|| self.is_wrapped(line, &mut cursor))
        })
    }

    /// As [`Terminal::is_wrapped`].
    fn is_wrapped(&self, line: u64, cursor: &mut LineCursor) -> Option<bool> {
        if line >= self.screen_top {
            let y = usize::try_from(line - self.screen_top).ok()?;
            return self.screen.get(y).map(|view| view.wrapped);
        }
        let index = usize::try_from(line.checked_sub(self.first_line)?).ok()?;
        let decoded = self.history.read_line(index, cursor).ok().flatten()?;
        Some(decoded.flags.contains(LineFlags::WRAPPED))
    }

    /// Runs `read` on row `line`, a screen row or a history line read through `cursor`.
    fn with_row<R>(
        &self,
        line: u64,
        cursor: &mut LineCursor,
        read: impl FnOnce(&RowView) -> R,
    ) -> Option<R> {
        if line >= self.screen_top {
            let y = usize::try_from(line - self.screen_top).ok()?;
            return self.screen.get(y).map(read);
        }
        let index = usize::try_from(line.checked_sub(self.first_line)?).ok()?;
        // A line that cannot be read back (spill I/O failure) counts as missing: copying never
        // fails, the text is just shorter.
        let decoded = self.history.read_line(index, cursor).ok().flatten()?;
        let view = RowView::from_text(&decoded.text, decoded.flags.contains(LineFlags::WRAPPED));
        Some(read(&view))
    }
}

/// The text of a selection ([`Terminal::selection_text_within`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Copied {
    /// The text.
    pub text: String,
    /// The selection held more than the cap: `text` is its beginning.
    pub is_truncated: bool,
}
