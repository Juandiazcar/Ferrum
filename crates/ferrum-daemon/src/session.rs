//! One session: its terminal state, its PTY and its lifecycle (FR-SESS-006).
//!
//! The I/O thread owns every session (`docs/02` §5). Output is read in chunks of at most
//! [`READ_CHUNK_BYTES`] into one buffer shared by all sessions and parsed at once, at most
//! [`FAIRNESS_QUANTUM_BYTES`] and [`FAIRNESS_READS_PER_TURN`] reads per session per loop turn, so
//! a flooding session cannot starve the others (FR-SESS-009, NFR-PERF-04). Parsing runs under
//! `catch_unwind`: a bug in one session's terminal marks that session failed and leaves every
//! other session running (`docs/02` §10, NFR-REL-01). The terminal is lent to the worker only for
//! a large reflow; meanwhile its output is not read, which is backpressure on that PTY only.

pub(crate) mod pictures;
mod pty;
pub(crate) mod restart;
pub(crate) mod sink;
pub(crate) mod spawn;
pub(crate) mod writer;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ferrum_proto::{
    Percent, ProgressState, ProjectId, SessionEvent, SessionId, SessionStatus, Text,
};
use ferrum_pty::ExitStatus;
use ferrum_vt::{Pause, Size};

use crate::encode::Term;
use crate::worker::{CancelOnDrop, Query};
use pictures::Pictures;
pub(crate) use pty::Pty;
use sink::PerClipboard;

/// Largest read from a PTY (`docs/02` §5: chunks of at most 64 KiB).
pub(crate) const READ_CHUNK_BYTES: usize = 64 * 1_024;
/// Most output parsed for one session per loop turn (`docs/02` §5: "e.g. ≤ 256 KiB per session
/// per loop turn"): one full read. Every other session and every client is served between two
/// quanta of a flood, so their latency is bounded by parsing 64 KiB (NFR-PERF-04).
pub(crate) const FAIRNESS_QUANTUM_BYTES: usize = READ_CHUNK_BYTES;
/// Most reads per session per loop turn. A Unix PTY hands a flood over in chunks of about 1 KiB
/// (ADR 0026 item 4), so the byte quantum alone would allow some 64 reads, each with its own
/// system calls, before the other sessions are served; 8 keeps a turn short (NFR-PERF-04) while a
/// large chunk still fills the byte quantum in one read.
pub(crate) const FAIRNESS_READS_PER_TURN: usize = 8;

/// Most events held before a session's `Created` went out: one per kind of `SessionEvent`
/// (fifteen kinds today), so a hold never has to drop one.
pub(crate) const MAX_HELD_EVENTS: usize = 16;

/// What runs in a session (`docs/02` §9: `Terminal` now, agent sessions in Phase 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub(crate) enum SessionKind {
    /// A shell or program in a PTY.
    Terminal,
}

impl SessionKind {
    /// The daemon's kind of a requested kind; `None` for a kind this daemon cannot run.
    pub(crate) fn from_proto(kind: ferrum_proto::SessionKind) -> Option<Self> {
        match kind {
            ferrum_proto::SessionKind::Terminal => Some(Self::Terminal),
            #[allow(unreachable_patterns, reason = "the protocol enum is non_exhaustive")]
            _ => None,
        }
    }

    /// The protocol form.
    pub(crate) fn to_proto(self) -> ferrum_proto::SessionKind {
        match self {
            Self::Terminal => ferrum_proto::SessionKind::Terminal,
        }
    }
}

/// What one turn of reading did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pump {
    /// Nothing more to read now.
    Drained,
    /// The quantum was used up; more output may be waiting.
    More,
    /// The output ended: the terminal was closed, or (macOS) its session leader is exiting.
    Ended,
    /// Parsing panicked; the session must be failed.
    Panicked,
}

/// What the end of a synchronized update (FR-TERM-007) does to a turn of reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpdateEnds {
    /// It ends the turn: a client shows the session and its next frame is due.
    Show,
    /// Reading goes on: no frame may go yet, and a later update replaces this one.
    Pass,
}

/// Flags set from the backend's threads (`Readiness::Notify`, Windows).
#[derive(Debug, Default)]
pub(crate) struct Notified {
    /// Output is waiting.
    pub(crate) output: AtomicBool,
    /// The PTY takes input again.
    pub(crate) input: AtomicBool,
}

/// One session.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent markers of one session, each set and read in one place"
)]
pub(crate) struct Session {
    pub(crate) id: SessionId,
    pub(crate) project: ProjectId,
    pub(crate) kind: SessionKind,
    /// `None` while lent to the worker.
    pub(crate) term: Option<Box<Term>>,
    pub(crate) pty: Option<Pty>,
    pub(crate) status: SessionStatus,
    /// Clients were told about the session (`Created` went out): its other events wait for it.
    pub(crate) announced: bool,
    /// Its `Created` is on the bus, not yet delivered.
    pub(crate) created_queued: bool,
    /// Events that happened before `Created` went out, delivered right after it; one of each kind
    /// (the latest wins), so at most [`MAX_HELD_EVENTS`].
    pub(crate) held: Vec<SessionEvent>,
    /// Output may be waiting (a readiness event or a notification arrived, or the last turn
    /// stopped at the quantum).
    pub(crate) readable: bool,
    /// The PTY reported room for input.
    pub(crate) writable: bool,
    /// Its shell runs a command (`OSC 133`), as the clients know it.
    pub(crate) is_busy: bool,
    /// The progress its program reports (`OSC 9;4`), as the clients know it.
    pub(crate) progress: Option<(ProgressState, Percent)>,
    /// It was restarted, and its terminal has not forgotten the last program yet.
    pub(crate) starts_program: bool,
    /// Its history on disk was switched off when no client was there to be told of it.
    pub(crate) is_spill_untold: bool,
    /// The name of the profile it was started with (`docs/09` §2), which the settings may no longer
    /// have or call the default.
    pub(crate) profile: Text,
    /// The file name of the program it was started with (`SessionEvent::Program`).
    pub(crate) program: Text,
    /// The process id and start of its program, also once that is over.
    pub(crate) started: Option<(u32, u64)>,
    /// Why it has no process, when that could not be started.
    pub(crate) start_failure: Option<StartFailure>,
    pub(crate) notified: Arc<Notified>,
    /// An `Activity` event was sent since the session was last attached.
    pub(crate) activity_sent: bool,
    /// The size asked for last.
    pub(crate) size: Size,
    /// A resize waiting for the terminal (lent to the worker) or not applied yet.
    pub(crate) pending_size: Option<Size>,
    /// Stops the reflow running on the worker when a newer size arrives.
    pub(crate) reflow_cancel: Arc<AtomicBool>,
    /// The time budget of the reflow lent to the worker.
    pub(crate) reflow_budget: Duration,
    /// A reflow yielded at its time budget and continues with this (doubled) one.
    pub(crate) reflow_resume: Option<Duration>,
    /// When this session's next damage frame is due: damage is paced per session, so a busy
    /// session never delays another one's first frame.
    pub(crate) frame_due: Option<Instant>,
    /// When the interval of its last frame began, from which the next one counts.
    pub(crate) last_frame: Option<Instant>,
    /// When its last frame went out, which may be late in its interval.
    pub(crate) frame_sent: Option<Instant>,
    /// Since when synchronized output (mode 2026) holds the damage back.
    pub(crate) sync_since: Option<Instant>,
    /// The program ended a synchronized update since the last look (it may have begun another).
    pub(crate) update_ended: bool,
    /// Output read and not parsed yet: what followed the end of an update shown on its own, or an
    /// image. At most one read, parsed before the next one.
    carry: Vec<u8>,
    pub(crate) pictures: Pictures,
    /// A search waiting for the terminal (lent to a reflow): the client that asked, the query.
    pub(crate) pending_search: Option<(u64, Query)>,
    /// The search running on the worker and the client that asked: dropping it stops the search.
    pub(crate) searching: Option<(u64, CancelOnDrop)>,
    /// Where the session works, as the clients know it.
    pub(crate) cwd: crate::cwd::Known,
    /// Chunks sealed while the terminal was lent, installed when it comes back.
    pub(crate) sealed_waiting: Vec<ferrum_scrollback::SealedBlob>,
    /// The program's OSC 52 reads waiting for the user's answer (`ClipboardReply`), one per
    /// clipboard; a newer read of the same one replaces it.
    pub(crate) pending_reads: PerClipboard<ClipboardRead>,
    /// The answers to allowed reads, waiting for the terminal (lent to a reflow).
    pub(crate) pending_answers: PerClipboard<ClipboardAnswer>,
    /// Which numbering the terminal's stable line numbers belong to: a reflow or a new terminal
    /// starts another one (`Daemon::renumbered`), so a line number of a client is never taken for
    /// one of another numbering.
    pub(crate) numbering: u32,
}

/// Why a session's process could not be started (`SessionEvent::StartFailed`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartFailure {
    pub(crate) reason: Text,
    pub(crate) command: Text,
}

/// An OSC 52 read of a program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClipboardRead {
    /// Its number (`ClipboardRequest::Load`), which the reply echoes.
    pub(crate) request: u64,
    /// The selection letters it names, for the answer.
    pub(crate) selection: String,
}

/// The clipboard text the user let a program read.
pub(crate) struct ClipboardAnswer {
    pub(crate) selection: String,
    pub(crate) text: Text,
}

/// What a new session is made of.
pub(crate) struct Parts {
    pub(crate) id: SessionId,
    pub(crate) project: ProjectId,
    pub(crate) kind: SessionKind,
    pub(crate) profile: Text,
    pub(crate) program: Text,
    pub(crate) term: Box<Term>,
}

impl Session {
    /// A session around a spawned PTY, or, without one, a session whose process could not be
    /// started (shown as exited, ready to restart).
    pub(crate) fn new(parts: Parts, pty: Option<Pty>) -> Self {
        let status = if pty.is_some() {
            SessionStatus::Running
        } else {
            SessionStatus::Exited { code: None }
        };
        Self {
            id: parts.id,
            project: parts.project,
            kind: parts.kind,
            size: parts.term.size(),
            term: Some(parts.term),
            profile: parts.profile,
            program: parts.program,
            started: pty.as_ref().and_then(|pty| pty.started),
            pty,
            status,
            announced: false,
            created_queued: false,
            held: Vec::new(),
            readable: true,
            writable: false,
            is_busy: false,
            is_spill_untold: false,
            progress: None,
            starts_program: false,
            start_failure: None,
            notified: Arc::new(Notified::default()),
            activity_sent: false,
            pending_size: None,
            reflow_cancel: Arc::new(AtomicBool::new(false)),
            reflow_budget: Duration::ZERO,
            reflow_resume: None,
            pending_search: None,
            sync_since: None,
            update_ended: false,
            carry: Vec::new(),
            pictures: Pictures::default(),
            frame_due: None,
            last_frame: None,
            frame_sent: None,
            searching: None,
            cwd: crate::cwd::Known::default(),
            sealed_waiting: Vec::new(),
            pending_reads: PerClipboard::default(),
            pending_answers: PerClipboard::default(),
            numbering: 0,
        }
    }

    /// Moves the notifications from the backend's threads into `readable` and `writable`.
    pub(crate) fn take_notifications(&mut self) {
        if self.notified.output.swap(false, Ordering::AcqRel) {
            self.readable = true;
        }
        if self.notified.input.swap(false, Ordering::AcqRel) {
            self.writable = true;
        }
    }

    /// Whether there may be output to read and it can be parsed now.
    pub(crate) fn is_ready(&self) -> bool {
        self.readable && self.term.is_some() && self.pty.is_some() && !self.pictures.is_busy()
    }

    /// Whether a size is to be applied, or a reflow that yielded to go on, and can be now. That one
    /// resumes once the frame showing the output read meanwhile went out.
    pub(crate) fn is_to_resize(&self) -> bool {
        let resumes = self.reflow_resume.is_some() && self.frame_due.is_none();
        self.term.is_some() && (self.pending_size.is_some() || resumes)
    }

    /// Reads and parses output until nothing is ready, the quantum is used up, an image is to be
    /// decoded, images took their share of work, or a synchronized update ended and `ends` says
    /// that its frame may go now.
    pub(crate) fn pump(&mut self, buf: &mut [u8], ends: UpdateEnds) -> Pump {
        let mut parsed = 0;
        if !self.carry.is_empty() {
            let carried = std::mem::take(&mut self.carry);
            parsed = carried.len();
            if let Some(pump) = self.feed(&carried, ends) {
                return pump;
            }
        }
        for _ in 0..FAIRNESS_READS_PER_TURN {
            if parsed >= FAIRNESS_QUANTUM_BYTES || self.term.is_none() {
                break;
            }
            let Some(pty) = self.pty.as_mut() else { return Pump::Drained };
            let Some(reader) = pty.reader.as_mut() else {
                self.readable = false;
                return Pump::Drained;
            };
            let read = match reader.try_read(buf) {
                Ok(Some(0)) => return Pump::Ended,
                Ok(Some(read)) => read,
                Ok(None) => {
                    self.readable = false;
                    return Pump::Drained;
                }
                Err(error) => {
                    tracing::warn!(session = self.id.0, %error, "PTY read failed");
                    // Nobody sees what the program does any more: it ends, and that is reported.
                    let _killed = pty.child.as_mut().map(|child| child.kill());
                    return Pump::Ended;
                }
            };
            if let Some(pump) = self.feed(buf.get(..read).unwrap_or_default(), ends) {
                return pump;
            }
            parsed += read;
        }
        Pump::More
    }

    /// Parses `bytes`; `Some` when the turn ends here, with the rest kept in `carry`.
    fn feed(&mut self, bytes: &[u8], ends: UpdateEnds) -> Option<Pump> {
        let term = self.term.as_deref_mut()?;
        let mut rest = bytes;
        while !rest.is_empty() {
            // The terminal is left as the panic found it; the session is failed and never parses
            // again, so the broken state cannot be observed.
            let Some((used, pause)) = guarded(|| term.parse_step(rest)) else {
                return Some(Pump::Panicked);
            };
            rest = rest.get(used..).unwrap_or_default();
            match pause {
                Some(Pause::UpdateEnd) => {
                    self.update_ended = true;
                    if ends == UpdateEnds::Pass {
                        continue;
                    }
                }
                Some(Pause::Image) => self.pictures.wanted = term.take_image_job(),
                Some(Pause::Work) => {} // it asked for a lot: the other sessions first
                _ => continue,
            }
            self.carry.extend_from_slice(rest);
            return Some(Pump::More);
        }
        None
    }

    /// When the image its program sends is given up, unless the terminal is lent.
    pub(crate) fn transfer_deadline(&self) -> Option<Instant> {
        self.pictures.transfer_deadline().filter(|_| self.term.is_some())
    }

    /// Its program ended: it runs no command and has no progress.
    pub(crate) fn stop_work(&mut self) {
        (self.is_busy, self.progress) = (false, None);
    }

    /// Records the exit status of the child.
    pub(crate) fn exited(&mut self, status: ExitStatus) {
        self.stop_work();
        self.status = match status {
            // Windows codes such as 0xC000013A keep their bits, as the OS tools show them.
            ExitStatus::Exited(code) => SessionStatus::Exited { code: Some(code.cast_signed()) },
            _ => SessionStatus::Killed,
        };
    }

    /// Keeps `event` until the session's `Created` went out: a newer event of the same kind
    /// replaces the older one, so nothing is lost but superseded values and the list stays
    /// bounded.
    pub(crate) fn hold(&mut self, event: SessionEvent) {
        let kind = std::mem::discriminant(&event);
        if let Some(older) = self.held.iter_mut().find(|held| std::mem::discriminant(*held) == kind)
        {
            *older = event;
        } else if self.held.len() < MAX_HELD_EVENTS {
            self.held.push(event);
        }
    }

    /// Whether the lines are being renumbered: a new size is not applied yet, or the reflow for
    /// the last one did not end.
    pub(crate) fn is_renumbering(&self) -> bool {
        self.pending_size.is_some() || self.reflow_resume.is_some() || self.term.is_none()
    }

    /// Whether the session was failed after an internal error.
    pub(crate) fn has_failed(&self) -> bool {
        matches!(self.status, SessionStatus::Failed { .. })
    }
}

/// The status of a session failed after an internal error (fixed words, never content).
pub(crate) fn failed_status(error: &str) -> SessionStatus {
    SessionStatus::Failed { error: Text::new(error) }
}

/// Runs `work` on a session's state at the session boundary (`docs/02` §10): a panic is caught
/// and reported as `None`, after which the caller fails that session only.
#[track_caller]
pub(crate) fn guarded<R>(work: impl FnOnce() -> R) -> Option<R> {
    caught(work).ok()
}

/// Runs `work` and catches a panic in it. Every guard goes through here, so that the tests can
/// make each one catch something (`injected.rs`).
#[track_caller]
pub(crate) fn caught<R>(work: impl FnOnce() -> R) -> std::thread::Result<R> {
    #[cfg(test)]
    let at = std::panic::Location::caller();
    #[cfg(test)]
    let work = || {
        crate::injected::strike(at);
        work()
    };
    catch_unwind(AssertUnwindSafe(work))
}

#[cfg(test)]
mod tests {
    use ferrum_scrollback::{Scrollback, ScrollbackConfig};
    use ferrum_vt::Terminal;

    use super::*;

    #[test]
    fn held_events_keep_the_latest_of_each_kind_in_order() {
        let scrollback = Scrollback::new(ScrollbackConfig::default());
        let term = Box::new(Terminal::new(Size::default(), scrollback, sink::Sink::default()));
        let parts = Parts {
            id: SessionId(1),
            project: ProjectId(ferrum_project::ProjectId::new_random().0),
            kind: SessionKind::Terminal,
            profile: Text::new("sh"),
            program: Text::new("sh"),
            term,
        };
        let mut session = Session::new(parts, None);
        session.hold(SessionEvent::Title(Text::new("a")));
        session.hold(SessionEvent::CwdChanged(Text::new("file:///x")));
        session.hold(SessionEvent::Title(Text::new("b")));
        let expected =
            [SessionEvent::Title(Text::new("b")), SessionEvent::CwdChanged(Text::new("file:///x"))];
        assert_eq!(session.held, expected);
    }
}
