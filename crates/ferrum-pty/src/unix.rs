//! Unix and macOS backend (ADR 0026, decision 2): `portable-pty` opens the pseudo terminal; the
//! child is started by `std::process::Command` with the environment given by the spawn and
//! nothing else (`docs/10` §3 item 10), found by the one lookup rule of every backend
//! ([`program`](crate::program)), as a session leader with the terminal as its controlling TTY.
//! Every descriptor of this process is close-on-exec, so the child inherits only the slave.
//!
//! Behavior matches the `ConPTY` backend: the output ends at `close`, never at the child's exit
//! ([`terminal`]); `kill` sends `SIGKILL` at once; `close` also kills every process attached to
//! the terminal ([`processes`]); a killed child reports [`ExitStatus::Killed`].

pub(crate) mod ended;
mod processes;
mod sys;
mod terminal;

use std::ffi::OsString;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::program::{self, Search};
use crate::{
    EnvOp, ExitSource, ExitStatus, PtyBackend, PtyChild, PtyError, PtyKiller, PtyReader, PtyResize,
    PtySession, PtySize, PtyWriter, Readiness, SpawnSpec,
};
use processes::Tty;
use terminal::{Terminal, Wait};

/// The Unix and macOS [`PtyBackend`].
#[derive(Clone, Copy, Debug, Default)]
pub struct UnixBackend;

impl PtyBackend for UnixBackend {
    fn spawn(&self, spec: &SpawnSpec) -> Result<PtySession, PtyError> {
        spec.validate()?;
        let env = environment(spec);
        let search = Search::new(lookup(&env, "PATH"), None);
        let program = program::resolve(&spec.program, &spec.cwd, &search)?;
        let (master, slave, tty) = open_terminal(spec.size)?;
        let terminal = Arc::new(Terminal::new(master, slave)?);
        // Last: an error after it would leave the program running with nobody to end it.
        let child = terminal
            .with_slave(|slave| spawn_child(spec, &program, &env, slave))
            .ok_or(PtyError::Closed)??;
        let pid = child.id();
        let process = Arc::new(Mutex::new(Process { child, killed: false }));
        Ok(PtySession {
            reader: Box::new(UnixReader(Arc::clone(&terminal))),
            writer: Box::new(UnixWriter(Arc::clone(&terminal))),
            resize: Box::new(UnixResize {
                terminal: Arc::clone(&terminal),
                size: Mutex::new(spec.size),
            }),
            child: Box::new(UnixChild { process, terminal, tty, pid, has_ended: false }),
        })
    }
}

/// The inherited environment with the spawn's changes applied in order (names match exactly).
fn environment(spec: &SpawnSpec) -> Vec<(OsString, OsString)> {
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    for (name, op) in &spec.env {
        env.retain(|(existing, _)| existing != name);
        if let EnvOp::Set(value) = op {
            env.push((name.clone(), value.clone()));
        }
    }
    env
}

fn lookup(env: &[(OsString, OsString)], name: &str) -> Option<OsString> {
    env.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone())
}

fn io_error(op: &'static str) -> impl Fn(std::io::Error) -> PtyError {
    move |source| PtyError::io(op, source)
}

/// Width and height of a terminal in pixels, 0 when they are not known.
fn pixels(size: PtySize) -> (u16, u16) {
    let (width, height) = size.cell;
    (size.cols.get().saturating_mul(width), size.rows.get().saturating_mul(height))
}

/// Opens a terminal: an owned master, the parent's slave descriptor and the terminal's identity.
fn open_terminal(
    size: PtySize,
) -> Result<(std::os::fd::OwnedFd, std::os::fd::OwnedFd, Tty), PtyError> {
    let open = io_error("open the pseudo terminal");
    let (pixel_width, pixel_height) = pixels(size);
    let pty_size = portable_pty::PtySize {
        rows: size.rows.get(),
        cols: size.cols.get(),
        pixel_width,
        pixel_height,
    };
    let pair = portable_pty::native_pty_system()
        .openpty(pty_size)
        .map_err(|error| open(std::io::Error::other(error.to_string())))?;
    let master = sys::duplicate_master(pair.master.as_ref()).map_err(&open)?;
    let path: PathBuf = pair
        .master
        .tty_name()
        .ok_or_else(|| open(std::io::Error::other("the terminal has no name")))?;
    let flags = rustix::fs::OFlags::RDWR | rustix::fs::OFlags::NOCTTY | rustix::fs::OFlags::CLOEXEC;
    let slave = rustix::fs::open(&path, flags, rustix::fs::Mode::empty())
        .map_err(|errno| open(errno.into()))?;
    let tty = Tty::new(&slave).map_err(&open)?;
    // `portable-pty`'s own descriptors close here; this process keeps its duplicates.
    drop(pair);
    Ok((master, slave, tty))
}

fn spawn_child(
    spec: &SpawnSpec,
    program: &std::path::Path,
    env: &[(OsString, OsString)],
    slave: &std::os::fd::OwnedFd,
) -> Result<std::process::Child, PtyError> {
    let stdio = || slave.try_clone().map(std::process::Stdio::from).map_err(io_error("spawn"));
    let mut command = std::process::Command::new(program);
    command
        .arg0(&spec.program)
        .args(&spec.args)
        .current_dir(&spec.cwd)
        .env_clear()
        .envs(env.iter().map(|(name, value)| (name.as_os_str(), value.as_os_str())))
        .stdin(stdio()?)
        .stdout(stdio()?)
        .stderr(stdio()?);
    sys::controlling_terminal(&mut command);
    command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
            PtyError::ProgramNotFound
        }
        _ => PtyError::io("spawn", error),
    })
}

/// Locks without panicking: a poisoned lock only means another thread panicked while holding it,
/// and the guarded process stays valid.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct UnixReader(Arc<Terminal>);

impl PtyReader for UnixReader {
    fn readiness(&self) -> Readiness {
        // The descriptor lives in the shared terminal, which this reader keeps alive.
        Readiness::Fd(self.0.raw_master())
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<usize, PtyError> {
        // With `Wait::Forever` the terminal always returns a count.
        Ok(self.0.read(buf, Wait::Forever)?.unwrap_or(0))
    }

    fn try_read(&mut self, buf: &mut [u8]) -> Result<Option<usize>, PtyError> {
        self.0.read(buf, Wait::Never)
    }
}

struct UnixWriter(Arc<Terminal>);

impl PtyWriter for UnixWriter {
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), PtyError> {
        self.0.write_all(bytes)
    }

    fn try_write(&mut self, bytes: &[u8]) -> Result<Option<usize>, PtyError> {
        if bytes.is_empty() {
            return Ok(Some(0));
        }
        self.0.try_write(bytes)
    }

    fn readiness(&self) -> Readiness {
        // The master: the same descriptor as the reader's, watched for writability.
        Readiness::Fd(self.0.raw_master())
    }
}

struct UnixResize {
    terminal: Arc<Terminal>,
    size: Mutex<PtySize>,
}

impl PtyResize for UnixResize {
    fn resize(&self, size: PtySize) -> Result<(), PtyError> {
        if self.terminal.is_closed() {
            return Err(PtyError::Closed);
        }
        let (width, height) = pixels(size);
        let winsize = rustix::termios::Winsize {
            ws_row: size.rows.get(),
            ws_col: size.cols.get(),
            ws_xpixel: width,
            ws_ypixel: height,
        };
        rustix::termios::tcsetwinsize(self.terminal.master_fd(), winsize)
            .map_err(|errno| PtyError::io("resize", errno.into()))?;
        *lock(&self.size) = size;
        Ok(())
    }

    fn size(&self) -> PtySize {
        *lock(&self.size)
    }
}

/// The child and whether this crate ended it.
struct Process {
    child: std::process::Child,
    killed: bool,
}

type SharedProcess = Arc<Mutex<Process>>;

struct UnixChild {
    process: SharedProcess,
    terminal: Arc<Terminal>,
    tty: Tty,
    pid: u32,
    has_ended: bool,
}

impl UnixChild {
    /// Ends the child and what is attached to its terminal, and releases the terminal.
    fn end(&mut self) -> Result<(), PtyError> {
        self.end_listed(|child| child.terminal.with_slave(|_| child.tty.attached_processes()))
    }

    /// The same, with `list` naming the processes on the terminal.
    fn end_listed(&mut self, list: impl FnOnce(&Self) -> Option<Vec<u32>>) -> Result<(), PtyError> {
        // Listed before the child dies (its exit detaches the terminal from the session), and
        // while the parent holds its slave descriptor, so no other session can reuse the terminal.
        // The child itself is ended whatever happens to the list.
        let attached = catch_unwind(AssertUnwindSafe(|| list(self))).ok().flatten();
        ended::expect(&self.process, self.terminal.with_slave(Arc::clone));
        let killed = kill(&self.process);
        processes::kill_all(&attached.unwrap_or_default());
        self.terminal.close();
        self.has_ended = true;
        ended::reap();
        killed
    }
}

impl Drop for UnixChild {
    fn drop(&mut self) {
        if !self.has_ended {
            let _best_effort = self.end(); // nobody is left to be told
        }
    }
}

impl PtyChild for UnixChild {
    fn pid(&self) -> Option<u32> {
        Some(self.pid)
    }

    #[cfg(target_os = "linux")]
    fn foreground_cwd(&self) -> Option<PathBuf> {
        processes::foreground_cwd(self.terminal.master_fd())
    }

    fn try_wait(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        let mut process = lock(&self.process);
        let status = process.child.try_wait().map_err(io_error("wait"))?;
        Ok(status.map(|status| match status.code() {
            Some(code) if !process.killed && status.signal().is_none() => {
                ExitStatus::Exited(code.cast_unsigned())
            }
            _ => ExitStatus::Killed,
        }))
    }

    fn exit_source(&self) -> ExitSource {
        ExitSource::Pid(self.pid)
    }

    fn kill(&mut self) -> Result<(), PtyError> {
        kill(&self.process)
    }

    fn killer(&self) -> Box<dyn PtyKiller> {
        Box::new(UnixKiller(Arc::clone(&self.process)))
    }

    fn close(mut self: Box<Self>) -> Result<(), PtyError> {
        self.end()
    }
}

struct UnixKiller(SharedProcess);

impl PtyKiller for UnixKiller {
    fn kill(&self) -> Result<(), PtyError> {
        kill(&self.0)
    }
}

/// `SIGKILL` to the child unless it already exited. The lock is held only for these two system
/// calls, so a reaped (and possibly reused) pid is never signalled.
fn kill(process: &Mutex<Process>) -> Result<(), PtyError> {
    let mut process = lock(process);
    if process.child.try_wait().map_err(io_error("wait"))?.is_some() {
        return Ok(());
    }
    process.child.kill().map_err(io_error("kill"))?;
    process.killed = true;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;
    use std::time::{Duration, Instant};

    use super::*;

    fn cat() -> SpawnSpec {
        let one = NonZeroU16::MIN;
        SpawnSpec {
            program: "/bin/cat".into(),
            args: Vec::new(),
            cwd: "/".into(),
            env: Vec::new(),
            size: PtySize { cols: one, rows: one, cell: (0, 0) },
        }
    }

    /// Needs a process without other children, as `cargo nextest` gives every test.
    #[test]
    fn a_spawn_that_fails_leaves_no_program() {
        use rustix::process::{WaitId, WaitIdOptions, waitid};
        terminal::FAILS.set(true);
        assert!(UnixBackend.spawn(&cat()).is_err());
        let any = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        assert_eq!(waitid(WaitId::All, any).unwrap_err(), rustix::io::Errno::CHILD);
    }

    /// The last sessions that are closed leave no zombies: nothing but the exit watcher, which the
    /// daemon sleeps on, says when they are dead. Neither has to have watched them.
    #[test]
    fn closed_children_are_reaped_when_they_die() {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut watch = crate::native_exit_watch().unwrap();
        let Readiness::Fd(fd) = watch.readiness() else { unreachable!() };
        let (mut poll, mut events) = (mio::Poll::new().unwrap(), mio::Events::with_capacity(1));
        let (mut source, token) = (mio::unix::SourceFd(&fd), mio::Token(0));
        poll.registry().register(&mut source, token, mio::Interest::READABLE).unwrap();
        for count in [1, 8] {
            let sessions: Vec<_> = (0..count).map(|_| UnixBackend.spawn(&cat()).unwrap()).collect();
            let pid = |session: &PtySession| i32::try_from(session.child.pid().unwrap()).unwrap();
            let mut left: Vec<i32> = sessions.iter().map(pid).collect();
            watch.watch(0, sessions[0].child.exit_source()).unwrap();
            watch.unwatch(0);
            for session in sessions {
                session.child.close().unwrap();
            }
            loop {
                // A dead child that is not reaped still answers.
                let is_there = |pid| rustix::process::test_kill_process(pid).is_ok();
                left.retain(|&pid| rustix::process::Pid::from_raw(pid).is_some_and(is_there));
                if left.is_empty() {
                    break;
                }
                let wait = deadline.saturating_duration_since(Instant::now());
                assert!(!wait.is_zero(), "never reaped: {left:?}");
                poll.poll(&mut events, Some(wait)).unwrap();
                let mut keys = Vec::new();
                watch.take_exited(&mut keys).unwrap();
                assert!(keys.is_empty(), "nobody watches them");
            }
        }
    }

    /// A terminal whose program is still dying keeps its number: on macOS its end would hang up the
    /// next terminal with that number (see [`ended`]).
    #[test]
    fn a_closed_terminal_is_kept_until_its_program_is_reaped() {
        use rustix::process::{Pid, WaitId, WaitIdOptions, waitid};
        let spec = SpawnSpec { program: "/usr/bin/yes".into(), ..cat() };
        let (master, slave, tty) = open_terminal(spec.size).unwrap();
        let terminal = Arc::new(Terminal::new(master, slave).unwrap());
        let child = terminal
            .with_slave(|slave| {
                spawn_child(&spec, std::path::Path::new("/usr/bin/yes"), &[], slave)
            })
            .unwrap()
            .unwrap();
        let slave = terminal.with_slave(Arc::downgrade).unwrap();
        // Unread output holds the end of the program back on macOS until the terminal is dropped.
        assert!(terminal.read(&mut [0; 1], Wait::Forever).unwrap() > Some(0));
        let pid = child.id();
        let process = Arc::new(Mutex::new(Process { child, killed: false }));
        Box::new(UnixChild { process, terminal, tty, pid, has_ended: false }).close().unwrap();
        let is_kept = slave.strong_count() > 0;
        let leader = WaitId::Pid(Pid::from_raw(i32::try_from(pid).unwrap()).unwrap());
        let dead = waitid(leader, WaitIdOptions::EXITED | WaitIdOptions::NOWAIT);
        assert!(is_kept || dead.is_err(), "released before the program was reaped");
        ended::reap();
        assert_eq!(slave.strong_count(), 0, "kept after the program was reaped");
    }

    /// The program ends even if the processes on its terminal cannot be listed.
    #[test]
    fn a_child_is_ended_whatever_happens_to_the_list() {
        let spec = cat();
        let (master, slave, tty) = open_terminal(spec.size).unwrap();
        let child = spawn_child(&spec, std::path::Path::new("/bin/cat"), &[], &slave).unwrap();
        let terminal = Arc::new(Terminal::new(master, slave).unwrap());
        let pid = child.id();
        let process = Arc::new(Mutex::new(Process { child, killed: false }));
        let shared = Arc::clone(&process);
        UnixChild { process, terminal, tty, pid, has_ended: false }
            .end_listed(|_| unreachable!("the panic the test injected"))
            .unwrap();
        assert!(lock(&shared).killed);
    }

    /// Programs that show images read the size of the terminal in pixels (`TIOCGWINSZ`).
    #[test]
    fn the_size_of_a_terminal_carries_its_pixels() {
        let size = |cell| PtySize {
            cols: NonZeroU16::new(80).unwrap(),
            rows: NonZeroU16::new(24).unwrap(),
            cell,
        };
        let (master, _slave, _tty) = open_terminal(size((10, 20))).unwrap();
        let winsize = rustix::termios::tcgetwinsize(&master).unwrap();
        assert_eq!((winsize.ws_xpixel, winsize.ws_ypixel), (800, 480));
        assert_eq!(pixels(size((0, 0))), (0, 0), "not known");
        assert_eq!(pixels(size((u16::MAX, 1))).0, u16::MAX);
    }
}
