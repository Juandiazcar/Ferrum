//! `cargo xtask idle` (`NFR-PERF-06`, `AC-PERF-06`): an idle Ferrum does nothing at all. The real
//! `ferrum` and `ferrumd` with one session at rest are watched from outside: in 30 s without a
//! pause no thread of theirs is scheduled, which also makes the CPU 0.0 %.
//!
//! The states:
//! - the window in view, with a cursor that does not blink, since a window that has the keyboard
//!   may blink it (the requirement excepts that); here nothing may happen for 120 s;
//! - the window in view without the keyboard, with the default settings, so with a cursor that
//!   would blink if it had it;
//! - the window minimized, with the default settings;
//! - the daemon beside each, and with its session after the window is gone.
//!
//! Windows runs threads of its own in every process, for minutes after it began. There the 120 s
//! are asked of the threads of Ferrum, and the 30 s of all of them, those too.
//!
//! What it can see: a timer that comes back within 120 s in the first state, and within 30 s in
//! the others. A slower one passes; so would one of over 30 s in the thread pool of Windows, where
//! Ferrum sets none; its wake-ups are printed with those of all threads until the watch ends. The
//! quiet time may begin later than the watch: what the work before armed (one return of freed
//! memory at most 30 s later) and what the system does to a window (the pointer over it, a change
//! of the desktop) are events, not timers. A run whose window was not in the state it is about
//! (covered, with the keyboard, not minimized) fails: nothing was measured.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "test code; the measurement is printed for xtask"
)]

#[path = "support/activity.rs"]
mod activity;
#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::path::Path;
use std::time::{Duration, Instant};

use activity::{Activity, Maker, activity};
use ferrum_config::{
    KeepSessions, Settings, WINDOW_STATE_FILE, WindowHeight, WindowState, WindowWidth,
};
use ferrum_proto::SessionId;
use harness::{Client, Guard, Home, kill};
use ui_process::{start_ui, ui_executable, wait_for_title_in, wait_for_ui_session, write_script};

/// The session child; ignored when run directly.
#[test]
#[ignore = "the session child of the idle test, started by ferrumd"]
fn helper_child() {
    helper::run_if_child();
}

/// How long no thread, and no thread of Ferrum, may wake, within what time that has to begin, and
/// how often it is looked.
#[derive(Debug, Clone, Copy)]
struct Quiet {
    lasts: Duration,
    lasts_for_ours: Duration,
    begins_within: Duration,
    look_every: Duration,
}

/// `AC-PERF-06`.
const QUIET: Quiet = Quiet {
    lasts: Duration::from_secs(30),
    lasts_for_ours: Duration::from_secs(30),
    begins_within: Duration::from_secs(240),
    look_every: Duration::from_secs(5),
};
/// To see slower timers too.
const LONG_QUIET: Quiet = Quiet {
    lasts: if cfg!(windows) { QUIET.lasts } else { Duration::from_secs(120) },
    lasts_for_ours: Duration::from_secs(120),
    begins_within: Duration::from_secs(360),
    look_every: QUIET.look_every,
};
/// The size of the window that takes the keyboard: smaller than the measured one, which it must
/// not cover.
const OTHER_WINDOW: (u32, u32) = (640, 400);
/// 0.0 % of a CPU: below half of the last digit.
const MAX_CPU_SHARE: f64 = 0.000_5;
/// Titles the script makes the session's helper set: at rest, and after its report.
const REST_TITLE: &str = "ui-at-rest";
const REPORT_TITLE: &str = "ui-reported";
/// The title once the window that takes the keyboard shows the session.
const OTHER_TITLE: &str = "other-at-rest";
/// What the test types after the watch.
const DONE_MARK: &str = "watched";

/// The processes watched and the time that passes: the system's, or a test's.
trait Watched {
    /// What each process did until now.
    fn look(&self) -> Vec<Activity>;
    fn now(&self) -> Instant;
    fn wait(&mut self, time: Duration);
}

/// Processes of the system, each with a name.
impl Watched for &[(&str, u32)] {
    fn look(&self) -> Vec<Activity> {
        self.iter().map(|&(_, pid)| activity(pid)).collect()
    }

    fn now(&self) -> Instant {
        Instant::now()
    }

    fn wait(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

fn wait_for_rest(state: &str, mut pids: &[(&str, u32)], quiet: Quiet) {
    let names: Vec<&str> = pids.iter().map(|&(name, _)| name).collect();
    let wakes = rest(state, &names, &mut pids, quiet);
    println!("IDLE {state}: all threads woke {wakes} times in the whole watch");
}

/// Waits for the two `quiet` times in which the processes `names` do nothing, which need not be the
/// same time. One in the middle of something starts all of them again. The wake-ups of all threads
/// are printed until both are over; returns how many there were.
fn rest(state: &str, names: &[&str], watched: &mut impl Watched, quiet: Quiet) -> u64 {
    let first = watched.look();
    let start = watched.now();
    let span = |makers, lasts| Span { makers, lasts, since: start, first: first.clone() };
    let mut spans = [
        span(&[Maker::Ferrum, Maker::System], quiet.lasts),
        span(&[Maker::Ferrum], quiet.lasts_for_ours),
    ];
    let mut done = [false; 2];
    let mut wakes = 0;
    while done != [true; 2] {
        watched.wait(quiet.look_every);
        let (now, at) = (watched.look(), watched.now());
        for (span, done) in spans.iter_mut().zip(&mut done) {
            let woke = span.woke(state, names, (&now, at));
            if span.makers.contains(&Maker::System) {
                wakes += woke;
            }
            *done = *done || (woke == 0 && span.has_rested(state, names, (&now, at)));
            let in_time = *done || at.duration_since(start) < quiet.begins_within;
            assert!(in_time, "AC-PERF-06: {state}: {span}: no {:?} without a wake-up", span.lasts);
        }
    }
    wakes
}

/// The time since a thread of `makers` woke, and what the processes had done by then.
struct Span {
    makers: &'static [Maker],
    lasts: Duration,
    since: Instant,
    first: Vec<Activity>,
}

impl std::fmt::Display for Span {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.makers.len() == 1 { "threads of Ferrum" } else { "all threads" })
    }
}

impl Span {
    /// How often something woke until `at`: that is printed, and the span begins again.
    fn woke(&mut self, state: &str, names: &[&str], (now, at): (&[Activity], Instant)) -> u64 {
        let rested = at.duration_since(self.since);
        let wakes = |(now, first): (&Activity, &Activity)| -> u64 {
            self.makers.iter().map(|&maker| now.wakes_since(first, maker)).sum()
        };
        let woke: Vec<u64> = now.iter().zip(&self.first).map(wakes).collect();
        let total = woke.iter().sum();
        if total > 0 {
            for (name, times) in names.iter().zip(woke) {
                println!("IDLE {state}: {name}: {self} woke {times} times in {rested:.0?}");
            }
            (self.since, self.first) = (at, now.to_vec());
        }
        total
    }

    /// Whether the span, in which nothing woke, is long enough at `at`.
    fn has_rested(&self, state: &str, names: &[&str], (now, at): (&[Activity], Instant)) -> bool {
        let rested = at.duration_since(self.since);
        if rested < self.lasts {
            return false;
        }
        for (name, (now, first)) in names.iter().zip(now.iter().zip(&self.first)) {
            let share = now.cpu.saturating_sub(first.cpu).as_secs_f64() / rested.as_secs_f64();
            let percent = share * 100.0;
            println!("IDLE {state}: {name}: {self} 0 wake-ups, {percent:.2} % CPU in {rested:.0?}");
            assert!(share < MAX_CPU_SHARE, "AC-PERF-06: {state}: {name} used the CPU");
        }
        true
    }
}

/// The UI's script: once the session shows, `steps`, then rest until the test's mark; the report.
fn script(home: &Home, steps: &[&str], report: &Path) -> std::path::PathBuf {
    let mut lines = vec!["quick-terminal".to_owned(), "wait-text READY".to_owned()];
    lines.extend(steps.iter().map(|&step| step.to_owned()));
    lines.extend([
        format!("type title {REST_TITLE}"),
        "key Enter".to_owned(),
        format!("wait-text OUT:{DONE_MARK}"),
        format!("report {}", report.display()),
        format!("type title {REPORT_TITLE}"),
        "key Enter".to_owned(),
    ]);
    write_script(home, &lines)
}

/// One state of the window: the script's steps to it, and how it is watched.
struct State {
    name: &'static str,
    steps: &'static [&'static str],
    quiet: Quiet,
    /// Another window has the keyboard.
    has_other_window: bool,
}

/// Watches a window in `state` and the daemon, then the daemon alone; returns the UI's report.
fn watch(state: &State, settings: impl FnOnce(&mut Settings)) -> String {
    let home = Home::new("idle");
    home.write_settings(settings);
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let report = home.dir("report.txt");
    let script = script(&home, state.steps, &report);
    let mut ui = start_ui(&ui_executable(), &home, &home.run_dir(), &script);
    let (_, session) = wait_for_ui_session(&mut client);
    wait_for_title_in(&home, &mut client, (session, REST_TITLE));
    let other = state.has_other_window.then(|| OtherWindow::open(&home, &mut client, session));
    wait_for_rest(state.name, &[("window", ui.id()), ("daemon", daemon.id())], state.quiet);
    let text = report_after(&home, &mut client, session, &report);
    drop(other);
    kill(&mut ui);
    drop(client);
    let alone = format!("{}, then no window", state.name);
    wait_for_rest(&alone, &[("daemon", daemon.id())], QUIET);
    kill(&mut daemon);
    text
}

/// A small second window of the same daemon (a user has one), which has the keyboard since it
/// opened last.
struct OtherWindow {
    _ui: Guard,
    _home: Home,
}

impl OtherWindow {
    /// Opens it on `session` of the daemon of `first`.
    fn open(first: &Home, client: &mut Client, session: SessionId) -> Self {
        let home = Home::new("other");
        let mut size = WindowState::default();
        size.width = WindowWidth::new(OTHER_WINDOW.0).unwrap();
        size.height = WindowHeight::new(OTHER_WINDOW.1).unwrap();
        size.save(&home.dir("state").join(WINDOW_STATE_FILE)).unwrap();
        let steps = ["wait-text READY", &format!("type title {OTHER_TITLE}"), "key Enter"];
        let script = write_script(&home, &steps.map(str::to_owned));
        let ui = start_ui(&ui_executable(), &home, &first.run_dir(), &script);
        wait_for_title_in(&home, client, (session, OTHER_TITLE));
        Self { _ui: ui, _home: home }
    }
}

fn report_after(home: &Home, client: &mut Client, session: SessionId, report: &Path) -> String {
    client.type_line(session, DONE_MARK);
    wait_for_title_in(home, client, (session, REPORT_TITLE));
    std::fs::read_to_string(report).unwrap()
}

fn value(report: &str, line: &str) -> Option<u64> {
    report.lines().find_map(|l| l.strip_prefix(line)?.strip_prefix(' ')?.trim().parse().ok())
}

/// Whether the window of `report` was in view.
fn assert_in_view(report: &str) {
    assert!(value(report, "Surface") > Some(0), "nothing was measured: the window was covered");
}

#[test]
#[ignore = "the AC-PERF-06 measurement run by cargo xtask idle"]
fn a_window_in_view_and_its_daemon_rest() {
    let state = State { name: "in view", steps: &[], quiet: LONG_QUIET, has_other_window: false };
    let report = watch(&state, |settings| {
        settings.appearance.cursor_blink = false;
        settings.window.keep_sessions_on_close = KeepSessions::Always;
    });
    assert_in_view(&report);
}

#[test]
#[ignore = "the AC-PERF-06 measurement run by cargo xtask idle"]
fn a_window_without_the_keyboard_and_its_daemon_rest() {
    let state =
        State { name: "without the keyboard", steps: &[], quiet: QUIET, has_other_window: true };
    let report = watch(&state, |_| {});
    assert_in_view(&report);
    assert_eq!(value(&report, "Focused"), Some(0), "nothing was measured: it had the keyboard");
}

#[test]
#[ignore = "the AC-PERF-06 measurement run by cargo xtask idle"]
fn a_minimized_window_and_its_daemon_rest() {
    let state =
        State { name: "minimized", steps: &["minimize"], quiet: QUIET, has_other_window: false };
    let report = watch(&state, |_| {});
    let is_minimized = value(&report, "Minimized").is_some();
    assert!(is_minimized, "nothing was measured: no window manager minimized the window");
}

/// A process with a timer that wakes a thread of `maker` `every` so often, on a clock of its own.
struct Timer {
    every: Duration,
    maker: Maker,
    start: Instant,
    now: Instant,
}

impl Watched for Timer {
    fn look(&self) -> Vec<Activity> {
        let wakes = self.now.duration_since(self.start).as_secs() / self.every.as_secs();
        vec![Activity { threads: [(1, (self.maker, wakes))].into(), cpu: Duration::ZERO }]
    }

    fn now(&self) -> Instant {
        self.now
    }

    fn wait(&mut self, time: Duration) {
        self.now += time;
    }
}

/// A process whose timer comes back within the quiet time is not at rest.
#[test]
fn a_slow_timer_is_not_rest() {
    let rests = |maker: Maker, every: u64, quiet: Quiet| {
        let start = Instant::now();
        let mut timer = Timer { every: Duration::from_secs(every), maker, start, now: start };
        std::panic::catch_unwind(move || rest("test", &["a timer"], &mut timer, quiet)).is_ok()
    };
    let (ours, pool) = (Maker::Ferrum, Maker::System);
    assert!(!rests(ours, 25, QUIET));
    for every in [60, 115] {
        assert!(!rests(ours, every, LONG_QUIET), "slower ones are seen with the window in view");
    }
    assert!(rests(ours, 3_600, QUIET) && rests(ours, 3_600, LONG_QUIET), "nothing woke it");
    assert!(!rests(pool, 25, QUIET) && !rests(pool, 25, LONG_QUIET), "the pool is watched too");
    // The limit of the gate, which its documentation names: one of the system looks the same.
    assert_eq!(rests(pool, 60, LONG_QUIET), cfg!(windows));
}

/// The wake-ups of the system's threads are counted also after the 30 s asked of them (the times of
/// Windows, on every system).
#[test]
fn the_wake_ups_of_the_pool_are_told_until_the_end() {
    let quiet = Quiet { lasts: QUIET.lasts, ..LONG_QUIET };
    let start = Instant::now();
    let mut timer =
        Timer { every: Duration::from_secs(50), maker: Maker::System, start, now: start };
    assert_eq!(rest("test", &["a pool timer"], &mut timer, quiet), 2, "at 50 s and 100 s");
    assert_eq!(timer.now - start, quiet.lasts_for_ours, "and they start the others' rest no more");
}

/// A thread that ended or began between two looks was awake.
#[test]
fn threads_that_end_or_begin_count_as_wake_ups() {
    let look = |threads: &[(u32, Maker, u64)]| Activity {
        threads: threads.iter().map(|&(id, maker, wakes)| (id, (maker, wakes))).collect(),
        cpu: Duration::ZERO,
    };
    let (ours, pool) = (Maker::Ferrum, Maker::System);
    let before = look(&[(1, ours, 5), (2, ours, 7), (3, pool, 9)]);
    assert_eq!(before.wakes_since(&before, ours), 0);
    let ended = look(&[(1, ours, 5)]);
    assert_eq!((ended.wakes_since(&before, ours), ended.wakes_since(&before, pool)), (1, 1));
    let began = look(&[(1, ours, 5), (2, ours, 7), (3, pool, 9), (4, ours, 0), (5, pool, 3)]);
    assert_eq!((began.wakes_since(&before, ours), began.wakes_since(&before, pool)), (1, 3));
}
