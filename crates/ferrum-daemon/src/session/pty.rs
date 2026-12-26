//! The PTY side of a session.

use std::time::{SystemTime, UNIX_EPOCH};

use ferrum_pty::{PtyChild, PtyReader, PtyResize, PtySession};

use super::writer::Input;

/// The PTY side of a session, until its output ended and its child's exit was reported, in either
/// order.
pub(crate) struct Pty {
    /// `None` once the output ended.
    pub(crate) reader: Option<Box<dyn PtyReader>>,
    pub(crate) resize: Box<dyn PtyResize>,
    /// `None` once its exit was seen, or it was handed to the worker to be closed.
    pub(crate) child: Option<Box<dyn PtyChild>>,
    /// `None` once the child exited or the output ended.
    pub(crate) input: Option<Input>,
    /// The loop waits for room in the PTY (input is waiting).
    pub(crate) watching_room: bool,
    /// The child's process id and when it started (seconds since the Unix epoch), for the
    /// sidebar's tooltip (`docs/09` §2).
    pub(crate) started: Option<(u32, u64)>,
}

impl Pty {
    /// Takes the parts of a spawned session.
    pub(crate) fn new(session: PtySession) -> Self {
        let started = started_event(session.child.as_ref());
        Self {
            reader: Some(session.reader),
            resize: session.resize,
            child: Some(session.child),
            started,
            input: Some(Input::new(session.writer)),
            watching_room: false,
        }
    }
}

/// The process id and start time of a child that has just been spawned.
fn started_event(child: &dyn PtyChild) -> Option<(u32, u64)> {
    let pid = child.pid()?;
    // A clock set before 1970 shows an uptime from the epoch; nothing depends on it.
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    Some((pid, since_epoch.as_secs()))
}
