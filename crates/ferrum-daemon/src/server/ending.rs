//! *End sessions* (protocol 1.9, `docs/09` §8): every session ends at once, and nothing that was
//! asked for before starts another one afterwards. What the client sent earlier and still waits
//! (`waiting.rs`) is done in its turn and what it started ends too; an import goes on, but its
//! sessions do not start (`transfer.rs`). Only then the client is answered, so a window that waits
//! for the answer leaves nothing running. It is done also when the client is gone by then.

use ferrum_proto::{END_SESSIONS_MINOR, SessionId};

use super::Daemon;

impl Daemon {
    pub(super) fn end_all(&mut self, client: u64, request: u64) {
        if !self.clients.get(&client).is_some_and(|c| c.speaks(END_SESSIONS_MINOR)) {
            return;
        }
        self.transfer.hold_starts();
        self.close_all();
        self.endings.insert(client, request);
    }

    fn close_all(&mut self) {
        let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
        for session in sessions {
            self.close_session(session);
        }
    }

    /// Answers the clients whose earlier changes are all done. An import holds back the `Closed`
    /// of the sessions, which come first.
    pub(super) fn finish_endings(&mut self) {
        if self.endings.is_empty() || self.transfer.is_importing() {
            return;
        }
        let is_done = |client: &u64| !self.waiting.holds(*client);
        let done: Vec<u64> = self.endings.keys().copied().filter(is_done).collect();
        for client in done {
            let Some(request) = self.endings.remove(&client) else { continue };
            self.close_all();
            self.answer(client, request, None);
        }
        if self.endings.is_empty() {
            self.transfer.settle_starts();
        }
    }

    /// `client` may show the sessions an import brought: those that *End sessions* held back
    /// start, once nobody waits for that any more.
    pub(super) fn wants_sessions(&mut self, client: u64) {
        if !self.endings.contains_key(&client) {
            self.transfer.want_starts();
            if self.endings.is_empty() {
                self.transfer.settle_starts();
            }
        }
    }
}
