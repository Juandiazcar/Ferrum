//! The messages that carry a session's rows (`docs/02` §4): a `Snapshot` with the screen rows
//! that fit, `Rows` for the rest and for history, and `Damage` for the rows a view missed.
//!
//! A block is sent once it holds 128 KiB (or when the next row does not fit a
//! frame), which keeps every message small enough for the client buffers (`client.rs`). Its
//! buffer comes back after the message is encoded, so a frame allocates nothing once the buffers
//! have grown (`docs/03` §3 rule 8, `tests/alloc_frame.rs`).

use std::hash::{BuildHasher, Hash, Hasher, RandomState};

use ferrum_proto::{
    Cursor, DaemonMessage, Damage, ProtoError, RowBlock, RowRegion, SessionId, Snapshot,
    TerminalModes, Text, Viewport,
};
use ferrum_scrollback::LineCursor;
use ferrum_vt::{CellFlags, EventSink, Terminal};

use crate::encode::{self, HistoryRow, RowScratch, clamp_u16};
pub use crate::encode::{ImageMarks, WrapMarks};
use crate::view::{View, best_shift, predicted};

/// Bytes of rows after which a block is sent: a full 200×55 screen of plain text is about
/// 20 KiB, so damage of a whole screen is one message.
const BLOCK_FLUSH_BYTES: usize = 128 * 1_024;
/// Bytes of the longest UTF-8 scalar.
const UTF8_MAX_BYTES: usize = 4;

/// Where the messages of a frame go (a client's send).
pub type Outbox<'a> = &'a mut dyn FnMut(&DaemonMessage);

/// Reusable encoding buffers, shared by every view.
#[derive(Default)]
pub struct FrameEncoder {
    block: RowBlock,
    scratch: RowScratch,
    cursor: LineCursor,
    hashes: Vec<u64>,
    hasher: RandomState,
    /// The first message of the current snapshot or frame went out.
    opened: bool,
    /// The cursor of a program that set no style (DECSCUSR).
    default_cursor: DefaultCursor,
}

/// The cursor style used while the program sets none: the user's `appearance.cursor_style` and
/// `appearance.cursor_blink` (`docs/09` §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultCursor {
    /// The shape.
    pub shape: ferrum_proto::CursorShape,
    /// Whether it blinks.
    pub blink: Blink,
}

/// Whether a cursor blinks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blink {
    /// Steady.
    Steady,
    /// Blinking.
    Blinking,
}

impl Default for DefaultCursor {
    /// The settings' defaults: a blinking block.
    fn default() -> Self {
        Self { shape: ferrum_proto::CursorShape::Block, blink: Blink::Blinking }
    }
}

/// The fixed part of the `Damage` messages of one frame.
#[derive(Clone, Copy)]
struct DamageHead {
    id: SessionId,
    cursor: Cursor,
    modes: Option<TerminalModes>,
    scroll_delta: i32,
}

/// Which message a block goes out as.
enum Out<'a, S: EventSink> {
    Snapshot { term: &'a Terminal<S>, id: SessionId, history: u16 },
    Rows { id: SessionId, region: RowRegion },
    Window { id: SessionId, start: u32, total: u32, more: bool },
    Damage(DamageHead),
}

/// How history rows go out: as `Rows` (a snapshot's history, and scrolling for 1.0–1.1 clients)
/// or as `HistoryWindow` (scrolling for clients at protocol 1.2 and later).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryForm {
    /// `Rows` of `RowRegion::History`, `y` being the history index.
    Rows,
    /// `HistoryWindow`, sent even when empty.
    Window(Tail),
}

/// How a view's owed history rows go out ([`HistoryForm`] without the step).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HistoryReply {
    /// `Rows` (a snapshot's history, scrolling for clients before 1.2).
    #[default]
    Rows,
    /// `HistoryWindow` (scrolling for clients at 1.2 and later).
    Window,
}

/// Whether more rows of the same history window follow in a later step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tail {
    /// More steps follow.
    More,
    /// This step ends the window.
    Last,
}

/// One row to append to a block.
type PushRow<'a> =
    &'a mut dyn FnMut(&mut RowBlock, &mut RowScratch, &mut LineCursor) -> Result<(), ProtoError>;

/// Sends the stable line of the top screen row and the numbering it belongs to, when the client of
/// `view` has another one (`ScreenTop`, protocol 1.4): just before the rows of the frame.
pub fn screen_top<S: EventSink>(
    term: &Terminal<S>,
    (id, numbering): (SessionId, u32),
    view: &mut View,
    send: Outbox<'_>,
) {
    let line = term.screen_line(0);
    if view.screen_top.replace((numbering, line)) != Some((numbering, line)) {
        send(&DaemonMessage::ScreenTop { session_id: id, numbering, line });
    }
}

impl FrameEncoder {
    /// An encoder that sends `default_cursor` while a program sets no cursor style.
    pub fn new(default_cursor: DefaultCursor) -> Self {
        Self { default_cursor, ..Self::default() }
    }

    /// Whether the next rows say that they are soft-wrapped: set before the rows of each client.
    pub fn mark_wraps(&mut self, marks: WrapMarks) {
        self.scratch.marks = marks;
    }

    /// Whether the next rows say which cells show an image: set in the same way.
    pub fn mark_images(&mut self, marks: ImageMarks) {
        self.scratch.images = marks;
    }

    /// Sends the block as `out` (`has_more` when rows follow) and takes its buffer back. Only
    /// the first message of a snapshot is a `Snapshot`, only the first `Damage` of a frame
    /// carries the scroll.
    fn emit<S: EventSink>(&mut self, out: &Out<'_, S>, has_more: bool, send: Outbox<'_>) {
        let rows = std::mem::take(&mut self.block);
        let first = !std::mem::replace(&mut self.opened, true);
        let message = match *out {
            Out::Snapshot { term, id, history } if first => DaemonMessage::Snapshot(
                snapshot_header(term, (id, history), (rows, has_more), self.default_cursor),
            ),
            Out::Snapshot { id, .. } => {
                DaemonMessage::Rows { session_id: id, region: RowRegion::Screen, rows }
            }
            Out::Rows { id, region } => DaemonMessage::Rows { session_id: id, region, rows },
            Out::Window { id, start, total, more } => DaemonMessage::HistoryWindow {
                session_id: id,
                start,
                total,
                rows,
                has_more: has_more || more,
            },
            Out::Damage(head) => DaemonMessage::Damage(Damage {
                session_id: head.id,
                rows,
                cursor: head.cursor,
                scroll_delta: if first { head.scroll_delta } else { 0 },
                modes: head.modes,
                has_more,
            }),
        };
        send(&message);
        self.block = take_block(message);
    }

    /// Appends one row, sending the block first when it is full or the row does not fit.
    fn push<S: EventSink>(&mut self, out: &Out<'_, S>, push: PushRow<'_>, send: Outbox<'_>) {
        if self.block.len_bytes() >= BLOCK_FLUSH_BYTES {
            self.emit(out, true, send);
        }
        let mut result = push(&mut self.block, &mut self.scratch, &mut self.cursor);
        if matches!(result, Err(ProtoError::BlockFull)) && !self.block.is_empty() {
            self.emit(out, true, send);
            result = push(&mut self.block, &mut self.scratch, &mut self.cursor);
        }
        if let Err(error) = result {
            tracing::warn!(%error, "a row could not be encoded");
        }
    }

    /// The snapshot of `term` announcing up to `history` history rows, which `view` then owes
    /// (sent by [`history_rows`](Self::history_rows) a step at a time); `view` holds what the
    /// client has.
    pub fn snapshot<S: EventSink>(
        &mut self,
        term: &Terminal<S>,
        (id, history): (SessionId, u16),
        view: &mut View,
        send: Outbox<'_>,
    ) {
        let history = history.min(clamp_u16(term.scrollback().len()));
        let out = Out::Snapshot { term, id, history };
        self.block.clear();
        self.opened = false;
        for y in 0..term.grid().lines() {
            let mut row = |b: &mut RowBlock, s: &mut RowScratch, _: &mut LineCursor| {
                encode::push_screen_row(b, term, y, s)
            };
            self.push(&out, &mut row, send);
        }
        self.emit(&out, false, send);
        view.history = (history > 0).then_some(0..u32::from(history));
        view.history_form = HistoryReply::Rows;
        view.dirty.clear();
        view.cursor = Some(encode::cursor(term, self.default_cursor));
        view.modes = Some(encode::modes(term));
        self.hash_rows(term, view, &mut |_| true);
        std::mem::swap(&mut view.hashes, &mut self.hashes);
    }

    /// History rows `range` (0 is the row just above the screen, counting up) in `form`.
    pub fn history_rows<S: EventSink>(
        &mut self,
        term: &Terminal<S>,
        (id, form): (SessionId, HistoryForm),
        range: std::ops::Range<u32>,
        send: Outbox<'_>,
    ) {
        let len = term.scrollback().len();
        let out = match form {
            HistoryForm::Rows => Out::<S>::Rows { id, region: RowRegion::History },
            HistoryForm::Window(tail) => Out::Window {
                id,
                start: range.start,
                total: u32::try_from(len).unwrap_or(u32::MAX),
                more: tail == Tail::More,
            },
        };
        let base = if form == HistoryForm::Rows { 0 } else { range.start };
        self.block.clear();
        for y in range {
            let Some(index) = usize::try_from(y).ok().and_then(|y| len.checked_sub(y + 1)) else {
                break;
            };
            let y = clamp_u16(usize::try_from(y - base).unwrap_or(usize::MAX));
            let mut row = |b: &mut RowBlock, s: &mut RowScratch, cursor: &mut LineCursor| {
                match term.scrollback().read_line(index, cursor) {
                    Ok(Some(line)) => encode::push_history_row(b, &HistoryRow { y, line }, term, s),
                    _ => Ok(()), // a line that cannot be read is left out
                }
            };
            self.push(&out, &mut row, send);
        }
        // A window is answered even when it holds no rows, so the client learns the history's end.
        if !self.block.is_empty() || matches!(form, HistoryForm::Window(_)) {
            self.emit(&out, false, send);
        }
    }

    /// The rows `view` misses, as `Damage`; nothing when nothing changed. A scroll is sent as
    /// `scroll_delta` and the rows it brings are not sent again.
    pub fn damage<S: EventSink>(
        &mut self,
        term: &Terminal<S>,
        id: SessionId,
        view: &mut View,
        send: Outbox<'_>,
    ) {
        let cursor = encode::cursor(term, self.default_cursor);
        let modes = encode::modes(term);
        if view.dirty.is_clean() && view.cursor == Some(cursor) && view.modes == Some(modes) {
            return;
        }
        let known = view.hashes.len() == term.grid().lines();
        let seen: &View = view;
        self.hash_rows(term, seen, &mut |y| !known || seen.dirty.is_dirty(y));
        let scroll_delta =
            if known { best_shift(&view.hashes, &self.hashes, view.dirty.scrolled()) } else { 0 };
        let changed = (view.modes != Some(modes)).then_some(modes);
        let head = DamageHead { id, cursor, modes: changed, scroll_delta };
        self.damage_rows(term, head, &view.hashes, send);
        view.cursor = Some(cursor);
        view.modes = Some(modes);
        view.dirty.clear();
        std::mem::swap(&mut view.hashes, &mut self.hashes);
    }

    /// Sends the rows that differ from the client's rows `before` shifted by the scroll.
    fn damage_rows<S: EventSink>(
        &mut self,
        term: &Terminal<S>,
        head: DamageHead,
        before: &[u64],
        send: Outbox<'_>,
    ) {
        let known = before.len() == self.hashes.len();
        let out = Out::<S>::Damage(head);
        self.block.clear();
        self.opened = false;
        for y in 0..self.hashes.len() {
            if known && predicted(before, y, head.scroll_delta) == self.hashes.get(y) {
                continue;
            }
            let mut row = |b: &mut RowBlock, s: &mut RowScratch, _: &mut LineCursor| {
                encode::push_screen_row(b, term, y, s)
            };
            self.push(&out, &mut row, send);
        }
        self.emit(&out, false, send);
    }

    /// Fills `self.hashes` with the screen rows: rows `fresh` says are new are hashed, the others
    /// are the client's (`view.hashes`).
    fn hash_rows<S: EventSink>(
        &mut self,
        term: &Terminal<S>,
        view: &View,
        fresh: &mut dyn FnMut(usize) -> bool,
    ) {
        self.hashes.clear();
        for y in 0..term.grid().lines() {
            let hash = match view.hashes.get(y) {
                Some(&hash) if !fresh(y) => hash,
                _ => row_hash(&self.hasher, term, y),
            };
            self.hashes.push(hash);
        }
    }
}

/// The header of a snapshot around its first block.
fn snapshot_header<S: EventSink>(
    term: &Terminal<S>,
    (id, history): (SessionId, u16),
    (rows, has_more): (RowBlock, bool),
    default_cursor: DefaultCursor,
) -> Snapshot {
    let grid = term.grid();
    Snapshot {
        session_id: id,
        viewport: Viewport { cols: clamp_u16(grid.cols()), rows: clamp_u16(grid.lines()) },
        cursor: encode::cursor(term, default_cursor),
        modes: encode::modes(term),
        title: Text::new(term.title()),
        rows,
        has_more,
        history_rows: history,
    }
}

/// The row buffer of a sent message, emptied for reuse.
fn take_block(message: DaemonMessage) -> RowBlock {
    let mut block = match message {
        DaemonMessage::Snapshot(snapshot) => snapshot.rows,
        DaemonMessage::Rows { rows, .. } => rows,
        DaemonMessage::Damage(damage) => damage.rows,
        _ => RowBlock::default(),
    };
    block.clear();
    block
}

/// A hash of what screen row `y` shows: the text, style words and width of each cell. The keys
/// are random per process, so content cannot be crafted to collide.
fn row_hash<S: EventSink>(hasher: &RandomState, term: &Terminal<S>, y: usize) -> u64 {
    let grid = term.grid();
    let mut state = hasher.build_hasher();
    let mut utf8 = [0; UTF8_MAX_BYTES];
    if let Some(row) = grid.row(y) {
        row.is_wrapped().hash(&mut state);
        for cell in row.cells().iter().take(row.used_len()) {
            // One write a cell: the hasher's is a call each time.
            let text = grid.cell_text(cell, &mut utf8);
            let scalar =
                text.bytes().take(UTF8_MAX_BYTES).fold(0, |all, b| all << 8 | u32::from(b));
            let is_long = text.len() > UTF8_MAX_BYTES;
            let style = u128::from(cell.fg_word()) << 32 | u128::from(cell.bg_word());
            let attrs = u128::from(cell.attr_word()) << 2
                | u128::from(cell.flags().contains(CellFlags::WIDE)) << 1
                | u128::from(is_long);
            state.write_u128(attrs << 96 | style << 32 | u128::from(scalar));
            if is_long {
                text.hash(&mut state);
            }
        }
    }
    state.finish()
}

#[cfg(test)]
mod tests {
    use ferrum_scrollback::{Scrollback, ScrollbackConfig};
    use ferrum_vt::{NullSink, Size};

    use super::*;

    /// Whatever makes a row look different makes its hash another one, or the client keeps the row.
    #[test]
    fn rows_that_differ_in_anything_have_other_hashes() {
        let hasher = RandomState::new();
        let hash = |output: &str| {
            let history = Scrollback::new(ScrollbackConfig::default());
            let mut term = Terminal::new(Size::new(4, 2), history, NullSink);
            term.parse(output.as_bytes());
            row_hash(&hasher, &term, 0)
        };
        let family = "\u{1F469}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        let couple = "\u{1F469}\u{200D}\u{1F469}\u{200D}\u{1F466}";
        let rows = [
            "",
            "a",
            "b",
            "ab",
            "ba",
            "é",
            "e\u{301}",
            "ab\u{301}",
            "\u{1F600}",
            "\u{1F601}",
            "字",
            "字a",
            family,
            couple,
            "\x1b[31ma",
            "\x1b[32ma",
            "\x1b[41ma",
            "\x1b[38;2;1;2;3ma",
            "\x1b[38;2;1;2;4ma",
            "\x1b[48;2;1;2;3ma",
            "\x1b[1ma",
            "\x1b[3ma",
            "\x1b[4ma",
            "\x1b[4:3ma",
            "\x1b[7ma",
            "\x1b[9ma",
            "abcd",
            "abcde",
        ];
        for (n, row) in rows.iter().enumerate() {
            assert_eq!(hash(row), hash(row));
            for other in rows.iter().skip(n + 1) {
                assert_ne!(hash(row), hash(other), "{row:?} and {other:?}");
            }
        }
    }
}
