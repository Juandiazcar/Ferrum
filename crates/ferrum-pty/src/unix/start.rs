//! Starting the program of a session on a new terminal.
//!
//! Between `fork` and `exec` the child enters its directory and takes the terminal; what fails
//! there reaches this process as a bare error number, as a failed `exec` does. The steps before
//! `exec` therefore report theirs moved by [`DIRECTORY`] or [`TERMINAL`]: "not found" from the
//! terminal, which macOS answers while terminals of any program are being closed, is no missing
//! program. The program has not started then, so it is started again on another terminal.

use std::ffi::{CString, OsStr, OsString};
use std::os::fd::OwnedFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use rustix::io::Errno;

use super::{io_error, sys};
use crate::{PtyError, SpawnSpec};

/// Terminals tried before the session is reported as not started.
const TERMINALS: usize = 3;
/// Added to the error numbers of the step that enters the directory.
const DIRECTORY: i32 = 1 << 20;
/// Added to the error numbers of the steps that take the terminal.
const TERMINAL: i32 = 1 << 21;
/// Above every error number of a system, also the negative ones macOS lets out.
const ERRNO_LIMIT: u32 = 1 << 15;

/// Why a session did not start. In both cases its program never ran.
#[derive(Debug)]
pub(super) enum Fault {
    /// The terminal failed; another one may work.
    Terminal(PtyError),
    /// Something another terminal does not change.
    Other(PtyError),
}

/// Runs `start`, which opens a terminal of its own, again while the terminal is what fails.
pub(super) fn on_new_terminal<T>(
    mut start: impl FnMut() -> Result<T, Fault>,
) -> Result<T, PtyError> {
    let mut started = start();
    for _ in 1..TERMINALS {
        if !matches!(started, Err(Fault::Terminal(_))) {
            break;
        }
        started = start();
    }
    started.map_err(|(Fault::Terminal(error) | Fault::Other(error))| error)
}

/// Starts `program` on the terminal of `slave`. After an error nothing of it is left: `Command`
/// has waited for the child that failed.
pub(super) fn spawn_child(
    spec: &SpawnSpec,
    program: &Path,
    env: &[(OsString, OsString)],
    slave: &OwnedFd,
) -> Result<Child, Fault> {
    let stdio = || slave.try_clone().map(Stdio::from).map_err(io_error("spawn"));
    let stdio = || stdio().map_err(Fault::Other);
    let cwd = CString::new(spec.cwd.as_os_str().as_bytes());
    let cwd = cwd.map_err(|_| Fault::Other(PtyError::InvalidCwd))?;
    let mut command = Command::new(program);
    command
        .arg0(&spec.program)
        .args(&spec.args)
        .env_clear()
        .envs(env.iter().map(|(name, value)| (OsStr::new(name), OsStr::new(value))))
        .stdin(stdio()?)
        .stdout(stdio()?)
        .stderr(stdio()?);
    sys::before_exec(&mut command, cwd);
    command.spawn().map_err(fault)
}

/// The error of the step that enters the directory, as the child reports it.
pub(super) fn directory_failed(errno: Errno) -> std::io::Error {
    std::io::Error::from_raw_os_error(errno.raw_os_error().wrapping_add(DIRECTORY))
}

/// The error of a step that takes the terminal, as the child reports it.
pub(super) fn terminal_failed(errno: Errno) -> std::io::Error {
    std::io::Error::from_raw_os_error(errno.raw_os_error().wrapping_add(TERMINAL))
}

/// What failed, from the error `Command` gives.
fn fault(error: std::io::Error) -> Fault {
    let of_step = |step: i32| {
        let errno = error.raw_os_error()?.checked_sub(step)?;
        (errno.unsigned_abs() < ERRNO_LIMIT).then(|| std::io::Error::from_raw_os_error(errno))
    };
    if let Some(error) = of_step(TERMINAL) {
        return Fault::Terminal(PtyError::io("take the pseudo terminal", error));
    }
    Fault::Other(of_step(DIRECTORY).map_or_else(|| program_error(error), directory_error))
}

/// The directory was there when the spawn was checked, and is not any more.
fn directory_error(error: std::io::Error) -> PtyError {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    match error.kind() {
        NotFound | NotADirectory => PtyError::InvalidCwd,
        _ => PtyError::io("enter the working directory", error),
    }
}

/// Why `exec` failed. "Operation not permitted" is the system's refusal of a program that is
/// there, unlike the other error of the same kind, a file that is not executable.
fn program_error(error: std::io::Error) -> PtyError {
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    let is_refused = error.raw_os_error() == Some(Errno::PERM.raw_os_error());
    match error.kind() {
        NotFound | PermissionDenied if !is_refused => PtyError::ProgramNotFound,
        _ => PtyError::io("spawn", error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::cat;
    use super::super::{UnixBackend, open, open_terminal, terminal};
    use super::*;
    use crate::PtyBackend;

    #[test]
    fn a_program_the_system_refuses_is_not_told_as_missing() {
        for missing in [Errno::NOENT, Errno::ACCESS] {
            assert!(matches!(fault(missing.into()), Fault::Other(PtyError::ProgramNotFound)));
        }
        let refused = fault(Errno::PERM.into());
        assert!(matches!(refused, Fault::Other(PtyError::Io { op: "spawn", .. })));
    }

    /// Whatever its number, also -6, which macOS lets out while terminals are being closed.
    #[test]
    fn no_error_of_a_step_before_the_program_is_told_as_one_of_the_program() {
        // On Linux `rustix` refuses numbers the kernel cannot return.
        let first = if cfg!(target_os = "linux") { 1 } else { -200 };
        for number in first..=200 {
            let errno = Errno::from_raw_os_error(number);
            let Fault::Terminal(PtyError::Io { op, source }) = fault(terminal_failed(errno)) else {
                panic!("{number} of the terminal is not told as such");
            };
            assert_eq!((op, source.raw_os_error()), ("take the pseudo terminal", Some(number)));
            match fault(directory_failed(errno)) {
                Fault::Other(PtyError::InvalidCwd) => {
                    assert!([Errno::NOENT, Errno::NOTDIR].contains(&errno));
                }
                Fault::Other(PtyError::Io { op, source }) => {
                    let told = (op, source.raw_os_error());
                    assert_eq!(told, ("enter the working directory", Some(number)));
                }
                other => panic!("{number} of the directory became {other:?}"),
            }
            let program = fault(std::io::Error::from_raw_os_error(number));
            assert!(matches!(program, Fault::Other(_)), "{number} of the program");
        }
    }

    /// No process of this one is left, dead or alive.
    fn no_child_is_left() -> bool {
        use rustix::process::{WaitId, WaitIdOptions, waitid};
        let any = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        waitid(WaitId::All, any).is_err_and(|errno| errno == Errno::CHILD)
    }

    /// Needs a process without other children, as `cargo nextest` gives every test.
    #[test]
    fn a_spawn_that_fails_leaves_no_program() {
        terminal::FAILS.set(true);
        assert!(UnixBackend.spawn(&cat()).is_err());
        assert!(no_child_is_left());
    }

    /// The child cannot take a terminal that is dead: its program starts on the next one, once.
    #[test]
    fn a_program_starts_once_after_terminals_that_were_dead() {
        let args = vec!["-c".into(), "echo started; read line".into()];
        let spec = SpawnSpec { program: "/bin/sh".into(), args, ..cat() };
        open::DEAD.set(2);
        let mut session = UnixBackend.spawn(&spec).unwrap();
        assert_eq!(open::DEAD.get(), 0, "every dead terminal was tried");
        let (mut output, mut buf) = (Vec::new(), [0; 64]);
        while !output.ends_with(b"\n") {
            let read = session.reader.read(&mut buf).unwrap();
            assert!(read > 0, "the output ended");
            output.extend_from_slice(&buf[..read]);
        }
        assert_eq!(output, b"started\r\n");
        session.child.close().unwrap();
    }

    /// Also needs a process without other children.
    #[test]
    fn terminals_that_are_all_dead_are_told_as_such() {
        let descriptors = || std::fs::read_dir("/dev/fd").unwrap().count();
        let before = descriptors();
        open::DEAD.set(4);
        let error = UnixBackend.spawn(&cat()).err().unwrap();
        assert!(matches!(error, PtyError::Io { op: "take the pseudo terminal", .. }), "{error:?}");
        assert_eq!(open::DEAD.get(), 1, "three terminals are tried");
        assert!(no_child_is_left());
        assert_eq!(descriptors(), before);
    }

    /// An error of the program is not one of the terminal: no other terminal is tried.
    #[test]
    fn a_program_that_cannot_run_is_tried_once() {
        let dir = std::env::temp_dir().join(format!("ferrum-pty-start-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("no-interpreter");
        std::fs::write(&script, "#!/ferrum-no-such-interpreter\n").unwrap();
        rustix::fs::chmod(&script, rustix::fs::Mode::RWXU).unwrap();
        let mut tries = 0;
        let error = on_new_terminal(|| {
            tries += 1;
            let (_master, slave, _tty) = open_terminal(cat().size)?;
            spawn_child(&cat(), &script, &[], &slave)
        });
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(error, Err(PtyError::ProgramNotFound)), "{error:?}");
        assert_eq!(tries, 1);
    }

    /// A directory that went away after the check is told as such, not as a missing program.
    #[test]
    fn a_directory_that_is_gone_is_not_a_missing_program() {
        let gone = std::env::temp_dir().join("ferrum-pty-no-such-directory");
        let spec = SpawnSpec { cwd: gone, ..cat() };
        let error = on_new_terminal(|| {
            let (_master, slave, _tty) = open_terminal(spec.size)?;
            spawn_child(&spec, Path::new("/bin/cat"), &[], &slave)
        });
        assert!(matches!(error, Err(PtyError::InvalidCwd)), "{error:?}");
    }

    /// No program but the session's own may hold its terminal open.
    #[test]
    fn a_terminal_is_close_on_exec() {
        let (master, slave, _tty) = on_new_terminal(|| open_terminal(cat().size)).unwrap();
        for fd in [&master, &slave] {
            let flags = rustix::io::fcntl_getfd(fd).unwrap();
            assert!(flags.contains(rustix::io::FdFlags::CLOEXEC));
        }
    }
}
