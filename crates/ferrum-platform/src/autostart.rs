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
    // A window that could not remove the setting of its own heap still has it (ADR 0031). Only
    // then: a changed environment is built anew, without the duplicates that shells would get.
    #[cfg(target_os = "macos")]
    if std::env::var_os(crate::memory::SYSTEM_HEAP_SETTING).is_some() {
        let _same = command.env_remove(crate::memory::SYSTEM_HEAP_SETTING);
    }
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
    keep_own_streams();
}

/// A new process gets every inheritable handle here, also with other standard streams, and those
/// this process was started with are inheritable: a daemon would hold the pipe of whoever started
/// the window, who would wait for its end as long as the daemon lives.
#[cfg(windows)]
#[allow(unsafe_code, reason = "docs/05 §4: SetHandleInformation; SAFETY below")]
fn keep_own_streams() {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    let own =
        [io::stdin().as_raw_handle(), io::stdout().as_raw_handle(), io::stderr().as_raw_handle()];
    for stream in own.into_iter().filter(|stream| !stream.is_null()) {
        // SAFETY: a standard handle of this process, open for its life; only its flag changes. A
        // failure leaves the daemon with one handle more, which it never uses.
        let _set = unsafe { SetHandleInformation(stream, HANDLE_FLAG_INHERIT, 0) };
    }
}

/// Asks the daemon process `pid` (the server of the UI's connection, checked to run as the
/// current user) to stop: `SIGTERM` on Unix, `TerminateProcess` on Windows.
///
/// # Errors
/// The OS error (no such process, not permitted).
pub fn terminate_daemon(pid: u32) -> io::Result<()> {
    terminate(pid)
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

    /// What the test below starts, with a pipe as its output: a window and its daemon.
    #[cfg(windows)]
    #[test]
    #[ignore = "a window that leaves a daemon behind, started by the test below"]
    fn a_window_that_leaves_a_daemon() {
        let daemon = spawn_daemon(Path::new("ping"), &["-n", "60", "127.0.0.1"]);
        let pid = daemon.map(|daemon| daemon.id()).unwrap();
        std::fs::write(std::env::var_os("FERRUM_TEST_OUT").unwrap(), pid.to_string()).unwrap();
    }

    /// Else the reader of the window's output waits until the daemon ends.
    #[cfg(windows)]
    #[test]
    fn a_daemon_does_not_hold_the_output_of_its_window() {
        let out = std::env::temp_dir().join(format!("ferrum-streams-{}", std::process::id()));
        let name = "autostart::tests::a_window_that_leaves_a_daemon";
        let mut window = Command::new(std::env::current_exe().unwrap());
        window.args(["--exact", name, "--ignored"]).env("FERRUM_TEST_OUT", &out);
        assert!(window.output().unwrap().status.success());
        let daemon = std::fs::read_to_string(&out).unwrap();
        std::fs::remove_file(out).unwrap();
        let end = Command::new("taskkill").args(["/F", "/PID", &daemon]).output().unwrap();
        assert!(end.status.success(), "the output ended with the daemon only");
    }

    /// What the test below starts, with the setting in its environment.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "a window with the setting of its heap, started by the test below"]
    fn a_window_that_kept_the_setting() {
        let mut daemon =
            spawn_daemon(Path::new("/bin/sh"), &["-c", "env > \"$FERRUM_TEST_OUT\""]).unwrap();
        assert!(daemon.wait().unwrap().success());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_daemon_does_not_inherit_the_setting_of_the_windows_heap() {
        let out = std::env::temp_dir().join(format!("ferrum-autostart-{}", std::process::id()));
        let name = "autostart::tests::a_window_that_kept_the_setting";
        let mut window = Command::new(std::env::current_exe().unwrap());
        window.args(["--exact", name, "--ignored"]).env("FERRUM_TEST_OUT", &out);
        let setting = crate::memory::SYSTEM_HEAP_SETTING;
        assert!(window.env(setting, "1").output().unwrap().status.success());
        let told = std::fs::read_to_string(&out).unwrap();
        std::fs::remove_file(out).unwrap();
        assert!(told.contains("FERRUM_TEST_OUT=") && !told.contains(setting), "{told}");
    }
}
