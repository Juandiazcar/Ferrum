//! Searches (FR-TERM-015) of the clients: the input is taken here from the terminal, the worker
//! reads it while the session keeps running (`docs/02` §5), and the answer goes to the client that
//! asked. The lines of an answer are stable ([`Stamp`]), so output written meanwhile does not move
//! them. A search nobody waits for any more (its client is gone, shows another session, closed the
//! search or changed it) is cancelled.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ferrum_proto::{
    ClientMessage, DaemonMessage, FindOutcome, List, SEARCH_MINOR, SearchMatch, SessionId,
    StableMatch,
};

use super::Daemon;
use super::state::MINOR_WITH_FAILED;
use crate::prompts::PromptAsk;
use crate::search::{Found, SearchInput};
use crate::session::guarded;
use crate::worker::{Asker, CancelOnDrop, InvalidPattern, Job, Query, SearchJob, Stamp};

/// What a session failed while its screen was copied for a search reports.
const FAILED_IN_SEARCH: &str = "internal error while preparing a search";

impl Daemon {
    /// `Search`, and the requests of protocol 1.5: a client that negotiated less has no answer it
    /// could decode to those.
    pub(super) fn handle_search(&mut self, client: u64, message: ClientMessage) {
        let speaks = self.clients.get(&client).is_some_and(|c| c.speaks(SEARCH_MINOR));
        match message {
            ClientMessage::Search { session_id, query, options } => {
                let query = Query { text: query.into_string(), options, request: None };
                self.search(client, session_id, query);
            }
            _ if !speaks => {}
            // An empty query has no matches: it ends the client's search.
            ClientMessage::Find { session_id, query, .. } if query.as_str().is_empty() => {
                self.end_search(client, session_id);
            }
            ClientMessage::Find { session_id, request, query, options } => {
                let query = Query { text: query.into_string(), options, request: Some(request) };
                self.search(client, session_id, query);
            }
            ClientMessage::ListPrompts { session_id, request, line } => {
                self.list_prompts(client, session_id, PromptAsk { request, line });
            }
            ClientMessage::RefreshCwd { session_id } => self.refresh_cwd(session_id),
            _ => {}
        }
    }

    /// Starts a search on the worker over the session's history as it is now; the session keeps
    /// running (`docs/02` §5). A newer search cancels the one running.
    fn search(&mut self, client: u64, id: SessionId, query: Query) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        session.searching = None;
        session.pending_search = Some((client, query));
        self.start_search(id);
    }

    /// `client` does not wait for its search of session `id` any more.
    pub(super) fn end_search(&mut self, client: u64, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        session.searching.take_if(|(asker, _)| *asker == client);
        session.pending_search.take_if(|(asker, _)| *asker == client);
    }

    /// Starts the pending search of session `id` once its terminal is here (not lent to a
    /// reflow).
    pub(super) fn start_search(&mut self, id: SessionId) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(term) = session.term.as_deref() else { return };
        let Some((client, query)) = session.pending_search.take() else { return };
        let cancel = session.searching.insert((client, CancelOnDrop::default())).1.flag();
        let stamp = Stamp { numbering: session.numbering, top: term.screen_line(0) };
        let Some(input) = guarded(|| SearchInput::of(term)) else {
            return self.fail_session(id, FAILED_IN_SEARCH);
        };
        let job = SearchJob { session: id, stamp, client, input, query, cancel };
        self.submit(Job::Search(Box::new(job)));
    }

    /// A search ended: its result goes to the client that asked, unless a newer search replaced
    /// it or the session is gone.
    pub(super) fn searched(
        &mut self,
        id: SessionId,
        asker: Asker,
        found: Result<Found, InvalidPattern>,
        cancel: &Arc<AtomicBool>,
    ) {
        let Some(session) = self.sessions.get_mut(&id) else { return };
        if cancel.load(Ordering::Acquire) {
            return;
        }
        session.searching.take_if(|(_, search)| search.is(cancel));
        let Some(c) = self.clients.get_mut(&asker.client) else { return };
        let message = match asker.request {
            Some(request) if c.speaks(SEARCH_MINOR) => {
                stable_matches(id, request, asker.stamp, found)
            }
            None if c.speaks(MINOR_WITH_FAILED) => {
                // An invalid expression matches nothing: 1.1 has no word for it.
                let Found { matches, is_truncated } = found.unwrap_or_default();
                let matches = List::new(matches.into()).unwrap_or_default();
                DaemonMessage::SearchResults { session_id: id, matches, is_truncated }
            }
            _ => return,
        };
        c.send(&message);
    }
}

/// The `Matches` that answers `request`: the matches by stable lines.
fn stable_matches(
    session_id: SessionId,
    request: u64,
    stamp: Stamp,
    found: Result<Found, InvalidPattern>,
) -> DaemonMessage {
    let outcome = match &found {
        Err(InvalidPattern) => FindOutcome::InvalidPattern,
        Ok(found) if found.is_truncated => FindOutcome::Truncated,
        Ok(_) => FindOutcome::Complete,
    };
    let line = |line: i32| stamp.top.saturating_add_signed(i64::from(line));
    let stable = |found: SearchMatch| StableMatch {
        line: line(found.start.line),
        col: found.start.col,
        end_line: line(found.end.line),
        end_col: found.end.col,
    };
    let matches = found.unwrap_or_default().matches.into_iter().map(stable).collect();
    DaemonMessage::Matches {
        session_id,
        request,
        numbering: stamp.numbering,
        outcome,
        matches: List::new(matches).unwrap_or_default(),
    }
}
