//! Prompt listings of the clients (`ListPrompts`, protocol 1.5, `docs/09` §5). Every request gets
//! its own `Prompts`. One listing of a client is on the worker at a time and one more waits per
//! session, so requests cannot pile up; a newer request about the same session replaces the one
//! waiting and stops the one running, and both are answered with no prompt.

use ferrum_proto::{DaemonMessage, List, SessionId};

use super::Daemon;
use crate::prompts::{PromptAsk, PromptInput, PromptJob, PromptList};
use crate::session::guarded;
use crate::worker::{CancelOnDrop, Job, Stamp};

/// What a session failed while its prompts were copied reports.
const FAILED_IN_PROMPTS: &str = "internal error while looking for prompts";

/// The listings a client asked for and has no answer to yet.
#[derive(Debug, Default)]
pub(crate) struct Listings {
    /// One per session at most.
    waiting: Vec<(SessionId, PromptAsk)>,
    /// The listing on the worker: dropped with the client, which cancels it.
    running: Option<(SessionId, CancelOnDrop)>,
}

impl Listings {
    /// Queues `ask` in the place of the one that waits for session `id`, which is returned.
    fn queue(&mut self, id: SessionId, ask: PromptAsk) -> Option<PromptAsk> {
        if let Some((_, job)) = self.running.as_ref().filter(|(session, _)| *session == id) {
            job.cancel();
        }
        if let Some((_, waiting)) = self.waiting.iter_mut().find(|(session, _)| *session == id) {
            return Some(std::mem::replace(waiting, ask));
        }
        self.waiting.push((id, ask));
        None
    }

    /// The client does not show session `id` any more.
    pub(crate) fn forget(&mut self, id: SessionId) {
        self.waiting.retain(|(session, _)| *session != id);
        if let Some((_, job)) = self.running.as_ref().filter(|(session, _)| *session == id) {
            job.cancel();
        }
    }
}

impl Daemon {
    /// Takes a `ListPrompts` in.
    pub(super) fn list_prompts(&mut self, client: u64, id: SessionId, ask: PromptAsk) {
        let Some(session) = self.sessions.get(&id) else { return };
        let stamp = Stamp { numbering: session.numbering, top: 0 };
        let Some(c) = self.clients.get_mut(&client) else { return };
        if let Some(replaced) = c.listings.queue(id, ask) {
            c.send(&answer(id, replaced, (stamp, PromptList::default())));
        }
    }

    /// Puts the next listing of every client that has none running on the worker, once the
    /// terminal is here (not lent to a reflow).
    pub(super) fn start_listings(&mut self) {
        let mut ids = std::mem::take(&mut self.scratch_clients);
        ids.clear();
        let is_ready =
            |listings: &Listings| listings.running.is_none() && !listings.waiting.is_empty();
        ids.extend(self.clients.iter().filter(|(_, c)| is_ready(&c.listings)).map(|(&id, _)| id));
        for &client in &ids {
            self.start_listing(client);
        }
        self.scratch_clients = ids;
    }

    fn start_listing(&mut self, client: u64) {
        let sessions = &self.sessions;
        let Some(c) = self.clients.get_mut(&client) else { return };
        c.listings.waiting.retain(|(id, _)| sessions.contains_key(id));
        let next = c.listings.waiting.iter().enumerate().find_map(|(index, (id, _))| {
            let session = sessions.get(id)?;
            Some((index, session.numbering, session.term.as_deref()?))
        });
        let Some((index, numbering, term)) = next else { return };
        let (id, ask) = c.listings.waiting.remove(index);
        let stamp = Stamp { numbering, top: term.screen_line(0) };
        let Some(input) = guarded(|| PromptInput::of(term)) else {
            c.send(&answer(id, ask, (stamp, PromptList::default())));
            return self.fail_session(id, FAILED_IN_PROMPTS);
        };
        let cancel = c.listings.running.insert((id, CancelOnDrop::default())).1.flag();
        let job = PromptJob { client, session: id, input, ask, stamp, cancel };
        self.submit(Job::Prompts(Box::new(job)));
    }

    /// A listing ended: it is answered, and the next one starts in this turn.
    pub(super) fn prompts_listed(
        &mut self,
        (client, id): (u64, SessionId),
        ask: PromptAsk,
        listed: (Stamp, PromptList),
    ) {
        let Some(c) = self.clients.get_mut(&client) else { return };
        c.listings.running = None;
        c.send(&answer(id, ask, listed));
    }
}

fn answer(
    session_id: SessionId,
    ask: PromptAsk,
    (stamp, list): (Stamp, PromptList),
) -> DaemonMessage {
    DaemonMessage::Prompts {
        session_id,
        request: ask.request,
        numbering: stamp.numbering,
        first_line: list.first_line,
        previous: list.previous,
        next: list.next,
        lines: List::new(list.lines).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;

    #[test]
    fn a_newer_request_cancels_the_listing_of_its_session_only() {
        let running = CancelOnDrop::default();
        let flag = running.flag();
        let mut listings = Listings { waiting: Vec::new(), running: Some((SessionId(1), running)) };
        let ask = |request| PromptAsk { request, line: 0 };
        assert_eq!(listings.queue(SessionId(2), ask(1)), None);
        assert!(!flag.load(Ordering::Relaxed), "another session's listing goes on");
        assert_eq!(listings.queue(SessionId(1), ask(2)), None);
        assert!(flag.load(Ordering::Relaxed), "the newer request stops the one running");
    }
}
