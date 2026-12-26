//! A real shell in a PTY, started with its integration.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;
#[cfg(windows)]
use std::time::Instant;

use ferrum_pty::{EnvOp, PtyError, PtyReader, PtySession, Readiness, SpawnSpec, shell_integration};
#[cfg(unix)]
use ferrum_scrollback::{LineFlags, Scrollback, ScrollbackConfig};
use ferrum_testkit::pty_contract::{Capture, NATIVE_STARTUP, contains, size};
#[cfg(unix)]
use ferrum_vt::{NullSink, Size, Terminal};

/// Cold shell start on a CI runner (Windows `PowerShell` took 2.3 s in spike S4).
const START: Duration = Duration::from_secs(30);

/// How long a line may have no echo before the test looks where its keys are (R-18).
#[cfg(windows)]
const ECHO: Duration = Duration::from_secs(10);
/// How long the look at the console may take: it starts a `pwsh`, and the shell it looks at is stuck.
#[cfg(windows)]
const LOOK: Duration = Duration::from_secs(30);

/// Whether `name` is on `PATH`; when it is not, says that its test is skipped.
///
/// # Panics
/// When `FERRUM_TEST_SHELLS` (space-separated names) says it must be there.
pub(crate) fn is_installed(name: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if std::env::split_paths(&path).any(|dir| dir.join(&file).is_file()) {
        return true;
    }
    let required = std::env::var("FERRUM_TEST_SHELLS").unwrap_or_default();
    assert!(!required.split_whitespace().any(|shell| shell == name), "{name} is not installed");
    eprintln!("skipped: {name} is not installed");
    false
}

/// The path in the environment variable `name`, for what a system does not install; when it is
/// not set, says that its test is skipped.
#[cfg(unix)]
pub(crate) fn given(name: &str) -> Option<String> {
    let path = std::env::var(name).ok().filter(|path| !path.is_empty());
    if path.is_none() {
        eprintln!("skipped: {name} is not set");
    }
    path
}

pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shell-integration").join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(dir.join("home").join("sub é")).unwrap();
    dir
}

/// Spawns `program` with integration from `dir/bootstrap` and `HOME` (and `USERPROFILE`) at
/// `dir/home`, after writing `rc.1` as the user's startup file `rc.0`.
pub(crate) fn start(program: &str, dir: &Path, rc: (&str, &str)) -> Live {
    start_with(program, dir, rc, None)
}

/// [`start`] with one more environment variable.
pub(crate) fn start_with(
    program: &str,
    dir: &Path,
    rc: (&str, &str),
    extra: Option<(&str, &str)>,
) -> Live {
    let mut spec = spec_of(program, dir, rc);
    if let Some((name, value)) = extra {
        spec.env.push((name.into(), EnvOp::Set(value.into())));
    }
    let bootstrap = dir.join("bootstrap");
    shell_integration::write_bootstrap_files(&bootstrap).unwrap();
    assert!(shell_integration::inject(&mut spec, &bootstrap).is_some());
    spawn(&spec, dir, rc)
}

/// [`start`] without the integration, to compare with.
#[cfg(unix)]
pub(crate) fn start_plain(program: &str, dir: &Path, rc: (&str, &str)) -> Live {
    spawn(&spec_of(program, dir, rc), dir, rc)
}

/// `program` in `dir/home`, after writing `rc.1` as the startup file `rc.0` there.
fn spec_of(program: &str, dir: &Path, rc: (&str, &str)) -> SpawnSpec {
    let home = dir.join("home");
    let rc_file = home.join(rc.0);
    std::fs::create_dir_all(rc_file.parent().unwrap()).unwrap();
    std::fs::write(&rc_file, rc.1).unwrap();
    let set = |name: &str, value: &Path| (OsString::from(name), EnvOp::Set(value.into()));
    SpawnSpec {
        program: program.into(),
        args: Vec::new(),
        cwd: home.clone(),
        env: vec![
            set("HOME", &home),
            set("USERPROFILE", &home),
            set("XDG_CONFIG_HOME", &home.join(".config")),
            set("XDG_DATA_HOME", &home.join(".local/share")),
            ("ZDOTDIR".into(), EnvOp::Remove),
            ("TERM".into(), EnvOp::Set("xterm-256color".into())),
            // macOS has startup files of its own for the terminal that runs the tests.
            ("TERM_PROGRAM".into(), EnvOp::Remove),
        ],
        size: size(120, 30),
    }
}

fn spawn(spec: &SpawnSpec, dir: &Path, rc: (&str, &str)) -> Live {
    let mut session = ferrum_pty::native_backend().spawn(spec).unwrap();
    // The test is the session layer: it answers the startup query of ConPTY (W1).
    ferrum_testkit::pty_contract::answer_startup(&mut session, NATIVE_STARTUP);
    let rc = (dir.join("home").join(rc.0), rc.1.to_owned());
    let out = Capture::start(std::mem::replace(&mut session.reader, Box::new(Done)));
    Live { session, out, answered: 0, seen: 0, end: INPUT, rc }
}

/// Placeholder left in the session once its reader moved to the capture thread.
struct Done;

impl PtyReader for Done {
    fn readiness(&self) -> Readiness {
        Readiness::Blocking
    }

    fn read(&mut self, _buf: &mut [u8]) -> Result<usize, PtyError> {
        Ok(0)
    }

    fn try_read(&mut self, _buf: &mut [u8]) -> Result<Option<usize>, PtyError> {
        Ok(Some(0))
    }
}

/// A running shell and everything it printed.
pub(crate) struct Live {
    session: PtySession,
    out: Capture,
    /// How far into the output the terminal queries are answered.
    answered: usize,
    /// Where the output after the last prompt read starts.
    seen: usize,
    /// What ends a prompt.
    pub(crate) end: &'static [u8],
    /// The user's startup file and what it said.
    rc: (PathBuf, String),
}

/// The cursor position and the device attributes, and the answers of a plain terminal.
/// shortcut: a query cut in two by a read is missed; keep its tail if a test ever hangs on one.
const QUERIES: [(&[u8], &[u8]); 2] = [(b"\x1b[6n", b"\x1b[1;1R"), (b"\x1b[c", b"\x1b[?6c")];

/// The end of a prompt.
const INPUT: &[u8] = b"\x1b]133;B";

/// Fails the test when `output` does not hold `expected`.
#[track_caller]
pub(crate) fn assert_has(output: &[u8], expected: &str) {
    let text = String::from_utf8_lossy(output);
    assert!(contains(output, expected.as_bytes()), "no {expected:?} in {text:?}");
}

/// Fails the test when `output` holds `unwanted`.
#[track_caller]
pub(crate) fn assert_lacks(output: &[u8], unwanted: &str) {
    let text = String::from_utf8_lossy(output);
    assert!(!contains(output, unwanted.as_bytes()), "{unwanted:?} in {text:?}");
}

/// Whether, on the screen after `output`, the rows with a prompt mark are the one with `first`.
#[cfg(unix)]
fn is_marked(output: &[u8], first: &str) -> bool {
    let mut term =
        Terminal::new(Size::new(120, 30), Scrollback::new(ScrollbackConfig::default()), NullSink);
    term.parse(output);
    let grid = term.grid();
    let marked = (0..grid.lines())
        .filter_map(|y| grid.row(y))
        .filter(|row| row.flags().contains(LineFlags::PROMPT_MARK));
    let texts: Vec<String> = marked
        .map(|row| {
            let mut utf8 = [0; 4];
            row.cells().iter().map(|cell| grid.cell_text(cell, &mut utf8).to_owned()).collect()
        })
        .collect();
    matches!(texts.as_slice(), [text] if text.contains(first))
}

/// Where the first `end` after the first `mark` ends in `output`.
fn end_of_prompt(output: &[u8], mark: &[u8], end: &[u8]) -> Option<usize> {
    let after = |from: usize, part: &[u8]| {
        let rest = output.get(from..)?;
        (0..=rest.len())
            .find(|&at| rest.get(at..).is_some_and(|tail| tail.starts_with(part)))
            .map(|at| from + at + part.len())
    };
    after(after(0, mark)?, end)
}

impl Live {
    /// Waits for `expected` in the output after byte `from`.
    #[cfg(unix)]
    fn wait_after(&mut self, from: usize, expected: &[u8]) -> bool {
        self.wait(|output| output.get(from..).is_some_and(|tail| contains(tail, expected)))
    }

    /// Waits until the output `is_done`. The test is the terminal, so it answers what shells ask
    /// one (`PowerShell` waits for its cursor position).
    fn wait(&mut self, is_done: impl Fn(&[u8]) -> bool) -> bool {
        self.wait_for(START, is_done)
    }

    fn wait_for(&mut self, patience: Duration, is_done: impl Fn(&[u8]) -> bool) -> bool {
        let (writer, answered) = (&mut self.session.writer, &mut self.answered);
        self.out.wait_until(patience, |output| {
            let new = output.get(*answered..).unwrap_or_default();
            for (query, reply) in QUERIES {
                for _ in new.windows(query.len()).filter(|bytes| *bytes == query) {
                    writer.write_all(reply).unwrap();
                }
            }
            *answered = output.len();
            is_done(output)
        })
    }

    /// Waits for the end of the next prompt and returns everything printed since the last one.
    #[track_caller]
    pub(crate) fn prompt(&mut self) -> Vec<u8> {
        self.prompt_after(b"")
    }

    /// [`Live::prompt`], for the first prompt after `mark`.
    #[track_caller]
    fn prompt_after(&mut self, mark: &[u8]) -> Vec<u8> {
        let (from, end) = (self.seen, self.end);
        let size = |output: &[u8]| end_of_prompt(output.get(from..)?, mark, end);
        self.wait(|output| size(output).is_some());
        let new = self.out.data.get(from..).unwrap_or_default();
        let size = size(&self.out.data);
        assert!(size.is_some(), "no prompt after {:?}", String::from_utf8_lossy(new));
        let size = size.unwrap_or_default();
        let printed = new.get(..size).unwrap_or_default().to_vec();
        self.seen += size;
        printed
    }

    /// Types `line` at a prompt; returns what is printed up to the end of the next one. A Unix shell
    /// ends the row of the line first, while bash may still draw the present prompt again in its
    /// place.
    #[track_caller]
    pub(crate) fn run(&mut self, line: &str) -> Vec<u8> {
        self.session.writer.write_all(format!("{line}\r").as_bytes()).unwrap();
        #[cfg(windows)]
        self.wake_line_input(line);
        self.prompt_after(if cfg!(unix) { b"\n" } else { b"" })
    }

    /// R-18 (`docs/14`): the line input of Windows sometimes waits though the whole line is in the
    /// console already, and goes on with the next key. Only then this types one, a space. A line
    /// that is not there whole was lost on the way, which fails the test as any other silence. The
    /// case was only seen without `PSReadLine`, and only there is a key typed.
    #[cfg(windows)]
    #[track_caller]
    fn wake_line_input(&mut self, line: &str) {
        if !contains(&self.out.data, b"without PSReadline") {
            return;
        }
        let from = self.seen;
        // The end of the last prompt's mark (BEL) may come after the line was typed.
        let is_echo = |output: &[u8]| {
            output.get(from..).is_some_and(|new| new.iter().any(|&byte| byte != b'\x07'))
        };
        if self.wait_for(ECHO, is_echo) {
            return;
        }
        let typed: Vec<String> =
            format!("{line}\r").encode_utf16().map(|unit| format!("{unit:x}")).collect();
        let held = self.console_input().unwrap();
        eprintln!("no echo of {line:?}; in the console, {held}");
        if held.trim_end() == format!("unread: {}", typed.join(" ")) {
            self.session.writer.write_all(b" ").unwrap();
        }
    }

    /// The keys in the shell's console that nobody has read, or why they cannot be told.
    #[cfg(windows)]
    fn console_input(&self) -> Result<String, String> {
        use std::process::{Command, Stdio};
        let script =
            concat!(env!("CARGO_MANIFEST_DIR"), "/tests/shell_integration/console-input.ps1");
        let pid = self.session.child.pid().unwrap().to_string();
        let args = ["-NoProfile", "-File", script, &pid];
        // What it prints fits in the pipes, so it can end before they are read.
        let mut look = Command::new("pwsh")
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("no echo, and pwsh did not start to look why: {error}"))?;
        let end = Instant::now() + LOOK;
        while look.try_wait().unwrap().is_none() {
            if Instant::now() >= end {
                look.kill().unwrap();
                look.wait().unwrap();
                return Err(format!("no echo, and the look at the console took over {LOOK:?}"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let output = look.wait_with_output().unwrap();
        Ok([output.stdout, output.stderr]
            .map(|text| String::from_utf8_lossy(&text).into_owned())
            .concat())
    }

    /// Types `line` and looks for `expected` in what follows.
    #[track_caller]
    pub(crate) fn check(&mut self, line: &str, expected: &str) {
        assert_has(&self.run(line), expected);
    }

    /// Types Ctrl+L at a prompt that starts with `first` and ends with `last`: the prompt is drawn
    /// again on a cleared screen, and its first line is the one that has a mark. Then types `line`
    /// and waits for `expected`: a shell may draw the prompt once more before it runs the line.
    #[cfg(unix)]
    #[track_caller]
    pub(crate) fn check_clear(
        &mut self,
        (first, last): (&str, &str),
        (line, expected): (&str, &str),
    ) {
        self.session.writer.write_all(b"\x0c").unwrap();
        let from = self.seen;
        let found = self.wait(|output| {
            let new = output.get(from..).unwrap_or_default();
            contains(new, b"\x1b[2J") && contains(new, last.as_bytes()) && is_marked(output, first)
        });
        let new = self.out.data.get(from..).unwrap_or_default();
        assert!(found, "no mark at the prompt after {:?}", String::from_utf8_lossy(new));
        let from = self.out.data.len();
        self.session.writer.write_all(format!("{line}\r").as_bytes()).unwrap();
        let found = self.wait_after(from, expected.as_bytes());
        let new = self.out.data.get(from..).unwrap_or_default();
        assert!(found, "no {expected:?} in {:?}", String::from_utf8_lossy(new));
        let size = expected.len();
        self.seen = from + new.windows(size).position(|b| b == expected.as_bytes()).unwrap() + size;
        self.prompt();
    }

    /// The checks shared by the Unix shells: the user's file was loaded, prompts are marked,
    /// changing directory reports the percent-encoded path, and a failing command reports its
    /// status.
    #[cfg(unix)]
    pub(crate) fn check_shell(&mut self) {
        let first = self.prompt();
        assert_has(&first, "\x1b]133;A");
        assert_has(&first, "\x1b]7;file://");
        self.check("echo rc-$FERRUM_TEST_RC", "rc-loaded");
        // Typed without the letter, which zsh takes apart in a locale that is not UTF-8.
        self.check("cd sub*", "sub%20%C3%A9");
        self.check("false", "\x1b]133;D;1");
    }

    /// The user's hook and prompt still run, and see the status of a command that `fails`; an
    /// empty line ends no command.
    pub(crate) fn check_users_hooks(&mut self, fails: &str) {
        let printed = self.run(fails);
        assert_has(&printed, "hook-saw-1");
        assert_has(&printed, "user-prompt>");
        assert_has(&printed, "\x1b]133;A");
        assert_lacks(&self.run(""), "\x1b]133;D");
    }

    /// Ends the shell; the user's startup file is as they left it.
    pub(crate) fn close(self) {
        self.session.child.close().unwrap();
        assert_eq!(std::fs::read_to_string(self.rc.0).unwrap(), self.rc.1);
    }
}
