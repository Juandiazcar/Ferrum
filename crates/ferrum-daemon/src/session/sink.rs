//! The event sink of a session's terminal: records what the I/O thread must act on after a
//! parse, in fixed-size state, so a hostile byte stream cannot grow it (`docs/03` §3 rule 4).
//!
//! Replies (DA, DSR, ...) go to the PTY; title, bell, working directory and progress become
//! `SessionEvent`s (the latest value wins: the title and directory are read back from the
//! terminal). The latest OSC 52 write to and read of each clipboard since the last turn are
//! kept (a program cannot queue more) for the clients' policy (`docs/10` §3 item 4, WP-11).

use ferrum_proto::ClipboardTarget;
use ferrum_vt::{Event, EventSink, ProgressState, ShellMark};

/// Most reply bytes kept between two flushes. Replies are a few bytes each; a program that asks
/// for more than this in one read is flooding queries, and the excess is dropped and counted.
pub(crate) const MAX_PENDING_REPLY_BYTES: usize = 16 * 1_024;

/// One value for each clipboard a program can name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PerClipboard<T> {
    pub(crate) clipboard: Option<T>,
    pub(crate) primary: Option<T>,
}

impl<T> Default for PerClipboard<T> {
    fn default() -> Self {
        Self { clipboard: None, primary: None }
    }
}

impl<T> PerClipboard<T> {
    /// The value of `target`.
    pub(crate) fn slot(&mut self, target: ClipboardTarget) -> &mut Option<T> {
        match target {
            ClipboardTarget::Primary => &mut self.primary,
            _ => &mut self.clipboard,
        }
    }

    /// Both slots.
    pub(crate) fn slots(&mut self) -> [&mut Option<T>; 2] {
        [&mut self.clipboard, &mut self.primary]
    }
}

/// The OSC 52 requests since the last [`Sink::take_clipboard`] (`docs/10` §3 item 4).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Osc52 {
    /// The latest write to each: decoded, at most 750 000 bytes (`ferrum_vt` caps the base64 at
    /// 1 MB).
    pub(crate) writes: PerClipboard<Vec<u8>>,
    /// The selection letters of the latest read of each (at most 8), for the answer.
    pub(crate) reads: PerClipboard<String>,
}

/// The clipboard an OSC 52 read asks for: `c` the clipboard, else `p` the primary selection,
/// else (`s`, the cut buffers `0`–`7`) the clipboard.
pub(crate) fn read_target(selection: &str) -> ClipboardTarget {
    if !selection.contains('c') && selection.contains('p') {
        ClipboardTarget::Primary
    } else {
        ClipboardTarget::Clipboard
    }
}

/// What happened since the last [`Sink::take`].
#[allow(clippy::struct_excessive_bools, reason = "independent change markers, each read once")]
#[derive(Debug, Default)]
pub(crate) struct Sink {
    replies: Vec<u8>,
    title: bool,
    cwd: bool,
    bell: bool,
    progress: Option<(ProgressState, u8)>,
    command: Option<bool>,
    spill_disabled: bool,
    osc52: Osc52,
    /// Set while the daemon frames the answer to an OSC 52 read the user allowed: that one reply
    /// is not held to [`MAX_PENDING_REPLY_BYTES`] (it is at most 1 MB of base64, `docs/10` §3
    /// item 4, and goes to the session's bounded input queue).
    answering: bool,
}

/// The non-reply part of [`Sink`], taken at once.
#[allow(clippy::struct_excessive_bools, reason = "independent change markers, each read once")]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Changes {
    /// The title changed (read it from the terminal).
    pub(crate) title: bool,
    /// The working directory changed (read it from the terminal).
    pub(crate) cwd: bool,
    /// BEL arrived.
    pub(crate) bell: bool,
    /// The latest progress report.
    pub(crate) progress: Option<(ProgressState, u8)>,
    /// Whether the shell runs a command, when its marks (`OSC 133`) said so.
    pub(crate) command: Option<bool>,
    /// Spilling was disabled for this session (disk full or cap).
    pub(crate) spill_disabled: bool,
}

impl Sink {
    /// The reply bytes to write to the PTY; empty them with [`clear_replies`](Self::clear_replies).
    pub(crate) fn replies(&self) -> &[u8] {
        &self.replies
    }

    pub(crate) fn clear_replies(&mut self) {
        self.replies.clear();
        if self.replies.capacity() > MAX_PENDING_REPLY_BYTES {
            self.replies = Vec::new(); // an OSC 52 answer does not keep its buffer
        }
    }

    /// Takes the recorded changes.
    pub(crate) fn take(&mut self) -> Changes {
        let changes = Changes {
            title: self.title,
            cwd: self.cwd,
            bell: self.bell,
            progress: self.progress,
            command: self.command,
            spill_disabled: self.spill_disabled,
        };
        self.title = false;
        self.cwd = false;
        self.bell = false;
        self.progress = None;
        self.command = None;
        self.spill_disabled = false;
        changes
    }

    /// Takes the OSC 52 requests.
    pub(crate) fn take_clipboard(&mut self) -> Osc52 {
        std::mem::take(&mut self.osc52)
    }

    /// The next replies are the answer to an allowed OSC 52 read, until
    /// [`end_answer`](Self::end_answer).
    pub(crate) fn begin_answer(&mut self) {
        self.answering = true;
    }

    /// The answer was written.
    pub(crate) fn end_answer(&mut self) {
        self.answering = false;
    }

    /// A program wrote `bytes` to the clipboards `selection` names: `c` and `p` each when both
    /// are there, the clipboard for any other letter.
    fn store(&mut self, selection: &str, bytes: &[u8]) {
        let primary = selection.contains('p');
        if primary {
            self.osc52.writes.primary = Some(bytes.to_vec());
        }
        if !primary || selection.contains('c') {
            self.osc52.writes.clipboard = Some(bytes.to_vec());
        }
    }

    fn reply(&mut self, bytes: &[u8]) {
        if !self.answering && self.replies.len() + bytes.len() > MAX_PENDING_REPLY_BYTES {
            // A program flooding queries does not read the answers either: the excess is dropped.
            return;
        }
        self.replies.extend_from_slice(bytes);
    }
}

impl EventSink for Sink {
    fn event(&mut self, event: Event<'_>) {
        match event {
            Event::Reply(bytes) => self.reply(bytes),
            Event::Title(_) => self.title = true,
            Event::Cwd(_) => self.cwd = true,
            Event::Bell => self.bell = true,
            Event::Progress { state, value } => self.progress = Some((state, value)),
            Event::ShellMark(ShellMark::CommandExecuted) => self.command = Some(true),
            Event::ShellMark(ShellMark::PromptStart | ShellMark::CommandFinished { .. }) => {
                self.command = Some(false);
            }
            Event::Scrollback(_) => self.spill_disabled = true,
            Event::ClipboardStore { selection, bytes } => self.store(selection, bytes),
            Event::ClipboardLoad { selection } => {
                *self.osc52.reads.slot(read_target(selection)) = Some(selection.to_owned());
            }
            // Prompt marks are flags of the lines themselves (`prompts.rs`); the palette is read
            // from the terminal when rows are encoded.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_are_capped_and_changes_are_taken_once() {
        let mut sink = Sink::default();
        sink.event(Event::Reply(b"\x1b[0n"));
        sink.event(Event::Reply(&[b'x'; MAX_PENDING_REPLY_BYTES]));
        assert_eq!(sink.replies(), b"\x1b[0n");
        sink.event(Event::Title("t"));
        sink.event(Event::Bell);
        let changes = sink.take();
        assert!(changes.title && changes.bell && !changes.cwd);
        assert_eq!(sink.take(), Changes::default());
    }

    /// A-02: the answer to an allowed OSC 52 read, up to the 1 MB of base64 OSC 52 allows, is
    /// not dropped by the cap on query replies.
    #[test]
    fn an_allowed_clipboard_answer_is_not_held_to_the_reply_cap() {
        let mut sink = Sink::default();
        let answer = vec![b'A'; ferrum_vt::MAX_CLIPBOARD_BYTES];
        sink.event(Event::Reply(&answer));
        assert!(sink.replies().is_empty(), "a query flood is capped");
        sink.begin_answer();
        sink.event(Event::Reply(&answer));
        sink.end_answer();
        assert_eq!(sink.replies().len(), answer.len());
        sink.clear_replies();
        sink.event(Event::Reply(&answer));
        assert!(sink.replies().is_empty(), "only the answer passes");
    }

    /// One read of the PTY may hold several OSC 52 requests: none hides another one.
    #[test]
    fn the_latest_osc_52_write_and_read_of_each_clipboard_are_kept() {
        let mut sink = Sink::default();
        sink.event(Event::ClipboardStore { selection: "s0", bytes: b"old" });
        sink.event(Event::ClipboardStore { selection: "c", bytes: b"copy" });
        sink.event(Event::ClipboardStore { selection: "p", bytes: b"primary" });
        sink.event(Event::ClipboardLoad { selection: "p" });
        sink.event(Event::ClipboardLoad { selection: "c" });
        sink.event(Event::ClipboardLoad { selection: "pc" });
        let taken = sink.take_clipboard();
        assert_eq!(taken.writes.clipboard.as_deref(), Some(&b"copy"[..]));
        assert_eq!(taken.writes.primary.as_deref(), Some(&b"primary"[..]));
        assert_eq!(taken.reads.clipboard.as_deref(), Some("pc"));
        assert_eq!(taken.reads.primary.as_deref(), Some("p"));
        assert_eq!(sink.take_clipboard(), Osc52::default());
        sink.event(Event::ClipboardStore { selection: "pc", bytes: b"both" });
        let PerClipboard { clipboard, primary } = sink.take_clipboard().writes;
        assert_eq!((clipboard, primary), (Some(b"both".into()), Some(b"both".into())));
    }

    #[test]
    fn a_read_names_the_clipboard_unless_it_asks_for_the_primary_selection_only() {
        assert_eq!(read_target("p"), ClipboardTarget::Primary);
        for selection in ["pc", "c", "s0", ""] {
            assert_eq!(read_target(selection), ClipboardTarget::Clipboard, "{selection}");
        }
    }
}
