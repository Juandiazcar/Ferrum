//! Every port of the daemon, panicking where the test says.

use std::io::{Read, Write};

use ferrum_pty::{
    ExitSource, ExitStatus, ExitWatch, Notify, PtyBackend, PtyChild, PtyError, PtyKiller,
    PtyReader, PtyResize, PtySession, PtySize, PtyWriter, Readiness, ResizeOutput, SpawnSpec,
};
use ferrum_scrollback::{SpillError, SpillHandle};

use super::super::*;
use crate::echo_pty::EchoBackend;

/// Where a panic happens; the last three are not one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    Spawn,
    Pid,
    SetNotify,
    Readiness,
    Read,
    Write,
    Resize,
    Cwd,
    TryWait,
    Close,
    DropReader,
    DropWriter,
    DropResize,
    Watch,
    Unwatch,
    TakeExited,
    Spill,
    DropSpill,
    Clock,
    Timer,
    Memory,
    Accept,
    Register,
    Deregister,
    Receive,
    Send,
    Peer,
    DropConnection,
    /// The program has ended, once asked.
    Exited,
    /// The PTY takes no input, once.
    Full,
    /// The PTY writes the visible rows again after a resize, once.
    Repaints,
}

/// The daemon's ports. Each fault set strikes once, after as many calls as it is told to let pass.
#[derive(Clone)]
pub(super) struct Faults(Arc<Mutex<Vec<(Fault, usize)>>>, TestClock);

impl Faults {
    /// Puts itself between the daemon and its ports.
    pub(super) fn into_rig(rig: &mut Rig) -> Self {
        let faults = Self(Arc::default(), rig.clock.clone());
        let ports = &mut rig.daemon.ports;
        ports.pty = Box::new(faults.clone());
        ports.spill = Box::new(faults.clone());
        ports.clock = Box::new(faults.clone());
        ports.memory = Box::new(faults.clone());
        let exits = ferrum_pty::native_exit_watch().unwrap();
        ports.exits = Box::new(Faulty(exits, faults.clone()));
        let timer = Box::new(TestTimer(wake_timer().unwrap(), Arc::clone(&rig.timer_sets)));
        ports.timer = Box::new(Faulty::<dyn WakeTimer>(timer, faults.clone()));
        let listener = Box::new(rig.listener.clone());
        ports.listener = Box::new(Faulty::<dyn Listener>(listener, faults.clone()));
        faults
    }

    pub(super) fn set(&self, fault: Fault) {
        self.set_after(0, fault);
    }

    /// Lets `calls` pass first.
    pub(super) fn set_after(&self, calls: usize, fault: Fault) {
        self.0.lock().unwrap().push((fault, calls));
    }

    pub(super) fn have_struck(&self) -> bool {
        self.0.lock().unwrap().is_empty()
    }

    /// Whether `at` is to happen now.
    fn take(&self, at: Fault) -> bool {
        let mut set = self.0.lock().unwrap();
        let Some(index) = set.iter().position(|(fault, _)| *fault == at) else { return false };
        if set[index].1 > 0 {
            set[index].1 -= 1;
            return false;
        }
        set.remove(index);
        true
    }

    fn strike(&self, at: Fault) {
        assert!(!self.take(at), "the panic the test injected at {at:?}");
    }
}

impl Clock for Faults {
    fn now(&self) -> Instant {
        self.strike(Fault::Clock);
        self.1.now()
    }

    fn wall(&self) -> SystemTime {
        self.strike(Fault::Clock);
        self.1.wall()
    }
}

impl MemoryRelease for Faults {
    fn release(&self) {
        self.strike(Fault::Memory);
    }
}

impl SpillFactory for Faults {
    fn create(&self, _: u64, _: u64) -> Option<Box<dyn SpillStore>> {
        self.strike(Fault::Spill);
        Some(Box::new(FullStore(OnDrop(self.clone(), Fault::DropSpill))))
    }
}

/// Panics when dropped, if the test says so.
struct OnDrop(Faults, Fault);

impl Drop for OnDrop {
    fn drop(&mut self) {
        self.0.strike(self.1);
    }
}

/// A store without room.
struct FullStore(OnDrop);

impl std::fmt::Debug for FullStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FullStore({:?})", self.0.1)
    }
}

impl SpillStore for FullStore {
    fn append(&mut self, _: &[u8]) -> Result<SpillHandle, SpillError> {
        Err(SpillError::Io(io::ErrorKind::StorageFull.into()))
    }
    fn read(&self, _: SpillHandle, _: &mut Vec<u8>) -> Result<(), SpillError> {
        Err(SpillError::UnknownHandle)
    }
    fn discard_oldest(&mut self) -> Result<(), SpillError> {
        Ok(())
    }
    fn live_bytes(&self) -> u64 {
        0
    }
    fn capacity_bytes(&self) -> u64 {
        0
    }
}

/// A port, or a part of a session, that panics where the test says.
struct Faulty<T: ?Sized>(Box<T>, Faults);

/// One that panics when it is dropped too.
struct Part<T: ?Sized>(Box<T>, Faults, #[expect(dead_code, reason = "for its drop")] OnDrop);

impl PtyBackend for Faults {
    fn spawn(&self, spec: &SpawnSpec) -> Result<PtySession, PtyError> {
        self.strike(Fault::Spawn);
        let PtySession { reader, writer, resize, child } = EchoBackend.spawn(spec)?;
        let on_drop = |fault| OnDrop(self.clone(), fault);
        Ok(PtySession {
            reader: Box::new(Part(reader, self.clone(), on_drop(Fault::DropReader))),
            writer: Box::new(Part(writer, self.clone(), on_drop(Fault::DropWriter))),
            resize: Box::new(Part(resize, self.clone(), on_drop(Fault::DropResize))),
            child: Box::new(Faulty(child, self.clone())),
        })
    }
}

impl PtyReader for Part<dyn PtyReader> {
    fn readiness(&self) -> Readiness {
        self.1.strike(Fault::Readiness);
        self.0.readiness()
    }
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, PtyError> {
        self.0.read(buf)
    }
    fn try_read(&mut self, buf: &mut [u8]) -> Result<Option<usize>, PtyError> {
        self.1.strike(Fault::Read);
        self.0.try_read(buf)
    }
    fn set_notify(&mut self, notify: Notify) {
        self.1.strike(Fault::SetNotify);
        self.0.set_notify(notify);
    }
}

impl PtyWriter for Part<dyn PtyWriter> {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), PtyError> {
        self.0.write_all(bytes)
    }
    fn try_write(&mut self, bytes: &[u8]) -> Result<Option<usize>, PtyError> {
        self.1.strike(Fault::Write);
        if self.1.take(Fault::Full) { Ok(None) } else { self.0.try_write(bytes) }
    }
}

impl PtyResize for Part<dyn PtyResize> {
    fn resize(&self, size: PtySize) -> Result<(), PtyError> {
        self.1.strike(Fault::Resize);
        self.0.resize(size)
    }
    fn size(&self) -> PtySize {
        self.0.size()
    }
    fn output_after_resize(&self) -> ResizeOutput {
        if self.1.take(Fault::Repaints) {
            ResizeOutput::VisibleRows
        } else {
            self.0.output_after_resize()
        }
    }
}

impl PtyChild for Faulty<dyn PtyChild> {
    fn pid(&self) -> Option<u32> {
        self.1.strike(Fault::Pid);
        self.0.pid()
    }
    fn foreground_cwd(&self) -> Option<std::path::PathBuf> {
        self.1.strike(Fault::Cwd);
        None
    }
    fn try_wait(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        self.1.strike(Fault::TryWait);
        if self.1.take(Fault::Exited) {
            return Ok(Some(ExitStatus::Exited(0)));
        }
        self.0.try_wait()
    }
    fn exit_source(&self) -> ExitSource {
        self.0.exit_source()
    }
    fn kill(&mut self) -> Result<(), PtyError> {
        self.0.kill()
    }
    fn killer(&self) -> Box<dyn PtyKiller> {
        self.0.killer()
    }
    fn close(self: Box<Self>) -> Result<(), PtyError> {
        self.1.strike(Fault::Close);
        self.0.close()
    }
}

impl ExitWatch for Faulty<dyn ExitWatch> {
    fn readiness(&self) -> Readiness {
        self.0.readiness()
    }
    fn watch(&mut self, key: u64, source: ExitSource) -> Result<(), PtyError> {
        self.1.strike(Fault::Watch);
        self.0.watch(key, source)
    }
    fn unwatch(&mut self, key: u64) {
        self.1.strike(Fault::Unwatch);
        self.0.unwatch(key);
    }
    fn take_exited(&mut self, out: &mut Vec<u64>) -> Result<(), PtyError> {
        self.1.strike(Fault::TakeExited);
        self.0.take_exited(out)
    }
}

impl WakeTimer for Faulty<dyn WakeTimer> {
    fn set(&mut self, at: SystemTime) -> io::Result<()> {
        self.1.strike(Fault::Timer);
        self.0.set(at)
    }
    fn source(&self) -> TimerSource {
        self.0.source()
    }
}

impl<T: mio::event::Source + ?Sized> mio::event::Source for Faulty<T> {
    fn register(&mut self, on: &mio::Registry, token: Token, of: Interest) -> io::Result<()> {
        self.1.strike(Fault::Register);
        self.0.register(on, token, of)
    }
    fn reregister(&mut self, on: &mio::Registry, token: Token, of: Interest) -> io::Result<()> {
        self.0.reregister(on, token, of)
    }
    fn deregister(&mut self, on: &mio::Registry) -> io::Result<()> {
        self.1.strike(Fault::Deregister);
        self.0.deregister(on)
    }
}

impl Listener for Faulty<dyn Listener> {
    fn accept(&mut self) -> io::Result<Option<Box<dyn Connection>>> {
        self.1.strike(Fault::Accept);
        let on_drop = || OnDrop(self.1.clone(), Fault::DropConnection);
        let faulty = |inner| Box::new(FaultyWire(Faulty(inner, self.1.clone()), on_drop()));
        Ok(self.0.accept()?.map(|inner| faulty(inner) as Box<dyn Connection>))
    }
}

struct FaultyWire(Faulty<dyn Connection>, #[expect(dead_code, reason = "for its drop")] OnDrop);

impl mio::event::Source for FaultyWire {
    fn register(&mut self, on: &mio::Registry, token: Token, of: Interest) -> io::Result<()> {
        self.0.register(on, token, of)
    }
    fn reregister(&mut self, on: &mio::Registry, token: Token, of: Interest) -> io::Result<()> {
        self.0.reregister(on, token, of)
    }
    fn deregister(&mut self, on: &mio::Registry) -> io::Result<()> {
        self.0.deregister(on)
    }
}

impl Read for FaultyWire {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.1.strike(Fault::Receive);
        self.0.0.read(buf)
    }
}

impl Write for FaultyWire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.1.strike(Fault::Send);
        self.0.0.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.0.flush()
    }
}

impl Connection for FaultyWire {
    fn is_peer_owner(&mut self) -> io::Result<bool> {
        self.0.1.strike(Fault::Peer);
        self.0.0.is_peer_owner()
    }
}
