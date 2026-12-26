//! Opening what the user Ctrl/Cmd+clicks (`FR-TERM-016`): a URL with the platform's opener and a
//! file path with the editor command template, both started as argv arrays, never through a
//! shell (`docs/10` §3 item 7). Starting a process may block, so the UI does it on its IPC thread
//! (`docs/05` §5); the processes are reaped there too ([`Launcher::reap`]).

use std::ffi::OsStr;
use std::io;
use std::process::{Child, Command, Stdio};

/// Processes started and not yet reaped. Reason: an opener exits at once and an editor runs
/// while the user edits; more than this many at once means clicks are repeating, and the next
/// one is refused instead of piling up processes.
pub const MAX_LAUNCHED: usize = 16;

/// The platform's opener and its arguments before the URL.
#[cfg(target_os = "macos")]
const OPENER: (&str, &[&str]) = ("open", &[]);
/// The platform's opener and its arguments before the URL.
#[cfg(windows)]
const OPENER: (&str, &[&str]) = ("rundll32", &["url.dll,FileProtocolHandler"]);
/// The platform's opener and its arguments before the URL.
#[cfg(not(any(target_os = "macos", windows)))]
const OPENER: (&str, &[&str]) = ("xdg-open", &[]);

/// Starts processes and reaps them.
#[derive(Debug, Default)]
pub struct Launcher {
    children: Vec<Child>,
}

impl Launcher {
    /// Opens `url` with the platform's opener (`open`, `xdg-open`, or `url.dll` on Windows).
    ///
    /// # Errors
    /// The opener could not start, or [`MAX_LAUNCHED`] processes still run.
    pub fn open_url(&mut self, url: &str) -> io::Result<()> {
        let (program, args) = OPENER;
        let mut command = Command::new(program);
        command.args(args).arg(url);
        self.start(command)
    }

    /// Opens the file or folder `path` with the platform's opener.
    ///
    /// # Errors
    /// As [`Self::open_url`].
    pub fn open_path(&mut self, path: &std::path::Path) -> io::Result<()> {
        let (program, args) = OPENER;
        let mut command = Command::new(program);
        command.args(args).arg(path);
        self.start(command)
    }

    /// Runs `program` with `args` (the editor command template, filled).
    ///
    /// # Errors
    /// The program could not start, or [`MAX_LAUNCHED`] processes still run.
    pub fn run(&mut self, program: &OsStr, args: &[&OsStr]) -> io::Result<()> {
        let mut command = Command::new(program);
        command.args(args);
        self.start(command)
    }

    fn start(&mut self, mut command: Command) -> io::Result<()> {
        self.reap();
        if self.children.len() >= MAX_LAUNCHED {
            return Err(io::Error::other("too many opened programs still run"));
        }
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        self.children.push(command.spawn()?);
        Ok(())
    }

    /// Reaps the processes that ended.
    pub fn reap(&mut self) {
        self.children.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }

    /// Processes still running.
    pub fn running(&self) -> usize {
        self.children.len()
    }
}

/// Goes on as `command` (an update hands over to the program that applies it, and that one to the
/// new version). Unix: the process becomes it, with the same id. Windows: it is started and this
/// process exits. Returns only the error of starting it.
pub fn become_program(mut command: Command) -> io::Error {
    #[cfg(unix)]
    {
        let error = std::os::unix::process::CommandExt::exec(&mut command);
        ignore_broken_pipes();
        error
    }
    #[cfg(windows)]
    {
        match command.spawn() {
            Ok(_) => std::process::exit(0),
            Err(error) => error,
        }
    }
}

/// Has a write to a closed pipe or socket fail again instead of ending the process: `exec` sets
/// the signal for the new program, and leaves it so when that program does not start.
#[cfg(unix)]
#[allow(unsafe_code, reason = "docs/05 §4: one libc call with SAFETY")]
fn ignore_broken_pipes() {
    // SAFETY: `SIG_IGN` is a valid disposition of `SIGPIPE`, and no handler is installed.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_IGN) };
}

/// This machine's host name, for `file://` URLs (`docs/10` §3 item 6: opened only when their
/// host is this machine).
pub fn host_name() -> Option<String> {
    #[cfg(unix)]
    {
        let name = rustix::system::uname();
        name.nodename().to_str().ok().map(str::to_owned)
    }
    #[cfg(windows)]
    {
        std::env::var("COMPUTERNAME").ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Time the program of the cap test runs unless it is killed: past any test.
    const LONG: std::time::Duration = std::time::Duration::from_mins(5);

    #[test]
    #[ignore = "the long-running program of the cap test, started by it"]
    fn a_program_that_keeps_running() {
        std::thread::sleep(LONG);
    }

    #[test]
    fn a_program_past_the_cap_is_refused_until_one_ends() {
        let mut launcher = Launcher::default();
        let exe = std::env::current_exe().unwrap();
        let name = "launch::tests::a_program_that_keeps_running";
        let args = ["--exact", name, "--ignored"].map(OsStr::new);
        let started: Vec<_> =
            (0..MAX_LAUNCHED).map(|_| launcher.run(exe.as_os_str(), &args).is_ok()).collect();
        let (running, refused) = (launcher.running(), launcher.run(exe.as_os_str(), &args));
        let first = launcher.children.first_mut().map(|child| (child.kill(), child.wait()));
        let again = launcher.run(exe.as_os_str(), &args);
        // Every program ends before anything is asserted, so a failure leaves none running.
        for child in &mut launcher.children {
            let _killed = child.kill();
            let _reaped = child.wait();
        }
        assert!(started.iter().all(|ok| *ok) && running == MAX_LAUNCHED);
        assert!(refused.is_err(), "one more than the cap");
        assert!(first.is_some_and(|(killed, reaped)| killed.is_ok() && reaped.is_ok()));
        assert!(again.is_ok(), "there is room once one ended");
    }

    #[test]
    fn programs_run_as_argv_and_are_reaped() {
        let mut launcher = Launcher::default();
        let exe = std::env::current_exe().unwrap();
        // The test binary listing no test exits at once: a program that ends.
        let args = [OsStr::new("--list"), OsStr::new("--exact"), OsStr::new("no such test")];
        launcher.run(exe.as_os_str(), &args).unwrap();
        while launcher.running() > 0 {
            std::thread::yield_now();
            launcher.reap();
        }
        assert!(launcher.run(OsStr::new("ferrum-no-such-program"), &[]).is_err());
        let error = become_program(Command::new("ferrum-no-such-program"));
        assert_eq!(error.kind(), io::ErrorKind::NotFound, "this process goes on");
        assert!(host_name().is_some_and(|name| !name.is_empty()));
    }

    #[cfg(unix)]
    #[test]
    fn a_closed_socket_is_an_error_after_a_program_that_did_not_start() {
        use std::io::Write as _;
        become_program(Command::new("ferrum-no-such-program"));
        let (mut ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
        drop(theirs);
        assert_eq!(ours.write(b"x").unwrap_err().kind(), io::ErrorKind::BrokenPipe);
    }
}
