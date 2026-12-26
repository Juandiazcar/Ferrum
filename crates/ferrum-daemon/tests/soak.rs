//! `cargo xtask soak` (`AC-MEM-05`, `docs/03` §6, ADR 0022: lands with WP-08): `ferrum` and
//! `ferrumd` run for an hour (`FERRUM_SOAK_MINUTES`, default 60) under random output, resizes and
//! attach/detach; their combined memory (the metric of `docs/03` §1) is sampled every 10 s and
//! must not grow by more than 1 MB/h after the warm-up (a least-squares slope over the samples
//! after it). Run by `xtask` against release builds (`FERRUM_TEST_FERRUM`, `FERRUM_TEST_FERRUMD`).
//!
//! Both sides are driven. The UI runs a seeded test script (`ferrum-app` `script.rs`): it opens
//! the driven sessions with the new-session shortcut, then, round after round, focuses its own
//! session, resizes its window to a random size, types a line of timed keys into it (the
//! `latency` step, which also paces the round: a key every 40 ms), and switches through the other
//! sessions with the next-session shortcut (detach, attach, a fresh snapshot into its viewport
//! cache). The test, as a second client, makes the driven sessions print random output, resizes
//! them and detaches and reattaches them.
//!
//! A window that is covered or minimized meanwhile paints nothing and keeps no surface, and its
//! rounds end at once, so the rest of the run would measure an idle window: the run is void.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    reason = "test code; the measurement is printed for xtask"
)]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/memory.rs"]
mod memory;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use ferrum_proto::{ClientMessage, SessionId, Viewport};
use harness::{Client, Home, kill};
use ui_process::{
    start_ui, times_in_view, ui_executable, wait_for_new_session, wait_for_title,
    wait_for_ui_session, write_script,
};

/// The session child; ignored when run directly.
#[test]
#[ignore = "the session child of the soak test, started by ferrumd"]
fn helper_child() {
    helper::run_if_child_with(numbered_step);
}

/// `step <turn> <command>`: the command's output, then the title that tells of its end. A line that
/// something got into is another command and sets no title, so the soak cannot take it for done.
fn numbered_step(line: &str, out: &mut dyn Write) -> Option<std::io::Result<()>> {
    let (turn, command) = line.strip_prefix("step ")?.split_once(' ')?;
    let title = format!("title {DONE_TITLE}{turn}");
    Some(helper::answer(out, command).and_then(|()| helper::answer(out, &title)))
}

#[test]
fn only_a_whole_command_is_told_as_done() {
    let told = |line: &str| {
        let mut out = Vec::new();
        numbered_step(line, &mut out).map(|done| done.map(|()| String::from_utf8(out).unwrap()))
    };
    let done = told("step 7 lines 2").unwrap().unwrap();
    assert_eq!(done, format!("LINE0\nLINE1\nDONE2\n\x1b]2;{DONE_TITLE}7\x07TITLE-OK\n"));
    assert!(told("aaaastep 7 lines 2").is_none());
}

/// `docs/03` §6: 60 minutes.
const DEFAULT_MINUTES: u64 = 60;
/// Seconds in a minute and in an hour (the slope is per hour, `AC-MEM-05`).
const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: f64 = 3_600.0;
/// Memory is sampled every 10 seconds, about once per round of the UI: its window's surface has a
/// random size each round (0.5 to 2.6 MB of PSS), which moved the slope of one sample a minute by
/// up to 0.4 MB/h.
const SAMPLE_EVERY: Duration = Duration::from_secs(10);
/// The first sixth of the run (10 minutes of an hour) is warm-up: caches and pools fill.
const WARM_UP_DIVISOR: u32 = 6;
/// Least time measured after the warm-up, that of a run of half an hour. The window's surface alone
/// (above) gives the slope a standard error of 0.4 MB/h then, and of 4.6 MB/h after 5 minutes.
const MIN_MEASURED: Duration = Duration::from_secs(24 * SECONDS_PER_MINUTE);
/// `AC-MEM-05`: at most 1 MB/h of growth after the warm-up.
const LIMIT_BYTES_PER_HOUR: f64 = 1_000_000.0;
/// Sessions: the UI's own and three it opens, which the test drives (up to 4 are visible in the
/// reference scenario, `docs/03` §1).
const SESSIONS: usize = 4;
/// The seed of both generators: a run is reproducible.
const SEED: u64 = 0x5EED;
/// `lines <n>` output: 100 to 1 999 lines (a screenful to several thousand rows of history).
const LINES_MIN: u64 = 100;
const LINES_SPAN: u64 = 1_900;
/// `wide <n>` output: 10 to 199 lines of 60 columns, which reflow on narrow resizes.
const WIDE_MIN: u64 = 10;
const WIDE_SPAN: u64 = 190;
/// Daemon-side resizes: 60 to 199 columns by 20 to 59 rows (narrower and wider than the
/// output, shorter and taller than a screenful of it).
const COLS_MIN: u64 = 60;
const COLS_SPAN: u64 = 140;
const ROWS_MIN: u64 = 20;
const ROWS_SPAN: u64 = 40;
/// Every 7th turn the test detaches and reattaches the session it drives (a prime, so the
/// reattach falls on every session in turn).
const REATTACH_EVERY: usize = 7;
/// The kinds of daemon-side step: lines, wide lines, resize.
const STEP_KINDS: u64 = 3;
/// UI window sizes, logical px: 640×400 (a small window) to 1 440×900 (the reference).
const WIDTH_MIN: u64 = 640;
const WIDTH_SPAN: u64 = 801;
const HEIGHT_MIN: u64 = 400;
const HEIGHT_SPAN: u64 = 501;
/// Timed keys the UI types into its own session per round. Each key waits 40 ms
/// (`ferrum-app` `script::TYPING_INTERVAL`), so a round lasts at least 10 s: few rounds, so the
/// script's consumed steps (freed as it runs) stay far below the growth limit.
const KEYS_PER_ROUND: u64 = 250;
const TYPING_INTERVAL: Duration = Duration::from_millis(40);
/// The UI switches through 1 to 3 sessions per round with the next-session shortcut.
const SWITCHES_MIN: u64 = 1;
const SWITCHES_SPAN: u64 = 3;

/// The shortcuts of `ferrum-ui`'s `COMMANDS` on this platform: new session, the first session,
/// the next session.
#[cfg(target_os = "macos")]
const SHORTCUTS: [&str; 3] = ["Cmd+T", "Cmd+1", "Ctrl+Tab"];
#[cfg(not(target_os = "macos"))]
const SHORTCUTS: [&str; 3] = ["Ctrl+Shift+T", "Alt+1", "Ctrl+Tab"];

/// Knuth's MMIX linear congruential generator; the top 31 bits of its state are used.
const LCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const LCG_INCREMENT: u64 = 1_442_695_040_888_963_407;
const LCG_SHIFT: u32 = 33;

/// A small deterministic generator (the run is reproducible from its seed).
struct Lcg(u64);

impl Lcg {
    /// A value in `min..min + span`.
    fn next(&mut self, min: u64, span: u64) -> u64 {
        self.0 = self.0.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
        min + (self.0 >> LCG_SHIFT) % span.max(1)
    }
}

/// Where the times of a round go: this and its number.
const ROUND_FILE: &str = "ui-round-";

/// How many rounds the UI has done, all of them in view.
///
/// # Panics
/// The window was covered during one of them: the run is void.
fn rounds_in_view(home: &Path) -> usize {
    let mut rounds = 0;
    for file in std::fs::read_dir(home).unwrap().map(|entry| entry.unwrap()) {
        if file.file_name().to_string_lossy().starts_with(ROUND_FILE) {
            let _times = times_in_view(&std::fs::read_to_string(file.path()).unwrap());
            rounds += 1;
        }
    }
    rounds
}

/// A covered window ends a soak at its next sample, also when it is in view again by then.
#[test]
fn a_soak_with_a_covered_window_is_void() {
    let home = Home::new("soak-covered");
    let round = |number, times| {
        let name = format!("{ROUND_FILE}{number}.txt");
        std::fs::write(home.root.join(name), times).unwrap();
    };
    round(0, "1\n2\n");
    round(1, "3\n");
    assert_eq!(rounds_in_view(home.root.path()), 2);
    round(2, "4\ncovered\n");
    round(3, "5\n");
    assert!(std::panic::catch_unwind(|| rounds_in_view(home.root.path())).is_err());
}

/// The UI's script: open the driven sessions, then rounds that last the whole run (each at
/// least [`KEYS_PER_ROUND`] × [`TYPING_INTERVAL`]).
fn ui_script(duration: Duration, home: &Path, random: &mut Lcg) -> Vec<String> {
    let [new_session, first_session, next_session] = SHORTCUTS;
    let mut steps = vec!["quick-terminal".to_owned(), "wait-text READY".to_owned()];
    steps.extend((1..SESSIONS).map(|_| format!("chord {new_session}")));
    let round = TYPING_INTERVAL * u32::try_from(KEYS_PER_ROUND).unwrap();
    let rounds = duration.as_millis().div_ceil(round.as_millis());
    for round in 0..rounds {
        steps.push(format!("chord {first_session}"));
        let (width, height) =
            (random.next(WIDTH_MIN, WIDTH_SPAN), random.next(HEIGHT_MIN, HEIGHT_SPAN));
        steps.push(format!("resize {width} {height}"));
        let times = home.join(format!("{ROUND_FILE}{round}.txt"));
        steps.push(format!("latency {KEYS_PER_ROUND} {}", times.display()));
        steps.push("key Enter".to_owned());
        let switches = random.next(SWITCHES_MIN, SWITCHES_SPAN);
        steps.extend((0..switches).map(|_| format!("chord {next_session}")));
    }
    steps
}

/// Title the helper sets after a step's output (this and the turn, `numbered_step`): the end of the output,
/// told by an event every client gets whatever its viewport (the UI may have resized the session).
const DONE_TITLE: &str = "soak-done-";

/// One random step on `session` at `turn`: output, wide output, or a resize.
fn step(client: &mut Client, session: SessionId, random: &mut Lcg, turn: usize) {
    let command = match random.next(0, STEP_KINDS) {
        0 => format!("lines {}", random.next(LINES_MIN, LINES_SPAN)),
        1 => format!("wide {}", random.next(WIDE_MIN, WIDE_SPAN)),
        _ => {
            let cols = u16::try_from(random.next(COLS_MIN, COLS_SPAN)).unwrap();
            let rows = u16::try_from(random.next(ROWS_MIN, ROWS_SPAN)).unwrap();
            let viewport = Viewport { cols, rows };
            return client.send(&ClientMessage::Resize { session_id: session, viewport });
        }
    };
    client.type_line(session, &format!("step {turn} {command}"));
    wait_for_title(client, session, &format!("{DONE_TITLE}{turn}"));
}

/// The samples after `warm_up`.
///
/// # Panics
/// They cover less than [`MIN_MEASURED`].
fn after_warm_up(samples: &[(f64, f64)], warm_up: Duration) -> &[(f64, f64)] {
    let first = samples.partition_point(|(at, _)| *at < warm_up.as_secs_f64());
    let steady = samples.get(first..).unwrap_or_default();
    let measured = steady.first().zip(steady.last()).map_or(0.0, |(from, to)| to.0 - from.0);
    let least = MIN_MEASURED.as_secs_f64();
    assert!(measured >= least, "too short to measure growth: {measured:.0} s of {least:.0}");
    steady
}

/// Many samples of a short run are still a short run.
#[test]
fn a_soak_is_measured_by_its_time_and_not_by_its_samples() {
    let every_second = |seconds: u32| (0..=seconds).map(|at| (f64::from(at), 1.0)).collect();
    let (short, long): (Vec<_>, Vec<_>) = (every_second(1_739), every_second(1_740));
    let warm_up = Duration::from_secs(300);
    assert_eq!(after_warm_up(&long, warm_up).len(), 1_441);
    assert!(std::panic::catch_unwind(|| after_warm_up(&short, warm_up).len()).is_err());
}

/// Least-squares slope of `(seconds, bytes)` in bytes per hour.
fn slope_per_hour(samples: &[(f64, f64)]) -> f64 {
    let n = samples.len() as f64;
    let (sx, sy) = samples.iter().fold((0.0, 0.0), |(x, y), (sx, sy)| (x + sx, y + sy));
    let (mx, my) = (sx / n, sy / n);
    let (num, den) = samples.iter().fold((0.0, 0.0), |(num, den), (x, y)| {
        (num + (x - mx) * (y - my), den + (x - mx) * (x - mx))
    });
    if den == 0.0 { 0.0 } else { num / den * SECONDS_PER_HOUR }
}

/// Starts the UI on its script and returns it with the sessions it opened for the test.
fn start(home: &Home, client: &mut Client, duration: Duration) -> (harness::Guard, Vec<SessionId>) {
    let script = ui_script(duration, home.root.path(), &mut Lcg(SEED));
    let ui = start_ui(&ui_executable(), home, &home.run_dir(), &write_script(home, &script));
    let (_project, _own) = wait_for_ui_session(client);
    let driven: Vec<SessionId> = (1..SESSIONS).map(|_| wait_for_new_session(client)).collect();
    for &session in &driven {
        client.attach(session, 0);
        client.wait_text(session, "READY", |text| text.contains("READY"));
    }
    (ui, driven)
}

#[test]
#[ignore = "the AC-MEM-05 soak run by cargo xtask soak"]
fn combined_memory_does_not_grow() {
    let minutes = std::env::var("FERRUM_SOAK_MINUTES").ok().and_then(|m| m.parse().ok());
    let duration = Duration::from_secs(SECONDS_PER_MINUTE * minutes.unwrap_or(DEFAULT_MINUTES));
    let home = Home::new("soak");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let (mut ui, sessions) = start(&home, &mut client, duration);
    let mut random = Lcg(SEED);
    let start = Instant::now();
    let mut next_sample = start;
    let mut samples = Vec::new();
    let mut turn = 0;
    while start.elapsed() < duration {
        if Instant::now() >= next_sample {
            let _so_far = rounds_in_view(home.root.path());
            let bytes =
                memory::process_memory(ui.id()).bytes + memory::process_memory(daemon.id()).bytes;
            samples.push((start.elapsed().as_secs_f64(), bytes as f64));
            println!("SOAK sample {:.0} s: {bytes} bytes combined", start.elapsed().as_secs_f64());
            next_sample += SAMPLE_EVERY;
        }
        let session = sessions[turn % sessions.len()];
        turn += 1;
        if turn.is_multiple_of(REATTACH_EVERY) {
            client.send(&ClientMessage::Detach { session_id: session });
            client.attach(session, 0);
        }
        step(&mut client, session, &mut random, turn);
    }
    assert!(matches!(ui.try_wait(), Ok(None)), "the UI ended during the soak");
    println!("SOAK rounds of the window, all in view: {}", rounds_in_view(home.root.path()));
    let warm_up = duration / WARM_UP_DIVISOR;
    let steady = after_warm_up(&samples, warm_up);
    let slope = slope_per_hour(steady);
    println!(
        "SOAK growth after {} s of warm-up: {slope:.0} bytes/h over {} samples (limit {LIMIT_BYTES_PER_HOUR:.0})",
        warm_up.as_secs(),
        steady.len()
    );
    kill(&mut ui);
    kill(&mut daemon);
    assert!(slope <= LIMIT_BYTES_PER_HOUR, "AC-MEM-05: memory grows more than 1 MB/h");
}
