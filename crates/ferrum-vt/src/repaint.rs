//! A resize that the PTY answers with a repaint of the visible rows (`docs/11` §4 item 3,
//! ADR 0026 W6, Q-48): the repaint is reconciled with the history instead of trusted blindly.
//!
//! The backend's repaint (`CSI ?25l`, `CSI H`, the visible rows, then the cursor placed and
//! shown) rewrites the screen from its top row with the rows *its* viewport shows, and its
//! viewport can sit a row or two away from the terminal's when output and the resize cross.
//! Overwriting the screen then loses the rows above the repaint's first one, or keeps rows that
//! were already sent to the history.
//!
//! So when a resize expects a repaint, the rows of the primary screen before the resize are kept
//! (encoded as history lines), and the rows the resize or later output moves off the top are held
//! back from the history, refreshed as they leave. The repaint starts at a home with the cursor
//! hidden. While it paints, a row scrolled off the top is taken only when it is a copy of the
//! next kept row (the repaint's rows are kept rows, in order); any other row ends the repaint.
//! The repaint also ends when it places the cursor elsewhere or shows it. At its end, the row it
//! put at the top is looked up among the kept rows: the rows above it go to the history, the rest
//! are on the screen. Without a match the held rows go as a plain resize would have sent them.
//! Every kept row whose copy scrolled off goes too, so no row is lost.

use ferrum_scrollback::{LineFlags, LineRef};

use crate::codec::{Encoded, encode_row_prefix};
use crate::core::Core;
use crate::events::EventSink;
use crate::modes::Mode;

/// A primary row kept as the history line it would become.
#[derive(Debug, Default)]
pub(crate) struct KeptRow {
    flags: LineFlags,
    line: Encoded,
}

impl KeptRow {
    fn text(&self) -> &str {
        self.line.text().trim_end()
    }
}

/// A resize waiting for its repaint.
#[derive(Debug, Default)]
pub(crate) struct Repaint {
    /// The primary rows before the resize, top to bottom.
    rows: Vec<KeptRow>,
    /// How many of them have left the top of the screen since (held back from the history).
    held: usize,
    /// The repaint has started (its `CSI H` with the cursor hidden) and not ended.
    painting: bool,
    /// The last kept row whose copy, painted by the repaint, scrolled off the top.
    copied: Option<usize>,
}

impl Repaint {
    /// The rows that go to the history when the repaint ends with `top` on the screen's top row:
    /// the rows above the kept row showing it, else the held ones; never fewer than the kept
    /// rows whose copies scrolled off.
    fn rows_above(&self, top: Option<&str>) -> usize {
        let above = top.and_then(|top| self.matching(top)).unwrap_or(self.held);
        above.max(self.copied.map_or(0, |copied| copied.saturating_add(1)))
    }

    /// The kept row showing `text`: the one nearest to the rows held (the rows a plain resize
    /// would have sent to the history), so repeated lines pick the place the screen most likely
    /// shows.
    fn matching(&self, text: &str) -> Option<usize> {
        let matches = self.rows.iter().enumerate().filter(|(_, kept)| kept.text() == text);
        matches.map(|(index, _)| index).min_by_key(|index| index.abs_diff(self.held))
    }

    /// Whether a row of `text` scrolling off during the repaint is the copy of the next kept row.
    fn takes_copy(&mut self, text: &str) -> bool {
        let next = match self.copied {
            Some(copied) => Some(copied.saturating_add(1))
                .filter(|&next| self.rows.get(next).is_some_and(|kept| kept.text() == text)),
            None => Some(text).filter(|text| !text.is_empty()).and_then(|text| self.matching(text)),
        };
        if next.is_some() {
            self.copied = next;
        }
        next.is_some()
    }
}

impl<S: EventSink> Core<S> {
    /// Starts waiting for a repaint: keeps the primary rows before a resize. Not while the
    /// alternate screen is shown (the repaint is then of the alternate screen).
    pub(crate) fn expect_repaint(&mut self) {
        self.settle_repaint();
        if self.alt_active() {
            return;
        }
        let lines = self.primary.grid.lines();
        let mut rows = Vec::with_capacity(lines);
        for y in 0..lines {
            let mut kept = KeptRow::default();
            self.encode_kept(y, &mut kept);
            rows.push(kept);
        }
        self.repaint = Some(Box::new(Repaint { rows, ..Repaint::default() }));
    }

    /// Row `y` of the primary screen leaves its top: `true` when the repaint took it (held back
    /// as it is now, or a copy of a kept row painted by the repaint), so it does not go to the
    /// history now.
    pub(crate) fn repaint_takes_row(&mut self, y: usize) -> bool {
        let Some(mut repaint) = self.repaint.take() else { return false };
        if repaint.painting {
            let line = &mut self.scratch.line;
            if let Some(row) = self.primary.grid.row(y) {
                encode_row_prefix(row, row.used_len(), self.primary.grid.graphemes(), line);
            }
            if repaint.takes_copy(line.text().trim_end()) {
                self.repaint = Some(repaint);
                return true;
            }
            // Not one of the repaint's rows: the repaint is over, this row is new output.
            self.finish_repaint(&repaint);
            return false;
        }
        let Some(kept) = repaint.rows.get_mut(repaint.held) else {
            // More rows left than were kept: the repaint is not coming as expected.
            self.store_kept(&repaint.rows, repaint.held);
            return false;
        };
        // The row as it is now: output may have changed it since the resize.
        self.encode_kept(y, kept);
        repaint.held += 1;
        self.repaint = Some(repaint);
        true
    }

    /// Rows that left the top of the primary screen and are not in the history yet.
    pub(crate) fn held_rows(&self) -> u64 {
        let held = self.repaint.as_deref().map_or(0, |repaint| repaint.held);
        u64::try_from(held).unwrap_or(u64::MAX)
    }

    fn encode_kept(&self, y: usize, kept: &mut KeptRow) {
        let grid = &self.primary.grid;
        let Some(row) = grid.row(y) else { return };
        let width = if row.is_wrapped() { row.len() } else { row.used_len() };
        encode_row_prefix(row, width, grid.graphemes(), &mut kept.line);
        kept.flags = row.flags();
    }

    /// `CSI H` home: with the cursor hidden it starts the repaint.
    pub(crate) fn repaint_home(&mut self) {
        let hidden = !self.modes.contains(Mode::CURSOR_VISIBLE);
        let primary = !self.alt_active();
        if let Some(repaint) = self.repaint.as_deref_mut()
            && hidden
            && primary
        {
            repaint.painting = true;
        }
    }

    /// `CSI H` elsewhere than home: a repaint in progress ends (its last step places the cursor).
    pub(crate) fn repaint_cursor_moved(&mut self) {
        if self.repaint.as_deref().is_some_and(|repaint| repaint.painting) {
            self.end_repaint();
        }
    }

    /// The cursor is shown again: a repaint in progress ends.
    pub(crate) fn repaint_cursor_shown(&mut self) {
        if self.repaint.as_deref().is_some_and(|repaint| repaint.painting) {
            self.end_repaint();
        }
    }

    /// Ends the repaint in progress and reconciles it with the history.
    fn end_repaint(&mut self) {
        let before = self.scrollback.pushed_lines();
        if let Some(repaint) = self.repaint.take() {
            self.finish_repaint(&repaint);
            self.move_alt_images(before);
        }
    }

    fn finish_repaint(&mut self, repaint: &Repaint) {
        let top = self.encoded_top_row();
        let above = repaint.rows_above(top.as_deref());
        self.store_kept(&repaint.rows, above);
    }

    /// Sends the held rows to the history as a plain resize would have, and stops waiting.
    pub(crate) fn settle_repaint(&mut self) {
        let before = self.scrollback.pushed_lines();
        if let Some(repaint) = self.repaint.take() {
            let above = repaint.rows_above(None);
            self.store_kept(&repaint.rows, above);
            self.move_alt_images(before);
        }
    }

    /// The text of the primary screen's top row, when it has any.
    fn encoded_top_row(&mut self) -> Option<String> {
        let grid = &self.primary.grid;
        let row = grid.row(0)?;
        let line = &mut self.scratch.line;
        encode_row_prefix(row, row.used_len(), grid.graphemes(), line);
        let text = line.text().trim_end();
        (!text.is_empty()).then(|| text.to_owned())
    }

    /// Sends the first `count` of `rows` to the history. The images on them, and on the rows of the
    /// screen after them, have these numbers already ([`Core::first_line`]).
    fn store_kept(&mut self, rows: &[KeptRow], count: usize) {
        for kept in rows.iter().take(count) {
            let line = LineRef { flags: kept.flags, text: kept.line.text(), runs: &kept.line.runs };
            self.store_history(&line);
        }
    }
}
