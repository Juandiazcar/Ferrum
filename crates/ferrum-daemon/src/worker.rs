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
//! Reflow and search run under `catch_unwind`, so a bug fails that session only. Results come
//! back on a bounded channel and wake the I/O thread through its `mio::Waker`. The worker may
//! block on that channel; the I/O thread never blocks on the worker (it uses `try_send` and keeps
//! what did not fit), so they cannot deadlock.

use std::panic::{AssertUnwindSafe, catch_unwind};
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
use crate::transfer::{self, Import, ImportError, Imported};

mod decoding;
mod searching;

pub(crate) use decoding::DecodeJob;
pub(crate) use searching::{Asker, InvalidPattern, Query, SearchJob, Stamp};

/// Jobs waiting in the channel. The worker drains it continuously; what does not fit waits in the
/// I/O thread's backlog, whose size is bounded by the sessions and the mutation cap
/// (`server.rs`), so this only sets how often the I/O thread retries.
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

/// A copy for the worker: the text of `selection`, read from `source`, for the client's
/// `CopySelection` number `request`.
pub(crate) struct CopyJob {
    pub(crate) client: u64,
    pub(crate) request: u64,
    pub(crate) source: ferrum_vt::CopySource,
    pub(crate) selection: ferrum_vt::Selection,
    pub(crate) cancel: Arc<AtomicBool>,
}

/// A walk for the worker: the whole logical line under `at`, for the selection of `client` in
/// `session`.
pub(crate) struct WalkJob {
    pub(crate) client: u64,
    pub(crate) session: SessionId,
    pub(crate) source: ferrum_vt::CopySource,
    pub(crate) at: ferrum_vt::Point,
    pub(crate) cancel: Arc<AtomicBool>,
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
    /// A lent terminal comes back; `None` when the reflow panicked.
    Returned {
        session: SessionId,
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
    Announced(Box<DaemonMessage>),
    Replied {
        client: u64,
        message: Box<DaemonMessage>,
    },
}

/// The I/O thread's end of the worker.
pub(crate) struct Worker {
    jobs: Option<SyncSender<Job>>,
    pub(crate) done: Receiver<Done>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// Starts the worker; `wake` is called after every result.
    pub(crate) fn start(wake: Box<dyn Fn() + Send>) -> std::io::Result<Self> {
        let (jobs, inbox) = sync_channel(JOB_QUEUE);
        let (outbox, done) = sync_channel(RESULT_QUEUE);
        let thread = std::thread::Builder::new()
            .name("daemon-worker".into())
            .stack_size(STACK_BYTES)
            .spawn(move || run(&inbox, &outbox, &*wake))?;
        Ok(Self { jobs: Some(jobs), done, thread: Some(thread) })
    }

    /// Queues `job` without blocking; gives it back when the queue is full.
    pub(crate) fn try_send(&self, job: Job) -> Result<(), Job> {
        let Some(jobs) = &self.jobs else { return Err(job) };
        jobs.try_send(job).map_err(|error| match error {
            TrySendError::Full(job) | TrySendError::Disconnected(job) => job,
        })
    }

    /// Finishes the queued jobs (saves, closes) and stops the thread.
    pub(crate) fn stop(&mut self) {
        self.jobs = None;
        // Results are no longer wanted; dropping them lets a worker waiting on the channel go on.
        while self.done.try_recv().is_ok() {}
        if let Some(thread) = self.thread.take() {
            let _joined = thread.join(); // a panic was already isolated per job
        }
    }
}

/// What the worker works with.
struct Desk<'a> {
    inbox: &'a Receiver<Job>,
    outbox: &'a SyncSender<Done>,
    wake: &'a dyn Fn(),
    sealer: ChunkSealer,
    waiting: searching::Waiting,
    images: decoding::Images,
    /// The I/O thread stopped.
    is_closed: bool,
}

fn run(inbox: &Receiver<Job>, outbox: &SyncSender<Done>, wake: &dyn Fn()) {
    let (sealer, waiting) = (ChunkSealer::new(), searching::Waiting::default());
    let images = decoding::Images::default();
    let mut desk = Desk { inbox, outbox, wake, sealer, waiting, images, is_closed: false };
    loop {
        if let Some(search) = desk.waiting.pop() {
            desk.perform(Job::Search(search));
        } else if !desk.images.is_empty() {
            desk.give_way();
        } else if let Ok(job) = inbox.recv() {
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
            other => perform(other, &mut self.sealer),
        };
        if let Some(done) = done {
            self.report(done);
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
    let loaded = ferrum_config::store::load(file, &ferrum_config::SETTINGS_SCHEMA).ok()?;
    (!matches!(loaded.source, ferrum_config::Source::Defaults)).then_some(loaded.value)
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
            save(&write);
            None
        }
        Job::Remove(path) => {
            remove(&path);
            None
        }
        Job::Search(_) | Job::Decode(_) => None, // `Desk::perform`
    }
}

fn copy(job: CopyJob) -> Done {
    let CopyJob { client, request, source, selection, cancel } = job;
    let _span = tracing::debug_span!("copy").entered();
    let copied = catch_unwind(AssertUnwindSafe(|| {
        source.text_within(&selection, ferrum_proto::MAX_SELECTION_TEXT_BYTES, &cancel)
    }));
    if copied.is_err() {
        tracing::error!("a copy panicked");
    }
    Done::Copied { client, request, copied: copied.ok().flatten() }
}

fn walk(job: WalkJob) -> Done {
    let WalkJob { client, session, source, at, cancel } = job;
    let _span = tracing::debug_span!("select_line", session = session.0).entered();
    let line = catch_unwind(AssertUnwindSafe(|| source.select_logical_line(at, &cancel)));
    if line.is_err() {
        tracing::error!(session = session.0, "a selection panicked");
    }
    Done::Walked { client, session, line: line.ok().flatten(), cancel }
}

fn run_sweep(sweep: &dyn ClipSweep, now: SystemTime) -> Done {
    let _span = tracing::debug_span!("clip_sweep").entered();
    let next = catch_unwind(AssertUnwindSafe(|| sweep.sweep(now)));
    if next.is_err() {
        tracing::error!("removing old clips panicked");
    }
    Done::Swept(next.unwrap_or_default())
}

fn advance_dump(mut dump: Box<Dump>) -> std::io::Result<Option<Box<Dump>>> {
    let ended = catch_unwind(AssertUnwindSafe(|| dump.advance())).unwrap_or_else(|_| {
        tracing::error!("writing a history panicked");
        Err(std::io::ErrorKind::Other.into())
    })?;
    Ok((!ended).then_some(dump))
}

fn advance_import(mut import: Box<Import>) -> Done {
    let _span = tracing::info_span!("import").entered();
    // A panic in the middle leaves the plan of the moves: the next start undoes them.
    let advanced = catch_unwind(AssertUnwindSafe(|| import.advance())).unwrap_or_else(|_| {
        tracing::error!("an import panicked");
        Err(ImportError::Io(std::io::ErrorKind::Other.into()))
    });
    match advanced {
        Ok(None) => Done::Importing(import),
        Ok(Some(imported)) => Done::Imported(Ok(Box::new(imported))),
        Err(error) => Done::Imported(Err(error)),
    }
}

fn advance_replay(mut replay: Box<Replay>, sealer: &mut ChunkSealer) -> Done {
    let ended = catch_unwind(AssertUnwindSafe(|| replay.advance(sealer)));
    if matches!(ended, Ok(Ok(false))) {
        return Done::Replaying(replay);
    }
    let Replay { session, term, path, .. } = *replay;
    transfer::remove_history(&path);
    match ended {
        Ok(Ok(_)) => {}
        Ok(Err(error)) => tracing::error!(kind = ?error.kind(), "an imported history was cut"),
        Err(_) => {
            tracing::error!(session = session.0, "an imported history panicked");
            return Done::Returned { session, term: None, reflowed: Reflowed::Complete };
        }
    }
    Done::Returned { session, term: Some(term), reflowed: Reflowed::Complete }
}

fn save(write: &Write) {
    if let Err(error) = ferrum_config::store::write_atomic(&write.path, write.text.as_bytes()) {
        tracing::error!(kind = error.kind(), "a project file could not be saved");
    }
}

fn remove(path: &std::path::Path) {
    match std::fs::remove_file(path) {
        // Never written (removed right after its creation): nothing to delete.
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            tracing::error!(kind = ?error.kind(), "a project file could not be deleted");
        }
        _ => {}
    }
}

/// Reflows a lent terminal until it is done, `cancel` is set or the budget is spent.
fn reflow(job: ReflowJob) -> Done {
    let ReflowJob { session, mut term, target, cancel, budget } = job;
    let _span = tracing::debug_span!("reflow", session = session.0).entered();
    let started = Instant::now();
    let mut stop = || cancel.load(Ordering::Acquire) || started.elapsed() >= budget;
    let reflowed = catch_unwind(AssertUnwindSafe(|| match target {
        ReflowTarget::Resize(size) => term.resize_until(size, &mut stop).map(|(_, done)| done),
        ReflowTarget::Resume => term.reflow_until(&mut stop),
    }));
    match reflowed {
        Ok(Ok(reflowed)) => Done::Returned { session, term: Some(term), reflowed },
        Ok(Err(error)) => {
            tracing::warn!(%error, "part of a session's history was lost in a reflow");
            Done::Returned { session, term: Some(term), reflowed: Reflowed::Complete }
        }
        Err(_) => {
            tracing::error!(session = session.0, "a reflow panicked; the session fails");
            Done::Returned { session, term: None, reflowed: Reflowed::Complete }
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
mod tests;
