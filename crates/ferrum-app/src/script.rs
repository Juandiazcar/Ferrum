//! The test script (`FERRUM_TEST_SCRIPT`): drives the real app for the system tests and the
//! measurements (`docs/08` §2 System: "full `ferrum` + `ferrumd`"), with no display tooling.
//! The times of a step are void when the window was covered or minimized during it: they then end
//! with the line `covered`. Each line is one step, run in order as the app's events arrive; a step that waits for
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
//! | `scroll N PATH` | `N` notches of the wheel up over the pane, [`SCROLL_INTERVAL`] apart, each timed until the frame with all its rows is ready |
//! | `pane-frames N PATH` | when each of the next `N` frames with another text in any pane on screen was presented, one line each, in microseconds since the Unix epoch |
//! | `shown PATH TEXT` | the same for the app's first frame, and for the first one with `TEXT` in the pane since the step began |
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
//! While a key of `latency` waits for its echo the app turns without a sleep, so that `xtask latency`
//! compares revisions measured the same way (`docs/08` §8). A key of the user finds the app asleep,
//! and waking it takes longer: on Linux runners the p50 was 236 µs with the sleep and 211 without,
//! and 410 and 331 on a slower one. The time is for comparing, not what a user waits. A notch of
//! `scroll` finds the app asleep.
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
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(crate) use steps::Step;

/// Time between timed keystrokes: slower than a frame at 60 Hz (16.7 ms), as typing is, so each
/// echo is a frame of its own (`docs/03` §4 times one keystroke, not a burst).
pub(crate) const TYPING_INTERVAL: Duration = Duration::from_millis(40);
/// Time between timed wheel notches: longer than the daemon's frame interval (`docs/02` §4), which
/// joins faster ones into one frame, so each has its own and none waits for the interval to end.
pub(crate) const SCROLL_INTERVAL: Duration = Duration::from_millis(17);
/// Time before the first one: the frames of the output before it are over.
pub(crate) const SCROLL_START: Duration = Duration::from_millis(500);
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
    /// Whether a `report` step wants the memory samples: they hold the window back while they are
    /// taken, so a script that times the app has none.
    has_report: bool,
    /// The [`Stage`]s whose memory sample was asked for.
    sampled: Vec<Stage>,
    /// A sample asked for and not taken yet: the app neither opens its window nor paints until
    /// it is, so each stage is measured where it is reached.
    pub(crate) awaiting: Option<Stage>,
    /// A keystroke (or wheel notch) being timed: when it was made, and whether its echo (or rows)
    /// arrived.
    pub(crate) keystroke: Option<(Instant, bool)>,
    /// Their times in microseconds.
    pub(crate) latencies: Vec<u64>,
    /// The window was not in view at some moment of the timed step: nothing is painted then, so
    /// its times are not those of a window in view. They then end with the line `covered`.
    is_covered: bool,
    /// When the app's first frame was presented.
    first_frame: Option<SystemTime>,
    /// When the first frame with the text of the `shown` step was.
    pub(crate) text_frame: Option<SystemTime>,
    /// When each frame of the `pane-frames` step under way was.
    frames: Option<Vec<SystemTime>>,
    /// The pane's text in the last of them.
    shown_text: String,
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
        Some(Self::new(&text))
    }

    /// The script with the steps of `text`.
    pub(crate) fn new(text: &str) -> Self {
        let steps: VecDeque<Step> = text.lines().filter_map(Step::parse).collect();
        Self {
            has_report: steps.iter().any(|step| matches!(step, Step::Report(_))),
            steps,
            sampled: Vec::new(),
            awaiting: None,
            keystroke: None,
            latencies: Vec::new(),
            is_covered: false,
            first_frame: None,
            text_frame: None,
            frames: None,
            shown_text: String::new(),
            resume_at: None,
            window: None,
        }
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

    /// The app presented a frame at `now`.
    pub(crate) fn frame_shown(&mut self, now: SystemTime) {
        self.first_frame.get_or_insert(now);
    }

    /// The window cannot be seen now: what is being timed, if anything, is void.
    pub(crate) fn covered(&mut self) {
        self.is_covered |= matches!(
            self.current(),
            Some(
                Step::Latency { .. }
                    | Step::Scroll { .. }
                    | Step::Frames { .. }
                    | Step::Shown { .. }
            )
        );
    }

    /// The times of the `latency` or `scroll` step, one line each, once there are `count` or they
    /// are void: a covered window may stay so. The pause after the last one belongs to the step, or
    /// the first key of the next would wait in the daemon for the frame interval of that echo.
    pub(crate) fn take_latencies(&mut self, count: usize) -> Option<String> {
        let is_pausing = self.resume_at.is_some_and(|at| at > Instant::now());
        if (self.latencies.len() < count || is_pausing) && !self.is_covered {
            return None;
        }
        (self.keystroke, self.resume_at) = (None, None);
        let mut out = String::new();
        for micros in self.latencies.drain(..) {
            let _ = writeln!(out, "{micros}"); // writing to a String never fails
        }
        Some(self.end_times(out))
    }

    /// `times` with what is known of the window while they were taken; the next step starts anew.
    fn end_times(&mut self, mut times: String) -> String {
        if std::mem::take(&mut self.is_covered) {
            times.push_str("covered\n");
        }
        times
    }

    /// Whether the `pane-frames` step is under way.
    pub(crate) fn times_frames(&self) -> bool {
        self.frames.is_some()
    }

    /// A frame with `text` in the panes was presented at `now`: it counts when the text is another
    /// one, not when only something beside it moved.
    pub(crate) fn pane_shown(&mut self, now: SystemTime, text: String) {
        if let Some(frames) = &mut self.frames
            && text != self.shown_text
        {
            frames.push(now);
            self.shown_text = text;
        }
    }

    /// The times of the next `count` frames, once they were presented or are void.
    pub(crate) fn frames(&mut self, count: usize) -> Option<String> {
        let frames = self.frames.get_or_insert_with(|| Vec::with_capacity(count));
        if frames.len() < count && !self.is_covered {
            return None;
        }
        let times = self.frames.take().map(epoch_lines)?;
        Some(self.end_times(times))
    }

    /// The times of the app's first frame and of the first one with the text, once there are both
    /// or they are void.
    pub(crate) fn shown(&mut self) -> Option<String> {
        if self.text_frame.is_none() && !self.is_covered {
            return None;
        }
        let times = epoch_lines(self.first_frame.into_iter().chain(self.text_frame.take()));
        Some(self.end_times(times))
    }

    /// Whether `stage` is reached for the first time and its sample is wanted.
    pub(crate) fn first_reach(&mut self, stage: Stage) -> bool {
        if !self.has_report || self.sampled.contains(&stage) {
            return false;
        }
        self.sampled.push(stage);
        true
    }
}

/// One line for each of `times`: microseconds since the Unix epoch.
fn epoch_lines(times: impl IntoIterator<Item = SystemTime>) -> String {
    let mut out = String::new();
    for at in times {
        let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
        let _ = writeln!(out, "{}", since.as_micros()); // writing to a String never fails
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_times_of_a_covered_window_say_so() {
        let mut script =
            Script::new("wait-text a\nlatency 1 a\nscroll 1 b\npane-frames 1 c\nshown d e");
        script.covered();
        script.advance();
        script.latencies.push(7);
        let seven = script.take_latencies(1);
        assert_eq!(seven.as_deref(), Some("7\n"), "nothing was timed while it was covered");
        script.latencies.push(8_878_067);
        assert_eq!(script.take_latencies(2), None, "one more to come");
        script.keystroke = Some((Instant::now(), false));
        script.covered();
        assert_eq!(
            script.take_latencies(2).as_deref(),
            Some("8878067\ncovered\n"),
            "nothing is waited for: it may stay covered"
        );
        assert_eq!(script.keystroke, None);
        script.advance();
        script.latencies.push(9);
        script.resume_at = Some(Instant::now() + TYPING_INTERVAL * 1_000);
        assert_eq!(script.take_latencies(1), None, "the pause after the last one");
        script.resume_at = Some(Instant::now());
        assert_eq!(script.take_latencies(1).as_deref(), Some("9\n"), "the next step starts anew");
        script.advance();
        assert_eq!(script.frames(2), None);
        script.pane_shown(UNIX_EPOCH, "text".to_owned());
        script.covered();
        assert_eq!(script.frames(2).as_deref(), Some("0\ncovered\n"));
        script.advance();
        script.frame_shown(UNIX_EPOCH);
        assert_eq!(script.shown(), None, "the text is to come");
        script.covered();
        assert_eq!(script.shown().as_deref(), Some("0\ncovered\n"));
    }
}
