//! `cargo xtask memcheck` (ADR 0022, `docs/12` WP-08): the reference scenario of `docs/03` §1
//! with both processes, `ferrum` and `ferrumd`, against the 50 MB gate (`NFR-MEM-01`,
//! `AC-MEM-01`), on the three OS, each with its own metric (`docs/03` §6), and the UI's process
//! base with the accounting of `docs/03` §2 (the window surface and the glyph cache counted on
//! their own lines).
//!
//! Scenario: the UI starts on an empty daemon, creates its project and first session and shows
//! it (one visible session, `docs/03` §1: 1 to 4 visible); the test adds nine hidden sessions
//! and every session prints 12 000 lines of the reference fixture mix (`fixtures/output/`,
//! seeds 1 to 10) at 200×55, the visible one while the UI paints it; after 10 s of idleness both
//! processes are read with the metric of `docs/03` §1 (PSS, `phys_footprint`, Private Working
//! Set). The window is the reference 1440×900 at 1x, or at the display's own scale of 1.5 or more
//! with `--hidpi`: a run at another scale, or whose window was covered, is void and fails.
//!
//! A number is the median of the samples of [`SAMPLED`], for each process: while the cursor blinks
//! macOS counts one more buffer of the window for less than half of the time, so one sample can be
//! off by 5.2 MB either way. The highest sample is printed too.
//!
//! `--idle` (`AC-MEM-02`) measures the two processes with one empty session, and `--release`
//! (`AC-MEM-03`) what comes back when nine of the ten loaded sessions close.
//!
//! The UI runs a test script (`ui_script`): after the first frame it writes its startup memory
//! report (`report`: the process at each startup stage, the surface and the glyph cache) and
//! signals the test through the session's helper (a title); once the test has filled every
//! session it waits for the test's mark in its pane, minimizes the window and samples it hidden
//! (its surface released, `docs/03` §5), restores it, samples it painted again and signals; after
//! the measurement it writes the report again and signals once more.
//! The test waits for those titles, never for a time. The tests are run by `xtask` against
//! release builds (`FERRUM_TEST_FERRUM`, `FERRUM_TEST_FERRUMD`), never in the ordinary test run.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "test code; the measurement is printed for xtask"
)]

#[path = "../../../fixtures/output/output.rs"]
mod fixture;
#[path = "support/harness.rs"]
mod harness;
#[path = "support/helper.rs"]
mod helper;
#[path = "support/memory.rs"]
mod memory;
#[path = "support/ui_process.rs"]
mod ui_process;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ferrum_proto::{
    ClientMessage, DaemonMessage, ProjectId, SessionEvent, SessionId, Text, Viewport,
};
use harness::{Client, Guard, Home, kill};
use memory::Measured;
use ui_process::{start_ui, ui_executable, wait_for_title_in, wait_for_ui_session, write_script};

/// The session child, with the `fixture <seed> <lines>` command; ignored when run directly.
#[test]
#[ignore = "the session child of the memcheck tests, started by ferrumd"]
fn helper_child() {
    helper::run_if_child_with(fixture_command);
}

/// Prints `lines` logical lines of the reference fixture, then sets the title `fixture-done`.
fn fixture_command(line: &str, out: &mut dyn Write) -> Option<std::io::Result<()>> {
    let rest = line.strip_prefix("fixture ")?;
    let (seed, lines) = rest.split_once(' ')?;
    let (seed, lines): (u64, usize) = (seed.parse().ok()?, lines.parse().ok()?);
    let (rows, _) = fixture::Fixture::rows(seed, fixture::Profile::Mixed, usize::from(COLS), lines);
    let mut buffer = Vec::new();
    let written = fixture::stream::write_rows(&rows, &mut buffer)
        .and_then(|()| out.write_all(&buffer))
        .and_then(|()| out.write_all(b"\x1b]2;fixture-done\x07"))
        .and_then(|()| out.flush());
    Some(written)
}

/// The reference window's grid (`docs/03` §1: about 200×55).
const COLS: u16 = 200;
const VIEWPORT: Viewport = Viewport { cols: COLS, rows: 55 };
/// Sessions and lines fed (`docs/03` §1).
const SESSIONS: u64 = 10;
const FED_LINES: usize = 12_000;
/// Steady state: 10 s of idleness after the fill. This is part of the measurement's definition
/// (`docs/03` §1, "State"), not a synchronization: every step before it waits for an event.
const IDLE: Duration = Duration::from_secs(10);
/// `AC-MEM-01`: fail at 50 MB, warn at 45 MB (`docs/03` §1).
const GATE_BYTES: u64 = 50_000_000;
const WARN_BYTES: u64 = 45_000_000;
/// `AC-MEM-04`: from a scale of 1.5, the total without the window surface (`docs/03` §1).
const HIDPI_PERCENT: u64 = 150;
const HIDPI_GATE_BYTES: u64 = 42_000_000;
/// A buffer of the reference window at 1x: 1440×900 pixels of 4 bytes.
const SURFACE_BYTES_AT_1X: u64 = 1_440 * 900 * 4;
/// `AC-MEM-02`: one empty session.
const IDLE_UI_GATE_BYTES: u64 = 22_000_000;
const IDLE_DAEMON_GATE_BYTES: u64 = 8_000_000;
/// `AC-MEM-03`: how much of the closed sessions' share is back, and when.
const RETURN_PERCENT: u64 = 70;
const RETURN_WITHIN: Duration = Duration::from_secs(10);
/// The longest that freed memory may wait (`docs/03` §3 rule 7: once per 30 s), and a second.
const RELEASED: Duration = Duration::from_secs(31);
/// For how long both processes are sampled, and the least time between two samples.
const SAMPLED: Duration = Duration::from_secs(5);
const SAMPLE_EVERY: Duration = Duration::from_millis(100);
/// Fewest samples for a median (reading the counters takes Windows about a second).
const MIN_SAMPLES: usize = 3;
/// Set by `cargo xtask memcheck --hidpi`: the display must have that scale.
const HIDPI_VAR: &str = "FERRUM_TEST_HIDPI";
/// Fill one session: a long fixture at test speed.
const FILL_DEADLINE: Duration = Duration::from_secs(180);
/// Titles the UI's script makes the visible session's helper set: after its first report
/// (startup), once the window is restored in the filled scenario, and after its last report.
const STARTUP_TITLE: &str = "ui-startup-reported";
const FILLED_TITLE: &str = "ui-filled-restored";
const MEASURED_TITLE: &str = "ui-measured-reported";
/// What the test types into the visible session once every fixture is printed, and after the
/// measurement; the helper answers `OUT:<mark>`, which the UI's script waits for in its pane.
const FILLED_MARK: &str = "scenario-filled";
const MEASURED_MARK: &str = "scenario-measured";

/// The UI's script: report after the first frame (the helper's `READY` painted), signal; wait
/// for the filled scenario, minimize and restore (each sampled), signal; then as [`idle_script`].
fn ui_script(startup: &Path, end: &Path) -> Vec<String> {
    let mut steps = idle_script(startup, end);
    let filled = [
        format!("wait-text OUT:{FILLED_MARK}"),
        "minimize".to_owned(),
        "restore".to_owned(),
        format!("type title {FILLED_TITLE}"),
        "key Enter".to_owned(),
    ];
    let measured = steps.len() - 4;
    steps.splice(measured..measured, filled);
    steps
}

/// The script of a window left as it is: report after the first frame, signal; wait for the end
/// of the measurement, report again, signal.
fn idle_script(startup: &Path, end: &Path) -> Vec<String> {
    vec![
        "quick-terminal".to_owned(),
        "wait-text READY".to_owned(),
        format!("report {}", startup.display()),
        format!("type title {STARTUP_TITLE}"),
        "key Enter".to_owned(),
        format!("wait-text OUT:{MEASURED_MARK}"),
        format!("report {}", end.display()),
        format!("type title {MEASURED_TITLE}"),
        "key Enter".to_owned(),
    ]
}

/// The UI's memory report (`ferrum-app` `script.rs`, step `report`): `<Line> <bytes>` lines.
fn report_value(report: &str, line: &str) -> u64 {
    report_line(report, line)
        .unwrap_or_else(|| panic!("the UI's report has no `{line}` line:\n{report}"))
}

/// A line the report has only when the window manager acted (`minimize`, `restore`).
fn report_line(report: &str, line: &str) -> Option<u64> {
    report.lines().find_map(|l| l.strip_prefix(line)?.strip_prefix(' ')?.trim().parse().ok())
}

fn or_none(value: Option<u64>) -> String {
    value.map_or_else(|| "none (the window manager did not act)".to_owned(), |v| v.to_string())
}

/// Prints the UI's startup memory with the `docs/03` §2 accounting: the process base is the
/// process after its first frame without the window surface and the glyph cache, which the
/// budget counts on their own lines; the two lines when the scenario is filled; and the whole
/// process minimized (surface released) and restored, in the filled scenario.
fn print_ui_base(startup: &Path, filled: &str, metric: &str) {
    let startup = std::fs::read_to_string(startup).unwrap();
    let first_frame = report_value(&startup, "FirstFrame");
    let (surface, glyphs) =
        (report_value(&startup, "Surface"), report_value(&startup, "GlyphCache"));
    println!(
        "UI-BASE ({metric}, bytes) before_window={} window_created={} first_frame={first_frame} \
         surface={surface} glyph_cache={glyphs} base_excl_surface_and_glyphs={}; filled scenario: \
         surface={} glyph_cache={} minimized={} restored={}",
        report_value(&startup, "BeforeWindow"),
        report_value(&startup, "WindowCreated"),
        first_frame.saturating_sub(surface + glyphs),
        report_value(filled, "Surface"),
        report_value(filled, "GlyphCache"),
        or_none(report_line(filled, "Minimized")),
        or_none(report_line(filled, "Restored")),
    );
}

/// Whether the measured window is the one the mode is about: in view (a covered one has given its
/// surface back, and its memory is not that of a window in view) and at the mode's scale.
fn check_window(report: &str, is_hidpi: bool) -> Result<(), String> {
    let scale = report_value(report, "ScalePercent");
    if report_value(report, "Surface") == 0 {
        return Err("the window was covered: run it again".to_owned());
    }
    let is_right = if is_hidpi { scale >= HIDPI_PERCENT } else { scale == 100 };
    is_right.then_some(()).ok_or_else(|| format!("nothing was measured: the scale is {scale} %"))
}

#[test]
fn a_covered_window_or_another_scale_is_no_measurement() {
    let report = |scale: u64, surface: u64| format!("ScalePercent {scale}\nSurface {surface}\n");
    assert!(check_window(&report(100, 1), false).is_ok());
    assert!(check_window(&report(200, 1), true).is_ok());
    for (scale, surface, is_hidpi) in
        [(100, 0, false), (200, 0, true), (200, 1, false), (100, 1, true)]
    {
        assert!(check_window(&report(scale, surface), is_hidpi).is_err(), "{scale} {surface}");
    }
}

/// Prints both numbers of `docs/03` §1 and holds the gate of the window's scale: the total
/// (`AC-MEM-01`), or the total without the window surface on a `HiDPI` display (`AC-MEM-04`).
fn check_gate(filled: &str, combined: u64) {
    let scale = report_value(filled, "ScalePercent");
    // One buffer at most: the report also counts spare ones, which are not charged at rest.
    let buffer = SURFACE_BYTES_AT_1X * scale * scale / 10_000;
    let without_surface = combined - report_value(filled, "Surface").min(buffer);
    println!(
        "MEMCHECK scale {scale} %: combined {combined} bytes, without the window surface \
         {without_surface} bytes"
    );
    if scale >= HIDPI_PERCENT {
        assert!(without_surface < HIDPI_GATE_BYTES, "AC-MEM-04: 42 MB or more without the surface");
        return;
    }
    if combined >= WARN_BYTES {
        println!("MEMCHECK WARNING: combined memory at or above {WARN_BYTES} bytes");
    }
    assert!(combined < GATE_BYTES, "AC-MEM-01: combined memory at or above 50 MB");
}

/// The median of what one process held, and the most.
struct Held {
    median: u64,
    most: u64,
    metric: &'static str,
}

impl Held {
    fn of(mut samples: Vec<Measured>) -> Self {
        assert!(samples.len() >= MIN_SAMPLES, "{} samples are no measurement", samples.len());
        samples.sort_unstable_by_key(|sample| sample.bytes);
        let (middle, last) = (samples.get(samples.len() / 2).unwrap(), samples.last().unwrap());
        Self { median: middle.bytes, most: last.bytes, metric: middle.metric }
    }
}

#[test]
fn one_buffer_more_for_part_of_the_time_changes_no_result() {
    let samples = [29, 23, 23, 29, 23, 23, 29, 23, 23, 29];
    let held = Held::of(samples.map(|bytes| Measured { bytes, metric: "" }).into());
    assert_eq!((held.median, held.most), (23, 29));
}

/// Waits for the session's helper, then makes it print the fixture of `seed`.
fn fill(client: &mut Client, session: SessionId, seed: u64) {
    client.attach_at(session, 0, VIEWPORT);
    client.wait_text(session, "READY", |text| text.contains("READY"));
    client.send(&ClientMessage::Detach { session_id: session });
    client.type_line(session, &format!("fixture {seed} {FED_LINES}"));
}

fn wait_filled(client: &mut Client, sessions: &[SessionId]) {
    let done = Text::new("fixture-done");
    let start = Instant::now();
    let mut left: Vec<SessionId> = sessions.to_vec();
    while !left.is_empty() {
        let wait = FILL_DEADLINE.checked_sub(start.elapsed()).unwrap_or_default();
        let message = client.next_message(wait).expect("the fixtures did not finish");
        if let DaemonMessage::SessionEvent { session_id, event: SessionEvent::Title(title) } =
            &message
            && *title == done
        {
            left.retain(|id| id != session_id);
        }
    }
}

/// Both processes, the test's client and the session the UI made and shows.
struct Scene {
    home: Home,
    daemon: Guard,
    ui: Guard,
    client: Client,
    project: ProjectId,
    shown: SessionId,
    startup: PathBuf,
    end: PathBuf,
}

impl Scene {
    /// Starts both; returns once the UI painted its session and reported its startup memory.
    fn start(name: &str, steps: fn(&Path, &Path) -> Vec<String>) -> Self {
        let home = Home::new(name);
        let daemon = home.start_daemon();
        let mut client = home.connect();
        let (startup, end) = (home.dir("report-startup.txt"), home.dir("report-end.txt"));
        let script = write_script(&home, &steps(&startup, &end));
        let ui = start_ui(&ui_executable(), &home, &home.run_dir(), &script);
        let (project, shown) = wait_for_ui_session(&mut client);
        wait_for_title_in(&home, &mut client, (shown, STARTUP_TITLE));
        Self { home, daemon, ui, client, project, shown, startup, end }
    }

    /// Creates the hidden sessions.
    fn add_sessions(&mut self) -> Vec<SessionId> {
        (1..SESSIONS).map(|_| self.client.create_session(self.project)).collect()
    }

    /// The memory of both processes from `idle` on, for [`SAMPLED`]: (UI, daemon).
    fn measure(&mut self, idle: Duration) -> (Held, Held) {
        let from = Instant::now() + idle;
        self.client.drain_until(from);
        let (mut ui, mut daemon) = (Vec::new(), Vec::new());
        while from.elapsed() < SAMPLED {
            ui.push(memory::process_memory(self.ui.id()));
            daemon.push(memory::process_memory(self.daemon.id()));
            self.client.drain_until(Instant::now() + SAMPLE_EVERY);
        }
        (Held::of(ui), Held::of(daemon))
    }

    /// The UI's report of now, after a measurement, which is void with another window than the
    /// one it is about ([`check_window`]).
    fn window(&mut self) -> String {
        self.client.type_line(self.shown, MEASURED_MARK);
        wait_for_title_in(&self.home, &mut self.client, (self.shown, MEASURED_TITLE));
        let report = std::fs::read_to_string(&self.end).unwrap();
        check_window(&report, std::env::var_os(HIDPI_VAR).is_some()).unwrap();
        report
    }

    fn end(mut self) {
        kill(&mut self.ui);
        kill(&mut self.daemon);
    }
}

#[test]
#[ignore = "the reference-scenario measurement run by cargo xtask memcheck"]
fn ui_and_daemon_memory_in_the_reference_scenario() {
    let mut scene = Scene::start("memui", ui_script);
    let mut sessions = vec![scene.shown];
    sessions.extend(scene.add_sessions());
    for (seed, &session) in (1..).zip(&sessions) {
        fill(&mut scene.client, session, seed);
    }
    wait_filled(&mut scene.client, &sessions);
    scene.client.type_line(scene.shown, FILLED_MARK);
    wait_for_title_in(&scene.home, &mut scene.client, (scene.shown, FILLED_TITLE));
    let (ui, daemon) = scene.measure(IDLE);
    let window = scene.window();
    let combined = ui.median + daemon.median;
    println!(
        "MEMCHECK ui {} bytes (most {}), daemon {} bytes (most {}), combined {combined} bytes ({})",
        ui.median, ui.most, daemon.median, daemon.most, ui.metric
    );
    print_ui_base(&scene.startup, &window, ui.metric);
    scene.end();
    check_gate(&window, combined);
}

/// `AC-MEM-02`: both processes with one empty session.
#[test]
#[ignore = "the idle measurement run by cargo xtask memcheck --idle"]
fn idle_memory_with_one_empty_session() {
    let mut scene = Scene::start("memidle", idle_script);
    let (ui, daemon) = scene.measure(IDLE);
    let window = scene.window();
    // An active window costs macOS about 2 MB more than one behind another app.
    println!(
        "MEMCHECK idle, scale {} %, focused {}, surface {}: ui {} bytes (most {}, gate \
         {IDLE_UI_GATE_BYTES}), daemon {} bytes (gate {IDLE_DAEMON_GATE_BYTES}) ({})",
        report_value(&window, "ScalePercent"),
        report_value(&window, "Focused"),
        report_value(&window, "Surface"),
        ui.median,
        ui.most,
        daemon.median,
        ui.metric
    );
    scene.end();
    assert!(
        daemon.median < IDLE_DAEMON_GATE_BYTES,
        "AC-MEM-02: the idle daemon is at 8 MB or more"
    );
    assert!(ui.median < IDLE_UI_GATE_BYTES, "AC-MEM-02: the idle UI is at 22 MB or more");
}

/// `AC-MEM-03`: nine of ten loaded sessions close. Their share is what the two processes grew by
/// when the nine were loaded beside the first.
///
/// The hard case is a release shortly before they close, since rule 7 lets glibc's `malloc_trim`
/// run once in 30 s only. So an empty session closes first, once any earlier release is older
/// than that: its release is over when the ten are measured, and on Linux the nine get none.
#[test]
#[ignore = "the measurement of returned memory run by cargo xtask memcheck --release"]
fn memory_returns_after_closing_nine_of_ten_sessions() {
    let mut scene = Scene::start("memback", idle_script);
    let total = |(ui, daemon): (Held, Held)| ui.median + daemon.median;
    fill(&mut scene.client, scene.shown, 1);
    wait_filled(&mut scene.client, &[scene.shown]);
    let one = total(scene.measure(RELEASED));
    let others = scene.add_sessions();
    for (seed, &session) in (2..).zip(&others) {
        fill(&mut scene.client, session, seed);
    }
    wait_filled(&mut scene.client, &others);
    let empty = scene.client.create_session(scene.project);
    scene.client.drain_until(Instant::now() + RELEASED * 2);
    scene.client.send(&ClientMessage::CloseSession { session_id: empty });
    let ten = total(scene.measure(Duration::from_secs(2)));
    for &session_id in &others {
        scene.client.send(&ClientMessage::CloseSession { session_id });
    }
    let (ui, daemon) = scene.measure(RETURN_WITHIN.checked_sub(SAMPLED).unwrap());
    let (metric, closed) = (ui.metric, total((ui, daemon)));
    let (share, returned) = (ten.saturating_sub(one), ten.saturating_sub(closed));
    let window = scene.window();
    println!(
        "MEMCHECK release, scale {} %, surface {}: one loaded session {one} bytes, \
         ten {ten}, nine closed {closed}: {returned} of their {share} bytes returned (gate \
         {RETURN_PERCENT} %) ({metric})",
        report_value(&window, "ScalePercent"),
        report_value(&window, "Surface"),
    );
    scene.end();
    assert!(share > 0, "the sessions took no memory: nothing was measured");
    assert!(returned * 100 >= share * RETURN_PERCENT, "AC-MEM-03: less than 70 % came back");
}
