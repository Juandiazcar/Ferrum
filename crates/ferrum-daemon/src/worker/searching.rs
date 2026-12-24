//! Searches on the worker. A search over a long line takes seconds, and a session's output is not
//! read while its reflow waits: every [`SLICE`] a search does the jobs that came meanwhile, for about
//! a [`REFLOW_BUDGET`], and goes on where it was, so it loses no work and ends however often sessions
//! are resized.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::time::{Duration, Instant};

use ferrum_proto::{SearchOptions, SessionId};

use super::{Desk, Done, Job, REFLOW_BUDGET};
use crate::search::{Found, Matcher, SearchInput, search};

/// Time a search has the worker for itself between two looks at the other jobs: a quarter of a
/// frame at 60 Hz, so a reflow hardly waits, and a stream of them leaves the search its part.
pub(super) const SLICE: Duration = Duration::from_millis(4);

/// A query as a client sent it; the worker compiles it (`Matcher::new`), never the I/O thread.
pub(crate) struct Query {
    pub(crate) text: String,
    pub(crate) options: SearchOptions,
    /// The number of a `Find` (protocol 1.5, answered with `Matches`); `None` for a `Search`
    /// (1.0, answered with `SearchResults`).
    pub(crate) request: Option<u64>,
}

/// The stable numbering and the line of the top screen row when a job's input was taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub(crate) numbering: u32,
    pub(crate) top: u64,
}

/// Who asked for a search and which answer it gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Asker {
    pub(crate) client: u64,
    pub(crate) request: Option<u64>,
    pub(crate) stamp: Stamp,
}

/// A regular expression that is invalid or needs too much memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InvalidPattern;

/// A search for the worker.
pub(crate) struct SearchJob {
    pub(crate) session: SessionId,
    pub(crate) stamp: Stamp,
    pub(crate) client: u64,
    pub(crate) input: SearchInput,
    pub(crate) query: Query,
    pub(crate) cancel: Arc<AtomicBool>,
}

/// The searches that wait for the one that runs: one per session at most, as a newer one cancels
/// the one before it.
#[derive(Default)]
pub(super) struct Waiting(VecDeque<Box<SearchJob>>);

impl Waiting {
    fn push(&mut self, job: Box<SearchJob>) {
        self.0.retain(|job| !job.cancel.load(Ordering::Acquire));
        self.0.push_back(job);
    }

    pub(super) fn pop(&mut self) -> Option<Box<SearchJob>> {
        self.0.pop_front()
    }
}

impl Desk<'_> {
    /// Runs a search to its end, doing the other jobs in between.
    pub(super) fn search(&mut self, job: SearchJob) -> Done {
        let SearchJob { session, stamp, client, input, query, cancel } = job;
        let _span = tracing::debug_span!("search", session = session.0).entered();
        let found = catch_unwind(AssertUnwindSafe(|| {
            let matcher = Matcher::new(&query.text, query.options).ok_or(InvalidPattern)?;
            let mut slice = Instant::now();
            Ok(search(&input, &matcher, &mut || {
                if slice.elapsed() >= SLICE {
                    self.give_way();
                    slice = Instant::now();
                }
                self.is_closed || cancel.load(Ordering::Acquire)
            }))
        }));
        let found = found.unwrap_or_else(|_| {
            tracing::error!(session = session.0, "a search panicked");
            Ok(Found::default())
        });
        Done::Searched {
            session,
            asker: Asker { client, request: query.request, stamp },
            found,
            cancel,
        }
    }

    /// Does the jobs in the queue, for about as long as one reflow takes, and then a [`SLICE`] of
    /// an image; the searches among the jobs wait. Two sessions that are resized all the time
    /// would keep the queue from ever being empty, and the search and the images from going on.
    /// The jobs have their turn again after the image, so none waits for it and a search in a row.
    pub(super) fn give_way(&mut self) {
        self.do_waiting_jobs();
        if !self.images.is_empty() {
            self.decode_some();
            self.do_waiting_jobs();
        }
    }

    fn do_waiting_jobs(&mut self) {
        let begun = Instant::now();
        while begun.elapsed() < REFLOW_BUDGET {
            let next = self.inbox.try_recv();
            if next.is_ok() {
                self.tell_room();
            }
            match next {
                Ok(Job::Search(job)) => self.waiting.push(job),
                Ok(job) => self.perform(job),
                Err(TryRecvError::Empty) => return,
                // The daemon stops: nobody waits for a search or an image.
                Err(TryRecvError::Disconnected) => {
                    self.images.clear();
                    self.is_closed = true;
                    return;
                }
            }
        }
    }
}
