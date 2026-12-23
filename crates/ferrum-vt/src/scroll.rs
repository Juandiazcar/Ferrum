//! Scrolling, line insertion and deletion; rows that leave the top of the primary screen go to
//! the scrollback (`docs/02` §3.2).

use ferrum_scrollback::{LineRef, Scrollback};

use crate::codec::encode_row_prefix;
use crate::core::Core;
use crate::events::{Event, EventSink};
use crate::extras::Extras;
use crate::images::Rows;

impl<S: EventSink> Core<S> {
    /// Encodes row `y` of the primary grid into the scrollback.
    pub(crate) fn push_history_row(&mut self, y: usize) {
        if self.scrollback.config().max_lines() == 0 {
            // No history: the row is only counted, so that line numbers stay stable.
            let empty = LineRef { flags: ferrum_scrollback::LineFlags::NONE, text: "", runs: &[] };
            Self::store_history_line(
                &mut self.scrollback,
                &mut self.extras,
                &mut self.sink,
                &empty,
            );
            return;
        }
        let Some(row) = self.primary.grid.row(y) else { return };
        // Blanks after the last character are trimmed by the scrollback anyway, so only a
        // wrapped row (whose blanks are content) is encoded to its full width.
        let width = if row.is_wrapped() { row.len() } else { row.used_len() };
        let encoded = &mut self.scratch.line;
        encode_row_prefix(row, width, self.primary.grid.graphemes(), encoded);
        let line = LineRef { flags: row.flags(), text: encoded.text(), runs: &encoded.runs };
        Self::store_history_line(&mut self.scrollback, &mut self.extras, &mut self.sink, &line);
    }

    /// Pushes `line` into the scrollback.
    pub(crate) fn store_history(&mut self, line: &LineRef<'_>) {
        Self::store_history_line(&mut self.scrollback, &mut self.extras, &mut self.sink, line);
    }

    /// Pushes one line into the scrollback, recording its extra ids (`history_extras.rs`). A row
    /// over the scrollback's size limits (a full-width row of long clusters) is still stored and
    /// counted, its text clipped and without styles (`Scrollback::push_line`); the loss is
    /// logged, never fatal.
    fn store_history_line(
        scrollback: &mut Scrollback,
        extras: &mut Extras,
        sink: &mut S,
        line: &LineRef<'_>,
    ) {
        if let Err(error) = extras.history.push(scrollback, line) {
            tracing::warn!(%error, "scrollback stored a row clipped");
        }
        if let Some(event) = scrollback.take_event() {
            sink.event(Event::Scrollback(event));
        }
    }

    /// Scrolls the scroll region up by `n` rows. On the primary screen, when the region starts at
    /// the top of the screen, the rows that leave go to the scrollback.
    pub(crate) fn scroll_up(&mut self, n: usize) {
        let alt = self.alt_active();
        let region = self.screen().region;
        let count = n.min(region.height());
        let mut before = self.first_line();
        if !alt && region.top() == 0 {
            for y in 0..count {
                if !self.repaint_takes_row(y) {
                    self.push_history_row(y);
                }
            }
            // These rows are in the history, or will be: what a repaint takes is not new there
            // (`repaint.rs`).
            before = self.first_line().saturating_sub(u64::try_from(count).unwrap_or(0));
        }
        let blank = self.screen().cursor.pen.blank();
        self.screen_mut().grid.scroll_up(region.top(), region.bottom(), count, blank);
        self.images_scrolled((region.top(), region.bottom()), Rows::Up(count), before);
    }

    /// Scrolls the scroll region down by `n` rows.
    pub(crate) fn scroll_down(&mut self, n: usize) {
        let region = self.screen().region;
        let blank = self.screen().cursor.pen.blank();
        self.screen_mut().grid.scroll_down(region.top(), region.bottom(), n, blank);
        let before = self.first_line();
        self.images_scrolled((region.top(), region.bottom()), Rows::Down(n), before);
    }

    /// IL: inserts `n` blank rows at the cursor, inside the scroll region only.
    pub(crate) fn insert_lines(&mut self, n: usize) {
        let region = self.screen().region;
        let screen = self.screen_mut();
        if !region.contains(screen.cursor.y) {
            return;
        }
        let blank = screen.cursor.pen.blank();
        let y = screen.cursor.y;
        screen.grid.scroll_down(y, region.bottom(), n, blank);
        screen.cursor.x = 0;
        screen.cursor.wrap_pending = false;
        let before = self.first_line();
        self.images_scrolled((y, region.bottom()), Rows::Down(n), before);
    }

    /// DL: deletes `n` rows at the cursor, inside the scroll region only.
    pub(crate) fn delete_lines(&mut self, n: usize) {
        let region = self.screen().region;
        let screen = self.screen_mut();
        if !region.contains(screen.cursor.y) {
            return;
        }
        let blank = screen.cursor.pen.blank();
        let y = screen.cursor.y;
        screen.grid.scroll_up(y, region.bottom(), n, blank);
        screen.cursor.x = 0;
        screen.cursor.wrap_pending = false;
        let before = self.first_line();
        self.images_scrolled((y, region.bottom()), Rows::Up(n), before);
    }
}
