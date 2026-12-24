//! One client connection: framing over a non-blocking stream with bounded buffers
//! (`docs/10` §2: frame cap, per-connection rate and memory limits; `docs/02` §4: the daemon
//! never queues unbounded data for a slow client).
//!
//! Incoming bytes are kept until a whole frame is there (at most one frame plus one read).
//! Outgoing frames are appended to one buffer; above [`CONGESTED_BYTES`] the client gets no damage
//! until the buffer drains (damage is coalesced to the latest state instead of queued), and a
//! client whose buffer would pass [`MAX_OUTBOX_BYTES`] is disconnected. All clients' output
//! together stays within the daemon's 2 MB reserve (`docs/03` §2): `client/outputs.rs` says who
//! gives up room when it is full. The text of a copy and a program's OSC 52 request may be large
//! and must not cost a client its connection (A-03): they go out whole ([`Client::send_whole`]),
//! as far as the rest leaves room.

mod outputs;

use std::collections::HashMap;
use std::io::{ErrorKind, Read};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ferrum_platform::ipc::Connection;
use ferrum_proto::{
    ClientMessage, DaemonMessage, MAX_FRAME_LEN, ProtoError, ProtocolVersion, SessionId,
    decode_message, encode_frame, split_frame,
};

use crate::server::copy::Copies;
use crate::server::images::Piece;
use crate::server::listing::Listings;
use crate::view::View;
pub(crate) use outputs::{Outputs, Whole, refused_copy};

/// Bytes read from a client per read call.
const READ_BYTES: usize = 64 * 1_024;
/// Capacity an empty output buffer keeps: a typical frame of damage.
const KEEP_OUTBOX_BYTES: usize = 64 * 1_024;
/// Capacity an empty input buffer keeps: two reads.
const KEEP_INBOX_BYTES: usize = 2 * READ_BYTES;
/// Pending output above which the client is congested: two row blocks as the daemon cuts them
/// (`frame::BLOCK_FLUSH_BYTES`, 128 KiB), more than a full screen of damage at 200×55.
pub(crate) const CONGESTED_BYTES: usize = 256 * 1_024;
/// Pending output above which one client is dropped: a client this far behind is not reading.
pub(crate) const MAX_OUTBOX_BYTES: usize = 1_024 * 1_024;
/// Most pending output of all clients together: the daemon's reserve (`docs/03` §2: 2 MB of the 18 MB allowance).
const TOTAL_OUTBOX_BYTES: usize = 2 * 1_024 * 1_024;
/// Frames handled per client per loop turn, so one client cannot monopolize the loop.
pub(crate) const FRAMES_PER_TURN: usize = 64;
/// Time a connection has to complete the handshake (`docs/10` §2): a connection that never says
/// `Hello` cannot hold a slot, nor keep an idle daemon alive (FR-SESS-003).
pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// Mutations (sessions and projects created, changed, closed) a client may send in a burst, and
/// the interval in which one more is allowed (`docs/10` §2: per-connection rate limit). A person
/// clicking never comes near; a process creating projects in a loop is held to 20 per second.
const MUTATION_BURST: u32 = 32;
const MUTATION_INTERVAL: Duration = Duration::from_millis(50);

/// Where a client is in its connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Waiting for `Hello` until the deadline.
    Handshake(Instant),
    /// Accepted at this protocol version.
    Ready(ProtocolVersion),
    /// Refused or broken: close once the output is flushed.
    Closing,
}

/// The result of reading what a client sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Received {
    /// The peer is still connected.
    Open,
    /// The peer closed or the connection failed.
    Gone,
}

/// A token bucket.
#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: u32,
    since: Instant,
}

/// What is known about the other end.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Peer {
    /// The peer's user was checked (`docs/10` §2), after its first bytes.
    pub(crate) checked: bool,
    /// The peer closed its end; the frames it sent before are still handled.
    pub(crate) closed: bool,
}

/// One connected client.
pub(crate) struct Client {
    pub(crate) conn: Box<dyn Connection>,
    pub(crate) phase: Phase,
    /// Sessions this client shows.
    pub(crate) views: HashMap<SessionId, View>,
    /// Bytes or frames may be waiting to be read.
    pub(crate) readable: bool,
    pub(crate) peer: Peer,
    /// Frames were skipped while the client was congested.
    pub(crate) skipped_frames: bool,
    /// It takes output again since then: its frames are to be scheduled.
    pub(crate) has_room: bool,
    /// The copies this client asked for and has no answer to yet.
    pub(crate) copies: Copies,
    /// The same for its listings of prompts.
    pub(crate) listings: Listings,
    /// The pixels of an image this client waits for.
    pub(crate) wanted_piece: Option<Piece>,
    mutations: Bucket,
    inbox: Vec<u8>,
    encode: Vec<u8>,
    /// The output of all clients, and the number of this one's queue there.
    outputs: Arc<Outputs>,
    queue: u64,
}

impl Client {
    /// A client accepted at `now`; `outputs` holds the pending output of every client.
    pub(crate) fn new(conn: Box<dyn Connection>, now: Instant, outputs: Arc<Outputs>) -> Self {
        let queue = outputs.lock().open();
        Self {
            conn,
            phase: Phase::Handshake(now + HANDSHAKE_TIMEOUT),
            views: HashMap::new(),
            readable: true,
            peer: Peer::default(),
            skipped_frames: false,
            has_room: false,
            copies: Copies::default(),
            listings: Listings::default(),
            wanted_piece: None,
            mutations: Bucket { tokens: MUTATION_BURST, since: now },
            inbox: Vec::new(),
            encode: Vec::new(),
            outputs,
            queue,
        }
    }

    /// Reads until the socket is empty or a whole frame is buffered.
    pub(crate) fn receive(&mut self) -> Received {
        while !self.peer.closed && self.inbox.len() <= MAX_FRAME_LEN {
            let start = self.inbox.len();
            self.inbox.resize(start + READ_BYTES, 0);
            let read = self.conn.read(self.inbox.get_mut(start..).unwrap_or_default());
            self.inbox.truncate(start + *read.as_ref().unwrap_or(&0));
            match read {
                Ok(0) => self.peer.closed = true,
                Ok(_) => {}
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Received::Open,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Received::Gone,
            }
        }
        Received::Open
    }

    /// Frees the unused end of the input buffer; the next read allocates it again.
    pub(crate) fn release_spare(&mut self) {
        self.inbox.shrink_to_fit();
    }

    /// Whether bytes arrived (the peer can be checked).
    pub(crate) fn has_input(&self) -> bool {
        !self.inbox.is_empty()
    }

    /// The next whole frame, decoded. A malformed frame is an error: the caller drops the client.
    pub(crate) fn next_message(&mut self) -> Result<Option<ClientMessage>, ProtoError> {
        let Some(frame) = split_frame(&self.inbox)? else { return Ok(None) };
        let used = frame.consumed;
        let message = decode_message(frame.payload)?;
        self.inbox.drain(..used);
        if self.inbox.is_empty() && self.inbox.capacity() > KEEP_INBOX_BYTES {
            // docs/03 §3 rule 7: a large frame does not keep its buffer.
            self.inbox.shrink_to(KEEP_INBOX_BYTES);
        }
        Ok(Some(message))
    }

    /// Whether one more mutation is allowed at `now` (and counts it).
    pub(crate) fn allow_mutation(&mut self, now: Instant) -> bool {
        let interval = MUTATION_INTERVAL.as_nanos().max(1);
        let earned = now.saturating_duration_since(self.mutations.since).as_nanos() / interval;
        if earned > 0 {
            let earned = u32::try_from(earned).unwrap_or(u32::MAX);
            self.mutations.tokens =
                self.mutations.tokens.saturating_add(earned).min(MUTATION_BURST);
            self.mutations.since = now;
        }
        let allowed = self.mutations.tokens > 0;
        self.mutations.tokens = self.mutations.tokens.saturating_sub(1);
        allowed
    }

    /// Queues `message`; a client that fell too far behind is marked closing.
    pub(crate) fn send(&mut self, message: &DaemonMessage) {
        if self.phase == Phase::Closing {
            return;
        }
        self.encode.clear();
        if let Err(error) = encode_frame(message, &mut self.encode) {
            tracing::error!(%error, "a message could not be encoded");
            return;
        }
        if !self.outputs.lock().push(self.queue, &self.encode) {
            tracing::warn!("a client stopped reading; it is disconnected");
            self.phase = Phase::Closing;
        }
    }

    /// Queues `message` whole; false when it was refused because the reserve of all clients is
    /// full (or the connection is closing).
    #[must_use]
    pub(crate) fn send_whole(&mut self, message: &DaemonMessage, kind: Whole) -> bool {
        if self.phase == Phase::Closing {
            return false;
        }
        let mut frame = Vec::new();
        if let Err(error) = encode_frame(message, &mut frame) {
            tracing::error!(%error, "a message could not be encoded");
            return false;
        }
        frame.shrink_to_fit(); // what is counted is what is held
        self.outputs.lock().push_whole(self.queue, kind, frame)
    }

    /// Whether the text of a copy still waits here, or is not written to its end: the client's
    /// next copy starts after it, so a client holds one at a time.
    pub(crate) fn holds_copy(&self) -> bool {
        self.outputs.lock().get(self.queue).is_some_and(|queue| queue.holds_copy())
    }

    /// Writes queued output until the socket is full; `Gone` too when the output gave its room to
    /// other clients.
    pub(crate) fn flush(&mut self) -> Received {
        if self.encode.capacity() > KEEP_OUTBOX_BYTES {
            self.encode.clear();
            self.encode.shrink_to(KEEP_OUTBOX_BYTES); // docs/03 §3 rule 7
        }
        let mut outputs = self.outputs.lock();
        let Some(queue) = outputs.get(self.queue) else { return Received::Gone };
        queue.flush(&mut self.conn)
    }

    /// Bytes queued and not yet written.
    pub(crate) fn pending(&self) -> usize {
        self.outputs.lock().get(self.queue).map_or(0, |queue| queue.pending())
    }

    /// Too far behind to get more damage now.
    pub(crate) fn is_congested(&self) -> bool {
        self.pending() > CONGESTED_BYTES
    }

    /// Whether the client was accepted at minor version `minor` or later.
    pub(crate) fn speaks(&self, minor: u16) -> bool {
        self.version().is_some_and(|version| version.minor >= minor)
    }

    /// The negotiated version, once accepted.
    pub(crate) fn version(&self) -> Option<ProtocolVersion> {
        match self.phase {
            Phase::Ready(version) => Some(version),
            _ => None,
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.outputs.lock().close(self.queue);
    }
}

#[cfg(test)]
mod tests;
