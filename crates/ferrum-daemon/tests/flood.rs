//! Flood isolation at the daemon level (FR-SESS-009, NFR-PERF-04: 20 sessions, one flooding at
//! full speed, the others' echo latency p99 at most 10 ms) and the 20-session scenario without a
//! UI (`docs/12` WP-06 exit criteria), against a real `ferrumd` and real PTYs.
//!
//! The latency gate is absolute here (NFR-PERF-04); `cargo xtask flood --against <rev>` runs it
//! against the daemon of an earlier commit on the same machine as well and compares the two
//! (`docs/08` §8), reading what this test writes to `FERRUM_FLOOD_REPORT`.
//!
//! The other half of the requirement, the window's frame rate while it shows the flooding session,
//! needs the real `ferrum`, so only `xtask` runs it (`the_window_shows_the_flood`).

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stderr,
    clippy::print_stdout,
    reason = "test code; the measured latencies are printed into the test log"
)]

#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::time::{Duration, Instant};

use ferrum_proto::{ClientMessage, DaemonMessage, SessionEvent, SessionId, Text};
use harness::{Client, Home, kill};
use ui_process::{
    start_ui, times_in_view, ui_executable, wait_for_ui_session, wait_ui_exit, write_script,
};

/// The session child (see `support/helper.rs`); ignored when run directly.
#[test]
#[ignore = "the session child of the daemon tests, started by ferrumd"]
fn helper_child() {
    helper::run_if_child();
}

/// Sessions of the scenario (NFR-PERF-04).
const SESSIONS: usize = 20;
/// Echo round trips measured per run; `cargo xtask flood` asks for more
/// (`FERRUM_FLOOD_SAMPLES`), so its comparison rests on a steadier p50 (Q-34).
const SAMPLES: usize = 200;
const SAMPLES_VAR: &str = "FERRUM_FLOOD_SAMPLES";
/// NFR-PERF-04: the other sessions' echo latency p99.
const ECHO_P99: Duration = Duration::from_millis(10);
/// Title marks the throughput is computed from (every `FLOOD_MARK_BYTES`).
const THROUGHPUT_MARKS: usize = 4;
/// Where the measurement goes for `cargo xtask flood`.
const REPORT_VAR: &str = "FERRUM_FLOOD_REPORT";
/// Frames of a part, 10 s at 60 a second, and the parts timed while the window shows the flood,
/// after [`FIRST_FRAMES`].
const FRAMES: usize = 600;
const PARTS: usize = 3;
/// How long the window may take for all of them, twice, at half the rate.
const WATCH: Duration = Duration::from_secs(180);
/// *Split right* on this platform (`ferrum-ui` `action/table.rs`).
const SPLIT_RIGHT: &str = if cfg!(target_os = "macos") { "Cmd+D" } else { "Ctrl+Shift+D" };
/// Frames before them, among them those from before the flood.
const FIRST_FRAMES: usize = 60;

fn start_sessions(client: &mut Client, home: &Home) -> Vec<SessionId> {
    let project = client.create_project(&home.dir("data"));
    let sessions: Vec<SessionId> = (0..SESSIONS).map(|_| client.create_session(project)).collect();
    for &session in &sessions {
        client.attach(session, 0);
        client.wait_text(session, "READY", |text| text.contains("READY"));
    }
    sessions
}

/// Echo latencies (keystroke sent to the echoed text received) of `SAMPLES` round trips over
/// `sessions`, sorted. A round is one person's step in one session: a line and its echo
/// (measured), the program's answer, then a second line whose answer the daemon sends in
/// the next frame interval, no earlier than half of one after the first frame (`docs/02` §4: at
/// most one frame per interval and session). So every wait is on a daemon event, nothing on the test's clock, and a session
/// is typed into again only after its frames are intervals old, as with a person
/// typing in 19 sessions in turn.
fn echo_latencies(client: &mut Client, sessions: &[SessionId], tag: &str) -> Vec<Duration> {
    let samples = samples();
    let mut latencies = Vec::with_capacity(samples);
    for round in 0..samples {
        let session = sessions[round % sessions.len()];
        // Fixed width, so no token is a prefix of another.
        let marker = format!("{tag}{round:04}#");
        let start = Instant::now();
        client.type_line(session, &marker);
        client.wait_text(session, &marker, |text| text.contains(&marker));
        latencies.push(start.elapsed());
        let answer = format!("OUT:{marker}");
        client.wait_text(session, &answer, |text| text.contains(&answer));
        let next = format!("{tag}{round:04}=");
        client.type_line(session, &next);
        let paced = format!("OUT:{next}");
        client.wait_text(session, &paced, |text| text.contains(&paced));
    }
    latencies.sort();
    latencies
}

fn samples() -> usize {
    std::env::var(SAMPLES_VAR).ok().and_then(|value| value.parse().ok()).unwrap_or(SAMPLES)
}

fn percentile(sorted: &[Duration], per_mille: usize) -> Duration {
    sorted[(sorted.len() * per_mille / 1_000).min(sorted.len() - 1)]
}

/// Marks of the flood seen so far: `(mark, arrival)`.
fn flood_marks(client: &Client, flooder: SessionId) -> Vec<(u64, Instant)> {
    client
        .titles
        .iter()
        .filter(|(session, _, _)| *session == flooder)
        .filter_map(|(_, title, at)| Some((title.strip_prefix("flood-")?.parse().ok()?, *at)))
        .collect()
}

/// Bytes per second the daemon takes from the flooding session, from [`THROUGHPUT_MARKS`]
/// marks (the flood never stops, so this also shows it ran through the measurement).
fn flood_throughput(client: &mut Client, flooder: SessionId) -> Option<f64> {
    client.pump_until("the flood's title marks", |c| {
        flood_marks(c, flooder).len() >= THROUGHPUT_MARKS
    });
    let marks = flood_marks(client, flooder);
    let (&(first, start), &(last, end)) = (marks.first()?, marks.last()?);
    let seconds = end.checked_duration_since(start)?.as_secs_f64();
    let mib = u32::try_from((last - first) * (helper::FLOOD_MARK_BYTES as u64 >> 20)).ok()?;
    let bytes = f64::from(mib) * f64::from(1_u32 << 20);
    (seconds > 0.0).then(|| bytes / seconds)
}

/// Starts the flood in the hidden first session and waits until it runs.
fn start_flood(client: &mut Client, flooder: SessionId) {
    // The flooding session runs hidden, as a background session does (docs/03 §1).
    client.send(&ClientMessage::Detach { session_id: flooder });
    client.type_line(flooder, "flood");
    client.wait_for("the flood", |m| {
        matches!(m, DaemonMessage::SessionEvent { session_id, event: SessionEvent::Activity } if *session_id == flooder)
    });
}

fn report(quiet: &[Duration], busy: &[Duration], throughput: Option<f64>) {
    let (p50, p99) = (percentile(busy, 500), percentile(busy, 990));
    let mib = throughput.map(|bytes| bytes / f64::from(1_u32 << 20));
    eprintln!(
        "NFR-PERF-04 echo latency over {} round trips, 19 sessions: quiet p50 {:?} p99 \
         {:?}; with one session flooding p50 {p50:?} p99 {p99:?}; flood {mib:.1?} MiB/s",
        samples(),
        percentile(quiet, 500),
        percentile(quiet, 990),
    );
    if let Some(path) = std::env::var_os(REPORT_VAR) {
        let (p50_ns, p99_ns) = (p50.as_nanos(), p99.as_nanos());
        let text =
            format!("p50_ns {p50_ns}\np99_ns {p99_ns}\nthroughput {}\n", throughput.unwrap_or(0.0));
        std::fs::write(path, text).unwrap();
    }
}

#[test]
fn a_flooding_session_does_not_delay_the_other_nineteen() {
    let home = Home::new("flood");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let sessions = start_sessions(&mut client, &home);
    let (&flooder, others) = sessions.split_first().unwrap();
    let quiet = echo_latencies(&mut client, others, "q");
    start_flood(&mut client, flooder);
    let busy = echo_latencies(&mut client, others, "f");
    let throughput = flood_throughput(&mut client, flooder);
    report(&quiet, &busy, throughput);
    let p99 = percentile(&busy, 990);
    assert!(throughput.is_some(), "the flood's throughput could not be measured");
    assert!(p99 <= ECHO_P99, "p99 {p99:?} with a flooding session is above {ECHO_P99:?}");
    kill(&mut daemon);
}

/// Detaches every session, then makes a round trip, after which no frame may arrive.
fn hide_all(client: &mut Client, sessions: &[SessionId]) {
    for &session in sessions {
        client.send(&ClientMessage::Detach { session_id: session });
    }
    let last = *sessions.last().unwrap();
    client.send(&ClientMessage::RenameSession { session_id: last, name: Text::new("hidden") });
    client.wait_for("the rename", |m| {
        matches!(m, DaemonMessage::SessionEvent { event: SessionEvent::Renamed(_), .. })
    });
    client.frames.clear();
}

/// Waits until every session reported the title `done-<index>`.
fn wait_titles(client: &mut Client, sessions: &[SessionId]) {
    let expected: Vec<String> = (0..sessions.len()).map(|index| format!("done-{index}")).collect();
    let is_done = |client: &Client, index: usize| {
        client.titles.iter().any(|(s, title, _)| *s == sessions[index] && *title == expected[index])
    };
    client.pump_until("every session's title", |c| {
        (0..sessions.len()).all(|index| is_done(c, index))
    });
}

#[test]
fn twenty_sessions_run_without_a_ui() {
    let home = Home::new("twenty");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let sessions = start_sessions(&mut client, &home);
    hide_all(&mut client, &sessions);
    for (index, &session) in sessions.iter().enumerate() {
        client.type_line(session, "lines 3000");
        client.type_line(session, &format!("title done-{index}"));
    }
    wait_titles(&mut client, &sessions);
    // Hidden sessions report through session events only (docs/02 §4).
    assert!(client.frames.is_empty(), "hidden sessions sent frames: {:?}", client.frames);
    let last = *sessions.last().unwrap();
    client.mirrors.remove(&last);
    client.attach(last, 3_100);
    client.wait_text(last, "DONE3000", |text| text.contains("DONE3000"));
    client.pump_until("the history rows", |c| c.mirrors[&last].is_complete());
    let text = client.mirrors[&last].text();
    assert!(text.contains("LINE10\n"), "the history of a hidden session was kept");
    kill(&mut daemon);
}

/// Frames a second of the median part, and the longest time between two frames, of the times (µs)
/// the window wrote. The median, so another program on the machine cannot decide it in one
/// moment, and one good moment cannot either.
fn frame_rate(times: &str) -> (f64, Duration) {
    let times = times_in_view(times);
    let flooded = &times[FIRST_FRAMES..];
    assert_eq!(flooded.len(), PARTS * FRAMES + 1, "the window timed too few frames");
    let longest = flooded.windows(2).map(|pair| pair[1] - pair[0]).max().unwrap();
    let mut rates: Vec<f64> =
        (0..PARTS).map(|part| rate(&flooded[part * FRAMES..=(part + 1) * FRAMES])).collect();
    eprintln!("NFR-PERF-04 window: {FRAMES} frames at {rates:.3?} a second");
    rates.sort_by(f64::total_cmp);
    (rates[PARTS / 2], Duration::from_micros(longest))
}

/// Frames a second of the frames at `times` (µs): the slope of the line that is nearest to all of
/// them (least squares). A count between the first and the last one would move by more than the
/// daemon's 60.002 is above the limit when one of the two is a few milliseconds late.
fn rate(times: &[u64]) -> f64 {
    let number = |n: usize| f64::from(u32::try_from(n).unwrap());
    let middle = number(times.len() - 1) / 2.0;
    let (mut frames, mut micros) = (0.0, 0.0);
    for (n, at) in times.iter().enumerate() {
        let from_middle = number(n) - middle;
        frames += from_middle * from_middle;
        micros += from_middle * Duration::from_micros(at - times[0]).as_secs_f64();
    }
    frames / micros
}

/// A frame every 16 690 µs is 59.92 a second, and one lost frame of 600 is seen too.
#[test]
fn a_rate_below_60_is_below_60() {
    let every = |micros: u64, late: fn(u64) -> u64| {
        let frames = u64::try_from(FIRST_FRAMES + PARTS * FRAMES).unwrap();
        let times = (0..=frames).map(|n| format!("{}\n", n * micros + late(n)));
        frame_rate(&times.collect::<String>()).0
    };
    assert!(every(16_666, |_| 0) >= 60.0);
    assert!(every(16_666, |n| (n * 7_919) % 5_000) >= 60.0, "each up to 5 ms late");
    assert!(every(16_667, |_| 0) < 60.0);
    assert!((59.91..59.93).contains(&every(16_690, |_| 0)));
    let lost = |n: u64| if n % 600 > 300 { 16_666 * (n / 600 + 1) } else { 16_666 * (n / 600) };
    assert!(every(16_666, lost) < 60.0, "one frame of each part was lost");
}

#[test]
#[should_panic(expected = "the window was covered")]
fn times_of_a_covered_window_are_no_measurement() {
    let _times = times_in_view("638\n8878067\n3040\ncovered\n");
}

#[test]
#[ignore = "the frame rate of NFR-PERF-04, run by cargo xtask flood with a release ferrum"]
fn the_window_shows_the_flood() {
    let home = Home::new("fps");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    // With the focus, then beside the focused pane of a quiet session: those frames wait their turn.
    let times = [home.dir("frames.txt"), home.dir("frames-beside.txt")];
    let [focused, beside] = times.each_ref().map(|path| {
        format!("pane-frames {} {}", FIRST_FRAMES + PARTS * FRAMES + 1, path.display())
    });
    let steps = [
        "quick-terminal".to_owned(),
        "wait-text READY".to_owned(),
        "wait-text F0".to_owned(),
        focused,
        format!("chord {SPLIT_RIGHT}"),
        "wait-text READY".to_owned(),
        beside,
        "quit".to_owned(),
    ];
    let script = write_script(&home, &steps);
    let mut ui = start_ui(&ui_executable(), &home, &home.run_dir(), &script);
    let (project, flooder) = wait_for_ui_session(&mut client);
    for _ in 1..SESSIONS {
        let session = client.create_session(project);
        client.attach(session, 0);
        client.wait_text(session, "READY", |text| text.contains("READY"));
    }
    client.type_line(flooder, "flood");
    wait_ui_exit(&mut ui, &home, WATCH);
    let rates = times.map(|path| frame_rate(&std::fs::read_to_string(path).unwrap()));
    for (name, (rate, longest)) in ["focused", "beside the focus"].iter().zip(rates) {
        eprintln!("NFR-PERF-04 window, {name}: {rate:.3} frames/s, longest wait {longest:?}");
    }
    let rate = rates[0].0.min(rates[1].0);
    if let Some(path) = std::env::var_os(REPORT_VAR) {
        std::fs::write(path, format!("fps {rate}\n")).unwrap();
    }
    kill(&mut daemon);
}
