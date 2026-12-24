//! The limit on mutations (sessions and projects created, changed, closed; `docs/10` §2:
//! per-connection rate and memory limits), and those that wait for it. None is dropped in silence:
//! one that came too fast, while the backlog is full or while an import replaces the projects, runs
//! later, in the order its client sent them, also when that client is gone by then. What waits is
//! bounded in bytes; a client that sends more is disconnected, connects again and is told what is
//! true. Closing a session never waits: each ends once, so what that costs is bounded by the
//! sessions there are.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ferrum_proto::{ClientMessage, encode_frame};

use super::Daemon;
use crate::client::{Phase, take_message};
use crate::session::guarded;

/// Mutations a client may send in a burst, and the interval in which one more is allowed. A person
/// clicking never comes near; a process creating projects in a loop is held to 20 per second.
const BURST: u32 = 32;
const INTERVAL: Duration = Duration::from_millis(50);
/// Most bytes of mutations that wait of one client, and of all, those that are gone included:
/// thousands of a person's changes.
const MAX_CLIENT_BYTES: usize = 64 * 1_024;
const MAX_BYTES: usize = 256 * 1_024;

/// The mutations of one client.
struct Queue {
    /// How many more it may do since `since`: a token bucket.
    tokens: u32,
    since: Instant,
    /// The frames of those that wait: bytes, so that what they take is known.
    frames: Vec<u8>,
}

/// The mutations of every client.
#[derive(Default)]
pub(super) struct Waiting(BTreeMap<u64, Queue>);

impl Waiting {
    fn queue(&mut self, client: u64, now: Instant) -> &mut Queue {
        let new = || Queue { tokens: BURST, since: now, frames: Vec::new() };
        self.0.entry(client).or_insert_with(new)
    }

    /// Whether `client` may do one more mutation at `now` (and counts it).
    pub(super) fn allow(&mut self, client: u64, now: Instant) -> bool {
        let queue = self.queue(client, now);
        let interval = INTERVAL.as_nanos().max(1);
        let earned = now.saturating_duration_since(queue.since).as_nanos() / interval;
        if earned > 0 {
            let earned = u32::try_from(earned).unwrap_or(u32::MAX);
            queue.tokens = queue.tokens.saturating_add(earned).min(BURST);
            queue.since = now;
        }
        let is_allowed = queue.tokens > 0;
        queue.tokens = queue.tokens.saturating_sub(1);
        is_allowed
    }

    fn holds(&self, client: u64) -> bool {
        self.0.get(&client).is_some_and(|queue| !queue.frames.is_empty())
    }

    #[cfg(test)]
    pub(super) fn knows(&self, client: u64) -> bool {
        self.0.contains_key(&client)
    }

    /// Whether nothing waits.
    pub(super) fn is_empty(&self) -> bool {
        self.bytes() == 0
    }

    /// Bytes of what waits.
    pub(super) fn bytes(&self) -> usize {
        self.0.values().map(|queue| queue.frames.len()).sum()
    }

    /// Keeps `message` for later; false when there is no room for it.
    #[must_use]
    fn push(&mut self, client: u64, message: &ClientMessage, now: Instant) -> bool {
        let mut frame = Vec::new();
        if encode_frame(message, &mut frame).is_err() {
            return false; // it came in a frame, so it fits in one
        }
        let taken = self.bytes();
        let queue = self.queue(client, now);
        let has_room = queue.frames.len().saturating_add(frame.len()) <= MAX_CLIENT_BYTES
            && taken.saturating_add(frame.len()) <= MAX_BYTES;
        if has_room {
            queue.frames.extend_from_slice(&frame);
        }
        has_room
    }

    /// The next one of `client`.
    fn pop(&mut self, client: u64) -> Option<ClientMessage> {
        let frames = &mut self.0.get_mut(&client)?.frames;
        let message = take_message(frames).ok().flatten();
        if frames.is_empty() || message.is_none() {
            *frames = Vec::new();
        }
        message
    }

    /// When the next one is allowed, if only the rate holds it back.
    fn next_at(&self) -> Option<Instant> {
        let waits = self.0.values().filter(|queue| !queue.frames.is_empty());
        waits.map(|queue| queue.since + INTERVAL).min()
    }
}

impl Daemon {
    /// Does what `message` of `client` asks for, now or in its turn.
    pub(super) fn mutate(&mut self, client: u64, message: ClientMessage) {
        let is_close = matches!(message, ClientMessage::CloseSession { .. });
        if is_close || (!self.waiting.holds(client) && self.may_mutate(client)) {
            return self.handle_mutation(client, message);
        }
        if !self.waiting.push(client, &message, self.ports.clock.now())
            && let Some(c) = self.clients.get_mut(&client)
        {
            tracing::warn!("a client sent more changes than can wait; it is disconnected");
            c.phase = Phase::Closing;
        }
    }

    fn may_mutate(&mut self, client: u64) -> bool {
        let now = self.ports.clock.now();
        self.takes_mutations() && self.waiting.allow(client, now)
    }

    /// Whether nothing but its rate holds a client back.
    fn takes_mutations(&self) -> bool {
        !self.is_backlog_full() && !self.transfer.is_importing()
    }

    /// Does the mutations whose turn has come.
    pub(super) fn run_waiting(&mut self) {
        let clients = &self.clients;
        self.waiting.0.retain(|id, queue| !queue.frames.is_empty() || clients.contains_key(id));
        let mut ids = std::mem::take(&mut self.scratch_clients);
        ids.clear();
        ids.extend(self.waiting.0.keys());
        for &client in &ids {
            while self.waiting.holds(client) && self.run_next(client) {}
        }
        self.scratch_clients = ids;
    }

    /// Does the next one of `client`; whether there may be another to do now.
    fn run_next(&mut self, client: u64) -> bool {
        let mut session = None;
        let done = guarded(|| {
            if !self.may_mutate(client) {
                return false;
            }
            let Some(message) = self.waiting.pop(client) else { return false };
            session = message.session_id();
            self.handle_mutation(client, message);
            true
        });
        if done.is_none() {
            self.request_failed(client, session);
        }
        done.unwrap_or(false)
    }

    /// When a mutation that waits can run. The end of an import and room in the backlog wake the
    /// loop by themselves.
    pub(super) fn waiting_deadline(&self) -> Option<Instant> {
        self.waiting.next_at().filter(|_| self.takes_mutations())
    }
}
