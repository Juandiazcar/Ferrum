//! The IPC thread (`docs/02` §5: the UI has the main thread and one IPC thread). It connects to
//! the daemon, starting `ferrumd` on demand (`FR-SESS-003`) and retrying with backoff
//! (`docs/02` §10), greets it, then makes blocking reads, decodes frames and forwards them to the
//! event loop.
//!
//! Every blocking call the main thread must not make (`docs/05` §5) runs here, asked for by the
//! main thread, which then wakes the read ([`Wire::wake`]) or the wait between connections, so
//! each request is served at once and an idle app has no timer (`NFR-PERF-06`):
//! - the frames to the daemon: the main thread queues them ([`Ipc::send`], bounded by
//!   [`OUTBOX_MAX`]) and this thread writes them;
//! - the system font scan; the git branch of a directory (`FR-PROJ-004`: asked on session focus,
//!   cwd change and window focus); the test script's files and memory samples
//!   ([`crate::script::Chore`]);
//! - what dropped, picked or typed paths name and their branches, the branches of the sidebar's
//!   session chips, and the folder-picker helper process, started here and waited on in the same
//!   wait as the daemon's bytes (WP-09, [`chores`]);
//! - the live memory of the status bar, sampled at most every 2 s while the window is visible
//!   (`docs/09` §1), only when the thread is awake for another reason.
//!
//! The backoff grows across connections that end before `Welcome` and resets only after one. A
//! daemon that refuses this UI's protocol version is not retried until the user restarts it
//! ([`Ipc::reconnect`], `docs/02` §4); a refused nonce is read again and retried with backoff.

mod chores;
mod desk;
mod pacing;
mod wire;
mod worker;

use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use ferrum_proto::MAX_FRAME_LEN;

use crate::app::UserEvent;
use crate::script::Chore;
pub(crate) use chores::{HelperPicker, PICK_FOLDER_OPTION, Picker};
pub(crate) use desk::{DeskChore, MAX_DESK_CHORES, Pasted};
pub(crate) use wire::{Connector, DaemonConnector, Wire};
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

/// Where the IPC thread's events go: the event loop (its proxy), or a test.
/// What the IPC thread serves besides the daemon: the connector, the folder picker and the
/// clipboard (`ferrum_platform::clipboard`, WP-11).
pub(crate) type Services =
    (Box<dyn Connector>, Box<dyn Picker>, Box<dyn ferrum_platform::clipboard::Clipboard>);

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
}

/// What the main thread asks of the IPC thread.
#[derive(Debug, Default)]
struct Requests {
    stop: AtomicBool,
    reconnect: AtomicBool,
    visible: AtomicBool,
    scan_fonts: AtomicBool,
    branch: Mutex<Option<PathBuf>>,
    script: Mutex<VecDeque<Chore>>,
    /// Paths whose kind and branch to read (`Action::InspectPaths`).
    inspect: Mutex<Vec<PathBuf>>,
    /// Directories whose branch to read (the sidebar's session chips).
    branches: Mutex<Vec<PathBuf>>,
    /// Folder pickers to start, by token.
    pick: Mutex<Vec<u64>>,
    desk: Mutex<VecDeque<DeskChore>>,
    outbox: Mutex<Outbox>,
    /// The current connection, whose read a wake ends.
    wire: Mutex<Option<Arc<dyn Wire>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The handle the main thread keeps; dropping it stops and joins the thread.
pub(crate) struct Ipc {
    requests: Arc<Requests>,
    thread: Option<JoinHandle<()>>,
}

impl Ipc {
    /// Starts the IPC thread.
    ///
    /// # Errors
    /// The OS error of spawning the thread.
    pub(crate) fn start(
        (connector, picker, clipboard): Services,
        meter: MeterSetting,
        events: impl Events,
    ) -> io::Result<Self> {
        let requests = Arc::new(Requests::default());
        requests.visible.store(true, Ordering::Release);
        let shared = Arc::clone(&requests);
        let thread = std::thread::Builder::new().name("ipc".into()).stack_size(IPC_STACK).spawn(
            move || {
                Worker::new((connector, picker, clipboard), meter, shared, events).run();
            },
        )?;
        Ok(Self { requests, thread: Some(thread) })
    }

    /// The window was shown or hidden.
    pub(crate) fn set_visibility(&self, visibility: Visibility) {
        self.requests.visible.store(visibility == Visibility::Visible, Ordering::Release);
    }

    /// Scans the system fonts.
    pub(crate) fn scan_fonts(&self) {
        self.requests.scan_fonts.store(true, Ordering::Release);
        self.wake();
    }

    /// Reads the branch of `dir`.
    pub(crate) fn read_branch(&self, dir: PathBuf) {
        *lock(&self.requests.branch) = Some(dir);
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

    /// Starts a folder-picker helper answering with `token`.
    pub(crate) fn pick_folders(&self, token: u64) {
        lock(&self.requests.pick).push(token);
        self.wake();
    }

    /// Connects again after a refusal (the user restarted the daemon).
    /// Queues a clipboard, clip or launch chore (WP-11), at most [`MAX_DESK_CHORES`].
    pub(crate) fn desk(&self, chore: DeskChore) {
        {
            let mut queue = lock(&self.requests.desk);
            if queue.len() >= MAX_DESK_CHORES {
                tracing::warn!("the IPC thread is behind; a clipboard or link request is dropped");
                return;
            }
            queue.push_back(chore);
        }
        self.wake();
    }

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
                return; // that connection ended
            }
            if outbox.frames.len().saturating_add(frame.len()) > OUTBOX_MAX {
                tracing::warn!("the daemon is not reading; a frame to it is dropped");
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
        if let Some(wire) = lock(&self.requests.wire).as_ref()
            && let Err(error) = wire.wake()
        {
            tracing::warn!(kind = ?error.kind(), "the IPC thread could not be woken");
        }
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
}

impl Drop for Ipc {
    /// Stops the thread: the flag, a wake (of its read or its wait), then the join
    /// (`docs/05` §5).
    fn drop(&mut self) {
        self.requests.stop.store(true, Ordering::Release);
        self.wake();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::error!("the IPC thread panicked");
        }
    }
}

/// The first frame of a connection: `Hello` with the daemon's `nonce` (`docs/10` §2).
///
/// # Errors
/// An encoding error (none for a well-formed hello).
fn hello_frame(nonce: [u8; ferrum_proto::NONCE_LEN]) -> io::Result<Vec<u8>> {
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
