//! Starting the daemon on demand (`FR-SESS-003`, `docs/11`): the UI spawns `ferrumd` as a
//! detached child, so it outlives the UI (`FR-SESS-001`) and no terminal signal of the UI's
//! session reaches it. Unix: a new session (`setsid`, `docs/11` §2). Windows: a detached process
//! in its own process group, without a console. And stopping it when the user restarts a daemon
//! that refused the UI's protocol version (`docs/02` §4: "the UI offers to restart the daemon").

use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// Starts `program` (the `ferrumd` executable, or the `AppImage` that holds it, with the `args`
/// that make it run `ferrumd`) detached, with null standard streams; the daemon logs to its
/// own file (`docs/05` §8). The returned child should be reaped (`try_wait`) when the UI notices
/// the daemon is gone.
///
/// # Errors
/// The OS error of starting the process.
pub fn spawn_daemon(program: &Path, args: &[&str]) -> io::Result<Child> {
    let mut command = Command::new(program);
    let _same = command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    detach(&mut command);
    command.spawn()
}

#[cfg(unix)]
#[allow(unsafe_code, reason = "docs/05 §4: pre_exec has no safe form; SAFETY below")]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt as _;
    // SAFETY: the closure runs in the forked child before `exec` and only calls `setsid`, which
    // is async-signal-safe and touches no memory of the parent.
    let _same = unsafe {
        command.pre_exec(|| rustix::process::setsid().map(|_| ()).map_err(io::Error::from))
    };
}

#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;
    use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, DETACHED_PROCESS};
    let _same = command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

/// Asks the daemon process `pid` (the server of the UI's connection, checked to run as the
/// current user) to stop: `SIGTERM` on Unix, `TerminateProcess` on Windows.
///
/// # Errors
/// The OS error (no such process, not permitted).
pub fn terminate_daemon(pid: u32) -> io::Result<()> {
    terminate(pid)
}

/// Whether a process `pid` runs, of any user; true when the system does not say.
pub fn is_running(pid: u32) -> bool {
    has_process(pid)
}

#[cfg(unix)]
fn has_process(pid: u32) -> bool {
    use rustix::process::{Pid, test_kill_process};
    // Zero and what `pid_t` cannot hold are no process.
    let Some(pid) = i32::try_from(pid).ok().and_then(Pid::from_raw) else { return false };
    test_kill_process(pid) != Err(rustix::io::Errno::SRCH)
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "docs/05 §4: OpenProcess/GetExitCodeProcess; SAFETY below")]
fn has_process(pid: u32) -> bool {
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use windows_sys::Win32::Foundation::{ERROR_INVALID_PARAMETER, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: plain call; a null result is checked below.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        // The error for an id no process has; any other one means that there is a process.
        let none = i32::try_from(ERROR_INVALID_PARAMETER).ok();
        return io::Error::last_os_error().raw_os_error() != none;
    }
    // SAFETY: a new process handle owned by nobody else, closed on drop.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut code = 0;
    // SAFETY: `process` is an open handle with query access and `code` is writable for the call.
    let is_known = unsafe { GetExitCodeProcess(process.as_raw_handle(), &raw mut code) } != 0;
    // An ended process stays while somebody holds a handle to it.
    !is_known || i32::try_from(code) == Ok(STILL_ACTIVE)
}

#[cfg(unix)]
fn terminate(pid: u32) -> io::Result<()> {
    let pid = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).map_err(io::Error::from)
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "docs/05 §4: OpenProcess/TerminateProcess; SAFETY below")]
fn terminate(pid: u32) -> io::Result<()> {
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    /// The exit code the stopped daemon reports.
    const STOPPED: u32 = 1;
    // SAFETY: plain call; a null result is checked below.
    let raw = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new process handle owned by nobody else, closed on drop.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: `process` is an open handle with `PROCESS_TERMINATE` access for the call.
    if unsafe { TerminateProcess(process.as_raw_handle(), STOPPED) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_program_is_an_error() {
        assert!(spawn_daemon(Path::new("/nonexistent/ferrumd-for-a-test"), &[]).is_err());
    }

    #[test]
    fn a_process_runs_until_it_ended() {
        assert!(is_running(std::process::id()));
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert!(!is_running(pid));
        assert!(!is_running(u32::MAX), "no system gives this id");
    }
}
