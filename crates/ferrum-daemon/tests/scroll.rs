//! `cargo xtask scroll` (`docs/03` §4: "Scroll with wheel through 10 000 lines, every frame
//! ≤ 4 ms"): the real `ferrum` and `ferrumd` (release), one session with the reference fixture in
//! its history, and the wheel turned one notch at a time from the live screen to the oldest line.
//!
//! A frame is timed from the wheel event to the frame painted with all its rows (`scroll` step,
//! `ferrum-app` `script.rs`): the question to the daemon, its reading of the compressed history,
//! the answer and the paint are in it. Every one counts, so the slowest decides. The notches come
//! a frame interval apart: the daemon joins faster ones into one frame (`docs/02` §4).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    reason = "test code; the measurement is printed for xtask"
)]

#[path = "../../../fixtures/output/output.rs"]
mod fixture;
#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::io::Write;
use std::time::Duration;

use harness::{Home, kill};
use ui_process::{
    start_ui, ui_executable, wait_for_title_in, wait_for_ui_session, wait_ui_exit, write_script,
};

/// `docs/03` §4.
const LINES: usize = 10_000;
const LIMIT: Duration = Duration::from_millis(4);
/// More than the history keeps (`docs/03` §1).
const FED_LINES: usize = 12_000;
/// The default of `terminal.scroll_speed`.
const LINES_PER_NOTCH: usize = 3;
/// The notches take about a minute.
const RUN_DEADLINE: Duration = Duration::from_secs(300);
/// Times the limit that is allowed: `xtask scroll --ceiling` sets 2 (`docs/08` §8).
const FACTOR_VAR: &str = "FERRUM_SCROLL_FACTOR";
const DONE_TITLE: &str = "fixture-done";

/// The session child, with the `fixture` command; ignored when run directly.
#[test]
#[ignore = "the session child of the scroll test, started by ferrumd"]
fn helper_child() {
    helper::run_if_child_with(|line, out| (line == "fixture").then(|| print_fixture(out)));
}

fn print_fixture(out: &mut dyn Write) -> std::io::Result<()> {
    let (rows, _) = fixture::Fixture::rows(1, fixture::Profile::Mixed, 200, FED_LINES);
    let mut buffer = Vec::new();
    fixture::stream::write_rows(&rows, &mut buffer)?;
    out.write_all(&buffer)?;
    write!(out, "\x1b]2;{DONE_TITLE}\x07")?;
    out.flush()
}

#[test]
#[ignore = "the scrolling measurement run by cargo xtask scroll"]
fn every_frame_of_scrolling_the_history_is_fast() {
    let home = Home::new("scroll");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let times = home.dir("scroll.txt");
    let notches = LINES.div_ceil(LINES_PER_NOTCH);
    let steps = [
        "quick-terminal".to_owned(),
        "wait-text OUT:filled".to_owned(),
        format!("scroll {notches} {}", times.display()),
        "quit".to_owned(),
    ];
    let script = write_script(&home, &steps);
    let mut ui = start_ui(&ui_executable(), &home, &home.run_dir(), &script);
    let (_, session) = wait_for_ui_session(&mut client);
    client.type_line(session, "fixture");
    wait_for_title_in(&home, &mut client, (session, DONE_TITLE));
    client.type_line(session, "filled");
    wait_ui_exit(&mut ui, &home, RUN_DEADLINE);
    kill(&mut daemon);

    let text = std::fs::read_to_string(&times).unwrap();
    let mut frames: Vec<(u64, usize)> =
        text.lines().enumerate().map(|(notch, line)| (line.parse().unwrap(), notch)).collect();
    assert_eq!(frames.len(), notches, "every notch was timed");
    frames.sort_unstable();
    assert!(frames[0].0 > 0, "a frame that painted nothing ended a notch");
    let ms = |micros: u64| Duration::from_micros(micros).as_secs_f64() * 1_000.0;
    println!(
        "SCROLL {LINES} lines, {notches} frames: p50 {:.2} ms, p99 {:.2} ms, max {:.2} ms; \
         slowest (us, notch): {:?}",
        ms(frames[notches / 2].0),
        ms(frames[notches * 99 / 100].0),
        ms(frames[notches - 1].0),
        &frames[notches - 8..]
    );
    let factor = std::env::var(FACTOR_VAR).map_or(1, |factor| factor.parse().unwrap());
    let slowest = Duration::from_micros(frames[notches - 1].0);
    assert!(slowest <= LIMIT * factor, "a frame took {slowest:?}, over {:?}", LIMIT * factor);
}
