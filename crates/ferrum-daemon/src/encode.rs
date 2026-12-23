//! Terminal state to protocol values: screen rows and history rows into a [`RowBlock`], the
//! cursor and the modes (`docs/02` §4).
//!
//! Rows are encoded from a reusable [`RowScratch`]: the cell texts are copied into one buffer and
//! the cells refer to it, so encoding a row does not allocate once the scratch has grown
//! (`docs/05` §6: `proto::encode_row` is a hot path).

use ferrum_proto::{
    Attrs, CellRef, CellWidth, Color, Cursor, CursorShape, Modes, ProtoError, RowBlock, Style,
    TerminalModes,
};
use ferrum_scrollback::{DecodedLine, LineFlags, Style as Words, StyleTable};
use ferrum_vt::{CellFlags, CellStyle, ColorKind, EventSink, ExtraId, Extras, Mode, Terminal};

use crate::frame::{Blink, DefaultCursor};
use crate::session::sink::Sink;

/// The terminal of a session.
pub(crate) type Term = Terminal<Sink>;

/// Bytes of the longest UTF-8 scalar (`Grid::cell_text` writes one into such a buffer).
const UTF8_MAX_BYTES: usize = 4;

/// One cell of the row being encoded: a slice of the scratch text, its width and its style.
#[derive(Debug, Clone, Copy)]
struct Slot {
    start: usize,
    end: usize,
    width: CellWidth,
    style: Words,
}

/// Whether the rows say that they are soft-wrapped into the next one, which only a client at
/// protocol 1.4 decodes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WrapMarks {
    /// Left out: the bytes of 1.0 to 1.3.
    #[default]
    Omitted,
    /// Sent (protocol 1.4).
    Sent,
}

/// Whether the rows say which cells show an image, which only a client at protocol 1.6 decodes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ImageMarks {
    /// Left out: the bytes of 1.0 to 1.5.
    #[default]
    Omitted,
    /// Sent (protocol 1.6).
    Sent,
}

/// Reusable buffers for encoding rows, and what the client they are for understands.
#[derive(Debug, Default)]
pub(crate) struct RowScratch {
    text: String,
    slots: Vec<Slot>,
    pub(crate) marks: WrapMarks,
    pub(crate) images: ImageMarks,
}

impl RowScratch {
    fn clear(&mut self) {
        self.text.clear();
        self.slots.clear();
    }

    fn push(&mut self, text: &str, width: CellWidth, style: Words) {
        let start = self.text.len();
        self.text.push_str(text);
        self.slots.push(Slot { start, end: self.text.len(), width, style });
    }

    /// Appends the row held to `block`, as row `y`.
    fn write(
        &self,
        block: &mut RowBlock,
        (y, is_wrapped): (u16, bool),
        cols: u16,
        extras: &Extras,
    ) -> Result<(), ProtoError> {
        if is_wrapped && self.marks == WrapMarks::Sent {
            block.push_wrapped_row(y, cols, self.cells(extras))
        } else {
            block.push_row(y, cols, self.cells(extras))
        }
    }

    /// The protocol style of a cell's style words. The attribute words of `ferrum-vt` and
    /// `ferrum-proto` share their layout (the underline style in bits 3 to 5 included).
    fn style<'a>(&self, words: &Words, extras: &'a Extras) -> Style<'a> {
        let cell = CellStyle::from_style(words);
        let attrs = Attrs::from_bits(words.attrs).unwrap_or(Attrs::NONE);
        let is_marked = self.images == ImageMarks::Sent;
        Style {
            attrs: if is_marked { attrs } else { attrs.without(Attrs::IMAGE) },
            fg: color(cell.fg),
            bg: color(cell.bg),
            underline_color: color(extras.underline_color(cell.extra)),
            link: link(cell.extra, extras),
        }
    }

    fn cells<'a>(&'a self, extras: &'a Extras) -> impl Iterator<Item = CellRef<'a>> + 'a {
        self.slots.iter().map(move |slot| CellRef {
            text: self.text.get(slot.start..slot.end).unwrap_or(" "),
            width: slot.width,
            style: self.style(&slot.style, extras),
        })
    }
}

fn color(color: ferrum_vt::Color) -> Color {
    match color.kind() {
        ColorKind::Indexed(index) => Color::indexed(index),
        ColorKind::Rgb(red, green, blue) => Color::rgb(red, green, blue),
        _ => Color::DEFAULT,
    }
}

fn link(extra: ExtraId, extras: &Extras) -> Option<&str> {
    extras.uri(extras.link(extra))
}

/// Appends screen row `y` of the visible grid to `block`.
///
/// # Errors
/// [`ProtoError::BlockFull`] when the block has no room (send it and retry in an empty one), or
/// another encoding error for a row the protocol cannot carry.
pub(crate) fn push_screen_row<S: EventSink>(
    block: &mut RowBlock,
    term: &Terminal<S>,
    y: usize,
    scratch: &mut RowScratch,
) -> Result<(), ProtoError> {
    let grid = term.grid();
    scratch.clear();
    let mut utf8 = [0; UTF8_MAX_BYTES];
    let mut is_wrapped = false;
    if let Some(row) = grid.row(y) {
        is_wrapped = row.is_wrapped();
        for cell in row.cells().iter().take(row.used_len()) {
            if cell.flags().contains(CellFlags::SPACER) {
                continue;
            }
            let is_wide = cell.flags().contains(CellFlags::WIDE);
            let width = if is_wide { CellWidth::Double } else { CellWidth::Single };
            let style = Words { fg: cell.fg_word(), bg: cell.bg_word(), attrs: cell.attr_word() };
            scratch.push(grid.cell_text(cell, &mut utf8), width, style);
        }
    }
    let cols = clamp_u16(grid.cols());
    scratch.write(block, (clamp_u16(y), is_wrapped), cols, term.extras())
}

/// A history line and where it goes: row `y` (0 is the row just above the screen).
pub(crate) struct HistoryRow<'a> {
    pub(crate) y: u16,
    pub(crate) line: &'a DecodedLine,
}

/// Appends a history line as a row of the width of the screen.
///
/// # Errors
/// As [`push_screen_row`].
pub(crate) fn push_history_row<S: EventSink>(
    block: &mut RowBlock,
    row: &HistoryRow<'_>,
    term: &Terminal<S>,
    scratch: &mut RowScratch,
) -> Result<(), ProtoError> {
    let cols = term.grid().cols();
    fill_history(scratch, row.line, term.scrollback().styles(), cols);
    let is_wrapped = row.line.flags.contains(LineFlags::WRAPPED);
    scratch.write(block, (row.y, is_wrapped), clamp_u16(cols), term.extras())
}

/// The cells of a history line: its grapheme clusters, each with the style of its first scalar.
fn fill_history(scratch: &mut RowScratch, line: &DecodedLine, styles: &StyleTable, cols: usize) {
    scratch.clear();
    let mut runs = line.runs.iter();
    let mut run = runs.next();
    let mut left_in_run = run.map_or(0, |run| run.len);
    let mut used = 0;
    for cluster in ferrum_vt::clusters(&line.text) {
        let wide = ferrum_vt::cluster_width(cluster) > 1;
        used += if wide { 2 } else { 1 };
        if used > cols {
            break;
        }
        let style = run.and_then(|run| styles.get(run.style)).unwrap_or_default();
        let width = if wide { CellWidth::Double } else { CellWidth::Single };
        scratch.push(cluster, width, style);
        for _ in cluster.chars() {
            while left_in_run == 0 && run.is_some() {
                run = runs.next();
                left_in_run = run.map_or(0, |run| run.len);
            }
            left_in_run = left_in_run.saturating_sub(1);
        }
    }
}

/// The cursor of the visible screen, with its DECSCUSR style; while the program sets none, the
/// user's default, blinking also when the program turned blinking on (DEC mode 12).
pub(crate) fn cursor<S: EventSink>(term: &Terminal<S>, default: DefaultCursor) -> Cursor {
    let position = term.cursor();
    let modes = term.modes();
    let default_blinks = default.blink == Blink::Blinking || modes.contains(Mode::CURSOR_BLINK);
    let (shape, is_blinking) =
        term.cursor_style().map_or((default.shape, default_blinks), |style| {
            let shape = match style.shape {
                ferrum_vt::CursorShape::Underline => CursorShape::Underline,
                ferrum_vt::CursorShape::Bar => CursorShape::Bar,
                _ => CursorShape::Block,
            };
            (shape, style.blinking)
        });
    Cursor {
        col: clamp_u16(position.x),
        row: clamp_u16(position.y),
        shape,
        is_blinking,
        is_visible: modes.contains(Mode::CURSOR_VISIBLE),
    }
}

/// The modes the UI needs to encode input and draw.
pub(crate) fn modes<S: EventSink>(term: &Terminal<S>) -> TerminalModes {
    const MAP: [(Mode, Modes); 13] = [
        (Mode::APP_CURSOR, Modes::APP_CURSOR),
        (Mode::APP_KEYPAD, Modes::APP_KEYPAD),
        (Mode::LINE_FEED_NEWLINE, Modes::LINE_FEED_NEWLINE),
        (Mode::BRACKETED_PASTE, Modes::BRACKETED_PASTE),
        (Mode::FOCUS_REPORTING, Modes::FOCUS_REPORTING),
        (Mode::MOUSE_X10, Modes::MOUSE_X10),
        (Mode::MOUSE_NORMAL, Modes::MOUSE_NORMAL),
        (Mode::MOUSE_BUTTON, Modes::MOUSE_BUTTON),
        (Mode::MOUSE_ANY, Modes::MOUSE_ANY),
        (Mode::MOUSE_SGR, Modes::MOUSE_SGR),
        (Mode::ALTERNATE_SCROLL, Modes::ALTERNATE_SCROLL),
        (Mode::ALT_SCREEN, Modes::ALT_SCREEN),
        (Mode::REVERSE_VIDEO, Modes::REVERSE_VIDEO),
    ];
    let mode = term.modes();
    let bits =
        MAP.iter().filter(|(vt, _)| mode.contains(*vt)).fold(0, |bits, (_, proto)| bits | proto.0);
    let kitty = u8::try_from(term.keyboard_flags().bits()).unwrap_or(u8::MAX);
    TerminalModes { modes: Modes(bits), kitty_keyboard: kitty }
}

/// A grid coordinate for the protocol; the grid is at most `MAX_COLS` by `MAX_ROWS`, far below
/// `u16::MAX`.
pub(crate) fn clamp_u16(value: usize) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod cursor_tests {
    use ferrum_proto::CursorShape;
    use ferrum_scrollback::{Scrollback, ScrollbackConfig};
    use ferrum_vt::{Size, Terminal};

    use super::*;

    #[test]
    fn the_settings_style_holds_until_the_program_sets_one() {
        let scrollback = Scrollback::new(ScrollbackConfig::default());
        let mut term = Terminal::new(Size::new(10, 2), scrollback, Sink::default());
        let bar = DefaultCursor { shape: CursorShape::Bar, blink: Blink::Steady };
        let cursor = cursor(&term, bar);
        assert_eq!((cursor.shape, cursor.is_blinking), (CursorShape::Bar, false));
        term.parse(b"\x1b[?12h");
        assert!(super::cursor(&term, bar).is_blinking, "DEC mode 12 turns blinking on");
        term.parse(b"\x1b[2 q");
        let set = super::cursor(&term, bar);
        assert_eq!((set.shape, set.is_blinking), (CursorShape::Block, false), "DECSCUSR 2 wins");
        term.parse(b"\x1b[0 q");
        let blinking = DefaultCursor::default();
        assert_eq!(super::cursor(&term, blinking).shape, CursorShape::Block);
    }
}
