//! `cargo xtask soak` (`AC-MEM-05`, `docs/03` §6, ADR 0022): release `ferrum` and `ferrumd` under
//! random output, resizes and attach/detach for `--minutes` (default [`DEFAULT_MINUTES`]); the test
//! `ferrum-daemon/tests/soak.rs` fails when the combined memory grows by more than 1 MB/h after
//! the warm-up and prints the `SOAK` lines.

use anyhow::Result;

use crate::out;

/// Soak length when `--minutes` is not given (`docs/03` §6: 60 minutes); xtask always passes it
/// to the test as `FERRUM_SOAK_MINUTES`.
pub(crate) const DEFAULT_MINUTES: u64 = 60;

/// Runs the soak for `minutes`; `Ok(true)` when the growth is within the limit.
pub(crate) fn run(minutes: u64) -> Result<bool> {
    let binaries = crate::memcheck::build(crate::Ui::With)?;
    let minutes = minutes.to_string();
    let extra = [("FERRUM_SOAK_MINUTES", minutes.as_str())];
    let cases = ["combined_memory_does_not_grow"];
    let passed = crate::memcheck::run_cases("soak", &cases, &binaries, &extra)?;
    if !passed {
        out::error("xtask soak: FAILED (see the SOAK lines above)");
    }
    Ok(passed)
}
