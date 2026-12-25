//! `cargo xtask startup [--against <rev>]` (`AC-PERF-05`, `NFR-PERF-05`): from the launch of the
//! release `ferrum` to its first frame (`ferrum-daemon/tests/startup.rs`, which says what is
//! timed and how).
//!
//! Cold (the window has to start `ferrumd`) at most 250 ms, and that is held to the first frame
//! with the restored session, since the daemon is what the limit adds; warm (`ferrumd` runs) at
//! most 120 ms to the first frame. `docs/01` gives no percentile, so the slowest of the launches
//! decides. The time to the session of a warm start is printed, with no limit.
//!
//! With `--against` (CI, `docs/08` §8: hosted runners are too noisy for the targets), the programs
//! of `rev` and of this commit are launched in [`PAIRS`] pairs of runs in alternating order; the
//! median of the ratios of their medians may be at most [`MAX_SLOWDOWN`], and no median of this
//! commit more than twice its target. A revision whose `ferrum` cannot time its frames is not
//! compared; that is said, and the ceiling still applies.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use cargo_metadata::MetadataCommand;

use crate::flood::median;
use crate::latency::{Tree, build};
use crate::memcheck::{Binaries, run_cases};
use crate::out;
use crate::worktree::Worktree;

/// The times that have a limit: the report's line, what it is, the limit in ms.
const GATES: [(&str, &str, f64); 2] = [
    ("cold_session_us", "cold start to the first frame with the session", 250.0),
    ("warm_first_us", "warm start to the first frame", 120.0),
];
/// The other lines of the report.
const PRINTED: [(&str, &str); 2] = [
    ("cold_first_us", "cold start to the first frame"),
    ("warm_session_us", "warm start to the first frame with the session"),
];
/// `docs/08` §8: the absolute ceiling is twice the target.
const CEILING_FACTOR: f64 = 2.0;
/// `docs/08` §8: at most 10 % slower than the previous `main`.
const MAX_SLOWDOWN: f64 = 1.10;
/// Pairs of runs, each of 20 launches in about 5 s.
const PAIRS: usize = 6;
/// Where a `ferrum` that can be timed has the step of the test script.
const STEPS: &str = "crates/ferrum-app/src/script/steps.rs";
const REPORT_VAR: &str = "FERRUM_STARTUP_REPORT";

/// One run: the times in ms of each launch, for each of [`GATES`].
type Run = [Vec<f64>; GATES.len()];

/// Runs the measurement; `Ok(true)` when it passes.
pub(crate) fn run(against: Option<&str>) -> Result<bool> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata failed")?;
    let root = PathBuf::from(metadata.workspace_root.as_std_path());
    let target = PathBuf::from(metadata.target_directory.as_std_path());
    let current = Tree { manifest: root.join("Cargo.toml"), target: target.clone() };
    build(&current)?;
    let Some(rev) = against else {
        return Ok(within(&measure(&current)?, slowest, 1.0));
    };
    let scratch = target.join("startup-previous");
    let tree = Worktree::add(&root, scratch.join("src"), rev)?;
    let steps = std::fs::read_to_string(tree.path.join(STEPS)).unwrap_or_default();
    if !steps.contains("\"shown\"") {
        out::info(&format!("startup: the ferrum of {rev} cannot be timed; only the 2x ceiling"));
        return Ok(within(&measure(&current)?, middle, CEILING_FACTOR));
    }
    let previous = Tree { manifest: tree.path.join("Cargo.toml"), target: scratch.join("target") };
    build(&previous)?;
    compare(rev, &previous, &current)
}

/// `PAIRS` pairs in ABBA order.
fn compare(rev: &str, previous: &Tree, current: &Tree) -> Result<bool> {
    let mut ratios: [Vec<f64>; GATES.len()] = Default::default();
    for pair in 0..PAIRS {
        out::info(&format!("startup: pair {}/{PAIRS}", pair + 1));
        let (base, head) = if pair.is_multiple_of(2) {
            let base = measure(previous)?;
            (base, measure(current)?)
        } else {
            let head = measure(current)?;
            (measure(previous)?, head)
        };
        if !within(&head, middle, CEILING_FACTOR) {
            return Ok(false);
        }
        for ((all, base), head) in ratios.iter_mut().zip(&base).zip(&head) {
            all.push(middle(head) / middle(base));
        }
    }
    Ok(not_slower(rev, &mut ratios))
}

/// Whether the median of each gate's ratios is within [`MAX_SLOWDOWN`].
fn not_slower(rev: &str, ratios: &mut [Vec<f64>; GATES.len()]) -> bool {
    let mut passed = true;
    for ((_, what, _), ratios) in GATES.iter().zip(ratios) {
        let ratio = median(ratios);
        let message = format!("startup: {what}: ratio this commit / {rev} {ratio:.3}");
        if ratio > MAX_SLOWDOWN {
            out::error(&format!("{message}: more than 10 % slower"));
            passed = false;
        } else {
            out::info(&message);
        }
    }
    passed
}

fn slowest(times: &[f64]) -> f64 {
    times.iter().copied().fold(0.0, f64::max)
}

fn middle(times: &[f64]) -> f64 {
    median(&mut times.to_vec())
}

/// Prints each gate; whether `statistic` of its times is within `factor` times its limit.
fn within(run: &Run, statistic: fn(&[f64]) -> f64, factor: f64) -> bool {
    let mut passed = true;
    for ((_, what, limit), times) in GATES.iter().zip(run) {
        let (value, limit) = (statistic(times), limit * factor);
        let message = format!(
            "startup: {what}: median {:.0} ms, slowest of {} {:.0} ms; {value:.0} of at most \
             {limit:.0} ms",
            middle(times),
            times.len(),
            slowest(times)
        );
        if value <= limit {
            out::info(&message);
        } else {
            out::error(&format!("{message}: OVER"));
            passed = false;
        }
    }
    passed
}

/// Runs the startup test against the programs of `tree`.
fn measure(tree: &Tree) -> Result<Run> {
    let utf8 = |path: &Path| -> Result<String> {
        Ok(path.to_str().context("the target directory is not valid UTF-8")?.to_owned())
    };
    let release = tree.target.join("release");
    let exe = |name: &str| utf8(&release.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)));
    let binaries = Binaries { daemon: exe("ferrumd")?, ui: Some(exe("ferrum")?) };
    let report = utf8(&tree.target.join("startup-report.txt"))?;
    // A report left by an earlier run must not be read as this one's.
    let _stale = std::fs::remove_file(&report);
    let extra = [(REPORT_VAR, report.as_str())];
    let passed = run_cases("startup", &["launch_to_first_frame"], &binaries, &extra)?;
    anyhow::ensure!(passed, "the startup test failed (see its output above)");
    let text = std::fs::read_to_string(&report).context("the startup test reported nothing")?;
    for (line, what) in PRINTED {
        out::info(&format!("startup: {what}: median {:.0} ms", middle(&times(&text, line)?)));
    }
    let [cold, warm] = GATES.map(|(line, ..)| times(&text, line));
    Ok([cold?, warm?])
}

/// The times in ms of the report's `line`.
fn times(report: &str, line: &str) -> Result<Vec<f64>> {
    let numbers = report.lines().find_map(|l| l.strip_prefix(line)?.strip_prefix(' '));
    let numbers = numbers.with_context(|| format!("the report has no {line}"))?;
    let micros = numbers.split(' ').map(str::parse::<f64>).collect::<Result<Vec<_>, _>>()?;
    Ok(micros.iter().map(|micros| micros / 1_000.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slowest_launch_the_ceiling_and_the_ratios_decide() {
        let run: Run = [vec![200.0, 240.0, 210.0], vec![100.0, 121.0, 100.0]];
        assert!(!within(&run, slowest, 1.0), "one warm launch over 120 ms");
        assert!(within(&run, middle, 1.0));
        assert!(!within(&[vec![501.0], vec![100.0]], middle, CEILING_FACTOR));
        assert!(!within(&[vec![], vec![100.0]], middle, 1.0), "nothing was measured");
        let same = || vec![1.0; PAIRS];
        assert!(not_slower("base", &mut [same(), same()]));
        assert!(!not_slower("base", &mut [same(), vec![1.15; PAIRS]]));
    }

    #[test]
    fn a_report_is_read_by_line() {
        let report = "cold_first_us 1000 2500\nwarm_first_us 900\n";
        assert_eq!(times(report, "cold_first_us").unwrap(), [1.0, 2.5]);
        assert!(times(report, "warm_session_us").is_err());
    }
}
