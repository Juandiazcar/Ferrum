//! The public terminal: bytes in, grid and events out.

use ferrum_scrollback::{PendingChunk, Scrollback, SealedBlob};

use crate::core::{Core, Pause};
use crate::cursor::{Cursor, CursorStyle};
use crate::damage::Damage;
use crate::error::VtError;
use crate::events::EventSink;
use crate::extras::Extras;
use crate::grid::Grid;
use crate::input::Input;
use crate::keyboard::KeyboardFlags;
use crate::modes::Mode;
use crate::palette::Palette;
use crate::reflow::Reflowed;
use crate::screen::Screen;
use crate::size::Size;

/// One terminal session's state machine (`docs/02` §3).
///
/// Feed it the bytes the program writes with [`parse`](Self::parse); read the screen with
/// [`grid`](Self::grid), the history with [`scrollback`](Self::scrollback) and learn about
/// everything else (title, bell, replies for the PTY, ...) through the [`EventSink`].
pub struct Terminal<S: EventSink> {
    input: Input,
    pub(crate) core: Core<S>,
}

impl<S: EventSink> Terminal<S> {
    /// A blank terminal. The scrollback is created by the caller so that the daemon decides on
    /// the spill store.
    pub fn new(size: Size, scrollback: Scrollback, sink: S) -> Self {
        Self { input: Input::new(), core: Core::new(size, scrollback, sink) }
    }

    /// Feeds bytes from the program, images included: they are decoded here and their pixels
    /// dropped (tests and benches; an owner that shows them uses [`Self::parse_step`]). Never
    /// panics and never fails: malformed input is dropped (`docs/10` §3 item 9).
    pub fn parse(&mut self, bytes: &[u8]) {
        let mut rest = bytes;
        while !rest.is_empty() {
            let (used, pause) = self.parse_step(rest);
            if pause == Some(Pause::Image) {
                self.decode_image();
            }
            rest = rest.get(used..).unwrap_or_default();
        }
    }

    /// Like [`parse`](Self::parse), but stops where the owner has something to do first
    /// ([`Pause`]). Returns the bytes consumed and why it stopped; `None`: at the end.
    pub fn parse_step(&mut self, bytes: &[u8]) -> (usize, Option<Pause>) {
        self.core.image_work = 0;
        let used = self.input.advance(&mut self.core, bytes);
        self.core.settle_images();
        (used, self.core.pause.take())
    }

    /// The next resize is answered by a repaint of the visible rows from the PTY (`ConPTY`,
    /// `docs/11` §4 item 3): the rows that resize moves off the top are reconciled with what the
    /// repaint shows before they go to the history (`repaint.rs`, Q-48). Call it right before the
    /// resize; it does nothing while the alternate screen is shown.
    pub fn expect_repaint(&mut self) {
        self.core.expect_repaint();
    }

    /// Resizes the terminal. A change of width reflows the primary screen and the scrollback
    /// (FR-TERM-010); the alternate screen is cut or padded. The size is clamped to the supported
    /// range, and the size that was actually applied is returned so that the caller can tell the
    /// UI when it differs from the request.
    ///
    /// # Errors
    /// [`VtError::Scrollback`] when the history cannot be read back; the terminal is consistent
    /// afterwards but the history may be shorter.
    pub fn resize(&mut self, size: Size) -> Result<Size, VtError> {
        self.resize_until(size, &mut || false).map(|(applied, _)| applied)
    }

    /// Like [`resize`](Self::resize), but `stop` is asked between chunks of history while the
    /// history is rewritten (`docs/02` §3.2: a large reflow is interruptible); when it returns
    /// `true` the reflow ends early with [`Reflowed::Interrupted`]: the screen has the new size and
    /// the history rows not reached keep their old width until the next resize.
    ///
    /// # Errors
    /// As [`resize`](Self::resize).
    pub fn resize_until(
        &mut self,
        size: Size,
        stop: &mut dyn FnMut() -> bool,
    ) -> Result<(Size, Reflowed), VtError> {
        let reflowed = self.core.resize(size, stop)?;
        Ok((self.size(), reflowed))
    }

    /// Rewraps the primary screen and its history again at the current size, asking `stop` as
    /// [`resize_until`](Self::resize_until) does: it continues an interrupted reflow (the rows a
    /// stop left at their old width get the current one). Margins, tab stops and modes are kept.
    ///
    /// # Errors
    /// As [`resize`](Self::resize).
    pub fn reflow_until(&mut self, stop: &mut dyn FnMut() -> bool) -> Result<Reflowed, VtError> {
        let size = self.size();
        self.core.reflow_primary(size, stop)
    }

    /// Another program starts on what the last one left (the same screen, history, images, title
    /// and theme): an unfinished sequence or image ends, and everything else a program can set is
    /// as in a new terminal. The cursor goes to the start of a row of its own.
    pub fn start_program(&mut self) {
        self.parse(b"\x18"); // CAN
        self.core.start_program();
    }

    /// The size of the terminal.
    pub fn size(&self) -> Size {
        self.core.primary.grid.size()
    }

    /// The visible screen (primary or alternate).
    pub fn screen(&self) -> &Screen {
        self.core.screen()
    }

    /// The visible grid.
    pub fn grid(&self) -> &Grid {
        &self.core.screen().grid
    }

    /// The cursor of the visible screen.
    pub fn cursor(&self) -> &Cursor {
        &self.core.screen().cursor
    }

    /// The terminal modes.
    pub fn modes(&self) -> Mode {
        self.core.modes
    }

    /// The history of rows that scrolled off the primary screen.
    pub fn scrollback(&self) -> &Scrollback {
        &self.core.scrollback
    }

    /// The oldest full history chunk that waits to be compressed and was not handed out yet
    /// ([`Scrollback::take_pending`]). The daemon I/O thread passes it to the worker between
    /// reads, the worker seals it with [`ferrum_scrollback::ChunkSealer`], and the result comes
    /// back through [`install_sealed_chunk`](Self::install_sealed_chunk) (`docs/02` §5).
    pub fn take_pending_chunk(&mut self) -> Option<PendingChunk> {
        self.core.scrollback.take_pending()
    }

    /// Frees the buffers of the history that hold no line ([`Scrollback::release_spare`]): the
    /// next output grows them again.
    pub fn release_spare(&mut self) {
        self.core.scrollback.release_spare();
    }

    /// Puts a chunk sealed by the worker in place of its pending chunk ([`Scrollback::install`]).
    /// A blob whose chunk was dropped meanwhile (eviction, CSI 3 J, RIS, reflow) is ignored.
    ///
    /// # Errors
    /// [`VtError::Scrollback`] with [`ferrum_scrollback::ScrollbackError::ForeignBlob`] when the
    /// blob came from another session's history; it is dropped.
    pub fn install_sealed_chunk(&mut self, sealed: SealedBlob) -> Result<(), VtError> {
        Ok(self.core.scrollback.install(sealed)?)
    }

    /// The damage of the visible screen since the last [`take_damage`](Self::take_damage).
    pub fn damage(&self) -> &Damage {
        self.core.screen().grid.damage()
    }

    /// Clears the damage of the visible screen.
    pub fn take_damage(&mut self) {
        self.core.screen_mut().grid.damage_mut().take();
    }

    /// The last title a program set (already sanitized).
    pub fn title(&self) -> &str {
        &self.core.title
    }

    /// The last working directory a program reported with OSC 7, as a `file://` URI.
    pub fn cwd(&self) -> &str {
        &self.core.cwd
    }

    /// The cursor style a program chose with DECSCUSR; `None` until it chooses one.
    pub fn cursor_style(&self) -> Option<CursorStyle> {
        self.core.cursor_style
    }

    /// The active kitty keyboard flags of the visible screen (0 when none were pushed).
    pub fn keyboard_flags(&self) -> KeyboardFlags {
        self.core.screen().keyboard.current()
    }

    /// The color palette and default colors.
    pub fn palette(&self) -> &Palette {
        &self.core.palette
    }

    /// Replaces the palette (a new theme). Marks the whole screen as damaged.
    pub fn set_palette(&mut self, palette: Palette) {
        self.core.palette = palette;
        self.core.screen_mut().grid.damage_mut().mark_all();
    }

    /// Answers a [`Event::ClipboardLoad`](crate::Event::ClipboardLoad) that the owner approved:
    /// writes the `OSC 52` reply carrying `clipboard` for `selection` to the sink. A denied
    /// request is simply never answered.
    pub fn answer_clipboard_request(&mut self, selection: &str, clipboard: &[u8]) {
        self.core.answer_clipboard(selection, clipboard);
    }

    /// The hyperlink and underline-color tables that cells and history styles refer to.
    pub fn extras(&self) -> &Extras {
        &self.core.extras
    }

    /// The event sink.
    pub fn sink(&self) -> &S {
        &self.core.sink
    }

    /// The event sink, mutable.
    pub fn sink_mut(&mut self) -> &mut S {
        &mut self.core.sink
    }
}
