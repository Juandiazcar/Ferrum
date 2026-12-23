//! Reports the program may ask for: device attributes, status, cursor position, the version and
//! the size in characters.
//!
//! Every reply is fixed text plus numbers the terminal itself owns; none carries text a program
//! supplied (`docs/10` §3 item 3). There is no title or icon report (`CSI 21 t` is ignored) and no
//! answerback (ENQ).

use crate::args::Args;
use crate::core::Core;
use crate::events::EventSink;
use crate::keyboard::{KeyboardFlags, SetMode};
use crate::limits::{MAX_IMAGE_SIDE, SIXEL_COLORS};
use crate::modes::{Mode, Scope};
use crate::reply::{self, Reply, ST};

/// Primary device attributes: a VT220 with ANSI color (`CSI c`).
const PRIMARY_ATTRIBUTES: &[u8] = b"\x1b[?62;22c";
/// The same with sixel graphics (4), while images are on.
const PRIMARY_ATTRIBUTES_SIXEL: &[u8] = b"\x1b[?62;4;22c";
/// Secondary device attributes: `>Pp;Pv;Pc` with VT220 as the terminal type and version 10.
const SECONDARY_ATTRIBUTES: &[u8] = b"\x1b[>1;10;0c";
/// `CSI 5 n`: the operating status request ("are you there?").
const DSR_STATUS: u16 = 5;
/// `CSI 6 n`: cursor position report.
const DSR_CURSOR_POSITION: u16 = 6;
/// `CSI 0 n`: the answer to `CSI 5 n`, the terminal is fine.
const STATUS_OK: &[u8] = b"\x1b[0n";
/// Start of the XTVERSION reply.
const VERSION_PREFIX: &[u8] = b"\x1bP>|Ferrum ";
/// The `CSI 18 t` request (report the text area size in characters).
const REPORT_TEXT_SIZE: u16 = 18;
/// `CSI 8 ; rows ; cols t`: the answer to [`REPORT_TEXT_SIZE`].
const TEXT_SIZE_REPLY: u16 = 8;
/// `CSI 14 t` (the text area in pixels) and its answer, `CSI 4 ; height ; width t`.
const REPORT_TEXT_PIXELS: u16 = 14;
const TEXT_PIXELS_REPLY: u16 = 4;
/// `CSI 16 t` (a cell in pixels) and its answer, `CSI 6 ; height ; width t`.
const REPORT_CELL_PIXELS: u16 = 16;
const CELL_PIXELS_REPLY: u16 = 6;
/// The items (Pi) and actions (Pa) of XTSMGRAPHICS.
const GRAPHICS_COLORS: u16 = 1;
const GRAPHICS_SIZE: u16 = 2;
const GRAPHICS_READ: u16 = 1;
const GRAPHICS_RESET: u16 = 2;
const GRAPHICS_SET: u16 = 3;
const GRAPHICS_MAXIMUM: u16 = 4;

/// Which device attributes report is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AttributeLevel {
    /// `CSI c`.
    Primary,
    /// `CSI > c`.
    Secondary,
}

impl<S: EventSink> Core<S> {
    /// `CSI c` and `CSI > c`.
    pub(crate) fn report_attributes(&mut self, level: AttributeLevel) {
        let text = match level {
            AttributeLevel::Primary if self.image_room > 0 => PRIMARY_ATTRIBUTES_SIXEL,
            AttributeLevel::Primary => PRIMARY_ATTRIBUTES,
            AttributeLevel::Secondary => SECONDARY_ATTRIBUTES,
        };
        self.send(&Reply::new().text(text));
    }

    /// `CSI > q`: XTVERSION.
    pub(crate) fn report_version(&mut self) {
        let reply =
            Reply::new().text(VERSION_PREFIX).text(env!("CARGO_PKG_VERSION").as_bytes()).text(ST);
        self.send(&reply);
    }

    /// `CSI Ps n` and `CSI ? Ps n`.
    pub(crate) fn report_status(&mut self, code: u16, scope: Scope) {
        match (code, scope) {
            (DSR_STATUS, Scope::Ansi) => self.send(&Reply::new().text(STATUS_OK)),
            (DSR_CURSOR_POSITION, _) => self.report_cursor_position(scope),
            _ => {}
        }
    }

    /// CPR / DECXCPR: the cursor position, 1-based, relative to the scroll region in origin mode.
    fn report_cursor_position(&mut self, scope: Scope) {
        let origin = self.modes.contains(Mode::ORIGIN);
        let screen = self.screen();
        let top = if origin { screen.region.top() } else { 0 };
        let (row, col) = (screen.cursor.y.saturating_sub(top) + 1, screen.cursor.x + 1);
        let head: &[u8] = match scope {
            Scope::Private => reply::CSI_PRIVATE,
            Scope::Ansi => reply::CSI,
        };
        self.send(&Reply::new().text(head).number(row).text(b";").number(col).text(b"R"));
    }

    /// `CSI Ps t`: the size of the text area in characters (18) and in pixels (14), and the size
    /// of a cell in pixels (16) are answered, nothing else.
    pub(crate) fn window_operation(&mut self, args: Args<'_>) {
        let grid = &self.screen().grid;
        let (rows, cols) = (grid.lines(), grid.cols());
        let (width, height) = (usize::from(self.cell_size.0), usize::from(self.cell_size.1));
        let (code, first, second) = match args.mode(0) {
            REPORT_TEXT_SIZE => (TEXT_SIZE_REPLY, rows, cols),
            REPORT_TEXT_PIXELS => (TEXT_PIXELS_REPLY, rows * height, cols * width),
            REPORT_CELL_PIXELS => (CELL_PIXELS_REPLY, height, width),
            _ => return,
        };
        let reply = Reply::new().text(reply::CSI).number(usize::from(code));
        self.send(&reply.text(b";").number(first).text(b";").number(second).text(b"t"));
    }

    /// `CSI ? Pi ; Pa ; Pv S` (XTSMGRAPHICS): the color registers of a sixel image (1) and the
    /// largest one that fits the screen (2). Neither can be set: a request to is answered as
    /// failed (3), and an unknown item (1) or action (2) as such.
    pub(crate) fn report_graphics(&mut self, args: Args<'_>) {
        if self.image_room == 0 {
            return;
        }
        let item = args.mode(0);
        let reply = Reply::new().text(reply::CSI_PRIVATE).number(usize::from(item)).text(b";");
        let grid = &self.screen().grid;
        let side = |cells: usize, pixels: u16| {
            cells.saturating_mul(usize::from(pixels)).min(crate::image::index(MAX_IMAGE_SIDE))
        };
        let reply = match (item, args.mode(1)) {
            (GRAPHICS_COLORS | GRAPHICS_SIZE, GRAPHICS_SET) => reply.text(b"3;0"),
            (GRAPHICS_COLORS, GRAPHICS_READ | GRAPHICS_RESET | GRAPHICS_MAXIMUM) => {
                reply.text(b"0;").number(SIXEL_COLORS)
            }
            (GRAPHICS_SIZE, GRAPHICS_READ | GRAPHICS_RESET | GRAPHICS_MAXIMUM) => reply
                .text(b"0;")
                .number(side(grid.cols(), self.cell_size.0))
                .text(b";")
                .number(side(grid.lines(), self.cell_size.1)),
            (GRAPHICS_COLORS | GRAPHICS_SIZE, _) => reply.text(b"2;0"),
            _ => reply.text(b"1;0"),
        };
        self.send(&reply.text(b"S"));
    }

    /// `CSI > flags u`: pushes keyboard flags.
    pub(crate) fn keyboard_push(&mut self, args: Args<'_>) {
        let flags = KeyboardFlags::from_bits_truncate(u32::from(args.mode(0)));
        self.screen_mut().keyboard.push(flags);
    }

    /// `CSI < n u`: pops keyboard flags.
    pub(crate) fn keyboard_pop(&mut self, args: Args<'_>) {
        self.screen_mut().keyboard.pop(args.count(0, 1));
    }

    /// `CSI = flags ; mode u`.
    pub(crate) fn keyboard_set(&mut self, args: Args<'_>) {
        let flags = KeyboardFlags::from_bits_truncate(u32::from(args.mode(0)));
        let mode = SetMode::from_code(args.raw(1).unwrap_or(1));
        if let Some(mode) = mode {
            self.screen_mut().keyboard.set(flags, mode);
        }
    }

    /// `CSI ? u`: reports the active keyboard flags.
    pub(crate) fn keyboard_query(&mut self) {
        let flags = self.screen().keyboard.current().bits();
        let reply =
            Reply::new().text(b"\x1b[?").number(usize::try_from(flags).unwrap_or(0)).text(b"u");
        self.send(&reply);
    }
}
