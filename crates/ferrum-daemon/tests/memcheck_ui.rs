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
//! Set). The window is the reference 1440×900 at the scale of the display (Linux CI: Xvfb at 1.0)
//! or, on a Mac, the one `xtask` chooses; the scale is printed and decides the gate.
//!
//! The UI runs a test script (`ui_script`): after the first frame it writes its startup memory
//! report (`report`: the process at each startup stage, the surface and the glyph cache) and
//! signals the test through the session's helper (a title); once the test has filled every
//! session it waits for the test's mark in its pane, minimizes the window and samples it hidden
//! (its surface released, `docs/03` §5), restores it and samples it painted again, writes the
//! report again and signals again.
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
use std::path::Path;
use std::time::{Duration, Instant};

use ferrum_proto::{ClientMessage, DaemonMessage, SessionEvent, SessionId, Text, Viewport};
use harness::{Client, Home, kill};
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
/// Set by `cargo xtask memcheck --hidpi`: the display must have that scale.
const HIDPI_VAR: &str = "FERRUM_TEST_HIDPI";
/// Fill one session: a long fixture at test speed.
const FILL_DEADLINE: Duration = Duration::from_secs(180);
/// Titles the UI's script makes the visible session's helper set: after its first report
/// (startup), and after its last one (the scenario filled).
const STARTUP_TITLE: &str = "ui-startup-reported";
const FILLED_TITLE: &str = "ui-filled-reported";
/// What the test types into the visible session once every fixture is printed; the helper
/// answers `OUT:<mark>`, which the UI's script waits for in its pane.
const FILLED_MARK: &str = "scenario-filled";

/// The UI's script: report after the first frame (the helper's `READY` painted), signal; wait
/// for the filled scenario, minimize and restore (each sampled), report again, signal.
fn ui_script(startup: &Path, filled: &Path) -> Vec<String> {
    vec![
        "quick-terminal".to_owned(),
        "wait-text READY".to_owned(),
        format!("report {}", startup.display()),
        format!("type title {STARTUP_TITLE}"),
        "key Enter".to_owned(),
        format!("wait-text OUT:{FILLED_MARK}"),
        "minimize".to_owned(),
        "restore".to_owned(),
        format!("report {}", filled.display()),
        format!("type title {FILLED_TITLE}"),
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
fn print_ui_base(startup: &Path, filled: &Path, metric: &str) {
    let startup = std::fs::read_to_string(startup).unwrap();
    let filled = std::fs::read_to_string(filled).unwrap();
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
        report_value(&filled, "Surface"),
        report_value(&filled, "GlyphCache"),
        or_none(report_line(&filled, "Minimized")),
        or_none(report_line(&filled, "Restored")),
    );
}

/// Prints both numbers of `docs/03` §1 and holds the gate of the window's scale: the total
/// (`AC-MEM-01`), or the total without the window surface on a `HiDPI` display (`AC-MEM-04`).
fn check_gate(filled: &Path, combined: u64) {
    let filled = std::fs::read_to_string(filled).unwrap();
    let scale = report_value(&filled, "ScalePercent");
    // One buffer at most: the report also counts spare ones, which are not charged at rest.
    let buffer = SURFACE_BYTES_AT_1X * scale * scale / 10_000;
    let without_surface = combined - report_value(&filled, "Surface").min(buffer);
    println!(
        "MEMCHECK scale {scale} %: combined {combined} bytes, without the window surface \
         {without_surface} bytes"
    );
    if scale >= HIDPI_PERCENT {
        assert!(without_surface < HIDPI_GATE_BYTES, "AC-MEM-04: 42 MB or more without the surface");
        return;
    }
    assert!(std::env::var_os(HIDPI_VAR).is_none(), "--hidpi needs a display at 1.5 or more");
    if combined >= WARN_BYTES {
        println!("MEMCHECK WARNING: combined memory at or above {WARN_BYTES} bytes");
    }
    assert!(combined < GATE_BYTES, "AC-MEM-01: combined memory at or above 50 MB");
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

#[test]
#[ignore = "the reference-scenario measurement run by cargo xtask memcheck"]
fn ui_and_daemon_memory_in_the_reference_scenario() {
    let home = Home::new("memui");
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let (startup, filled) = (home.dir("report-startup.txt"), home.dir("report-filled.txt"));
    let script = write_script(&home, &ui_script(&startup, &filled));
    let mut ui = start_ui(&ui_executable(), &home, &home.run_dir(), &script);
    let (project, shown) = wait_for_ui_session(&mut client);
    wait_for_title_in(&home, &mut client, (shown, STARTUP_TITLE));
    let mut sessions = vec![shown];
    sessions.extend((1..SESSIONS).map(|_| client.create_session(project)));
    for (seed, &session) in (1..).zip(&sessions) {
        fill(&mut client, session, seed);
    }
    wait_filled(&mut client, &sessions);
    client.type_line(shown, FILLED_MARK);
    wait_for_title_in(&home, &mut client, (shown, FILLED_TITLE));
    client.drain_until(Instant::now() + IDLE);
    let ui_memory = memory::process_memory(ui.id());
    let daemon_memory = memory::process_memory(daemon.id());
    let combined = ui_memory.bytes + daemon_memory.bytes;
    println!(
        "MEMCHECK ui {} bytes, daemon {} bytes, combined {combined} bytes ({})",
        ui_memory.bytes, daemon_memory.bytes, ui_memory.metric
    );
    print_ui_base(&startup, &filled, ui_memory.metric);
    kill(&mut ui);
    kill(&mut daemon);
    check_gate(&filled, combined);
}
