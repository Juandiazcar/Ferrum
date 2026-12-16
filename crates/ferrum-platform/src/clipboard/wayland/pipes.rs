//! Contents on their way through pipes, read and written only as far as they go without blocking.

use std::io::{ErrorKind, Read, Write};
use std::sync::Arc;
use std::time::Instant;

use crate::clipboard::format::Format;
use crate::clipboard::{
    Content, Finished, MAX_READ_BYTES, MAX_READS, MAX_SENDS, READ_TIMEOUT, SEND_TIMEOUT,
};

/// Most bytes of a content read in one turn. Reason: an owner that writes as fast as Ferrum
/// reads does not keep the thread from the daemon's frames; a turn takes well under a
/// millisecond.
const TURN_BYTES: usize = 1 << 20;

/// A content another program writes.
#[derive(Debug)]
struct Incoming<R> {
    token: u64,
    format: Format,
    pipe: R,
    bytes: Vec<u8>,
    deadline: Instant,
}

/// A copied text another program reads.
#[derive(Debug)]
struct Outgoing<W> {
    pipe: W,
    text: Arc<str>,
    sent: usize,
    deadline: Instant,
}

/// The transfers in progress; their pipes do not block.
#[derive(Debug)]
pub(super) struct Pipes<R, W> {
    incoming: Vec<Incoming<R>>,
    outgoing: Vec<Outgoing<W>>,
}

impl<R, W> Default for Pipes<R, W> {
    fn default() -> Self {
        Self { incoming: Vec::new(), outgoing: Vec::new() }
    }
}

impl<R: Read, W: Write> Pipes<R, W> {
    /// Whether one more read can wait.
    pub(super) fn can_read(&self) -> bool {
        self.incoming.len() < MAX_READS
    }

    /// Reads `pipe`, a content in `format`, for `token`.
    pub(super) fn read(&mut self, token: u64, (format, pipe): (Format, R), now: Instant) {
        let (bytes, deadline) = (Vec::new(), now + READ_TIMEOUT);
        self.incoming.push(Incoming { token, format, pipe, bytes, deadline });
    }

    /// Writes `text` to `pipe`: what fits now, the rest in later turns. With too many transfers
    /// in progress the pipe is closed.
    pub(super) fn write(&mut self, pipe: W, text: Arc<str>, now: Instant) {
        let mut outgoing = Outgoing { pipe, text, sent: 0, deadline: now + SEND_TIMEOUT };
        if !outgoing.turn(now) {
            return;
        }
        if self.outgoing.len() < MAX_SENDS {
            self.outgoing.push(outgoing);
        } else {
            tracing::warn!("too many programs read the clipboard at once");
        }
    }

    /// Moves every transfer as far as it goes; returns the reads that finished or whose time is
    /// over.
    pub(super) fn turn(&mut self, now: Instant) -> Vec<Finished> {
        self.outgoing.retain_mut(|outgoing| outgoing.turn(now));
        let mut finished = Vec::new();
        let mut held: usize = self.incoming.iter().map(|incoming| incoming.bytes.len()).sum();
        for mut incoming in std::mem::take(&mut self.incoming) {
            let before = incoming.bytes.len();
            let content = incoming.turn(now);
            held += incoming.bytes.len().saturating_sub(before);
            match content {
                Some(content) => finished.push((incoming.token, content)),
                None if held > MAX_READ_BYTES => {
                    tracing::warn!("the content of the clipboard is too large");
                    held = held.saturating_sub(incoming.bytes.len());
                    finished.push((incoming.token, Content::Failed));
                }
                None => self.incoming.push(incoming),
            }
        }
        finished
    }

    /// Fails every read: the connection is lost.
    pub(super) fn fail(&mut self) -> Vec<Finished> {
        self.incoming.drain(..).map(|incoming| (incoming.token, Content::Failed)).collect()
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        let reads = self.incoming.iter().map(|incoming| incoming.deadline);
        reads.chain(self.outgoing.iter().map(|outgoing| outgoing.deadline)).min()
    }
}

impl<R: Read> Incoming<R> {
    /// Reads what is there; the content at its end, or a failure.
    fn turn(&mut self, now: Instant) -> Option<Content> {
        let limit = u64::try_from(TURN_BYTES).unwrap_or(u64::MAX);
        // `read_to_end` keeps what it read before an error, "would block" included.
        match (&mut self.pipe).take(limit).read_to_end(&mut self.bytes) {
            Ok(TURN_BYTES) => {}
            Ok(_) => return Some(self.format.content(std::mem::take(&mut self.bytes))),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {}
            Err(error) => {
                tracing::warn!(kind = ?error.kind(), "the clipboard could not be read");
                return Some(Content::Failed);
            }
        }
        if self.deadline > now {
            return None;
        }
        tracing::warn!("the program that owns the clipboard did not answer in time");
        Some(Content::Failed)
    }
}

impl<W: Write> Outgoing<W> {
    /// Writes what fits; whether there is more to write.
    fn turn(&mut self, now: Instant) -> bool {
        loop {
            let rest = self.text.as_bytes().get(self.sent..).unwrap_or_default();
            if rest.is_empty() {
                return false;
            }
            match self.pipe.write(rest) {
                Ok(0) => return false,
                Ok(written) => {
                    self.sent += written;
                    self.deadline = now + SEND_TIMEOUT;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => return self.deadline > now,
                Err(error) => {
                    // The reader closed its end: it wants no more.
                    tracing::debug!(kind = ?error.kind(), "a program stopped reading the clipboard");
                    return false;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "pipes_tests.rs"]
mod tests;
