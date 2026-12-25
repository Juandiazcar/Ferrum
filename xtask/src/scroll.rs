//! `cargo xtask scroll [--ceiling]` (`docs/03` §4): every frame of a wheel that scrolls through
//! 10 000 lines within 4 ms, on release `ferrum` and `ferrumd` (`ferrum-daemon/tests/scroll.rs`,
//! which holds the limit). With `--ceiling` within twice that: on hosted runners only the loose
//! ceiling of `docs/08` §8 holds, and a maximum has no ratio to an earlier revision worth gating.

use anyhow::Result;

use crate::memcheck::{at_scale_one, build, run_cases};
use crate::out;

/// What a frame may take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Limit {
    Target,
    /// Twice the target.
    Ceiling,
}

/// Runs the gate in the reference window, 1440×900 at 1x (`docs/03` §1), as `NFR-PERF-03` is;
/// `Ok(true)` when it passes.
pub(crate) fn run(limit: Limit) -> Result<bool> {
    let factor = match limit {
        Limit::Target => "1",
        Limit::Ceiling => "2",
    };
    let cases = &["every_frame_of_scrolling_the_history_is_fast"];
    let extra = [("FERRUM_SCROLL_FACTOR", factor)];
    let binaries = at_scale_one(&build(crate::Ui::With)?)?;
    let passed = run_cases("scroll", cases, &binaries, &extra)?;
    if !passed {
        out::error("xtask scroll: FAILED (see the output above)");
    }
    Ok(passed)
}
