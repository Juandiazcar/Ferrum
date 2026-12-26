//! The worker thread (`docs/02` §5): CPU-heavy and blocking work off the I/O thread, through
//! bounded channels.
//!
//! - **Seal**: LZ4 compression of a full history chunk (maintainer decisions Q-21/Q-26); the
//!   pending chunk is an immutable handle, the sealed blob goes back to the session.
//! - **Reflow**: the session's terminal is lent (moved) to the worker and given back; the reflow
//!   stops at a chunk boundary when a newer size cancels it (`docs/05` §5) or when its time budget
//!   is spent, so the session's output is read before it resumes (`docs/02` §3.2).
//! - **Search** ([`searching`]): compiles the query and searches a history snapshot and a screen
//!   copy, while the session runs on. It gives way to every other job.
//! - **Decode** ([`decoding`]): an image, a slice at a time, in turn with those of other sessions.
//! - **Prompts**: lists the prompt marks of a history snapshot and a screen copy (`crate::prompts`).
//! - **Copy**: the text of a client's selection, read from a copy source taken off the terminal
//!   (history handles and the screen rows), so a copy over a long or spilled history never holds
//!   the I/O thread (A-04). It stops at the next row once its client is gone.
//! - **Walk**: finds the ends of a logical line too long to walk on the I/O thread, for a
//!   triple-click, from such a copy source.
//! - **Sweep**: removes the pasted images that are a day old (it reads a directory).
//! - **Close**: ends a session's processes (`PtyChild::close` can take a moment on old `ConPTY`
//!   builds).
//! - **Stage**, **Dump**, **Import**, **Replay**: the daemon's files of an export or import
//!   (`crate::transfer`, `crate::history`); all but the first go in slices.
//! - **Write**: atomic writes of project files (`docs/02` §8).
//!
//! Every job runs under `catch_unwind`: a bug fails its session or is logged, and the worker goes on
//! (`NFR-REL-01`). Results come back on a bounded channel and wake the I/O thread through its
//! `mio::Waker`. The worker may block on that channel; the I/O thread never blocks on the worker (it
//! uses `try_send` and keeps what did not fit) but in [`Worker::stop`], which closes the channel
//! first, so they cannot deadlock.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use ferrum_proto::{DaemonMessage, SessionId};
use ferrum_pty::PtyChild;
use ferrum_scrollback::{ChunkSealer, PendingChunk, ScrollbackError, SealedBlob};
use ferrum_vt::{ImageError, Picture, Reflowed, Size};

use crate::clip_sweep::ClipSweep;
use crate::encode::Term;
use crate::history::{Dump, Replay};
use crate::projects::Write;
use crate::prompts::{PromptAsk, PromptJob, PromptList};
use crate::search::Found;
use crate::session::{caught, guarded};
use crate::transfer::{self, Import, ImportError, Imported};

mod copying;
mod decoding;
mod files;
mod searching;

pub(crate) use copying::{CopyJob, WalkJob};
use copying::{copy, walk};
pub(crate) use decoding::DecodeJob;
use files::{advance_dump, advance_import, advance_replay, remove, run_sweep, save};
pub(crate) use searching::{Asker, InvalidPattern, Query, SearchJob, Stamp};

/// Jobs waiting in the channel. The worker drains it continuously; what does not fit waits in the
/// I/O thread's backlog, whose size is bounded by the sessions and the mutation cap
/// (`server.rs`), and the worker wakes that thread once there is room ([`Room`]).
const JOB_QUEUE: usize = 64;
/// Results waiting for the I/O thread; the worker waits when it is full.
const RESULT_QUEUE: usize = 64;
/// Time a reflow runs on the worker before it gives the terminal back: one frame at 60 Hz, so a
/// session's output waits at most about a frame (`docs/02` §3.2).
pub(crate) const REFLOW_BUDGET: Duration = Duration::from_millis(16);
/// Stack of the worker: LZ4 and reflow keep their buffers on the heap (`docs/03` §3 rule 9).
const STACK_BYTES: usize = 512 * 1_024;

/// The asker's end of a job's cancel flag: dropping it cancels the job, so work whose client or
/// view is gone stops.
#[derive(Debug, Default)]
pub(crate) struct CancelOnDrop(Arc<AtomicBool>);

impl CancelOnDrop {
    /// The worker's end.
    pub(crate) fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.0)
    }

    /// Cancels the job without forgetting it: it still reports its end.
    pub(crate) fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether `flag` is this job's.
    pub(crate) fn is(&self, flag: &Arc<AtomicBool>) -> bool {
        Arc::ptr_eq(&self.0, flag)
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// What a reflow does: a new size, or the rest of a reflow that yielded at the current size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReflowTarget {
    Resize(Size),
    Resume,
}

/// A reflow for the worker: it stops at a chunk boundary when `cancel` is set (a newer size) or
/// when `budget` is spent (`docs/02` §3.2: a time budget and yield), and gives the terminal
/// back either way.
pub(crate) struct ReflowJob {
    pub(crate) session: SessionId,
    pub(crate) term: Box<Term>,
    pub(crate) target: ReflowTarget,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) budget: Duration,
}

/// Work for the worker.
pub(crate) enum Job {
    Seal {
        session: SessionId,
        chunk: PendingChunk,
    },
    Reflow(Box<ReflowJob>),
    Search(Box<SearchJob>),
    Decode(Box<DecodeJob>),
    Prompts(Box<PromptJob>),
    Copy(Box<CopyJob>),
    Walk(Box<WalkJob>),
    /// Read the settings file.
    Settings(std::path::PathBuf),
    /// Remove the pasted images that are a day old.
    Sweep(Arc<dyn ClipSweep>, SystemTime),
    Close(Box<dyn PtyChild>),
    /// Copy the projects for an export into a staging directory.
    Stage {
        files: Vec<Write>,
        dir: std::path::PathBuf,
    },
    /// Write a slice of a history for an export.
    Dump(Box<Dump>),
    /// Do a slice of putting the projects of an import in place.
    Import(Box<Import>),
    /// Read a slice of an imported history into a lent terminal.
    Replay(Box<Replay>),
    Write(Write),
    /// As `Write`, and tell whether it is stored: a move of a session waits for it.
    Store(Write),
    /// Delete a project file (the project was removed).
    Remove(std::path::PathBuf),
    /// A message to broadcast once every job queued before it is done (an echo of a mutation
    /// goes out only after its project file is on disk).
    Announce(Box<DaemonMessage>),
    /// A message to one client once every job queued before it is done (`Answered`).
    Reply {
        client: u64,
        message: Box<DaemonMessage>,
    },
}

/// A finished job the I/O thread must act on.
pub(crate) enum Done {
    Sealed {
        session: SessionId,
        blob: Result<SealedBlob, ScrollbackError>,
    },
    /// A lent terminal comes back; `None` when the work on it panicked. `loan` is the flag of the
    /// job it was lent with: the session may have another terminal by now.
    Returned {
        session: SessionId,
        loan: Arc<AtomicBool>,
        term: Option<Box<Term>>,
        reflowed: Reflowed,
    },
    /// A search result; `Err` when the expression is invalid or needs too much memory, and
    /// nothing found when the search panicked.
    Searched {
        session: SessionId,
        asker: Asker,
        found: Result<Found, InvalidPattern>,
        cancel: Arc<AtomicBool>,
    },
    /// The prompts of a session; none when the listing panicked or was cancelled.
    Prompts {
        client: u64,
        session: SessionId,
        ask: PromptAsk,
        stamp: Stamp,
        list: PromptList,
    },
    /// A copy's text; `None` when the copy panicked or was cancelled.
    Copied {
        client: u64,
        request: u64,
        copied: Option<ferrum_vt::Copied>,
    },
    /// The logical line of a walk; `None` when it panicked or was cancelled.
    Walked {
        client: u64,
        session: SessionId,
        line: Option<ferrum_vt::Selection>,
        cancel: Arc<AtomicBool>,
    },
    /// An image was decoded, or could not be.
    Decoded {
        session: SessionId,
        result: Result<Picture, ImageError>,
        cancel: Arc<AtomicBool>,
    },
    /// The sweep ran: how long until the oldest clip left is due, if any is.
    Swept(Option<SystemTime>),
    /// The settings of the file; `None` when it is missing or cannot be used.
    Settings(Option<Box<ferrum_config::Settings>>),
    /// The projects are copied, or could not be.
    Staged(std::io::Result<()>),
    /// A history was written up to here; `Ok(None)`: to its end.
    Dumped(std::io::Result<Option<Box<Dump>>>),
    /// An import goes on after this slice; its end is `Imported`.
    Importing(Box<Import>),
    /// An import ended.
    Imported(Result<Box<Imported>, ImportError>),
    /// An imported history goes on after this slice; its end is `Returned`.
    Replaying(Box<Replay>),
    /// The file is stored; `None` when it could not be.
    Stored(Option<Write>),
    Announced(Box<DaemonMessage>),
    Replied {
        client: u64,
        message: Box<DaemonMessage>,
    },
}

/// Whether a job waits for room in the queue: the worker then wakes the I/O thread when it takes
/// one out, also when that one has no result (`NFR-PERF-06`: nobody retries in a loop).
type Room = Arc<AtomicBool>;

/// The I/O thread's end of the worker.
pub(crate) struct Worker {
    jobs: Option<SyncSender<Job>>,
    wants_room: Room,
    pub(crate) done: Receiver<Done>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// Starts the worker; `wake` is called after every result, and when there is room for a job
    /// that did not fit.
    pub(crate) fn start(wake: Box<dyn Fn() + Send>) -> std::io::Result<Self> {
        let (jobs, inbox) = sync_channel(JOB_QUEUE);
        let (outbox, done) = sync_channel(RESULT_QUEUE);
        let wants_room = Room::default();
        let thread = std::thread::Builder::new()
            .name("daemon-worker".into())
            .stack_size(STACK_BYTES)
            .spawn({
                let wants_room = Arc::clone(&wants_room);
                move || run((&inbox, &wants_room), &outbox, &*wake)
            })?;
        Ok(Self { jobs: Some(jobs), wants_room, done, thread: Some(thread) })
    }

    /// Queues `job` without blocking; gives it back when the queue is full.
    pub(crate) fn try_send(&self, job: Job) -> Result<(), Job> {
        let Some(jobs) = &self.jobs else { return Err(job) };
        let unsent = |error| match error {
            TrySendError::Full(job) | TrySendError::Disconnected(job) => job,
        };
        // Before the queue is looked at: whatever the worker takes out of a full one, it sees this.
        self.wants_room.store(true, Ordering::SeqCst);
        jobs.try_send(job).map_err(unsent)?;
        self.wants_room.store(false, Ordering::SeqCst);
        Ok(())
    }

    /// Finishes the queued jobs (saves, closes) and then those of `left`, and stops the thread.
    pub(crate) fn stop(&mut self, left: impl IntoIterator<Item = Job>) {
        // Results are no longer wanted. Without this end of the channel the worker never waits to
        // hand one over, so waiting for it below is safe.
        self.done = sync_channel(0).1;
        if let Some(jobs) = self.jobs.take() {
            let is_done = left.into_iter().try_for_each(|job| jobs.send(job)).is_ok();
            if !is_done {
                tracing::error!("the worker is gone; the last changes are not stored");
            }
        }
        if let Some(thread) = self.thread.take() {
            let _joined = thread.join(); // a panic was already isolated per job
        }
    }
}

/// What the worker works with.
struct Desk<'a> {
    inbox: &'a Receiver<Job>,
    wants_room: &'a AtomicBool,
    outbox: &'a SyncSender<Done>,
    wake: &'a dyn Fn(),
    sealer: ChunkSealer,
    waiting: searching::Waiting,
    images: decoding::Images,
    /// The I/O thread stopped.
    is_closed: bool,
}

fn run(
    (inbox, wants_room): (&Receiver<Job>, &AtomicBool),
    outbox: &SyncSender<Done>,
    wake: &dyn Fn(),
) {
    let (sealer, waiting) = (ChunkSealer::new(), searching::Waiting::default());
    let images = decoding::Images::default();
    let is_closed = false;
    let mut desk = Desk { inbox, wants_room, outbox, wake, sealer, waiting, images, is_closed };
    loop {
        if let Some(search) = desk.waiting.pop() {
            desk.perform(Job::Search(search));
        } else if !desk.images.is_empty() {
            desk.give_way();
        } else if let Ok(job) = inbox.recv() {
            desk.tell_room();
            desk.perform(job);
        } else {
            return;
        }
    }
}

impl Desk<'_> {
    /// Does `job` and hands its result to the I/O thread; an image is decoded in turns.
    fn perform(&mut self, job: Job) {
        let done = match job {
            Job::Search(job) => Some(self.search(*job)),
            Job::Decode(job) => return self.images.push(*job),
            other => self.attempt(other),
        };
        if let Some(done) = done {
            self.report(done);
        }
    }

    /// Does `job`; a panic in it gives what the I/O thread must know of it (`NFR-REL-01`).
    fn attempt(&mut self, job: Job) -> Option<Done> {
        let failed = failed(&job);
        // Each seal clears the sealer's buffers first, so what a panic left there does no harm.
        guarded(|| perform(job, &mut self.sealer)).unwrap_or(failed)
    }

    /// A job left the queue: the I/O thread may have one waiting for its place.
    fn tell_room(&self) {
        if self.wants_room.swap(false, Ordering::SeqCst) {
            (self.wake)();
        }
    }

    /// Hands a result to the I/O thread.
    fn report(&mut self, done: Done) {
        if self.outbox.send(done).is_err() {
            self.is_closed = true;
        } else {
            (self.wake)();
        }
    }
}

/// The settings in `file`; `None` when it is missing or cannot be used (`docs/02` §10).
pub(crate) fn read_settings(file: &std::path::Path) -> Option<ferrum_config::Settings> {
    let loaded = ferrum_config::Settings::read(file).ok()?;
    (!matches!(loaded.source, ferrum_config::Source::Defaults)).then_some(loaded.value)
}

/// The result of a job that panicked, of those whose session or request waits for it. A chunk stays
/// uncompressed, as when the compression fails.
fn failed(job: &Job) -> Option<Done> {
    let returned = |session, loan: &Arc<AtomicBool>| Done::Returned {
        session,
        loan: Arc::clone(loan),
        term: None,
        reflowed: Reflowed::Complete,
    };
    match job {
        Job::Seal { session, .. } => {
            Some(Done::Sealed { session: *session, blob: Err(ScrollbackError::Compress) })
        }
        Job::Reflow(job) => Some(returned(job.session, &job.cancel)),
        Job::Replay(replay) => Some(returned(replay.session, &replay.loan)),
        Job::Settings(_) => Some(Done::Settings(None)),
        Job::Store(_) => Some(Done::Stored(None)),
        Job::Stage { .. } => Some(Done::Staged(Err(std::io::ErrorKind::Other.into()))),
        _ => None,
    }
}

fn perform(job: Job, sealer: &mut ChunkSealer) -> Option<Done> {
    match job {
        Job::Seal { session, chunk } => Some(Done::Sealed { session, blob: sealer.seal(chunk) }),
        Job::Reflow(job) => Some(reflow(*job)),
        Job::Prompts(job) => Some(crate::prompts::list(*job)),
        Job::Copy(job) => Some(copy(*job)),
        Job::Walk(job) => Some(walk(*job)),
        Job::Sweep(sweep, now) => Some(run_sweep(&*sweep, now)),
        Job::Settings(file) => Some(Done::Settings(read_settings(&file).map(Box::new))),
        Job::Stage { files, dir } => Some(Done::Staged(transfer::stage(&files, &dir))),
        Job::Dump(dump) => Some(Done::Dumped(advance_dump(dump))),
        Job::Import(import) => Some(advance_import(import)),
        Job::Replay(replay) => Some(advance_replay(replay, sealer)),
        Job::Announce(message) => Some(Done::Announced(message)),
        Job::Reply { client, message } => Some(Done::Replied { client, message }),
        Job::Close(child) => {
            close(child);
            None
        }
        Job::Write(write) => {
            let _logged = save(&write);
            None
        }
        Job::Store(write) => Some(Done::Stored(save(&write).then_some(write))),
        Job::Remove(path) => {
            remove(&path);
            None
        }
        Job::Search(_) | Job::Decode(_) => None, // `Desk::perform`
    }
}

/// Reflows a lent terminal until it is done, `cancel` is set or the budget is spent.
fn reflow(job: ReflowJob) -> Done {
    let ReflowJob { session, mut term, target, cancel, budget } = job;
    let _span = tracing::debug_span!("reflow", session = session.0).entered();
    let started = Instant::now();
    let mut stop = || cancel.load(Ordering::Acquire) || started.elapsed() >= budget;
    let reflowed = caught(|| match target {
        ReflowTarget::Resize(size) => term.resize_until(size, &mut stop).map(|(_, done)| done),
        ReflowTarget::Resume => term.reflow_until(&mut stop),
    });
    match reflowed {
        Ok(Ok(reflowed)) => Done::Returned { session, loan: cancel, term: Some(term), reflowed },
        Ok(Err(error)) => {
            tracing::warn!(%error, "part of a session's history was lost in a reflow");
            Done::Returned { session, loan: cancel, term: Some(term), reflowed: Reflowed::Complete }
        }
        Err(_) => {
            tracing::error!(session = session.0, "a reflow panicked; the session fails");
            Done::Returned { session, loan: cancel, term: None, reflowed: Reflowed::Complete }
        }
    }
}

/// Ends a session's processes.
pub(crate) fn close(child: Box<dyn PtyChild>) {
    if let Err(error) = child.close() {
        tracing::warn!(%error, "a session could not be closed cleanly");
    }
}

#[cfg(test)]
pub(crate) mod tests;
