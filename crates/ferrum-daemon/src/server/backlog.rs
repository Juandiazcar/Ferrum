//! Jobs that did not fit the worker's channel, kept in order for the next turn (`docs/05` §5:
//! bounded queues). The backlog stays bounded: seals, reflows and closes are bounded by the
//! sessions (at most two pending chunks each, one reflow, one close), copies by the clients (one
//! each, `copy.rs`), the clip sweep is one, a newer search of a session replaces its older
//! one, a newer image of a session and a newer walk of a view their cancelled one, a newer
//! write of a file replaces the older one where it stands (it carries every change before it, so
//! an announcement queued after the older write still follows a write that holds its change), and
//! mutations (announcements) wait while the backlog holds
//! [`MAX_BACKLOG_JOBS`] jobs (`waiting.rs`), but for the end of a session, which is bounded by the
//! sessions too.

use std::collections::VecDeque;

use super::Daemon;
use crate::worker::Job;

/// Jobs above which mutations wait: far more than a burst of a person's actions, and a
/// few hundred small jobs at most (a write is one project file of a few KiB).
const MAX_BACKLOG_JOBS: usize = 256;

/// Jobs waiting for room in the worker's channel.
#[derive(Default)]
pub(super) struct Backlog {
    jobs: VecDeque<Job>,
}

impl Backlog {
    pub(super) fn is_empty(&self) -> bool {
        self.jobs.is_empty()
    }

    pub(super) fn len(&self) -> usize {
        self.jobs.len()
    }

    pub(super) fn pop(&mut self) -> Option<Job> {
        self.jobs.pop_front()
    }

    /// Keeps `job`, merging it with a job it supersedes.
    pub(super) fn push(&mut self, job: Job) {
        match job {
            Job::Write(write) => {
                let older = self.jobs.iter_mut().find_map(|queued| match queued {
                    Job::Write(queued) if queued.path == write.path => Some(queued),
                    _ => None,
                });
                match older {
                    Some(older) => older.text = write.text,
                    None => self.jobs.push_back(Job::Write(write)),
                }
            }
            Job::Search(search) => {
                let session = search.session;
                self.jobs
                    .retain(|queued| !matches!(queued, Job::Search(s) if s.session == session));
                self.jobs.push_back(Job::Search(search));
            }
            Job::Decode(image) => {
                let session = image.session;
                self.jobs
                    .retain(|queued| !matches!(queued, Job::Decode(d) if d.session == session));
                self.jobs.push_back(Job::Decode(image));
            }
            Job::Walk(walk) => {
                let of = (walk.client, walk.session);
                self.jobs.retain(
                    |queued| !matches!(queued, Job::Walk(w) if (w.client, w.session) == of),
                );
                self.jobs.push_back(Job::Walk(walk));
            }
            other => self.jobs.push_back(other),
        }
    }
}

impl Daemon {
    /// Sends a job to the worker, or keeps it, in order, for the next turn.
    pub(super) fn submit(&mut self, job: Job) {
        let Some(job) = self.hold_for_import(job) else { return };
        if !self.backlog.is_empty() {
            return self.backlog.push(job);
        }
        if let Err(job) = self.worker.try_send(job) {
            self.backlog.push(job);
        }
    }

    /// Whether mutations must wait (`MAX_BACKLOG_JOBS`), what an import holds back included.
    pub(super) fn is_backlog_full(&self) -> bool {
        self.backlog.len().saturating_add(self.transfer.held()) >= MAX_BACKLOG_JOBS
    }

    pub(super) fn send_backlog(&mut self) {
        while let Some(job) = self.backlog.pop() {
            if let Err(job) = self.worker.try_send(job) {
                self.backlog.jobs.push_front(job);
                break;
            }
        }
    }

    /// Ends the worker once it did all that was asked of it.
    pub(super) fn shutdown(&mut self) {
        let mut backlog = std::mem::take(&mut self.backlog);
        while let Some(job) = backlog.pop() {
            self.submit_blocking(job);
        }
        self.worker.stop();
    }

    /// At shutdown the remaining jobs (project writes) must not be lost: wait for room.
    fn submit_blocking(&mut self, mut job: Job) {
        loop {
            match self.worker.try_send(job) {
                Ok(()) => return,
                Err(back) => {
                    job = back;
                    while self.worker.done.try_recv().is_ok() {}
                    std::thread::yield_now();
                }
            }
        }
    }
}
