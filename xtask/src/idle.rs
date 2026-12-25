//! `cargo xtask idle` (`AC-PERF-06`, `NFR-PERF-06`): release `ferrum` and `ferrumd` at rest have no
//! wake-up and use 0.0 % CPU in 30 s, in the states of `ferrum-daemon/tests/idle.rs`, which holds
//! the gate. It is absolute on every machine: whether a timer fires does not depend on the speed.

use anyhow::Result;

use crate::memcheck::{build, run_cases};
use crate::out;

const CASES: &[&str] = &[
    "a_window_in_view_and_its_daemon_rest",
    "a_window_without_the_keyboard_and_its_daemon_rest",
    "a_minimized_window_and_its_daemon_rest",
];

/// Runs the gate; `Ok(true)` when it passes.
pub(crate) fn run() -> Result<bool> {
    let passed = run_cases("idle", CASES, &build(crate::Ui::With)?, &[])?;
    if !passed {
        out::error("xtask idle: FAILED (see the output above)");
    }
    Ok(passed)
}
