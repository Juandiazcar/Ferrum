//! The fake PTY echo of the keystroke-latency measurement (`docs/03` §4, NFR-PERF-01: "write
//! byte to fake PTY echo, time until renderer reports frame ready (in-process)").
//!
//! A session of [`EchoBackend`] starts no process and opens no terminal: every byte written to it
//! comes back as its output, in the daemon's own process, so the measurement times Ferrum's path
//! (UI, IPC, daemon, parser, renderer) and no kernel PTY or child. `ferrumd` uses it only when
//! [`ECHO_PTY_VAR`] is set at startup, which only the latency test does
//! (`tests/latency.rs`); every other run uses the OS backend.
//!
//! Its reader reports [`Readiness::Notify`], the path the daemon serves on every OS.

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use ferrum_pty::{
    ExitSource, ExitStatus, Notify, PtyBackend, PtyChild, PtyError, PtyKiller, PtyReader,
    PtyResize, PtySession, PtySize, PtyWriter, Readiness, SpawnSpec,
};

/// The variable that makes `ferrumd` start every session on [`EchoBackend`] (any value).
pub const ECHO_PTY_VAR: &str = "FERRUM_TEST_ECHO_PTY";

/// Sessions whose output is their input.
#[derive(Debug, Clone, Copy, Default)]
pub struct EchoBackend;

/// The output not yet read, and the session's state.
struct State {
    output: VecDeque<u8>,
    notify: Option<Arc<dyn Fn() + Send + Sync>>,
    size: PtySize,
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    readable: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wakes a blocked `read` and the notified reader, with no lock held (`set_notify`'s contract).
    fn wake(&self, notify: Option<Arc<dyn Fn() + Send + Sync>>) {
        self.readable.notify_all();
        if let Some(notify) = notify {
            notify();
        }
    }
}

impl PtyBackend for EchoBackend {
    fn spawn(&self, spec: &SpawnSpec) -> Result<PtySession, PtyError> {
        spec.validate()?;
        let state = State { output: VecDeque::new(), notify: None, size: spec.size, closed: false };
        let shared = Arc::new(Shared { state: Mutex::new(state), readable: Condvar::new() });
        Ok(PtySession {
            reader: Box::new(EchoReader(Arc::clone(&shared))),
            writer: Box::new(EchoWriter(Arc::clone(&shared))),
            resize: Box::new(EchoResize(Arc::clone(&shared))),
            child: Box::new(EchoChild(shared)),
        })
    }
}

/// Moves pending output into `buf`: `Some(0)` once closed and drained, `None` while empty.
fn take_output(state: &mut State, buf: &mut [u8]) -> Option<usize> {
    if state.output.is_empty() {
        return state.closed.then_some(0);
    }
    let count = buf.len().min(state.output.len());
    for (slot, byte) in buf.iter_mut().zip(state.output.drain(..count)) {
        *slot = byte;
    }
    Some(count)
}

struct EchoReader(Arc<Shared>);

impl PtyReader for EchoReader {
    fn readiness(&self) -> Readiness {
        Readiness::Notify
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<usize, PtyError> {
        let mut state = self.0.lock();
        loop {
            if let Some(read) = take_output(&mut state, buf) {
                return Ok(read);
            }
            state = self.0.readable.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn try_read(&mut self, buf: &mut [u8]) -> Result<Option<usize>, PtyError> {
        Ok(take_output(&mut self.0.lock(), buf))
    }

    fn set_notify(&mut self, notify: Notify) {
        let notify: Arc<dyn Fn() + Send + Sync> = Arc::from(notify);
        let ready = {
            let mut state = self.0.lock();
            state.notify = Some(Arc::clone(&notify));
            !state.output.is_empty() || state.closed
        };
        if ready {
            notify();
        }
    }
}

struct EchoWriter(Arc<Shared>);

impl PtyWriter for EchoWriter {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), PtyError> {
        let notify = {
            let mut state = self.0.lock();
            if state.closed {
                return Err(PtyError::Closed);
            }
            state.output.extend(bytes);
            state.notify.clone()
        };
        self.0.wake(notify);
        Ok(())
    }
}

struct EchoResize(Arc<Shared>);

impl PtyResize for EchoResize {
    fn resize(&self, size: PtySize) -> Result<(), PtyError> {
        let mut state = self.0.lock();
        if state.closed {
            return Err(PtyError::Closed);
        }
        state.size = size;
        Ok(())
    }

    fn size(&self) -> PtySize {
        self.0.lock().size
    }
}

/// No process: the "child" lives until the session is closed.
struct EchoChild(Arc<Shared>);

impl PtyChild for EchoChild {
    fn pid(&self) -> Option<u32> {
        None
    }

    fn try_wait(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        Ok(self.0.lock().closed.then_some(ExitStatus::Killed))
    }

    fn exit_source(&self) -> ExitSource {
        ExitSource::Polling
    }

    fn kill(&mut self) -> Result<(), PtyError> {
        Ok(())
    }

    fn killer(&self) -> Box<dyn PtyKiller> {
        Box::new(EchoKiller)
    }

    fn close(self: Box<Self>) -> Result<(), PtyError> {
        Ok(()) // dropping it closes the session
    }
}

impl Drop for EchoChild {
    fn drop(&mut self) {
        let notify = {
            let mut state = self.0.lock();
            state.closed = true;
            state.notify.clone()
        };
        self.0.wake(notify);
    }
}

/// Nothing to kill: there is no process.
struct EchoKiller;

impl PtyKiller for EchoKiller {
    fn kill(&self) -> Result<(), PtyError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn size(cols: u16, rows: u16) -> PtySize {
        PtySize {
            cols: NonZeroU16::new(cols).unwrap(),
            rows: NonZeroU16::new(rows).unwrap(),
            cell: (0, 0),
        }
    }

    fn spec() -> SpawnSpec {
        let (program, cwd) = ("echo".into(), std::env::temp_dir());
        SpawnSpec { program, args: Vec::new(), cwd, env: Vec::new(), size: size(80, 24) }
    }

    #[test]
    fn every_written_byte_comes_back_with_a_notification_until_close() {
        let PtySession { mut reader, mut writer, resize, child } =
            EchoBackend.spawn(&spec()).unwrap();
        assert_eq!(reader.readiness(), Readiness::Notify);
        let notified = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&notified);
        reader.set_notify(Box::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        }));
        let mut buf = [0_u8; 8];
        assert_eq!(reader.try_read(&mut buf).unwrap(), None);
        writer.write_all(b"ab").unwrap();
        writer.write_all(b"c").unwrap();
        assert_eq!(notified.load(Ordering::Relaxed), 2);
        assert_eq!(reader.try_read(&mut buf).unwrap(), Some(3));
        assert_eq!(&buf[..3], b"abc");
        resize.resize(size(20, 10)).unwrap();
        assert_eq!(resize.size(), size(20, 10));
        writer.write_all(b"z").unwrap();
        child.close().unwrap();
        assert_eq!(reader.read(&mut buf).unwrap(), 1, "output written before close is read");
        assert_eq!(reader.read(&mut buf).unwrap(), 0);
        assert!(matches!(writer.write_all(b"x"), Err(PtyError::Closed)));
    }
}
