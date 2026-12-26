//! The limit on mutations (sessions and projects created, changed, closed; `docs/10` §2:
//! per-connection rate and memory limits), and those that wait for it. None is dropped in silence:
//! one that came too fast, while the backlog is full, while an import replaces the projects or while a
//! move is being stored, runs
//! later, in the order its client sent them, also when that client is gone by then. What waits of a
//! client is bounded; one that sends more is disconnected, connects again and is told what is
//! true. What those that are gone left is bounded in all, apart from the others, so that a process
//! that connects again and again costs no other client its room. Closing a session never waits:
//! each ends once, so what that costs is bounded by the sessions there are.
//!
//! A signal that ends the daemon does not wait for them: they are dropped, with a warning. None was
//! done, stored or answered.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use ferrum_proto::{ClientMessage, encode_frame};

use super::Daemon;
use crate::client::{Phase, take_message};
use crate::layout;
use crate::session::guarded;

/// Mutations a client may send in a burst, and the interval in which one more is allowed. A person
/// clicking never comes near; a process creating projects in a loop is held to 20 per second.
const BURST: u32 = 32;
const INTERVAL: Duration = Duration::from_millis(50);
/// With this much waiting of a client, or of all that are gone, no more is kept: far more than a
/// person changes while an import runs, and done within minutes. What comes before that is kept
/// whatever its size, one frame at most, so a large recipe is not refused for being one.
const MAX_CHANGES: usize = 4_000;
const MAX_BYTES: usize = 512 * 1_024;

/// The mutations of one client.
struct Queue {
    /// How many more it may do since `since`: a token bucket.
    tokens: u32,
    since: Instant,
    /// The frames of those that wait: bytes, so that what they take is known.
    frames: Vec<u8>,
    /// How many they are.
    changes: usize,
}

/// Whether so much waits that no more is kept.
fn is_full(changes: usize, bytes: usize) -> bool {
    changes >= MAX_CHANGES || bytes >= MAX_BYTES
}

/// The mutations of every client.
#[derive(Default)]
pub(super) struct Waiting(BTreeMap<u64, Queue>);

impl Waiting {
    fn queue(&mut self, client: u64, now: Instant) -> &mut Queue {
        let new = || Queue { tokens: BURST, since: now, frames: Vec::new(), changes: 0 };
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

    pub(super) fn holds(&self, client: u64) -> bool {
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
        let queue = self.queue(client, now);
        if is_full(queue.changes, queue.frames.len()) {
            return false;
        }
        let start = queue.frames.len();
        if encode_frame(message, &mut queue.frames).is_err() {
            queue.frames.truncate(start);
            return false; // it came in a frame, so it fits in one
        }
        queue.changes += 1;
        true
    }

    /// Forgets the clients that are gone, once nothing of them waits. Of what they left the
    /// smaller queues stay: a window that closed left a few changes, not one that floods.
    fn forget_gone(&mut self, is_here: impl Fn(u64) -> bool) {
        self.0.retain(|&id, queue| !queue.frames.is_empty() || is_here(id));
        let mut gone: Vec<(usize, u64)> = Vec::new(); // allocates only while some wait
        gone.extend(
            self.0.iter().filter(|(id, _)| !is_here(**id)).map(|(&id, q)| (q.frames.len(), id)),
        );
        gone.sort_unstable();
        let (mut changes, mut bytes) = (0, 0);
        for (_, id) in gone {
            if is_full(changes, bytes) {
                tracing::warn!("clients that are gone left more changes than can wait; dropped");
                self.0.remove(&id);
            } else if let Some(queue) = self.0.get(&id) {
                changes += queue.changes;
                bytes += queue.frames.len();
            }
        }
    }

    /// The next one of `client`.
    fn pop(&mut self, client: u64) -> Option<ClientMessage> {
        let queue = self.0.get_mut(&client)?;
        let message = take_message(&mut queue.frames).ok().flatten();
        queue.changes = queue.changes.saturating_sub(1);
        if queue.frames.is_empty() || message.is_none() {
            (queue.frames, queue.changes) = (Vec::new(), 0);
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
        !self.is_backlog_full() && !self.transfer.is_importing() && self.moving.is_none()
    }

    /// Does the mutations whose turn has come.
    pub(super) fn run_waiting(&mut self) {
        let clients = &self.clients;
        self.waiting.forget_gone(|id| clients.contains_key(&id));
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
            let message = self.without_gone_panes(message);
            self.handle_mutation(client, message);
            true
        });
        if done.is_none() {
            self.request_failed(client, session);
        }
        done.unwrap_or(false)
    }

    /// An import replaced the projects: what waits about one, which was asked of the one before, is
    /// not done to the new one that may have its id. What only makes a new one still waits.
    pub(super) fn forget_replaced(&mut self) {
        let clients: Vec<u64> = self.waiting.0.keys().copied().collect();
        for client in clients {
            let all: Vec<_> = std::iter::from_fn(|| self.waiting.pop(client)).collect();
            for message in all {
                match message {
                    ClientMessage::CreateProject { .. }
                    | ClientMessage::NewProject(_)
                    | ClientMessage::QuickTerminal { .. } => {
                        let now = self.ports.clock.now();
                        let _fits = self.waiting.push(client, &message, now); // it did before
                    }
                    other => self.tell_forgotten(client, &other),
                }
            }
        }
    }

    /// `client` learns what is there instead of what it asked for, where it waits for an answer.
    fn tell_forgotten(&mut self, client: u64, message: &ClientMessage) {
        tracing::warn!("a change of a project that an import replaced is not made");
        match *message {
            ClientMessage::OpenProject { request, .. }
            | ClientMessage::DuplicateLayout { request, .. } => self.answer(client, request, None),
            ClientMessage::SaveLayout { project_id, .. } => self.layout_reply(client, project_id),
            ClientMessage::SetRecipe { project_id, .. } => self.recipe_reply(client, project_id),
            _ => {}
        }
    }

    /// A layout that waited, without the sessions that closed meanwhile: it would be refused.
    fn without_gone_panes(&self, message: ClientMessage) -> ClientMessage {
        let ClientMessage::SaveLayout { project_id, layout } = message else { return message };
        let project = self.projects.get(ferrum_project::ProjectId(project_id.0));
        let listed = project.map_or(&[][..], |project| project.sessions());
        let is_gone = |key| !listed.iter().any(|entry| entry.key == key);
        ClientMessage::SaveLayout { project_id, layout: layout::without(layout, is_gone) }
    }

    /// When a mutation that waits can run. The end of an import and room in the backlog wake the
    /// loop by themselves.
    pub(super) fn waiting_deadline(&self) -> Option<Instant> {
        self.waiting.next_at().filter(|_| self.takes_mutations())
    }
}
