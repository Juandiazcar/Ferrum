//! A session's history as text, for an export with scrollback, and back into the terminal of an
//! imported session (`FR-DATA-002`, `docs/10` §4). Runs on the worker in slices of
//! [`SLICE`], so a history of a million lines never keeps the other sessions' work waiting.
//!
//! The format is what `cat` would show: UTF-8 lines with SGR sequences for colors and
//! attributes, a soft-wrapped line written whole. Links and underline colors are left out. An
//! archive is untrusted, so reading keeps only that: printable text, line feeds and SGR
//! ([`Cleaner`]); no other sequence of a file reaches the terminal, and nothing is answered. An
//! image is left out both ways: blanks are written for the cells it hangs on, and the sequence of
//! one in a file is text.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use ferrum_proto::SessionId;
use ferrum_scrollback::{ChunkSealer, HistorySnapshot, LineCursor, LineFlags, Style};
use ferrum_vt::{Attrs, CellFlags, CellStyle, Color, ColorKind, EventSink, Mode, Terminal};

use crate::encode::Term;

/// Time one slice works before the worker takes its next job: one frame at 60 Hz, as a reflow's
/// (`server/lend.rs`).
pub(crate) const SLICE: Duration = Duration::from_millis(16);
/// Bytes read and parsed between two looks at the clock.
const REPLAY_CHUNK_BYTES: usize = 32 * 1_024;
/// Bytes of the longest SGR kept: every attribute and three direct colors take under 100.
const MAX_SGR_BYTES: usize = 128;
/// Bytes of the longest UTF-8 scalar.
const UTF8_MAX_BYTES: usize = 4;

/// Writes text with the SGR sequences of its style changes.
#[derive(Default)]
struct Painter {
    text: String,
    style: Style,
}

impl Painter {
    fn push(&mut self, text: &str, style: Style) {
        if style != self.style {
            self.style = style;
            push_sgr(&mut self.text, &style);
        }
        self.text.push_str(text);
    }

    fn end_line(&mut self) {
        self.push("\n", Style::default());
    }
}

/// Appends the SGR that sets exactly `style`.
fn push_sgr(out: &mut String, style: &Style) {
    const ATTRS: [(Attrs, &str); 8] = [
        (Attrs::BOLD, ";1"),
        (Attrs::DIM, ";2"),
        (Attrs::ITALIC, ";3"),
        (Attrs::BLINK, ";5"),
        (Attrs::INVERSE, ";7"),
        (Attrs::HIDDEN, ";8"),
        (Attrs::STRIKE, ";9"),
        (Attrs::OVERLINE, ";53"),
    ];
    let cell = CellStyle::from_style(style);
    out.push_str("\x1b[0");
    ATTRS.iter().filter(|(attr, _)| cell.attrs.contains(*attr)).for_each(|(_, sgr)| {
        out.push_str(sgr);
    });
    out.push_str(match cell.underline {
        ferrum_vt::Underline::Single => ";4",
        ferrum_vt::Underline::Double => ";4:2",
        ferrum_vt::Underline::Curly => ";4:3",
        ferrum_vt::Underline::Dotted => ";4:4",
        ferrum_vt::Underline::Dashed => ";4:5",
        _ => "",
    });
    push_color(out, 38, cell.fg);
    push_color(out, 48, cell.bg);
    out.push('m');
}

fn push_color(out: &mut String, target: u8, color: Color) {
    // Writing to a `String` never fails.
    let _written = match color.kind() {
        ColorKind::Indexed(index) => write!(out, ";{target};5;{index}"),
        ColorKind::Rgb(red, green, blue) => write!(out, ";{target};2;{red};{green};{blue}"),
        _ => Ok(()),
    };
}

/// The text of the screen down to its last used row, ending with a line break. The alternate screen (a full-screen
/// program) is not part of the history, so it is left out.
fn screen_text<S: EventSink>(term: &Terminal<S>) -> String {
    let mut painter = Painter::default();
    if term.modes().contains(Mode::ALT_SCREEN) {
        return painter.text;
    }
    let grid = term.grid();
    let mut utf8 = [0; UTF8_MAX_BYTES];
    let used = (0..grid.lines()).rev().find(|&y| grid.row(y).is_some_and(|r| r.used_len() > 0));
    for row in (0..used.map_or(0, |last| last + 1)).filter_map(|y| grid.row(y)) {
        for cell in row.cells().iter().take(row.used_len()) {
            if !cell.flags().contains(CellFlags::SPACER) {
                let style =
                    Style { fg: cell.fg_word(), bg: cell.bg_word(), attrs: cell.attr_word() };
                painter.push(grid.cell_text(cell, &mut utf8), style);
            }
        }
        if !row.is_wrapped() {
            painter.end_line();
        }
    }
    if !(painter.text.is_empty() || painter.text.ends_with('\n')) {
        painter.end_line(); // the line went on, but the new shell must not start on it
    }
    painter.text
}

/// A session's history being written to a file.
pub(crate) struct Dump {
    path: PathBuf,
    out: Option<BufWriter<File>>,
    history: HistorySnapshot,
    screen: String,
    next: usize,
    cursor: LineCursor,
    painter: Painter,
    /// The last line written goes on in the next one.
    is_line_open: bool,
}

impl Dump {
    /// Takes the history handles and the screen's text of `term` (a few KiB) for `path`.
    pub(crate) fn of(term: &Term, path: PathBuf) -> Self {
        Self {
            path,
            out: None,
            history: term.scrollback().snapshot(),
            screen: screen_text(term),
            next: 0,
            cursor: LineCursor::default(),
            painter: Painter::default(),
            is_line_open: false,
        }
    }

    /// Writes for one [`SLICE`]; true once all is written.
    ///
    /// # Errors
    /// The I/O error of the file.
    pub(crate) fn advance(&mut self) -> io::Result<bool> {
        let started = Instant::now();
        let mut out = match self.out.take() {
            Some(out) => out,
            None => BufWriter::new(File::create(&self.path)?),
        };
        while self.next < self.history.len() {
            if started.elapsed() >= SLICE {
                self.out = Some(out);
                return Ok(false);
            }
            self.write_line(&mut out)?;
        }
        if self.screen.is_empty() && self.is_line_open {
            self.painter.end_line();
        } else {
            self.painter.push("", Style::default()); // the screen's text starts without a style
        }
        out.write_all(self.painter.text.as_bytes())?;
        out.write_all(self.screen.as_bytes())?;
        out.flush()?;
        Ok(true)
    }

    fn write_line(&mut self, out: &mut impl Write) -> io::Result<()> {
        let line = self.history.read_line(self.next, &mut self.cursor);
        self.next += 1;
        // A line that cannot be read (its spill record was reused) is left out: the rest counts.
        let Ok(Some(line)) = line else { return Ok(()) };
        let mut rest = line.text.as_str();
        for run in &line.runs {
            let len = usize::try_from(run.len).unwrap_or(usize::MAX);
            let end = rest.char_indices().nth(len).map_or(rest.len(), |(at, _)| at);
            let (text, after) = rest.split_at(end);
            self.painter.push(text, self.history.styles().get(run.style).unwrap_or_default());
            rest = after;
        }
        self.is_line_open = line.flags.contains(LineFlags::WRAPPED);
        if !self.is_line_open {
            self.painter.end_line();
        }
        out.write_all(self.painter.text.as_bytes())?;
        self.painter.text.clear();
        Ok(())
    }
}

/// A session's imported history being read back into its terminal, lent to the worker: the
/// output of its new shell waits, so it comes after the history.
pub(crate) struct Replay {
    pub(crate) session: SessionId,
    pub(crate) term: Box<Term>,
    /// Which loan of the terminal this is (`Done::Returned`).
    pub(crate) loan: Arc<AtomicBool>,
    pub(crate) path: PathBuf,
    file: Option<File>,
    cleaner: Cleaner,
}

impl Replay {
    pub(crate) fn new(session: SessionId, term: Box<Term>, path: PathBuf) -> Self {
        Self { session, term, loan: Arc::default(), path, file: None, cleaner: Cleaner::default() }
    }

    /// Reads for one [`SLICE`]; true once the file ended, with the history above an empty screen
    /// for the new shell.
    ///
    /// # Errors
    /// The I/O error of the file; what was read stays.
    pub(crate) fn advance(&mut self, sealer: &mut ChunkSealer) -> io::Result<bool> {
        let started = Instant::now();
        let mut file = match self.file.take() {
            Some(file) => file,
            None => File::open(&self.path)?,
        };
        let mut chunk = vec![0; REPLAY_CHUNK_BYTES];
        let mut clean = Vec::with_capacity(REPLAY_CHUNK_BYTES);
        while started.elapsed() < SLICE {
            let read = file.read(&mut chunk)?;
            if read == 0 {
                self.leave_screen();
                self.seal(sealer);
                return Ok(true);
            }
            clean.clear();
            self.cleaner.clean(chunk.get(..read).unwrap_or_default(), &mut clean);
            self.term.parse(&clean);
            self.seal(sealer);
        }
        self.file = Some(file);
        Ok(false)
    }

    /// Scrolls the text off the screen, so a program that starts at the top (`ConPTY` paints its
    /// whole screen) covers none of it: from any row, as many line feeds as rows but one scroll
    /// the rows above the cursor's out.
    fn leave_screen(&mut self) {
        self.term.parse(b"\x1b[0m\r");
        for _ in 1..self.term.grid().lines() {
            self.term.parse(b"\n");
        }
        self.term.parse(b"\x1b[H");
    }

    /// Compresses the full chunks here, as the I/O thread would have the worker do.
    fn seal(&mut self, sealer: &mut ChunkSealer) {
        while let Some(chunk) = self.term.take_pending_chunk() {
            let installed = sealer.seal(chunk).map(|blob| self.term.install_sealed_chunk(blob));
            if !matches!(installed, Ok(Ok(()))) {
                tracing::error!("a chunk of an imported history could not be compressed");
            }
        }
    }
}

/// Lets printable text, line feeds and SGR sequences through, whatever the bytes.
#[derive(Default)]
struct Cleaner {
    state: State,
    sgr: Vec<u8>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Text,
    /// After the first byte of U+0080 to U+00BF, of which the first half are C1 controls.
    MaybeC1,
    Escape,
    Sgr,
}

impl Cleaner {
    fn clean(&mut self, bytes: &[u8], out: &mut Vec<u8>) {
        for &byte in bytes {
            match (std::mem::take(&mut self.state), byte) {
                (State::MaybeC1, 0x80..=0x9f) => {}
                (State::MaybeC1, _) => {
                    out.push(0xc2);
                    self.text(byte, out);
                }
                (State::Escape, b'[') => {
                    self.sgr.clear();
                    self.state = State::Sgr;
                }
                (State::Sgr, b'0'..=b'9' | b';' | b':') if self.sgr.len() < MAX_SGR_BYTES => {
                    self.sgr.push(byte);
                    self.state = State::Sgr;
                }
                (State::Sgr, b'm') => {
                    out.extend_from_slice(b"\x1b[");
                    out.extend_from_slice(&self.sgr);
                    out.push(b'm');
                }
                _ => self.text(byte, out),
            }
        }
    }

    fn text(&mut self, byte: u8, out: &mut Vec<u8>) {
        match byte {
            b'\n' => out.extend_from_slice(b"\r\n"),
            0x1b => self.state = State::Escape,
            0xc2 => self.state = State::MaybeC1,
            0x00..=0x1f | 0x7f => {}
            _ => out.push(byte),
        }
    }
}

#[cfg(test)]
mod tests;
