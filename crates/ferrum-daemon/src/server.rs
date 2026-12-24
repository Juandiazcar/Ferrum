//! The daemon's event loop (`docs/02` §5): one I/O thread polls the IPC endpoint, every
//! client, every PTY and the exit watcher with `mio`, and does all session work inline except
//! what goes to the worker. It sleeps without a timeout when nothing is pending (NFR-PERF-06: no
//! timer fires while idle); the only timers are the next damage frame of a visible session, a
//! handshake deadline, the end of an image that a program is sending (`images.rs`), the idle exit
//! (FR-SESS-003) and the day of a pasted image (`clips.rs`). When the loop is about to sleep with
//! nothing pending, freed memory goes back to the OS (`docs/03` §3 rule 7), at most once per
//! [`MEMORY_RELEASE_INTERVAL`].

mod backlog;
mod clients;
mod clipboard;
mod clips;
pub(crate) mod copy;
mod cwd;
mod find;
mod frames;
pub(crate) mod images;
mod isolation;
mod lend;
mod lifecycle;
pub(crate) mod listing;
mod mutations;
mod opening;
mod output;
mod recipe;
mod requests;
mod select;
mod settings;
mod state;
mod transfer;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use ferrum_platform::ipc::Listener;
use ferrum_platform::memory::MemoryRelease;
use ferrum_platform::wake_timer::WakeTimer;
use ferrum_proto::{DaemonMessage, SessionId};
use ferrum_pty::{ExitWatch, PtyBackend};
use ferrum_scrollback::SpillStore;
use ferrum_vt::ImageRoom;
use mio::{Events, Interest, Poll, Token, Waker};

use crate::bus::{EventBus, EventSubscriber};
use crate::client::{Client, Outputs};
use crate::clip_sweep::ClipSweep;
use crate::clock::Clock;
use crate::config::DaemonConfig;
use crate::error::DaemonError;
use crate::frame::FrameEncoder;
use crate::projects::Projects;
use crate::session::{READ_CHUNK_BYTES, Session};
use crate::worker::Worker;
use backlog::Backlog;
use isolation::RETRY;
use transfer::Transfers;

/// Token of the IPC endpoint.
const LISTENER: Token = Token(0);
/// Token of the waker (worker results, Windows PTY and exit notifications).
const WAKER: Token = Token(1);
/// Token of the exit watcher.
const EXITS: Token = Token(2);
/// Token of the timer of the next clip sweep (Unix).
const TIMER: Token = Token(3);
/// Tokens of sessions carry this bit and their id; ids never reach it.
const SESSION_BIT: usize = 1 << 61;
/// Tokens of clients carry this bit and their connection number.
const CLIENT_BIT: usize = 1 << 62;
/// Events taken from the poller per wake-up; more stay ready for the next call.
const EVENTS_PER_POLL: usize = 256;
/// Most clients at once. One UI per window plus a few tools fit; the cap bounds the client
/// buffers (`client.rs`) against a local process that opens connections in a loop (`docs/10` §2).
const MAX_CLIENTS: usize = 16;
/// How soon the status of an exiting child is asked for again: macOS tells of an exit a moment
/// before the status can be read.
const EXIT_RETRY: Duration = Duration::from_millis(1);
/// Least time between two returns of freed memory to the OS: a call walks the allocator's heaps
/// (about a millisecond for a large heap), so typing, which makes the loop idle between keys,
/// does not pay it at every key.
const MEMORY_RELEASE_INTERVAL: Duration = Duration::from_secs(30);

/// Creates the spill store of a session (`docs/03` §3 rule 11), owner-only in the run directory.
pub trait SpillFactory: Send {
    /// The store for session `session` of at most `cap` bytes; `None` keeps that session's history
    /// in RAM only.
    fn create(&self, session: u64, cap: u64) -> Option<Box<dyn SpillStore>>;
}

/// What the composition root injects (ADR 0023: real implementations only in `ferrumd`'s
/// `main`; tests may inject their own).
pub struct Ports {
    /// Starts session children.
    pub pty: Box<dyn PtyBackend>,
    /// Learns about child exits.
    pub exits: Box<dyn ExitWatch>,
    /// The IPC endpoint (`ferrum_platform::ipc::listen`).
    pub listener: Box<dyn Listener>,
    /// Spill stores of the sessions.
    pub spill: Box<dyn SpillFactory>,
    /// Gives freed memory back to the OS.
    pub memory: Box<dyn MemoryRelease>,
    /// Removes old pasted images.
    pub clips: Arc<dyn ClipSweep>,
    /// Time.
    pub clock: Box<dyn Clock>,
    /// Ends the loop's wait at a wall-clock time, sleep included (`ferrum_platform::wake_timer`).
    pub timer: Box<dyn WakeTimer>,
}

/// The daemon: sessions, projects and clients, driven by [`Daemon::run`].
pub struct Daemon {
    poll: Poll,
    waker: Arc<Waker>,
    ports: Ports,
    config: DaemonConfig,
    sessions: BTreeMap<SessionId, Session>,
    clients: HashMap<u64, Client>,
    next_client: u64,
    next_session: u64,
    projects: Projects,
    /// `FileSetAside` for every file set aside at start, told to every client.
    set_aside: Vec<DaemonMessage>,
    /// Replies to one client, sent after the turn's events (`Answered` follows what its
    /// request caused).
    replies: Vec<(u64, DaemonMessage)>,
    worker: Worker,
    backlog: Backlog,
    /// The export or import under way (`transfer.rs`).
    transfer: Transfers,
    bus: EventBus,
    read_buf: Vec<u8>,
    encoder: FrameEncoder,
    /// Whether the settings are being read again (`settings.rs`).
    reload: settings::Reload,
    /// Reused lists of sessions and clients to visit in a turn (no allocation per turn).
    scratch_ids: Vec<SessionId>,
    scratch_clients: Vec<u64>,
    /// What is queued for all clients (`client/outputs.rs`).
    outputs: Arc<Outputs>,
    /// The number of the last OSC 52 read, unique in this daemon.
    last_read: u64,
    /// When the pasted images are swept next (`clips.rs`).
    clips_due: Option<SystemTime>,
    /// What the timer is set to and has not fired for.
    clip_timer_at: Option<SystemTime>,
    /// The size of the cells the user sees (`images.rs`); `None` until a client tells it.
    cell_size: Option<(u16, u16)>,
    /// The memory of the images of all sessions, and how many pictures it lost by the last look.
    image_room: ImageRoom,
    image_evictions: u64,
    /// When the daemon became idle (no session, no client).
    idle_since: Option<Instant>,
    /// When freed memory was last given back, and whether work happened since.
    released_at: Option<Instant>,
    accept_ready: bool,
    /// The exit watcher may have something to tell.
    exits_ready: bool,
    /// A step of the loop panicked in this turn (`isolation.rs`).
    must_retry: bool,
    /// Sessions whose child is exiting, but the system has no status for it yet.
    exiting: Vec<SessionId>,
    /// When every child is asked for its status, after the exit watcher failed.
    ask_all_at: Option<Instant>,
}

impl Daemon {
    /// Sets the daemon up: the poller, the worker, the projects from disk, and the sessions of
    /// every project respawned in their last working directory (FR-SESS-008).
    ///
    /// # Errors
    /// [`DaemonError`] when the poller, the worker or the project directory fails.
    pub fn new(config: DaemonConfig, mut ports: Ports) -> Result<Self, DaemonError> {
        let (poll, waker) = poller(&mut ports.listener)?;
        let worker = start_worker(&waker)?;
        crate::transfer::recover(&config.data_dir);
        let projects = Projects::load(&config.data_dir).map_err(DaemonError::Projects)?;
        let set_aside = state::set_aside_messages(&config.set_aside, &projects);
        let mut daemon = Self {
            poll,
            waker,
            clips_due: Some(ports.clock.wall()),
            clip_timer_at: None,
            ports,
            sessions: BTreeMap::new(),
            clients: HashMap::new(),
            next_client: 0,
            next_session: 1,
            projects,
            set_aside,
            replies: Vec::new(),
            worker,
            backlog: Backlog::default(),
            transfer: Transfers::new(&config.data_dir),
            bus: EventBus::default(),
            read_buf: vec![0; READ_CHUNK_BYTES],
            encoder: FrameEncoder::new(config.default_cursor()),
            reload: settings::Reload::default(),
            scratch_ids: Vec::new(),
            scratch_clients: Vec::new(),
            outputs: Arc::default(),
            last_read: 0,
            cell_size: None,
            image_room: ImageRoom::new(config.image_room()),
            image_evictions: 0,
            idle_since: None,
            released_at: None,
            accept_ready: true,
            exits_ready: false,
            must_retry: false,
            exiting: Vec::new(),
            ask_all_at: None,
            config,
        };
        daemon.begin()?;
        Ok(daemon)
    }

    fn begin(&mut self) -> Result<(), DaemonError> {
        self.watch_exits()?;
        self.watch_timer()?;
        self.prepare_runtime();
        self.restore_sessions();
        Ok(())
    }

    /// Adds a subscriber to the internal event bus (`docs/02` §9).
    pub fn subscribe(&mut self, subscriber: Box<dyn EventSubscriber>) {
        self.bus.subscribe(subscriber);
    }

    /// Runs until the daemon has had no session and no client for the grace period
    /// (FR-SESS-003).
    ///
    /// # Errors
    /// [`DaemonError::Poll`] when the poller fails.
    pub fn run(mut self) -> Result<(), DaemonError> {
        let mut events = Events::with_capacity(EVENTS_PER_POLL);
        while self.cycle(&mut events)? {}
        self.shutdown();
        Ok(())
    }

    /// Sleeps until there is something to do, and does it; false once the daemon is done.
    fn cycle(&mut self, events: &mut Events) -> Result<bool, DaemonError> {
        let timeout = self.attempt(Self::next_wait).unwrap_or(Some(RETRY));
        match self.poll.poll(events, timeout) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => return Ok(true),
            Err(error) => return Err(DaemonError::poll("wait for events")(error)),
        }
        for event in &*events {
            self.attempt(|daemon| daemon.on_event(event));
        }
        self.turn();
        Ok(!self.attempt(|daemon| daemon.is_done()).unwrap_or_default())
    }

    /// How long the poller may sleep. Nothing to do for long gives freed memory back first (a
    /// clip's day does not count).
    fn next_wait(&mut self) -> Option<Duration> {
        let deadline = self.deadline();
        if deadline.is_none() {
            self.release_memory();
        }
        let wait = deadline.map(|at| at.saturating_duration_since(self.ports.clock.now()));
        let retry = self.must_retry.then_some(RETRY);
        wait.into_iter().chain(self.clips_wait()).chain(retry).min()
    }

    fn on_event(&mut self, event: &mio::event::Event) {
        match event.token() {
            LISTENER => self.accept_ready = true,
            EXITS => self.exits_ready = true,
            TIMER => self.clip_timer_at = None,
            WAKER => {}
            Token(raw) if raw & SESSION_BIT != 0 => {
                let id = SessionId(token_id(raw, SESSION_BIT));
                if let Some(session) = self.sessions.get_mut(&id) {
                    session.readable = true;
                    session.writable |= event.is_writable();
                }
            }
            Token(raw) => self.on_client_event(token_id(raw, CLIENT_BIT), event),
        }
    }

    fn on_client_event(&mut self, id: u64, event: &mio::event::Event) {
        let Some(client) = self.clients.get_mut(&id) else { return };
        client.readable = true;
        if !(event.is_writable() && client.skipped_frames) {
            return;
        }
        // A client that was congested can take frames again, at the sessions' next boundary.
        let mut ids = std::mem::take(&mut self.scratch_ids);
        ids.clear();
        ids.extend(client.views.keys().copied());
        for &id in &ids {
            self.schedule_frame(id);
        }
        self.scratch_ids = ids;
        if let Some(client) = self.clients.get_mut(&id) {
            client.skipped_frames = false;
        }
    }

    /// One pass over everything that may have work.
    fn turn(&mut self) {
        const STEPS: [fn(&mut Daemon); 21] = [
            Daemon::accept_clients,
            Daemon::drain_worker,
            Daemon::advance_transfer,
            Daemon::handle_exits,
            Daemon::pump_sessions,
            Daemon::serve_clients,
            Daemon::flush_inputs,
            Daemon::expire_handshakes,
            Daemon::expire_transfers,
            Daemon::sync_evicted,
            // Frames first: a terminal back from a reflow that yielded shows its new size and the
            // output read meanwhile before it is lent again.
            Daemon::send_frames,
            Daemon::dispatch_resizes,
            Daemon::deliver_events,
            Daemon::deliver_replies,
            Daemon::send_pieces,
            Daemon::flush_clients,
            Daemon::start_copies, // the one before may just have been written out
            Daemon::start_listings,
            Daemon::sweep_clips,
            Daemon::send_backlog,
            Daemon::update_idle,
        ];
        self.must_retry = false;
        for step in STEPS {
            self.attempt(step);
        }
    }

    /// Until when the poller may sleep: not at all while output or frames are pending, until the
    /// next frame, handshake or idle deadline otherwise, and forever when there is nothing to do.
    /// A backlog is not: the worker wakes the loop when it has room.
    fn deadline(&self) -> Option<Instant> {
        let busy = self.sessions.values().any(Session::is_ready)
            || self.exits_ready
            || self.sessions.values().any(|s| s.writable)
            || self.clients.values().any(|client| client.readable)
            || self.transfer.has_sessions_to_start();
        if busy {
            return Some(self.ports.clock.now());
        }
        let idle_end = self.idle_since.map(|since| since + self.config.exit_grace());
        let frames = self.sessions.values().filter_map(|session| session.frame_due);
        let transfers = self.sessions.values().filter_map(Session::transfer_deadline);
        let handshake = self.next_handshake_deadline();
        let exits = (!self.exiting.is_empty()).then(|| self.ports.clock.now() + EXIT_RETRY);
        frames
            .chain(idle_end)
            .chain(transfers)
            .chain(handshake)
            .chain(exits)
            .chain(self.ask_all_at)
            .min()
    }

    /// Gives freed memory back before a sleep with nothing pending, unless that was done less
    /// than [`MEMORY_RELEASE_INTERVAL`] ago (no timer: the next idle sleep does it).
    fn release_memory(&mut self) {
        let now = self.ports.clock.now();
        if self.released_at.is_some_and(|at| now < at + MEMORY_RELEASE_INTERVAL) {
            return;
        }
        self.released_at = Some(now);
        self.ports.memory.release();
    }

    fn update_idle(&mut self) {
        // An import whose client is gone ends first: what it held back is still written.
        let is_idle =
            self.sessions.is_empty() && self.clients.is_empty() && !self.transfer.is_importing();
        self.idle_since = match (is_idle, self.idle_since) {
            (true, None) => Some(self.ports.clock.now()),
            (true, since) => since,
            (false, _) => None,
        };
    }

    fn is_done(&self) -> bool {
        self.idle_since
            .is_some_and(|since| self.ports.clock.now() >= since + self.config.exit_grace())
    }
}

/// The worker, which wakes the loop after every result.
fn start_worker(waker: &Arc<Waker>) -> Result<Worker, DaemonError> {
    let wake = Arc::clone(waker);
    // A failed wake-up only delays the result to the next event; nothing is lost.
    let wake = move || drop(wake.wake());
    Worker::start(Box::new(wake)).map_err(DaemonError::Worker)
}

/// The poller, its waker and the endpoint registered with it.
fn poller(listener: &mut Box<dyn Listener>) -> Result<(Poll, Arc<Waker>), DaemonError> {
    let poll = Poll::new().map_err(DaemonError::poll("create the poller"))?;
    let waker =
        Waker::new(poll.registry(), WAKER).map_err(DaemonError::poll("create the waker"))?;
    poll.registry()
        .register(listener, LISTENER, Interest::READABLE | Interest::WRITABLE)
        .map_err(DaemonError::poll("register the endpoint"))?;
    Ok((poll, Arc::new(waker)))
}

/// The id inside a session or client token.
fn token_id(raw: usize, bit: usize) -> u64 {
    u64::try_from(raw & !bit).unwrap_or(u64::MAX)
}

/// The token of a session.
fn session_token(id: SessionId) -> Token {
    Token(SESSION_BIT | usize::try_from(id.0).unwrap_or(0))
}

/// The token of a client connection.
fn client_token(id: u64) -> Token {
    Token(CLIENT_BIT | usize::try_from(id).unwrap_or(0))
}

#[cfg(test)]
mod tests;
