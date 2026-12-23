//! The viewport cache (`docs/02` §1, `docs/03` §2 "viewport caches … encoded rows only"): the
//! visible rows of one attached session. The screen rows are kept encoded (`EncodedRows`); the
//! rows on view, and only those, are decoded into the painter's cells (`RowGrid`), which the
//! painter borrows. The UI holds only what it shows, never the whole history (`docs/03` §3
//! rule 2).
//!
//! Scrolled back by `offset` lines, row `y` of the view shows screen row `y - offset` when that
//! is not negative, else history row `offset - y - 1` (history row 0 is the line just above the
//! screen). The daemon answers `Scroll` with a `HistoryWindow` (protocol 1.2): the rows of the
//! scroll position from a `u32` start and the history's length, which bounds the scroll. History
//! rows are kept only while on view: rows scrolled into view are blank until the daemon's reply,
//! and screen rows scrolled back into view are decoded again from their encoding. So the cache
//! holds one decoded screen and the encoded screen rows, live or scrolled back (`docs/03` §2:
//! viewport caches 1.5 MB for 4 sessions).

use ferrum_proto::{
    Cursor, Damage, Modes, ProtoError, RowBlock, RowRegion, SessionId, Snapshot, TerminalModes,
    Viewport,
};
use ferrum_render::{Row, Rows};

use super::colors::{Resolver, ScreenVideo};
use super::encoded::EncodedRows;
use super::grid::RowGrid;
use super::links::WrappedRows;

/// The visible screen of one session.
#[derive(Debug)]
pub struct ViewportCache {
    session: SessionId,
    size: Viewport,
    /// The screen rows, encoded.
    screen: EncodedRows,
    /// The rows on view, decoded: screen and history rows per the scroll offset.
    view: RowGrid,
    /// Lines scrolled back from the live screen.
    offset: u32,
    /// The history length, from the last `HistoryWindow`.
    history_end: Option<u32>,
    /// A `HistoryWindow` moved the view back to the history's end: ask for its rows again once
    /// the reply is complete.
    snapped: Snapped,
    cursor: Cursor,
    modes: TerminalModes,
    /// A `Damage` or `Snapshot` with `has_more` was applied: the frame is not complete yet.
    is_partial: bool,
    /// The rows were resolved with other default colors than the current ones.
    is_stale: bool,
}

/// Whether a reply moved the view back to the history's end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Snapped {
    No,
    /// The rows scrolled out by earlier replies must be asked for again.
    ToEnd,
}

/// The header of a `HistoryWindow` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowHeader {
    /// History row of the block's row 0.
    pub start: u32,
    /// The history's length.
    pub total: u32,
    /// More parts of the same reply follow.
    pub has_more: bool,
}

/// What a message left the view in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameState {
    /// The frame is complete: paint.
    Complete,
    /// More messages of the same frame follow (`has_more`).
    Partial,
    /// Every default color changed (reverse video, DECSCNM) and the daemon does not resend rows
    /// for a mode: ask for a fresh snapshot (attach again).
    Stale,
    /// The view is scrolled back and its history rows moved (new output, or a reply that ended
    /// the history): ask for the history rows of the scroll position again.
    Refetch,
}

impl ViewportCache {
    /// The cache of `snapshot`'s session, filled from it.
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row (the daemon is trusted, but nothing panics).
    pub fn from_snapshot(snapshot: &Snapshot, resolver: &mut Resolver) -> Result<Self, ProtoError> {
        let mut cache = Self {
            session: snapshot.session_id,
            size: snapshot.viewport,
            screen: EncodedRows::default(),
            view: RowGrid::default(),
            offset: 0,
            history_end: None,
            snapped: Snapped::No,
            cursor: snapshot.cursor,
            modes: snapshot.modes,
            is_partial: false,
            is_stale: false,
        };
        cache.apply_snapshot(snapshot, resolver)?;
        Ok(cache)
    }

    /// The session shown.
    pub fn session(&self) -> SessionId {
        self.session
    }

    /// The grid size.
    pub fn size(&self) -> Viewport {
        self.size
    }

    /// The cursor, when it is on the visible rows.
    pub fn cursor(&self) -> Option<Cursor> {
        let row = u32::from(self.cursor.row).checked_add(self.offset)?;
        let row = u16::try_from(row).ok().filter(|&row| row < self.size.rows)?;
        self.cursor.is_visible.then_some(Cursor { row, ..self.cursor })
    }

    /// The terminal modes (for input encoding).
    pub fn modes(&self) -> TerminalModes {
        self.modes
    }

    /// Lines scrolled back.
    pub fn offset(&self) -> u32 {
        self.offset
    }

    /// Replaces everything with `snapshot` (the live screen, not scrolled).
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row.
    pub fn apply_snapshot(
        &mut self,
        snapshot: &Snapshot,
        resolver: &mut Resolver,
    ) -> Result<FrameState, ProtoError> {
        self.set_modes(snapshot.modes, resolver);
        self.size = snapshot.viewport;
        self.screen.reset(self.size.cols, self.size.rows);
        self.view.reset(self.size.cols, self.size.rows, resolver);
        (self.offset, self.history_end, self.snapped) = (0, None, Snapped::No);
        self.is_stale = false;
        self.cursor = snapshot.cursor;
        self.is_partial = snapshot.has_more;
        self.write_screen(&snapshot.rows, resolver)?;
        Ok(self.state())
    }

    /// Whether the cache's last frame is still waiting for messages (`has_more`).
    pub fn is_partial(&self) -> bool {
        self.is_partial
    }

    /// Applies a `Rows` message. The screen rows of a split snapshot complete it with its last
    /// row (the daemon sends every screen row in order).
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row.
    pub fn apply_rows(
        &mut self,
        region: RowRegion,
        block: &RowBlock,
        resolver: &Resolver,
    ) -> Result<FrameState, ProtoError> {
        let last_row = self.size.rows.saturating_sub(1);
        let mut completes = false;
        for row in block.rows() {
            let (y, cells) = row?;
            completes |= y == last_row;
            match region {
                RowRegion::History => self.write_history(u32::from(y), cells, resolver)?,
                _ => self.write_screen_row(y, cells, resolver)?,
            }
        }
        if region == RowRegion::Screen && completes {
            self.is_partial = false;
        }
        Ok(self.state())
    }

    /// Applies a `HistoryWindow`: rows `start ..` of the history and its length `total`, which
    /// bounds the scroll. A window past the end moves the view back to the end; the rows earlier
    /// replies filled there may have scrolled out meanwhile, so once the reply is complete the
    /// view asks for them again ([`FrameState::Refetch`]).
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row.
    pub fn apply_window(
        &mut self,
        header: WindowHeader,
        block: &RowBlock,
        resolver: &Resolver,
    ) -> Result<FrameState, ProtoError> {
        self.history_end = Some(header.total);
        if self.offset > header.total {
            self.scroll_to(header.total, resolver)?;
            self.snapped = Snapped::ToEnd;
        }
        for row in block.rows() {
            let (y, cells) = row?;
            self.write_history(header.start.saturating_add(u32::from(y)), cells, resolver)?;
        }
        if header.has_more {
            return Ok(FrameState::Partial);
        }
        let snapped = std::mem::replace(&mut self.snapped, Snapped::No);
        Ok(match (self.state(), snapped) {
            (FrameState::Complete, Snapped::ToEnd) => FrameState::Refetch,
            (state, _) => state,
        })
    }

    /// The OSC 8 hyperlink at column `col` of view row `y`: its URI, first and last columns.
    pub(crate) fn link(&self, y: u16, col: u16) -> Option<(&str, u16, u16)> {
        self.view.link(y, col)
    }

    /// Heap bytes the cache holds (`docs/03` §2 viewport caches).
    pub fn heap_bytes(&self) -> usize {
        self.screen.heap_bytes() + self.view.heap_bytes()
    }

    /// Applies one `Damage` message: scroll, rows, cursor, modes.
    ///
    /// # Errors
    /// [`ProtoError`] for a malformed row.
    pub fn apply_damage(
        &mut self,
        damage: &Damage,
        resolver: &mut Resolver,
    ) -> Result<FrameState, ProtoError> {
        let delta = i64::from(damage.scroll_delta);
        self.screen.shift(delta);
        if let Some(modes) = damage.modes {
            self.set_modes(modes, resolver);
        }
        let mut state = None;
        if self.offset == 0 {
            self.view.shift(delta, resolver);
        } else if damage.scroll_delta > 0 {
            // The new lines pushed the history down: stay on the same lines (anchored), which
            // the view already shows.
            let lines = damage.scroll_delta.unsigned_abs();
            self.offset = self.offset.saturating_add(lines);
            self.history_end = self.history_end.map(|end| end.saturating_add(lines));
            state = Some(FrameState::Refetch);
        } else if damage.scroll_delta < 0 {
            self.redraw_screen_rows(0, resolver)?;
        }
        self.write_screen(&damage.rows, resolver)?;
        self.cursor = damage.cursor;
        self.is_partial = damage.has_more;
        Ok(state.filter(|_| !self.is_stale).unwrap_or_else(|| self.state()))
    }

    /// Scrolls the view back by `lines` (negative: toward the live screen) and returns the new
    /// offset, which the caller sends to the daemon (`Scroll`). The alternate screen has no
    /// history, so it stays at 0.
    ///
    /// # Errors
    /// [`ProtoError`] when a screen row brought back into view does not decode.
    pub fn scroll_by(&mut self, lines: i64, resolver: &Resolver) -> Result<u32, ProtoError> {
        let wanted = i64::from(self.offset).saturating_add(lines).max(0);
        let mut offset = u32::try_from(wanted).unwrap_or(u32::MAX);
        if self.modes.modes.contains(Modes::ALT_SCREEN) {
            offset = 0;
        }
        if let Some(end) = self.history_end {
            offset = offset.min(end);
        }
        self.scroll_to(offset, resolver)?;
        Ok(offset)
    }

    /// Moves the view to `offset`: the rows on view move with it, history rows brought into view
    /// are blank until the daemon's reply, and screen rows brought into view are decoded again.
    fn scroll_to(&mut self, offset: u32, resolver: &Resolver) -> Result<(), ProtoError> {
        let delta = i64::from(self.offset) - i64::from(offset);
        self.view.shift(delta, resolver);
        self.offset = offset;
        if let Ok(toward_live @ 1..) = u32::try_from(delta) {
            let exposed = u32::from(self.size.rows).saturating_sub(toward_live);
            self.redraw_screen_rows(exposed, resolver)?;
        }
        Ok(())
    }

    /// Decodes the screen rows on view from view row `from` down.
    fn redraw_screen_rows(&mut self, from: u32, resolver: &Resolver) -> Result<(), ProtoError> {
        let first = from.max(self.offset);
        for y in first..u32::from(self.size.rows) {
            let Ok(view_row) = u16::try_from(y) else { break };
            let Ok(screen_row) = u16::try_from(y - self.offset) else { break };
            match self.screen.row(screen_row) {
                Some(cells) => self.view.write(view_row, cells?, resolver)?,
                None => self.view.clear_row(view_row, resolver),
            }
        }
        Ok(())
    }

    fn state(&self) -> FrameState {
        if self.is_stale {
            FrameState::Stale
        } else if self.is_partial {
            FrameState::Partial
        } else {
            FrameState::Complete
        }
    }

    fn set_modes(&mut self, modes: TerminalModes, resolver: &mut Resolver) {
        self.modes = modes;
        let video = if modes.modes.contains(Modes::REVERSE_VIDEO) {
            ScreenVideo::Reverse
        } else {
            ScreenVideo::Normal
        };
        if resolver.set_video(video) {
            self.is_stale = true;
        }
    }

    fn write_screen(&mut self, block: &RowBlock, resolver: &Resolver) -> Result<(), ProtoError> {
        for row in block.rows() {
            let (y, cells) = row?;
            self.write_screen_row(y, cells, resolver)?;
        }
        Ok(())
    }

    /// Stores screen row `y` and decodes it when it is on view.
    fn write_screen_row(
        &mut self,
        y: u16,
        cells: ferrum_proto::RowCells<'_>,
        resolver: &Resolver,
    ) -> Result<(), ProtoError> {
        self.screen.store(y, cells.clone())?;
        let on_view = u32::from(y).checked_add(self.offset).and_then(|y| u16::try_from(y).ok());
        match on_view {
            Some(view_row) => self.view.write(view_row, cells, resolver),
            None => Ok(()),
        }
    }

    /// Decodes history row `index` when it is on view.
    fn write_history(
        &mut self,
        index: u32,
        cells: ferrum_proto::RowCells<'_>,
        resolver: &Resolver,
    ) -> Result<(), ProtoError> {
        let on_view = self.offset.checked_sub(index).and_then(|y| y.checked_sub(1));
        match on_view.and_then(|y| u16::try_from(y).ok()) {
            Some(view_row) => self.view.write(view_row, cells, resolver),
            None => Ok(()),
        }
    }
}

impl WrappedRows for ViewportCache {
    fn is_wrapped(&self, y: u16) -> bool {
        self.view.is_wrapped(y)
    }
}

impl Rows for ViewportCache {
    fn row(&self, y: u16) -> Option<Row<'_>> {
        self.view.row(y)
    }
}

#[cfg(test)]
mod tests;
