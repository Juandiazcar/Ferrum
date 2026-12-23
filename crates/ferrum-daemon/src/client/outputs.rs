//! What is queued for every client, in one place, so the sum is known and one client's output can
//! give its room to another's. The sum never passes [`TOTAL_OUTBOX_BYTES`], the daemon's reserve
//! (`docs/03` §2).
//!
//! **Ordinary messages** are appended to the client's outbox. **Whole messages** (the text of a
//! copy, a program's OSC 52 request: up to 1 MB, A-03) wait until that outbox is empty, then go
//! out at its head, so their bytes are known and never count as the backlog of a client that
//! stopped reading. They only use room nobody else needs:
//! 1. one that does not fit is refused, not queued;
//! 2. when an ordinary message does not fit, those of which no byte was written yet give up their
//!    room, whichever client they are for: a copy is answered empty and truncated instead (a
//!    few bytes), an OSC 52 request is missed as if refused;
//! 3. only when that is not enough is a client disconnected: the one with the most output not
//!    read, which may be in the middle of a whole message it stopped reading.

use std::collections::VecDeque;
use std::io::{ErrorKind, Write};
use std::sync::{Mutex, MutexGuard, PoisonError};

use ferrum_proto::{ClipboardTarget, DaemonMessage, SessionId, Text, encode_frame};

use super::{KEEP_OUTBOX_BYTES, MAX_OUTBOX_BYTES, Received, TOTAL_OUTBOX_BYTES};

/// A whole message's kind: a newer OSC 52 request takes the place of the one of its kind still
/// waiting, so a client holds one write and one read per clipboard of each session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Whole {
    /// The text of the copy with this request number (`SelectionText`).
    Copy(u64),
    /// A program's write to a clipboard.
    Store(SessionId, ClipboardTarget),
    /// A program's read of the clipboard.
    Load(SessionId, ClipboardTarget),
}

/// The answer to a copy that cannot be given.
pub(crate) fn refused_copy(request: u64) -> DaemonMessage {
    DaemonMessage::SelectionText { request, text: Text::new(""), is_truncated: true }
}

/// An encoded whole message waiting for the outbox to empty.
struct Held {
    kind: Whole,
    frame: Vec<u8>,
}

/// The output of every client.
#[derive(Default)]
pub(crate) struct Outputs(Mutex<Pool>);

impl Outputs {
    pub(super) fn lock(&self) -> MutexGuard<'_, Pool> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Bytes queued for all clients.
    #[cfg(test)]
    pub(super) fn all(&self) -> usize {
        self.lock().total()
    }
}

/// The queues of the clients, at most `server::MAX_CLIENTS`.
#[derive(Default)]
pub(super) struct Pool {
    queues: Vec<Queue>,
    last: u64,
}

/// The queue of one client.
#[derive(Default)]
pub(super) struct Queue {
    id: u64,
    outbox: Vec<u8>,
    sent: usize,
    /// The whole message the outbox starts with, and its length.
    whole_out: Option<(Whole, usize)>,
    /// Whole messages waiting for the outbox to empty, in order.
    held: VecDeque<Held>,
    /// The client lost its place: its output is gone and its connection ends.
    is_dropped: bool,
}

impl Pool {
    /// Adds a queue; its number.
    pub(super) fn open(&mut self) -> u64 {
        self.last += 1;
        self.queues.push(Queue { id: self.last, ..Queue::default() });
        self.last
    }

    /// Removes a queue with what is in it.
    pub(super) fn close(&mut self, id: u64) {
        self.queues.retain(|queue| queue.id != id);
    }

    pub(super) fn get(&mut self, id: u64) -> Option<&mut Queue> {
        self.queues.iter_mut().find(|queue| queue.id == id)
    }

    fn total(&self) -> usize {
        self.queues.iter().map(Queue::bytes).sum()
    }

    /// Queues an ordinary message; false when the client is to be disconnected.
    pub(super) fn push(&mut self, id: u64, message: &[u8]) -> bool {
        let Some(queue) = self.get(id) else { return false };
        let backlog = queue.pending() - queue.whole_pending();
        if queue.is_dropped || (backlog > 0 && backlog + message.len() > MAX_OUTBOX_BYTES) {
            return false;
        }
        let has_room = self.make_room(message.len());
        let queue = self.get(id).filter(|queue| has_room && !queue.is_dropped);
        queue.is_some_and(|queue| {
            queue.outbox.extend_from_slice(message);
            true
        })
    }

    /// Makes room for `len` bytes (module docs, 2 and 3); false when there is none to make.
    fn make_room(&mut self, len: usize) -> bool {
        let limit = TOTAL_OUTBOX_BYTES.saturating_sub(len);
        for index in 0..self.queues.len() {
            while self.total() > limit && self.queues.get_mut(index).is_some_and(Queue::give_up) {}
        }
        while self.total() > limit {
            let Some(worst) = self.queues.iter_mut().max_by_key(|queue| queue.pending()) else {
                break;
            };
            if worst.pending() == 0 {
                break;
            }
            tracing::warn!("a client stopped reading; it is disconnected");
            *worst = Queue { id: worst.id, is_dropped: true, ..Queue::default() };
        }
        self.total() <= limit
    }

    /// Queues a whole message; false when it does not fit.
    pub(super) fn push_whole(&mut self, id: u64, kind: Whole, frame: Vec<u8>) -> bool {
        let total = self.total();
        let Some(queue) = self.get(id).filter(|queue| !queue.is_dropped) else { return false };
        let is_newer = |held: &&mut Held| !matches!(kind, Whole::Copy(_)) && held.kind == kind;
        let older = queue.held.iter_mut().find(is_newer);
        let replaced = older.as_ref().map_or(0, |held| held.frame.len());
        if total - replaced + frame.len() > TOTAL_OUTBOX_BYTES {
            tracing::warn!("the output for the clients is full; a copy or OSC 52 was refused");
            return false;
        }
        match older {
            Some(older) => older.frame = frame,
            None => queue.held.push_back(Held { kind, frame }),
        }
        if queue.pending() == 0 {
            queue.release_whole();
        }
        true
    }
}

impl Queue {
    /// Bytes of the outbox not yet written.
    pub(super) fn pending(&self) -> usize {
        self.outbox.len() - self.sent
    }

    /// Bytes not yet written of the whole message at the head of the outbox.
    fn whole_pending(&self) -> usize {
        self.whole_out.map_or(0, |(_, end)| end.saturating_sub(self.sent))
    }

    fn bytes(&self) -> usize {
        self.pending() + self.held.iter().map(|held| held.frame.len()).sum::<usize>()
    }

    /// Whether the text of a copy still waits here, or is not written to its end.
    pub(super) fn holds_copy(&self) -> bool {
        let going_out = matches!(self.whole_out, Some((Whole::Copy(_), _)));
        (going_out && self.whole_pending() > 0)
            || self.held.iter().any(|held| matches!(held.kind, Whole::Copy(_)))
    }

    /// Moves a waiting whole message into the empty outbox.
    fn release_whole(&mut self) -> bool {
        let Some(Held { kind, frame }) = self.held.pop_front() else { return false };
        self.whole_out = Some((kind, frame.len()));
        self.outbox = frame;
        self.sent = 0;
        true
    }

    /// Gives up the newest whole message of which nothing was written; false when there is none.
    fn give_up(&mut self) -> bool {
        let kind = if let Some(held) = self.held.pop_back() {
            held.kind
        } else if self.sent == 0
            && let Some((kind, end)) = self.whole_out.take()
        {
            self.outbox.drain(..end);
            self.outbox.shrink_to_fit();
            kind
        } else {
            return false;
        };
        tracing::warn!("the output for the clients is full; a copy or OSC 52 was dropped");
        if let Whole::Copy(request) = kind
            && let Err(error) = encode_frame(&refused_copy(request), &mut self.outbox)
        {
            tracing::error!(%error, "a message could not be encoded");
        }
        true
    }

    /// Writes to `conn` until nothing is left or the socket is full.
    pub(super) fn flush(&mut self, conn: &mut dyn Write) -> Received {
        if self.is_dropped {
            return Received::Gone;
        }
        loop {
            let result = self.write_some(conn);
            if result == Received::Gone || self.pending() > 0 {
                return result;
            }
            self.outbox.clear();
            self.sent = 0;
            self.whole_out = None;
            if self.outbox.capacity() > KEEP_OUTBOX_BYTES {
                // docs/03 §3 rule 7: a snapshot burst does not keep its buffer.
                self.outbox.shrink_to(KEEP_OUTBOX_BYTES);
            }
            if !self.release_whole() {
                return result;
            }
        }
    }

    fn write_some(&mut self, conn: &mut dyn Write) -> Received {
        while self.pending() > 0 {
            match conn.write(self.outbox.get(self.sent..).unwrap_or_default()) {
                Ok(0) => return Received::Gone,
                Ok(written) => self.sent += written,
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Received::Gone,
            }
        }
        Received::Open
    }
}
