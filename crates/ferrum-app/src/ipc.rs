//! The IPC thread (`docs/02` §5: the UI has the main thread and one IPC thread). It connects to
//! the daemon, starting `ferrumd` on demand (`FR-SESS-003`) and retrying with backoff
//! (`docs/02` §10), greets it, then makes blocking reads, decodes frames and forwards them to the
//! event loop.
//!
//! Every blocking call the main thread must not make (`docs/05` §5) runs here, asked for by the
//! main thread, which then wakes the read ([`Wire::wake`]) or the wait between connections
//! (`ferrum_platform::ipc::wait`), so each request is served at once and an idle app has no timer
//! (`NFR-PERF-06`):
//! - the frames to the daemon: the main thread queues them ([`Ipc::send`], bounded by
//!   [`OUTBOX_MAX`]) and this thread writes them;
//! - the system font scan; the git branch of a directory (`FR-PROJ-004`: asked on session focus,
//!   cwd change and window focus); the test script's files and memory samples
//!   ([`crate::script::Chore`]);
//! - what dropped, picked or typed paths name and their branches, the branches of the sidebar's
//!   session chips, and the helper process (folder and archive pickers, exports and imports), started here and waited on in the same
//!   wait as the daemon's bytes (WP-09, [`chores`]);
//! - the clipboard ([`desk`], WP-11): on Linux the texts copied from Ferrum are served from here
//!   to the programs that paste them, connected or not, in the same wait too (`docs/14` Q-50);
//! - the settings: changes are stored, themes, fonts and shells listed, files imported and exported
//!   (WP-13, [`settings`]);
//! - the live memory of the status bar, sampled at most every 2 s while the window is visible
//!   (`docs/09` §1), only when the thread is awake for another reason.
//!
//! The backoff grows across connections that end before `Welcome` and resets only after one. A
//! daemon that refuses this UI's protocol version is not retried until the user restarts it
//! ([`Ipc::reconnect`], `docs/02` §4); a refused nonce is read again and retried with backoff.

mod chores;
mod desk;
mod pacing;
mod settings;
mod wire;
mod worker;

use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use ferrum_platform::ipc::Waker;
use ferrum_proto::MAX_FRAME_LEN;

use crate::app::UserEvent;
use crate::pick::Task;
use crate::script::Chore;
pub(crate) use chores::{
    HelperPicker, INSTALLED_OPTION, PICK_ARCHIVE_OPTION, PICK_FOLDER_OPTION, PICK_KEYS_OPTION,
    PICK_THEME_OPTION, Picker, TRANSFER_OPTION,
};
pub(crate) use desk::{DeskChore, MAX_DESK_CHORES, Pasted, Shown};
pub(crate) use settings::{Files, SettingsAnswer, SettingsChore};
pub(crate) use wire::{Connector, DaemonConnector, FrameReader, Wire};
use worker::Worker;

/// Stack of the IPC thread (`docs/03` §3 rule 9; frames and the font database are on the heap).
const IPC_STACK: usize = 512 * 1_024;
/// Characters of a detached commit id shown (git's own short form).
const SHORT_ID: usize = 7;
/// Most bytes of frames waiting for the IPC thread: one frame of the largest size. More means the
/// daemon stopped reading; later frames are dropped (logged), not held (`docs/03` §2).
const OUTBOX_MAX: usize = MAX_FRAME_LEN;
/// The outbound buffer keeps at most this capacity once written: a large paste must not stay
/// resident (`docs/03` §2).
const KEEP_OUTBOX: usize = 64 * 1_024;
/// How long the app waits, as it ends, for the frames queued to be written: a daemon that reads
/// needs milliseconds, and one that does not must not keep the app from ending.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// What the IPC thread serves besides the daemon: the connector, the folder picker and the
/// clipboard (`ferrum_platform::clipboard`, WP-11).
pub(crate) type Services =
    (Box<dyn Connector>, Box<dyn Picker>, Box<dyn ferrum_platform::clipboard::Clipboard>);

/// Where the IPC thread's events go: the event loop (its proxy), or a test.
pub(crate) trait Events: Send + 'static {
    /// Delivers `event`; `false` when the receiver is gone (the UI is exiting).
    fn send(&self, event: UserEvent) -> bool;
}

impl Events for winit::event_loop::EventLoopProxy<UserEvent> {
    fn send(&self, event: UserEvent) -> bool {
        self.send_event(event).is_ok()
    }
}

/// Whether the window can be seen (the meter runs only then, `docs/09` §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Visibility {
    /// On screen.
    Visible,
    /// Minimized or fully covered.
    Hidden,
}

/// Whether the status bar shows the memory (`window.status_bar.memory`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MeterSetting {
    /// Sample it.
    On,
    /// Never sample.
    Off,
}

/// One connection as the main thread knows it ([`UserEvent::Connected`]); frames sent with an
/// earlier one are dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Link(u64);

/// Frames to the daemon of the connection `link`, not written yet.
#[derive(Debug, Default)]
struct Outbox {
    link: u64,
    frames: Vec<u8>,
    /// Some frame did not reach a daemon, in any connection so far ([`Ipc::stop`]).
    has_lost: bool,
}

/// What the main thread asks of the IPC thread.
#[derive(Debug)]
struct Requests {
    /// Ends the wait between connections.
    waker: Waker,
    stop: AtomicBool,
    reconnect: AtomicBool,
    visible: AtomicBool,
    /// Whether the memory is sampled ([`MeterSetting`]).
    meter: AtomicBool,
    scan_fonts: AtomicBool,
    /// Directories whose branch to read (the focused session of each window).
    branch: Mutex<Vec<PathBuf>>,
    script: Mutex<VecDeque<Chore>>,
    /// Paths whose kind and branch to read (`Action::InspectPaths`).
    inspect: Mutex<Vec<PathBuf>>,
    /// Directories whose branch to read (the sidebar's session chips).
    branches: Mutex<Vec<PathBuf>>,
    /// Helper processes to start, by token.
    pick: Mutex<Vec<(u64, Task)>>,
    desk: Mutex<VecDeque<DeskChore>>,
    outbox: Mutex<Outbox>,
    /// The current connection, whose read a wake ends.
    wire: Mutex<Option<Arc<dyn Wire>>>,
}

impl Requests {
    /// Nothing asked, the window visible.
    ///
    /// # Errors
    /// The OS error of creating the waker.
    fn new(meter: MeterSetting) -> io::Result<Self> {
        Ok(Self {
            waker: Waker::new()?,
            stop: AtomicBool::default(),
            reconnect: AtomicBool::default(),
            visible: AtomicBool::new(true),
            meter: AtomicBool::new(meter == MeterSetting::On),
            scan_fonts: AtomicBool::default(),
            branch: Mutex::default(),
            script: Mutex::default(),
            inspect: Mutex::default(),
            branches: Mutex::default(),
            pick: Mutex::default(),
            desk: Mutex::default(),
            outbox: Mutex::default(),
            wire: Mutex::default(),
        })
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The handle the main thread keeps; dropping it stops the thread ([`Self::stop`]).
pub(crate) struct Ipc {
    requests: Arc<Requests>,
    /// The thread, and what tells that it ended: its other end goes with the thread.
    thread: Option<(JoinHandle<()>, Receiver<()>)>,
}

impl Ipc {
    /// Starts the IPC thread.
    ///
    /// # Errors
    /// The OS error of creating the waker or spawning the thread.
    pub(crate) fn start(
        (connector, picker, clipboard): Services,
        meter: MeterSetting,
        events: impl Events,
    ) -> io::Result<Self> {
        let requests = Arc::new(Requests::new(meter)?);
        let shared = Arc::clone(&requests);
        let (ends, ended) = channel();
        let thread = std::thread::Builder::new().name("ipc".into()).stack_size(IPC_STACK).spawn(
            move || {
                let _ends: std::sync::mpsc::Sender<()> = ends;
                Worker::new((connector, picker, clipboard), shared, events).run();
            },
        )?;
        Ok(Self { requests, thread: Some((thread, ended)) })
    }

    /// The window was shown or hidden.
    pub(crate) fn set_visibility(&self, visibility: Visibility) {
        self.requests.visible.store(visibility == Visibility::Visible, Ordering::Release);
    }

    /// The memory meter was turned on or off.
    pub(crate) fn set_meter(&self, meter: MeterSetting) {
        self.requests.meter.store(meter == MeterSetting::On, Ordering::Release);
        self.wake(); // a sample now, if it was turned on
    }

    /// Scans the system fonts.
    pub(crate) fn scan_fonts(&self) {
        self.requests.scan_fonts.store(true, Ordering::Release);
        self.wake();
    }

    /// Reads the branch of `dir`.
    pub(crate) fn read_branch(&self, dir: PathBuf) {
        let mut asked = lock(&self.requests.branch);
        if !asked.contains(&dir) {
            if asked.len() >= MAX_DESK_CHORES {
                asked.remove(0); // a burst of directory changes: the older ones are stale
            }
            asked.push(dir);
        }
        drop(asked);
        self.wake();
    }

    /// Reads what `paths` name and their branches.
    pub(crate) fn inspect(&self, paths: Vec<PathBuf>) {
        lock(&self.requests.inspect).extend(paths);
        self.wake();
    }

    /// Reads the branch of each directory of `dirs` (the sidebar's session chips).
    pub(crate) fn read_branches(&self, dirs: Vec<PathBuf>) {
        let mut asked = lock(&self.requests.branches);
        for dir in dirs {
            if !asked.contains(&dir) {
                asked.push(dir);
            }
        }
        drop(asked);
        self.wake();
    }

    /// Starts a helper process doing `task`, which answers with `token`.
    pub(crate) fn start_helper(&self, token: u64, task: Task) {
        lock(&self.requests.pick).push((token, task));
        self.wake();
    }

    /// Whether the IPC thread took every chore of [`Self::desk`].
    #[cfg(test)]
    pub(crate) fn is_desk_queue_empty(&self) -> bool {
        lock(&self.requests.desk).is_empty()
    }

    /// What [`Self::set_visibility`] said last.
    #[cfg(test)]
    pub(crate) fn is_visible(&self) -> bool {
        self.requests.visible.load(Ordering::Acquire)
    }

    /// Queues a clipboard, clip or launch chore (WP-11), at most [`MAX_DESK_CHORES`]; `false`
    /// when it is dropped because that many wait.
    #[must_use]
    pub(crate) fn desk(&self, chore: DeskChore) -> bool {
        {
            let mut queue = lock(&self.requests.desk);
            if queue.len() >= MAX_DESK_CHORES {
                tracing::warn!("the IPC thread is behind; a clipboard or link request is dropped");
                return false;
            }
            queue.push_back(chore);
        }
        self.wake();
        true
    }

    /// Connects again after a refusal (the user restarted the daemon).
    pub(crate) fn reconnect(&self) {
        self.requests.reconnect.store(true, Ordering::Release);
        self.wake();
    }

    /// Queues `frame` for the daemon of `link`; the IPC thread writes it (`docs/05` §5: no
    /// socket write on the main thread).
    pub(crate) fn send(&self, link: Link, frame: &[u8]) {
        {
            let mut outbox = lock(&self.requests.outbox);
            if outbox.link != link.0 {
                outbox.has_lost = true;
                return; // that connection ended
            }
            if outbox.frames.len().saturating_add(frame.len()) > OUTBOX_MAX {
                tracing::warn!("the daemon is not reading; a frame to it is dropped");
                outbox.has_lost = true;
                return;
            }
            outbox.frames.extend_from_slice(frame);
        }
        self.wake();
    }

    /// Runs a test script's `chore`.
    pub(crate) fn script(&self, chore: Chore) {
        lock(&self.requests.script).push_back(chore);
        self.wake();
    }

    /// Ends the thread's read or its wait between connections.
    fn wake(&self) {
        // A connection that starts or ends meanwhile misses no request: the thread takes them
        // after it changed `wire` and before it waits.
        let woken = match lock(&self.requests.wire).as_ref() {
            Some(wire) => wire.wake(),
            None => self.requests.waker.wake(),
        };
        if let Err(error) = woken {
            tracing::warn!(kind = ?error.kind(), "the IPC thread could not be woken");
        }
    }
}

impl Drop for Ipc {
    fn drop(&mut self) {
        let _written = self.stop(); // nobody is left to tell
    }
}

impl Ipc {
    /// Stops the thread once the frames queued are written: the flag, a wake (of its read or its
    /// wait), then the join (`docs/05` §5). `false` when a frame may not have reached the daemon:
    /// one was lost, or the thread did not end within [`STOP_WAIT`], for the daemon does not read;
    /// it ends with the process then.
    pub(crate) fn stop(&mut self) -> bool {
        self.requests.stop.store(true, Ordering::Release);
        self.wake();
        let Some((thread, ended)) = self.thread.take() else { return true };
        if ended.recv_timeout(STOP_WAIT) == Err(RecvTimeoutError::Timeout) {
            tracing::warn!("the daemon is not reading; the last frames to it are lost");
            return false;
        }
        if thread.join().is_err() {
            tracing::error!("the IPC thread panicked");
            return false;
        }
        !lock(&self.requests.outbox).has_lost
    }
}

/// The first frame of a connection: `Hello` with the daemon's `nonce` (`docs/10` §2).
///
/// # Errors
/// An encoding error (none for a well-formed hello).
pub(crate) fn hello_frame(nonce: [u8; ferrum_proto::NONCE_LEN]) -> io::Result<Vec<u8>> {
    use ferrum_proto::{ClientKind, ClientMessage, Hello, Nonce, PROTOCOL_VERSION};
    let hello = Hello {
        protocol_version: PROTOCOL_VERSION,
        client_kind: ClientKind::Ui,
        nonce: Nonce(nonce),
    };
    let mut frame = Vec::new();
    ferrum_proto::encode_frame(&ClientMessage::Hello(hello), &mut frame)
        .map_err(io::Error::other)?;
    Ok(frame)
}

#[cfg(test)]
pub(crate) mod fakes;
#[cfg(test)]
mod tests;
