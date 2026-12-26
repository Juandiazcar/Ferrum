//! `cargo xtask startup` (`NFR-PERF-05`, `AC-PERF-05`): from the launch of the real `ferrum` to its
//! first frame, on a computer that has a project with one session, as after the first day of use.
//!
//! `docs/01` says what cold and warm are: *warm*, `ferrumd` runs with the session; *cold*, it does
//! not, and the window starts it, which restores the session. The programs may be in the system's
//! file cache in both.
//!
//! The clock starts right before the process is created and stops when a frame was handed to the
//! system (without scan-out, as in `docs/03` §4). Two frames are timed: the first one, and the
//! first one with the text of the session, which needs the daemon.
//!
//! `xtask` runs this against release programs and holds the verdict: it reads the times from
//! `FERRUM_STARTUP_REPORT`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "test code; the measurement is printed for xtask"
)]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::fmt::Write as _;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ferrum_config::KeepSessions;
use harness::{DEADLINE, Home};
use ui_process::{start_ui, times_in_view, ui_executable, wait_ui_exit, write_script};

/// The session child; ignored when run directly.
#[test]
#[ignore = "the session child of the startup test, started by ferrumd"]
fn helper_child() {
    helper::run_if_child();
}

/// Launches of each kind.
const LAUNCHES: usize = 10;
/// Where the times go: a line for each kind of start and frame, with one number per launch.
const REPORT_VAR: &str = "FERRUM_STARTUP_REPORT";

/// Whether `ferrumd` runs when the window is launched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Start {
    Cold,
    Warm,
}

/// Ends the daemon that a window started, also when the test fails.
struct Daemon<'a>(&'a Home);

impl Daemon<'_> {
    /// Kills it and waits until nothing listens.
    fn end(&self) {
        let start = Instant::now();
        while let Some(pid) = daemon_pid(&self.0.run_dir()) {
            assert!(start.elapsed() < DEADLINE, "the daemon could not be ended");
            let pid = pid.to_string();
            let (program, args) = if cfg!(windows) {
                ("taskkill", ["/F", "/PID", pid.as_str()])
            } else {
                ("kill", ["-s", "KILL", pid.as_str()])
            };
            let _gone_already = Command::new(program).args(args).output().unwrap();
        }
    }
}

impl Drop for Daemon<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return self.end();
        }
        let _best_effort = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.end()));
    }
}

/// The process that serves `run`, if one does.
#[cfg(unix)]
fn daemon_pid(run: &Path) -> Option<u32> {
    use std::os::fd::AsFd as _;
    let ferrum_platform::ipc::Endpoint::Socket(path) = ferrum_platform::ipc::endpoint(run).ok()?
    else {
        return None;
    };
    let stream = std::os::unix::net::UnixStream::connect(path).ok()?;
    ferrum_platform::ipc::server_pid(stream.as_fd()).ok()
}

/// The process that serves `run`, if one does.
#[cfg(windows)]
fn daemon_pid(run: &Path) -> Option<u32> {
    use std::os::windows::io::AsHandle as _;
    let ferrum_platform::ipc::Endpoint::Pipe(name) = ferrum_platform::ipc::endpoint(run).ok()?
    else {
        return None;
    };
    let path = format!(r"\\.\pipe\{name}");
    let pipe = std::fs::File::options().read(true).write(true).open(path).ok()?;
    ferrum_platform::ipc::server_pid(pipe.as_handle()).ok()
}

/// Launches a window that quits once it showed the session; the times to the first frame and to the
/// one with the session.
fn launch(home: &Home, first_step: &str) -> (Duration, Duration) {
    let times = home.dir("frames.txt");
    let shown = format!("shown {} READY", times.display());
    let script = write_script(home, &[first_step.to_owned(), shown, "quit".to_owned()]);
    let launched = SystemTime::now();
    let mut ui = start_ui(&ui_executable(), home, &home.run_dir(), &script);
    wait_ui_exit(&mut ui, home, DEADLINE);
    let text = std::fs::read_to_string(&times).unwrap();
    std::fs::remove_file(&times).unwrap();
    let mut frames = times_in_view(&text).into_iter().map(|micros| {
        let at = UNIX_EPOCH + Duration::from_micros(micros);
        at.duration_since(launched).expect("the clock was set back: run it again")
    });
    (frames.next().unwrap(), frames.next().unwrap())
}

/// The report's two lines of `LAUNCHES` starts; prints each.
fn series(daemon: &Daemon<'_>, (start, name): (Start, &str)) -> String {
    let (mut firsts, mut sessions) = (format!("{name}_first_us"), format!("{name}_session_us"));
    for _ in 0..LAUNCHES {
        if start == Start::Cold {
            daemon.end();
        }
        let (first, session) = launch(daemon.0, "");
        println!("STARTUP {start:?}: first frame {first:?}, with the session {session:?}");
        write!(firsts, " {}", first.as_micros()).unwrap();
        write!(sessions, " {}", session.as_micros()).unwrap();
    }
    format!("{firsts}\n{sessions}\n")
}

#[test]
#[ignore = "the NFR-PERF-05 measurement run by cargo xtask startup"]
fn launch_to_first_frame() {
    let home = Home::new("start");
    home.write_settings(|settings| settings.window.keep_sessions_on_close = KeepSessions::Always);
    let daemon = Daemon(&home);
    // Makes the project and the session. A system that checks a new program does it here, once.
    let _not_measured = launch(&home, "quick-terminal");
    // The daemon of the last cold start serves the warm ones.
    let report = [(Start::Cold, "cold"), (Start::Warm, "warm")].map(|kind| series(&daemon, kind));
    if let Some(path) = std::env::var_os(REPORT_VAR) {
        std::fs::write(path, report.concat()).unwrap();
    }
}
