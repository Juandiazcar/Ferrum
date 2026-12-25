//! `cargo xtask idle` (`NFR-PERF-06`, `AC-PERF-06`): an idle Ferrum does nothing at all. The real
//! `ferrum` and `ferrumd` with one session at rest are watched from outside: in 30 s without a
//! pause no thread of theirs is scheduled, which also makes the CPU 0.0 %.
//!
//! The states:
//! - the window in view, with a cursor that does not blink, as it does by default only while the
//!   window has the keyboard (the requirement excepts that);
//! - the window minimized, with the default settings;
//! - the daemon beside both, and with its session after the window is gone.
//!
//! The 30 s may begin later than the watch: what the work before armed (one return of freed memory
//! at most 30 s later) and what the system does to a window (the pointer over it, a change of the
//! desktop) are events, not timers. A timer of Ferrum's own comes back, so no 30 s would be free of
//! it. A run in which the window was covered instead of in view is void.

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

use activity::{Activity, activity};
use ferrum_config::{KeepSessions, Settings};
use ferrum_proto::SessionId;
use harness::{Client, Home, kill};
use ui_process::{start_ui, ui_executable, wait_for_title_in, wait_for_ui_session, write_script};

/// The session child; ignored when run directly.
#[test]
#[ignore = "the session child of the idle test, started by ferrumd"]
fn helper_child() {
    helper::run_if_child();
}

/// `AC-PERF-06`: how long nothing may happen.
const IDLE: Duration = Duration::from_secs(30);
/// Within what time those 30 s have to be found, and how often it is looked.
const WATCH: Duration = Duration::from_secs(240);
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// 0.0 % of a CPU: below half of the last digit.
const MAX_CPU_SHARE: f64 = 0.000_5;
/// Titles the script makes the session's helper set: at rest, and after its report.
const REST_TITLE: &str = "ui-at-rest";
const REPORT_TITLE: &str = "ui-reported";
/// What the test types after the watch.
const DONE_MARK: &str = "watched";

/// Waits for [`IDLE`] in which the processes `pids` do nothing, each with a name; fails after
/// [`WATCH`]. One in the middle of something starts all of them again.
fn wait_for_rest(state: &str, pids: &[(&str, u32)]) {
    let look = || pids.iter().map(|&(_, pid)| activity(pid)).collect::<Vec<Activity>>();
    let start = Instant::now();
    let (mut since, mut first) = (Instant::now(), look());
    loop {
        std::thread::sleep(LOOK_EVERY);
        let now = look();
        let rested = since.elapsed();
        if now.iter().zip(&first).any(|(now, first)| now.switches != first.switches) {
            for ((name, _), (now, first)) in pids.iter().zip(now.iter().zip(&first)) {
                let times = now.switches.abs_diff(first.switches);
                println!("IDLE {state}: {name} woke {times} times in {rested:.0?}");
            }
            assert!(start.elapsed() < WATCH, "AC-PERF-06: {state}: no 30 s without a wake-up");
            (since, first) = (Instant::now(), now);
        } else if rested >= IDLE {
            for ((name, _), (now, first)) in pids.iter().zip(now.iter().zip(&first)) {
                let share = now.cpu.saturating_sub(first.cpu).as_secs_f64() / rested.as_secs_f64();
                println!(
                    "IDLE {state}: {name} 0 wake-ups, {:.2} % CPU in {rested:.0?}",
                    share * 100.0
                );
                assert!(share < MAX_CPU_SHARE, "AC-PERF-06: {state}: {name} used the CPU");
            }
            return;
        }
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

/// Watches a window after `steps` and the daemon, then the daemon alone; returns the UI's report.
fn watch(state: &str, steps: &[&str], settings: impl FnOnce(&mut Settings)) -> String {
    let home = Home::new("idle");
    home.write_settings(settings);
    let mut daemon = home.start_daemon();
    let mut client = home.connect();
    let report = home.dir("report.txt");
    let mut ui = start_ui(&ui_executable(), &home, &home.run_dir(), &script(&home, steps, &report));
    let (_, session) = wait_for_ui_session(&mut client);
    wait_for_title_in(&home, &mut client, (session, REST_TITLE));
    wait_for_rest(state, &[("window", ui.id()), ("daemon", daemon.id())]);
    let text = report_after(&home, &mut client, session, &report);
    kill(&mut ui);
    drop(client);
    wait_for_rest(&format!("{state}, then no window"), &[("daemon", daemon.id())]);
    kill(&mut daemon);
    text
}

fn report_after(home: &Home, client: &mut Client, session: SessionId, report: &Path) -> String {
    client.type_line(session, DONE_MARK);
    wait_for_title_in(home, client, (session, REPORT_TITLE));
    std::fs::read_to_string(report).unwrap()
}

fn value(report: &str, line: &str) -> Option<u64> {
    report.lines().find_map(|l| l.strip_prefix(line)?.strip_prefix(' ')?.trim().parse().ok())
}

#[test]
#[ignore = "the AC-PERF-06 measurement run by cargo xtask idle"]
fn a_window_in_view_and_its_daemon_rest() {
    let report = watch("in view", &[], |settings| {
        settings.appearance.cursor_blink = false;
        settings.window.keep_sessions_on_close = KeepSessions::Always;
    });
    assert!(value(&report, "Surface") > Some(0), "the window was covered: run it again");
}

#[test]
#[ignore = "the AC-PERF-06 measurement run by cargo xtask idle"]
fn a_minimized_window_and_its_daemon_rest() {
    let report = watch("minimized", &["minimize"], |_| {});
    if value(&report, "Minimized").is_none() {
        println!("IDLE minimized: the window manager did not minimize it: a window in view");
    }
}
