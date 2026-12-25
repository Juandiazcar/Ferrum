//! `cargo xtask latency [--against <rev>]` (`AC-PERF-01`, `NFR-PERF-01`): keystroke to
//! frame-ready of release `ferrum` and `ferrumd` (`ferrum-daemon/tests/latency.rs`: the real
//! app, its session child a fake PTY echo), and the comparison of `docs/08` §8.
//!
//! Without `--against`, the verdict is the target of `NFR-PERF-01`: p50 at most 4 ms and p99 at
//! most 10 ms. With `--against` (CI, `docs/03` §6: "gates for latency use a relative comparison
//! against the previous `main` commit run on the same job, plus loose absolute ceilings"), the
//! harness of `rev` is built in a git worktree and run on this machine in [`PAIRS`] pairs, base
//! and head back to back in alternating order (ABBA) as `xtask flood` does. The timed keys of
//! every run of a revision are pooled; the head/base ratio of the pooled p50 and of the pooled p99
//! fails when the head is more than [`MAX_SLOWDOWN`] slower with 95 % confidence: the runs of
//! each revision are resampled ([`RESAMPLES`] times, a seeded bootstrap over whole runs, since a
//! run's machine state is what varies) and the 5th percentile of the resampled ratios must be at
//! most [`MAX_SLOWDOWN`]. A single run's p99 is its third-highest key of 300, which moves by more
//! than 10 % between runs of identical code on hosted runners; the comparison asks whether the
//! head is slower, not whether one draw of the noise is. A base whose harness reports no samples
//! is compared by the median of the per-pair ratios instead. Every
//! head run must be within the ceiling of twice the target (`docs/08` §8, "a loose absolute
//! ceiling (2× target) that always fails"). A revision without this harness has nothing
//! comparable: that is said, the relative part is skipped, and the ceiling still applies.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use cargo_metadata::MetadataCommand;

use crate::memcheck::Binaries;
use crate::worktree::Worktree;
use crate::{out, tools};

/// `NFR-PERF-01` target in microseconds: p50 at most 4 ms, p99 at most 10 ms.
const P50_TARGET_US: f64 = 4_000.0;
const P99_TARGET_US: f64 = 10_000.0;
/// `docs/08` §8: the absolute ceiling is twice the target (8 ms p50, 20 ms p99).
const CEILING_FACTOR: f64 = 2.0;
/// `docs/08` §8: at most 10 % slower than the previous `main`.
const MAX_SLOWDOWN: f64 = 1.10;
/// Pairs of runs (base, head): each run is about 20 s (300 keys 40 ms apart plus startup), so
/// six pairs keep the comparison near 5 minutes while the median ignores one or two disturbed
/// pairs.
const PAIRS: usize = 6;
/// Fewest valid pairs (both runs reported) for a verdict: three quarters of them.
const MIN_VALID_PAIRS: usize = PAIRS * 3 / 4;
/// The harness a revision must have to be compared (it writes `FERRUM_LATENCY_REPORT`).
const HARNESS: &str = "crates/ferrum-daemon/tests/latency.rs";
const REPORT_VAR: &str = "FERRUM_LATENCY_REPORT";

/// A workspace checkout and the target directory its release binaries are built in.
pub(crate) struct Tree {
    pub(crate) manifest: PathBuf,
    pub(crate) target: PathBuf,
}

impl Tree {
    /// The release programs that [`build`] makes.
    pub(crate) fn binaries(&self) -> Result<Binaries> {
        let release = self.target.join("release");
        let path = |name: &str| -> Result<String> {
            let exe = release.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            Ok(exe.to_str().context("the target directory is not valid UTF-8")?.to_owned())
        };
        Ok(Binaries { daemon: path("ferrumd")?, ui: Some(path("ferrum")?) })
    }
}

/// The percentiles of one run, in microseconds.
#[derive(Debug, Clone)]
struct Latency {
    p50: f64,
    p99: f64,
    /// Every timed key in microseconds, when the harness reports them.
    samples: Vec<f64>,
}

/// Bootstrap resamples of the runs of each revision.
const RESAMPLES: usize = 1_000;
/// The resampled ratios' percentile that must stay within [`MAX_SLOWDOWN`]: "slower" is claimed
/// with 95 % confidence (one-sided).
const CONFIDENCE_LOW: f64 = 0.05;
/// Seed of the bootstrap, so a comparison of the same samples always decides the same way.
const BOOTSTRAP_SEED: u64 = 0x5EED;
/// Knuth's MMIX linear congruential generator.
const LCG_MULTIPLIER: u64 = 6_364_136_223_846_793_005;
const LCG_INCREMENT: u64 = 1_442_695_040_888_963_407;
/// The high bits of the generator's state are the random ones.
const LCG_SHIFT: u32 = 33;

/// Percentiles of the pooled comparison.
const P50: f64 = 0.50;
const P99: f64 = 0.99;

/// The `fraction` percentile of `values` (nearest rank); infinity when empty.
fn percentile(values: &mut [f64], fraction: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    #[allow(clippy::cast_precision_loss, reason = "a few thousand samples")]
    let rank = (values.len() as f64 * fraction).ceil();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a small rank")]
    let index = (rank as usize).saturating_sub(1);
    values.get(index.min(values.len().saturating_sub(1))).copied().unwrap_or(f64::INFINITY)
}

/// Runs the measurement; `Ok(true)` when it passes.
pub(crate) fn run(against: Option<&str>) -> Result<bool> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata failed")?;
    let root = PathBuf::from(metadata.workspace_root.as_std_path());
    let target = PathBuf::from(metadata.target_directory.as_std_path());
    let current = Tree { manifest: root.join("Cargo.toml"), target: target.clone() };
    build(&current)?;
    let Some(rev) = against else {
        let run = measure(&current)?.context("the latency test reported nothing")?;
        return Ok(within(&run, 1.0, "the NFR-PERF-01 target"));
    };
    let scratch = target.join("latency-previous");
    let tree = Worktree::add(&root, scratch.join("src"), rev)?;
    if !is_comparable(&tree.path) {
        out::info(&format!(
            "latency: {rev} has no comparable latency harness ({HARNESS} writing {REPORT_VAR}); \
             the relative comparison of docs/08 §8 is skipped, the 2x ceiling applies"
        ));
        let run = measure(&current)?.context("the latency test reported nothing")?;
        // In CI the target is reported; the ceiling and the comparison gate (docs/08 §8).
        within(&run, 1.0, "the NFR-PERF-01 target");
        return Ok(within(&run, CEILING_FACTOR, "the docs/08 §8 ceiling (2x the target)"));
    }
    let previous = Tree { manifest: tree.path.join("Cargo.toml"), target: scratch.join("target") };
    build(&previous)?;
    compare(rev, &previous, &current)
}

/// Whether the checkout at `dir` has a harness whose report this command reads.
fn is_comparable(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join(HARNESS)).is_ok_and(|text| text.contains(REPORT_VAR))
}

/// Prints the verdict of `run` against the target times `factor`; `true` when within.
fn within(run: &Latency, factor: f64, what: &str) -> bool {
    let (p50, p99) = (P50_TARGET_US * factor, P99_TARGET_US * factor);
    let ok = run.p50 <= p50 && run.p99 <= p99;
    let verdict = if ok { "within" } else { "OVER" };
    let message = format!(
        "latency: p50 {:.0} us, p99 {:.0} us: {verdict} {what} (p50 {p50:.0} us, p99 {p99:.0} us)",
        run.p50, run.p99
    );
    if ok {
        out::info(&message);
    } else {
        out::error(&message);
    }
    ok
}

/// `PAIRS` pairs in ABBA order, then the pooled comparison (or the per-pair medians).
fn compare(rev: &str, previous: &Tree, current: &Tree) -> Result<bool> {
    let (mut bases, mut heads) = (Vec::with_capacity(PAIRS), Vec::with_capacity(PAIRS));
    for pair in 0..PAIRS {
        let order = if pair.is_multiple_of(2) { [true, false] } else { [false, true] };
        let (mut base, mut head) = (None, None);
        for is_previous in order {
            let name = if is_previous { rev } else { "this commit" };
            out::info(&format!("latency: pair {}/{PAIRS}: {name}", pair + 1));
            if is_previous {
                base = measure(previous)?;
            } else {
                head = measure(current)?;
            }
        }
        if let Some(head) = &head {
            // Reported; the ceiling and the comparison gate (docs/08 §8).
            within(head, 1.0, "the NFR-PERF-01 target");
            if !within(head, CEILING_FACTOR, "the docs/08 §8 ceiling (2x the target)") {
                return Ok(false);
            }
        }
        if let (Some(base), Some(head)) = (base, head) {
            bases.push(base);
            heads.push(head);
        }
    }
    if bases.len() < MIN_VALID_PAIRS {
        out::error(&format!(
            "xtask latency: only {} of {PAIRS} pairs measured both revisions; nothing was compared",
            bases.len()
        ));
        return Ok(false);
    }
    Ok(compare_runs(rev, &bases, &heads))
}

/// The pooled comparison when every run reported its samples, else the per-pair medians.
fn compare_runs(rev: &str, bases: &[Latency], heads: &[Latency]) -> bool {
    if bases.iter().chain(heads).all(|run| !run.samples.is_empty()) {
        let samples = |runs: &[Latency]| runs.iter().map(|run| run.samples.clone()).collect();
        let (bases, heads): (Vec<_>, Vec<_>) = (samples(bases), samples(heads));
        return not_slower("latency", rev, (&bases, &heads));
    }
    let mut p50s: Vec<f64> = bases.iter().zip(heads).map(|(b, h)| h.p50 / b.p50).collect();
    let mut p99s: Vec<f64> = bases.iter().zip(heads).map(|(b, h)| h.p99 / b.p99).collect();
    let (p50, p99) = (crate::flood::median(&mut p50s), crate::flood::median(&mut p99s));
    let is_slower = |what, ratio| is_slower(("latency", what), rev, ratio);
    !(is_slower("median p50", p50) | is_slower("median p99", p99))
}

/// Whether the p50 and the p99 of all the samples of this commit's runs are, with 95 %
/// confidence, at most 10 % above those of the runs of `rev`: (theirs, this commit's).
pub(crate) fn not_slower(gate: &str, rev: &str, runs: (&[Vec<f64>], &[Vec<f64>])) -> bool {
    let (mut base, mut head) = (runs.0.concat(), runs.1.concat());
    let mut ok = true;
    for (what, fraction) in [("p50", P50), ("p99", P99)] {
        let ratio = percentile(&mut head, fraction) / percentile(&mut base, fraction);
        out::info(&format!("{gate}: pooled {what} ratio this commit / {rev}: {ratio:.3}"));
        let low = bootstrap_low(runs.0, runs.1, fraction);
        ok &= !is_slower((gate, &format!("pooled {what} (95 % lower bound)")), rev, low);
    }
    ok
}

/// The [`CONFIDENCE_LOW`] percentile of the head/base ratio of the pooled `fraction`
/// percentile, over [`RESAMPLES`] resamples (with replacement) of each revision's runs.
fn bootstrap_low(bases: &[Vec<f64>], heads: &[Vec<f64>], fraction: f64) -> f64 {
    let mut state = BOOTSTRAP_SEED;
    let mut draw = |runs: &[Vec<f64>]| -> Vec<f64> {
        let mut pooled = Vec::new();
        for _ in runs {
            state = state.wrapping_mul(LCG_MULTIPLIER).wrapping_add(LCG_INCREMENT);
            let pick = usize::try_from(state >> LCG_SHIFT).unwrap_or(0) % runs.len().max(1);
            pooled.extend(runs.get(pick).into_iter().flatten());
        }
        pooled
    };
    let mut ratios: Vec<f64> = (0..RESAMPLES)
        .map(|_| {
            let (mut base, mut head) = (draw(bases), draw(heads));
            percentile(&mut head, fraction) / percentile(&mut base, fraction)
        })
        .collect();
    percentile(&mut ratios, CONFIDENCE_LOW)
}

/// Whether the head/base `ratio` of what the gate measures is above `MAX_SLOWDOWN`.
fn is_slower((gate, what): (&str, &str), rev: &str, ratio: f64) -> bool {
    out::info(&format!("{gate}: {what} ratio this commit / {rev}: {ratio:.3}"));
    if ratio > MAX_SLOWDOWN {
        out::error(&format!("xtask {gate}: the {what} is more than 10 % above {rev}"));
        return true;
    }
    false
}

/// Builds the release `ferrum` and `ferrumd` of `tree`.
pub(crate) fn build(tree: &Tree) -> Result<()> {
    let (manifest, target) = (tree.manifest.to_string_lossy(), tree.target.to_string_lossy());
    let argv = [
        "cargo",
        "build",
        "--release",
        "--locked",
        "--manifest-path",
        &manifest,
        "--target-dir",
        &target,
        "-p",
        "ferrum-daemon",
        "--bin",
        "ferrumd",
        "-p",
        "ferrum-app",
        "--bin",
        "ferrum",
    ];
    anyhow::ensure!(tools::build_release(&argv)?, "the release binaries did not build");
    Ok(())
}

/// Runs the latency test of `tree` against its release binaries; `None` when it reported
/// nothing (its output shows why).
fn measure(tree: &Tree) -> Result<Option<Latency>> {
    let utf8 = |path: &Path| -> Result<String> {
        Ok(path.to_str().context("the target directory is not valid UTF-8")?.to_owned())
    };
    let release = tree.target.join("release");
    let exe = |name: &str| utf8(&release.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)));
    let report = tree.target.join("latency-report.txt");
    // A report left by an earlier run must not be read as this one's.
    let _stale = std::fs::remove_file(&report);
    let (manifest, target) = (utf8(&tree.manifest)?, utf8(&tree.target)?);
    let argv = [
        "cargo",
        "test",
        "--locked",
        "--manifest-path",
        &manifest,
        "--target-dir",
        &target,
        "-p",
        "ferrum-daemon",
        "--test",
        "latency",
        "--",
        "--ignored",
        "--exact",
        "keystroke_to_frame_ready",
        "--nocapture",
    ];
    let (ui, daemon, report_arg) = (exe("ferrum")?, exe("ferrumd")?, utf8(&report)?);
    let env = [
        ("FERRUM_TEST_FERRUM", ui.as_str()),
        ("FERRUM_TEST_FERRUMD", daemon.as_str()),
        (REPORT_VAR, report_arg.as_str()),
    ];
    if !tools::run(&argv, &env)? {
        out::error("xtask latency: the latency test failed (see its output above)");
    }
    let text = std::fs::read_to_string(&report).unwrap_or_default();
    let value = |key: &str| -> Option<f64> {
        text.lines().find_map(|line| line.strip_prefix(key))?.trim().parse().ok()
    };
    let samples = text
        .lines()
        .find_map(|line| line.strip_prefix("samples_us "))
        .map(|line| line.split_whitespace().filter_map(|v| v.parse().ok()).collect())
        .unwrap_or_default();
    Ok(value("p50_us ").zip(value("p99_us ")).map(|(p50, p99)| Latency { p50, p99, samples }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_target_the_ceiling_and_the_ratios_decide() {
        let run = |p50, p99, samples: &[f64]| Latency { p50, p99, samples: samples.to_vec() };
        assert!(!within(&run(5_000.0, 9_000.0, &[]), 1.0, "target"), "a p50 over 4 ms misses");
        assert!(within(&run(5_000.0, 9_000.0, &[]), CEILING_FACTOR, "ceiling"), "within 2x");
        let same: Vec<f64> = (1..=300).map(f64::from).collect();
        let bases = vec![run(150.0, 297.0, &same); MIN_VALID_PAIRS];
        assert!(compare_runs("base", &bases, &bases), "identical samples pass");
        let slower: Vec<f64> = same.iter().map(|v| v * 1.15).collect();
        let heads = vec![run(172.0, 341.0, &slower); MIN_VALID_PAIRS];
        assert!(!compare_runs("base", &bases, &heads), "a consistent 15 % slowdown fails");
        let mut one_spike = same.clone();
        one_spike[299] = 9_000.0;
        let heads = vec![run(150.0, 297.0, &one_spike); MIN_VALID_PAIRS];
        assert!(compare_runs("base", &bases, &heads), "one slow key per run does not decide");
        // One disturbed run of the head among identical ones is noise, not a slowdown.
        let disturbed: Vec<f64> = same.iter().map(|v| v * 1.5).collect();
        let mut heads = vec![run(150.0, 297.0, &same); MIN_VALID_PAIRS];
        heads[0] = run(225.0, 446.0, &disturbed);
        assert!(compare_runs("base", &bases, &heads), "one disturbed run does not decide");
        let old_base = vec![run(150.0, 297.0, &[]); MIN_VALID_PAIRS];
        assert!(compare_runs("base", &old_base, &bases), "a base without samples: medians");
    }

    #[test]
    fn percentiles_use_the_nearest_rank() {
        let mut values: Vec<f64> = (1..=100).map(f64::from).collect();
        assert!((percentile(&mut values, P50) - 50.0).abs() < f64::EPSILON);
        assert!((percentile(&mut values, P99) - 99.0).abs() < f64::EPSILON);
        assert!(percentile(&mut [], P99).is_infinite());
    }
}
