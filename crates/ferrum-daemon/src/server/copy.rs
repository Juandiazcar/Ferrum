//! Copying a selection (`CopySelection`, protocol 1.4, `FR-UI-009`). Every request gets its own
//! `SelectionText`: they wait in order, at most [`MAX_WAITING_COPIES`] per client, and one at a
//! time is read on the worker (`docs/02` §5, A-04) and written out whole, so a client costs at
//! most one copy's text whatever it asks for. The selection is the one at the request: clearing
//! it afterwards does not change the copy. A copy that cannot be given (its lines were
//! renumbered meanwhile, too many wait, the output for the clients is full or needs its room) is
//! answered empty and truncated.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ferrum_proto::{DaemonMessage, SessionId, Text};
use ferrum_vt::Copied;

use super::Daemon;
use crate::client::{Client, Whole, refused_copy};
use crate::selection::Selected;
use crate::session::guarded;
use crate::worker::{CancelOnDrop, CopyJob, Job};

/// Copies of a client waiting for the one before: as many as the UI has unanswered at most
/// (`ferrum-app` `ipc/desk.rs`, `MAX_DESK_CHORES`).
const MAX_WAITING_COPIES: usize = 64;
/// What a session failed while its screen was copied reports.
const FAILED_IN_COPY: &str = "internal error while copying text";

/// The copies a client asked for and has no answer to yet.
#[derive(Default)]
pub(crate) struct Copies {
    waiting: VecDeque<Waiting>,
    /// The copy on the worker: dropped with the client, which cancels it.
    running: Option<CancelOnDrop>,
}

struct Waiting {
    session: SessionId,
    request: u64,
    /// The session's numbering at the request.
    numbering: u32,
    of: CopyOf,
}

/// What starting copies did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Started {
    /// Nothing to write came of it.
    Quiet,
    /// A copy was answered at once: that answer is to be written.
    Answered,
}

/// What a copy is of.
enum CopyOf {
    /// The selection at the request, if there was one.
    Selection(Option<Selected>),
    /// The selection a walk (`crate::selection::Walk`) was making at the request.
    Walk(Arc<AtomicBool>),
}

impl Copies {
    /// The walk `flag` ended with `selection`: the copies that waited for it are of that.
    pub(super) fn resolve(&mut self, flag: &Arc<AtomicBool>, selection: Option<Selected>) {
        for copy in &mut self.waiting {
            if matches!(&copy.of, CopyOf::Walk(walk) if Arc::ptr_eq(walk, flag)) {
                copy.of = CopyOf::Selection(selection);
            }
        }
    }
}

impl Daemon {
    /// Takes a `CopySelection` in.
    pub(super) fn copy_selection(&mut self, client: u64, id: SessionId, request: u64) {
        let numbering = self.sessions.get(&id).map_or(0, |session| session.numbering);
        let Some(c) = self.clients.get_mut(&client) else { return };
        if c.copies.waiting.len() >= MAX_WAITING_COPIES {
            tracing::warn!("a client asked for too many copies; one was refused");
            return answer_copy(c, request, refused());
        }
        let view = c.views.get(&id);
        let of = match view.and_then(|view| view.walk.as_ref()) {
            Some(walk) => CopyOf::Walk(walk.job.flag()),
            None => CopyOf::Selection(view.and_then(|view| view.selection)),
        };
        c.copies.waiting.push_back(Waiting { session: id, request, numbering, of });
        let _flushed_this_turn = self.start_copy(client);
    }

    /// Starts the next copy of every client that waits for one, after a flush. A copy may be
    /// answered at once; that answer is written here too: nothing else would wake the loop for it.
    pub(super) fn start_copies(&mut self) {
        let mut ids = std::mem::take(&mut self.scratch_clients);
        loop {
            ids.clear();
            let waiting = self.clients.iter().filter(|(_, c)| !c.copies.waiting.is_empty());
            ids.extend(waiting.map(|(&id, _)| id));
            let mut started = Started::Quiet;
            for &id in &ids {
                if self.start_copy(id) == Started::Answered {
                    started = Started::Answered;
                }
            }
            if started == Started::Quiet {
                break;
            }
            self.flush_clients();
        }
        self.scratch_clients = ids;
    }

    /// Puts the client's next copy on the worker, once the one before was read and written out.
    fn start_copy(&mut self, client: u64) -> Started {
        let mut started = Started::Quiet;
        while let Some(c) = self.clients.get_mut(&client)
            && let Some(copy) = next_copy(c)
        {
            let request = copy.request;
            match self.copy_job(client, &copy) {
                Ok(job) => {
                    self.submit(Job::Copy(Box::new(job)));
                    break;
                }
                Err(answer) => {
                    started = Started::Answered;
                    if let Some(c) = self.clients.get_mut(&client) {
                        answer_copy(c, request, answer);
                    }
                }
            }
        }
        started
    }

    /// The job for `copy`, or its answer when there is nothing to read.
    fn copy_job(&mut self, client: u64, copy: &Waiting) -> Result<CopyJob, Copied> {
        let selected = match &copy.of {
            CopyOf::Selection(selected) => selected.ok_or_else(Copied::default)?,
            CopyOf::Walk(_) => return Err(refused()), // cancelled: another click came
        };
        let session = self.sessions.get(&copy.session).ok_or_else(refused)?;
        if session.numbering != copy.numbering {
            return Err(refused());
        }
        let term = session.term.as_deref().ok_or_else(refused)?;
        let source = guarded(|| selected.current(term).map(|s| (*s, term.copy_source())));
        let Some(source) = source else {
            self.fail_session(copy.session, FAILED_IN_COPY);
            return Err(refused());
        };
        let (selection, source) = source.ok_or_else(Copied::default)?;
        let c = self.clients.get_mut(&client).ok_or_else(refused)?;
        let cancel = c.copies.running.insert(CancelOnDrop::default()).flag();
        Ok(CopyJob { client, request: copy.request, source, selection, cancel })
    }

    /// The worker read a copy (`None`: it panicked): its answer goes out whole.
    pub(super) fn copied(&mut self, client: u64, request: u64, copied: Option<Copied>) {
        let Some(c) = self.clients.get_mut(&client) else { return };
        c.copies.running = None;
        answer_copy(c, request, copied.unwrap_or_else(refused));
    }
}

/// The client's next copy, if none is under way and its selection is known.
fn next_copy(client: &mut Client) -> Option<Waiting> {
    if client.copies.running.is_some() || client.holds_copy() {
        return None;
    }
    let front = client.copies.waiting.front()?;
    if let CopyOf::Walk(flag) = &front.of {
        let walk = client.views.get(&front.session).and_then(|view| view.walk.as_ref());
        if walk.is_some_and(|walk| walk.job.is(flag)) {
            return None;
        }
    }
    client.copies.waiting.pop_front()
}

/// The answer to a copy that could not be given.
fn refused() -> Copied {
    Copied { text: String::new(), is_truncated: true }
}

/// Answers `request`; a text that does not fit in the output of all clients is refused.
fn answer_copy(client: &mut Client, request: u64, copied: Copied) {
    let (is_empty, is_truncated) = (copied.text.is_empty(), copied.is_truncated);
    let text = Text::new(copied.text);
    let answer = DaemonMessage::SelectionText { request, text, is_truncated };
    if is_empty {
        client.send(&answer);
    } else if !client.send_whole(&answer, Whole::Copy(request)) {
        client.send(&refused_copy(request));
    }
}
