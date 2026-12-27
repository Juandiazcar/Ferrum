//! `cargo xtask scroll [--against <rev>]` (`docs/03` §4): of the frames of a wheel that scrolls
//! through 10 000 lines 99.8 % within 4 ms and none over 20 ms, on release `ferrum` and `ferrumd`
//! (`ferrum-daemon/tests/scroll.rs`, which says what a frame's time is).
//!
//! With `--against` (CI, `docs/08` §8: hosted runners are too noisy for the target), the programs
//! of `rev` and of this commit scroll in [`PAIRS`] pairs of runs in alternating order; the p50 and
//! the p99 of all their frames are compared as those of `cargo xtask latency` are, at most 10 %
//! slower, and the frames of this commit keep to the target with twice its times. A revision whose
//! `ferrum` cannot time its scrolling is not compared; that is said, and the ceiling still applies.

use std::path::PathBuf;

use anyhow::{Context, Result};
use cargo_metadata::MetadataCommand;

use crate::latency::{Tree, build, not_slower};
use crate::memcheck::{at_scale_one, run_cases};
use crate::out;
use crate::worktree::Worktree;

/// `docs/03` §4, in microseconds.
const TARGET_US: f64 = 4_000.0;
/// One frame in this many may take longer (0.2 %, ADR 0035), up to [`SLOWEST_US`].
const ONE_SLOW_IN: usize = 500;
const SLOWEST_US: f64 = 20_000.0;
/// `docs/08` §8: the absolute ceiling is twice the target.
const CEILING_FACTOR: f64 = 2.0;
/// Pairs of runs, each of about 70 s.
const PAIRS: usize = 3;
/// Where a `ferrum` that can be timed has the step of the test script.
const STEPS: &str = "crates/ferrum-app/src/script/steps.rs";
const REPORT_VAR: &str = "FERRUM_SCROLL_REPORT";

/// Runs the measurement; `Ok(true)` when it passes.
pub(crate) fn run(against: Option<&str>) -> Result<bool> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata failed")?;
    let root = PathBuf::from(metadata.workspace_root.as_std_path());
    let target = PathBuf::from(metadata.target_directory.as_std_path());
    let current = Tree { manifest: root.join("Cargo.toml"), target: target.clone() };
    build(&current)?;
    let Some(rev) = against else {
        return Ok(within(&measure(&current)?, 1.0));
    };
    let scratch = target.join("scroll-previous");
    let tree = Worktree::add(&root, scratch.join("src"), rev)?;
    let steps = std::fs::read_to_string(tree.path.join(STEPS)).unwrap_or_default();
    if !steps.contains("\"scroll\"") {
        out::info(&format!("scroll: the ferrum of {rev} cannot be timed; only the 2x ceiling"));
        return Ok(within(&measure(&current)?, CEILING_FACTOR));
    }
    let previous = Tree { manifest: tree.path.join("Cargo.toml"), target: scratch.join("target") };
    build(&previous)?;
    compare(rev, &previous, &current)
}

/// `PAIRS` pairs in ABBA order.
fn compare(rev: &str, previous: &Tree, current: &Tree) -> Result<bool> {
    let (mut bases, mut heads) = (Vec::with_capacity(PAIRS), Vec::with_capacity(PAIRS));
    for pair in 0..PAIRS {
        out::info(&format!("scroll: pair {}/{PAIRS}", pair + 1));
        if pair.is_multiple_of(2) {
            bases.push(measure(previous)?);
            heads.push(measure(current)?);
        } else {
            heads.push(measure(current)?);
            bases.push(measure(previous)?);
        }
    }
    let is_below_ceiling = heads.iter().all(|frames| within(frames, CEILING_FACTOR));
    Ok(not_slower("scroll", rev, (&bases, &heads)) && is_below_ceiling)
}

/// Whether `frames` keep to the target with `factor` times its times; nothing measured does not.
fn within(frames: &[f64], factor: f64) -> bool {
    let (limit, most) = (TARGET_US * factor, SLOWEST_US * factor);
    let slowest = frames.iter().copied().fold(0.0, f64::max);
    let over = frames.iter().filter(|&&micros| micros > limit).count();
    let message = format!(
        "scroll: {over} of {} frames over {limit:.0} us, at most {} may be; \
         slowest {slowest:.0} us of {most:.0}",
        frames.len(),
        frames.len() / ONE_SLOW_IN
    );
    let passed = over <= frames.len() / ONE_SLOW_IN && slowest <= most && !frames.is_empty();
    if passed {
        out::info(&message);
    } else {
        out::error(&format!("{message}: OVER"));
    }
    passed
}

/// Runs the test against the programs of `tree` in the reference window, 1440×900 at 1x
/// (`docs/03` §1), as `NFR-PERF-03` is: the time of each frame in microseconds.
fn measure(tree: &Tree) -> Result<Vec<f64>> {
    let binaries = at_scale_one(&tree.binaries()?)?;
    let report = tree.target.join("scroll-report.txt");
    let report = report.to_str().context("the target directory is not valid UTF-8")?;
    // A report left by an earlier run must not be read as this one's.
    let _stale = std::fs::remove_file(report);
    let cases = &["every_frame_of_scrolling_the_history_is_timed"];
    let passed = run_cases("scroll", cases, &binaries, &[(REPORT_VAR, report)])?;
    anyhow::ensure!(passed, "the scroll test failed (see its output above)");
    let text = std::fs::read_to_string(report).context("the scroll test reported nothing")?;
    text.lines().map(|line| line.parse().context("not a time")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_slow_frames_pass_and_a_very_slow_one_does_not() {
        let run = |slow: &[f64]| [vec![900.0; 3_334 - slow.len()], slow.to_vec()].concat();
        assert!(within(&run(&[20_000.0; 6]), 1.0));
        assert!(!within(&run(&[4_001.0; 7]), 1.0), "0.21 % are slow");
        assert!(within(&run(&[4_001.0; 7]), CEILING_FACTOR));
        assert!(!within(&run(&[20_001.0]), 1.0));
        assert!(within(&run(&[20_001.0]), CEILING_FACTOR));
        assert!(!within(&run(&[40_001.0]), CEILING_FACTOR));
        assert!(!within(&[], 1.0), "nothing was measured");
    }
}
