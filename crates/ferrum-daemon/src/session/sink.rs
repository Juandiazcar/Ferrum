//! The event sink of a session's terminal: records what the I/O thread must act on after a
//! parse, in fixed-size state, so a hostile byte stream cannot grow it (`docs/03` §3 rule 4).
//!
//! Replies (DA, DSR, ...) go to the PTY; title, bell, working directory and progress become
//! `SessionEvent`s (the latest value wins: the title and directory are read back from the
//! terminal). The latest OSC 52 request since the last turn is kept (a program cannot queue
//! more than one) for the clients' policy (`docs/10` §3 item 4, WP-11).

use ferrum_proto::ClipboardTarget;
use ferrum_vt::{Event, EventSink, ProgressState};

/// Most reply bytes kept between two flushes. Replies are a few bytes each; a program that asks
/// for more than this in one read is flooding queries, and the excess is dropped and counted.
pub(crate) const MAX_PENDING_REPLY_BYTES: usize = 16 * 1_024;

/// An OSC 52 request (`docs/10` §3 item 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ClipboardEvent {
    /// Write `bytes` (decoded; at most 750 000 of them, `ferrum_vt` caps the base64 at 1 MB).
    Store {
        /// The clipboard named.
        target: ClipboardTarget,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// Read the clipboard.
    Load {
        /// The clipboard named.
        target: ClipboardTarget,
        /// The selection letters of the request (at most 8), for the answer.
        selection: String,
    },
}

/// The clipboard an OSC 52 selection names: `c` the clipboard, else `p` the primary selection,
/// else (`s`, the cut buffers `0`–`7`) the clipboard.
fn target_of(selection: &str) -> ClipboardTarget {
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
    spill_disabled: bool,
    clipboard: Option<ClipboardEvent>,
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
            spill_disabled: self.spill_disabled,
        };
        self.title = false;
        self.cwd = false;
        self.bell = false;
        self.progress = None;
        self.spill_disabled = false;
        changes
    }

    /// Takes the latest OSC 52 request.
    pub(crate) fn take_clipboard(&mut self) -> Option<ClipboardEvent> {
        self.clipboard.take()
    }

    /// Marks the next replies as the answer to an allowed OSC 52 read (`false` ends it).
    pub(crate) fn set_answering(&mut self, answering: bool) {
        self.answering = answering;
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
            Event::Scrollback(_) => self.spill_disabled = true,
            Event::ClipboardStore { selection, bytes } => {
                let target = target_of(selection);
                self.clipboard = Some(ClipboardEvent::Store { target, bytes: bytes.to_vec() });
            }
            Event::ClipboardLoad { selection } => {
                let (target, selection) = (target_of(selection), selection.to_owned());
                self.clipboard = Some(ClipboardEvent::Load { target, selection });
            }
            // Prompt marks belong to WP-12; the palette is read from the terminal when rows are
            // encoded.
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
        sink.set_answering(true);
        sink.event(Event::Reply(&answer));
        sink.set_answering(false);
        assert_eq!(sink.replies().len(), answer.len());
        sink.clear_replies();
        sink.event(Event::Reply(&answer));
        assert!(sink.replies().is_empty(), "only the answer passes");
    }

    #[test]
    fn the_latest_osc_52_request_is_kept_with_its_clipboard() {
        let mut sink = Sink::default();
        sink.event(Event::ClipboardStore { selection: "s0", bytes: b"old" });
        sink.event(Event::ClipboardStore { selection: "p", bytes: b"new" });
        let store =
            ClipboardEvent::Store { target: ClipboardTarget::Primary, bytes: b"new".to_vec() };
        assert_eq!(sink.take_clipboard(), Some(store));
        assert_eq!(sink.take_clipboard(), None);
        sink.event(Event::ClipboardLoad { selection: "pc" });
        let load =
            ClipboardEvent::Load { target: ClipboardTarget::Clipboard, selection: "pc".into() };
        assert_eq!(sink.take_clipboard(), Some(load), "`c` wins");
    }
}
