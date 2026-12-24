//! The test script (`FERRUM_TEST_SCRIPT`): drives the real app for the system tests and the
//! measurements (`docs/08` §2 System: "full `ferrum` + `ferrumd`"), with no display tooling.
//! Each line is one step, run in order as the app's events arrive; a step that waits for
//! something stays until it happens (keys also wait for a session in the pane):
//!
//! | Step | Effect |
//! |---|---|
//! | `wait-text TEXT` | until the terminal pane shows `TEXT` |
//! | `wait-title TEXT` | until the window's title is `TEXT` |
//! | `type TEXT` | each character typed as a key |
//! | `key NAME` | one key: `Enter`, `Escape`, `Tab`, `Backspace`, `Up`, `Down`, `Left`, `Right`, or `Ctrl+X` |
//! | `chord MODS+KEY` | a shortcut, through the keymap (`Ctrl+Shift+T`, `Ctrl+Tab`) |
//! | `snapshot PATH` | the next frame's pixels as a 24-bit BMP |
//! | `latency N PATH` | `N` keystrokes [`TYPING_INTERVAL`] apart, each timed until the frame with its echo is ready |
//! | `ready PATH` | an empty file, as a signal to the test |
//! | `report PATH` | the process memory at startup stages, with its breakdown |
//! | `desktop PATH` | what the system has of the window and of the menu bar (`tests/real_window.rs`) |
//! | `resize W H` | the window's inner size in logical pixels |
//! | `minimize` | minimizes the window; once it is hidden (its surface released), samples the memory (`Minimized`) |
//! | `restore` | restores the window; once a frame is presented again, samples the memory (`Restored`) |
//! | `wait-fonts` | until a character the embedded font lacks is drawn with the system fonts |
//! | `window N` | the steps after it are for window `N` (1: the first one opened), once it is open; without it they are for the one with the keyboard |
//! | `windows N` | until `N` windows are open |
//! | `close-window` | closes the window, as its button does |
//! | `quit` | ends the app |
//! | `quick-terminal` | a quick terminal (the empty state's button), once the daemon's state arrived |
//!
//! `minimize` and `restore` give up after [`WINDOW_WAIT`] when the window manager does not act
//! (a display without one), with no sample. The files and the memory samples are [`Chore`]s of
//! the IPC thread (`docs/05` §5: no blocking call on the UI main thread), run in the order the
//! steps asked for them and before any later frame to the daemon is written, so a test that sees
//! a step's effect in the daemon finds the earlier steps' files written.

mod bmp;
mod steps;

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(crate) use steps::Step;

/// Time between timed keystrokes: slower than a frame at 60 Hz (16.7 ms), as typing is, so each
/// echo is a frame of its own (`docs/03` §4 times one keystroke, not a burst).
pub(crate) const TYPING_INTERVAL: Duration = Duration::from_millis(40);
/// How long `minimize` and `restore` wait for the window manager: an observation window, ample
/// for a minimize animation (about half a second on macOS).
pub(crate) const WINDOW_WAIT: Duration = Duration::from_secs(5);

/// The variable naming the script file.
pub(crate) const SCRIPT_VAR: &str = "FERRUM_TEST_SCRIPT";

/// Where the startup memory is sampled (`docs/03` §1: the process base is measured without the
/// window surface and the other lines budgeted on their own).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Before the window exists: binary, libraries, config, the glyph cache empty.
    BeforeWindow,
    /// The window and its surface exist, nothing painted.
    WindowCreated,
    /// The first frame was presented.
    FirstFrame,
    /// Minimized by the script, the surface released.
    Minimized,
    /// Restored by the script, a frame presented again.
    Restored,
}

/// A running script.
#[derive(Debug)]
pub(crate) struct Script {
    steps: VecDeque<Step>,
    /// The [`Stage`]s whose memory sample was asked for.
    sampled: Vec<Stage>,
    /// A sample asked for and not taken yet: the app neither opens its window nor paints until
    /// it is, so each stage is measured where it is reached.
    pub(crate) awaiting: Option<Stage>,
    /// A keystroke being timed: when it was typed, and whether its echo arrived.
    pub(crate) keystroke: Option<(Instant, bool)>,
    /// Keystroke times in microseconds.
    pub(crate) latencies: Vec<u64>,
    /// The next timed keystroke waits until then; `minimize` and `restore` give up then.
    pub(crate) resume_at: Option<Instant>,
    /// The window the steps are for; `None`: the one with the keyboard.
    pub(crate) window: Option<u32>,
}

impl Script {
    /// The script of `FERRUM_TEST_SCRIPT`, read at startup (before the event loop); `None` when
    /// the variable is not set or the file is unreadable (logged).
    pub(crate) fn from_env() -> Option<Self> {
        let path = PathBuf::from(std::env::var_os(SCRIPT_VAR)?);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                tracing::error!(kind = ?error.kind(), "the test script could not be read");
                return None;
            }
        };
        let steps = text.lines().filter_map(Step::parse).collect();
        Some(Self {
            steps,
            sampled: Vec::new(),
            awaiting: None,
            keystroke: None,
            latencies: Vec::new(),
            resume_at: None,
            window: None,
        })
    }

    /// The step to run now.
    pub(crate) fn current(&self) -> Option<&Step> {
        self.steps.front()
    }

    /// The current step is done.
    pub(crate) fn advance(&mut self) {
        self.steps.pop_front();
        // The UI's log is the only trace of a test run on a machine nobody can watch (CI): it
        // shows how many steps remain when a test times out (no step text: it may hold paths).
        tracing::warn!(left = self.steps.len(), "test script step done");
    }

    /// Whether `stage` is reached for the first time (its sample is then asked for).
    pub(crate) fn first_reach(&mut self, stage: Stage) -> bool {
        if self.sampled.contains(&stage) {
            return false;
        }
        self.sampled.push(stage);
        true
    }
}

/// A blocking part of a step, run on the IPC thread ([`Recorder`]).
#[derive(Debug)]
pub(crate) enum Chore {
    /// Sample the UI process's memory at a stage.
    Sample(Stage),
    /// Write a file for the test.
    Write(PathBuf, Vec<u8>),
    /// Write the memory report: the samples so far, then these lines.
    Report(PathBuf, String),
}

/// The IPC thread's side of the script: the memory samples, and the files.
#[derive(Debug, Default)]
pub(crate) struct Recorder {
    samples: Vec<(Stage, u64)>,
}

impl Recorder {
    /// Does `chore`; a failure is logged (the test then times out or reports the line missing).
    /// Returns the stage sampled, if it was a sample.
    pub(crate) fn run(&mut self, chore: Chore) -> Option<Stage> {
        match chore {
            Chore::Sample(stage) => {
                match ferrum_platform::memory::process_memory(std::process::id()) {
                    Ok(bytes) => self.samples.push((stage, bytes)),
                    Err(error) => {
                        tracing::error!(kind = ?error.kind(), "the memory could not be read");
                    }
                }
                return Some(stage);
            }
            Chore::Write(path, contents) => write(&path, &contents),
            Chore::Report(path, tail) => {
                let mut out = String::new();
                for (stage, bytes) in &self.samples {
                    let _ = writeln!(out, "{stage:?} {bytes}"); // writing to a String never fails
                }
                out.push_str(&tail);
                write(&path, out.as_bytes());
            }
        }
        None
    }
}

/// Writes `contents` to `path` for the test; a failure is logged (the test then times out).
fn write(path: &std::path::Path, contents: &[u8]) {
    if let Err(error) = std::fs::write(path, contents) {
        tracing::error!(kind = ?error.kind(), "a test script output could not be written");
    }
}

pub(crate) use bmp::encode as bmp;
