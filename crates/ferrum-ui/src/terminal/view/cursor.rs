//! The terminal cursor as the painter draws it, and the visible text for tests: its shape (hollow while the window is not
//! focused, `FR-TERM-017`) and its blinking. A blinking cursor blinks only while the window is
//! focused (`NFR-PERF-06`: no timer fires when idle and unfocused); `ferrum-app` runs the timer
//! at `appearance.cursor_blink_ms` while [`TerminalView::cursor_blinks`] says so.

use ferrum_proto::CursorShape as ProtoShape;
use ferrum_render::{Cursor, CursorShape};

use super::{TerminalView, ViewportCache, WindowFocus};

/// Which half of its blink a blinking cursor is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlinkPhase {
    /// Drawn.
    Shown,
    /// Not drawn.
    Hidden,
}

impl TerminalView {
    /// Whether the cursor blinks now: the program (or `appearance.cursor_blink`) asked for a
    /// blinking cursor, it is visible, the window has focus, and the session has a program.
    pub fn cursor_blinks(&self) -> bool {
        self.focus == WindowFocus::Focused
            && self.resolver.fade().is_none()
            && self.cache.as_ref().and_then(ViewportCache::cursor).is_some_and(|c| c.is_blinking)
    }

    /// Flips a blinking cursor between shown and hidden; `true` when the look changed (paint).
    pub fn blink(&mut self) -> bool {
        if !self.cursor_blinks() {
            let changed = self.blink == BlinkPhase::Hidden;
            self.blink = BlinkPhase::Shown;
            return changed;
        }
        self.blink = match self.blink {
            BlinkPhase::Shown => BlinkPhase::Hidden,
            BlinkPhase::Hidden => BlinkPhase::Shown,
        };
        true
    }

    /// The text of the visible rows, one line per row, trailing blanks trimmed (the test script
    /// of `ferrum-app` waits for text with it).
    pub fn screen_text(&self, out: &mut String) {
        use ferrum_render::{CellText, Rows as _};
        out.clear();
        let Some(cache) = &self.cache else { return };
        for y in 0..cache.size().rows {
            let Some(row) = cache.row(y) else { continue };
            for cell in row.cells {
                match cell.text {
                    CellText::Char(ch) => out.push(ch),
                    CellText::Cluster { start, len } => {
                        let (start, len) = (start as usize, len as usize);
                        out.push_str(row.clusters.get(start..start + len).unwrap_or_default());
                    }
                    CellText::Empty => out.push(' '),
                }
            }
            let trimmed = out.trim_end_matches(' ').len();
            out.truncate(trimmed);
            out.push('\n');
        }
    }

    pub(super) fn cursor(&self, cache: &ViewportCache) -> Option<Cursor> {
        let cursor = cache.cursor()?;
        if self.blink == BlinkPhase::Hidden && self.cursor_blinks() {
            return None;
        }
        let colors = self.resolver.colors();
        let shape = match (self.focus, cursor.shape) {
            (WindowFocus::Unfocused, _) => CursorShape::Hollow,
            (_, ProtoShape::Underline) => CursorShape::Underline,
            (_, ProtoShape::Bar) => CursorShape::Bar,
            _ => CursorShape::Block,
        };
        Some(Cursor {
            col: cursor.col,
            row: cursor.row,
            shape,
            color: self.resolver.faded(colors.cursor),
            text_color: self.resolver.faded(colors.cursor_text),
        })
    }
}
