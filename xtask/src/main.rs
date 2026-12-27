//! `cargo xtask`: repository automation (docs/04 §1, docs/05 §3).
//!
//! `memcheck --daemon-only` measures the daemon (WP-06); `memcheck`, `latency` and `soak` run the
//! release `ferrum` and `ferrumd` together (WP-08). `dist` and `release` make a release (WP-18).

mod alacritty;
mod bench;
mod check;
mod deps;
mod dist;
mod flood;
mod idle;
mod import_refs;
mod latency;
mod memcheck;
mod out;
mod release;
mod scroll;
mod setup;
mod soak;
mod startup;
mod tools;
mod worktree;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "xtask", about = "Ferrum repository automation")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Activate git hooks (core.hooksPath=.githooks) and check the required tools.
    Setup,
    /// Run everything CI runs: fmt, clippy, tests, doctests, deny, check-deps, typos, docs.
    Check {
        /// Fast subset used by the pre-push hook: fmt, clippy, check-deps, typos.
        #[arg(long)]
        fast: bool,
    },
    /// Validate the crate dependency graph against xtask/deps-rules.toml (docs/04 §2).
    CheckDeps,
    /// Run the criterion benches and gate them (docs/03 §6, docs/08 §8): against
    /// `benches/baselines/{os}.json` by default, or against the previous commit with `--against`.
    Bench {
        /// Criterion quick mode: fewer samples, same comparison rules.
        #[arg(long)]
        quick: bool,
        /// Write the baseline of this OS instead of comparing (a deliberate, reviewed act).
        #[arg(long)]
        save_baseline: bool,
        /// Bench this git revision and the current commit on this machine and compare them (CI).
        #[arg(long, value_name = "REV", conflicts_with = "save_baseline")]
        against: Option<String>,
    },
    /// Convert the reference tests of `alacritty_terminal` (`tests/ref`, Apache-2.0) into the
    /// compact fixtures of `fixtures/vt/alacritty/` (docs/08 section 4).
    ImportAlacrittyRefs {
        /// The `tests/ref` directory of an `alacritty_terminal` source tree.
        #[arg(long, value_name = "DIR")]
        from: PathBuf,
        /// Where the fixtures are written.
        #[arg(long, value_name = "DIR", default_value = "fixtures/vt/alacritty")]
        to: PathBuf,
    },
    /// Reference-scenario memory measurement: `--daemon-only` measures `ferrumd` (WP-06);
    /// without it, `ferrum` and `ferrumd` together (WP-08).
    Memcheck {
        /// Only the scenario (`AC-MEM-01`): before a push (`docs/06` §4).
        #[arg(long, conflicts_with_all = ["daemon_only", "hidpi", "idle", "release"])]
        quick: bool,
        /// Measure the daemon alone against its allowance (`docs/03` §2).
        #[arg(long)]
        daemon_only: bool,
        /// Only the scenario, at the scale of a `HiDPI` display (`AC-MEM-04`).
        #[arg(long, conflicts_with = "daemon_only")]
        hidpi: bool,
        /// Only both processes with one empty session (`AC-MEM-02`).
        #[arg(long, conflicts_with_all = ["daemon_only", "hidpi"])]
        idle: bool,
        /// Only the memory that comes back when sessions close (`AC-MEM-03`).
        #[arg(long, conflicts_with_all = ["daemon_only", "hidpi", "idle"])]
        release: bool,
    },
    /// The flood-isolation gate (NFR-PERF-04) against a release `ferrumd`, and with `--against`
    /// the comparison with the daemon of an earlier revision on this machine (`docs/08` §8).
    Flood {
        /// Also run the gate against the daemon of this git revision and compare (CI).
        #[arg(long, value_name = "REV")]
        against: Option<String>,
    },
    /// Keystroke-to-frame-ready latency (`AC-PERF-01`) of release `ferrum` and `ferrumd`, and
    /// with `--against` the comparison with an earlier revision on this machine (`docs/08` §8).
    Latency {
        /// Also measure this git revision and compare (CI).
        #[arg(long, value_name = "REV")]
        against: Option<String>,
    },
    /// Launch to first frame (`AC-PERF-05`) of release `ferrum`, without and with `ferrumd`
    /// running, and with `--against` the comparison with an earlier revision (`docs/08` §8).
    Startup {
        /// Also measure this git revision and compare (CI).
        #[arg(long, value_name = "REV")]
        against: Option<String>,
    },
    /// No wake-ups and 0.0 % CPU in 30 s (`AC-PERF-06`) of release `ferrum` and `ferrumd` at rest.
    Idle,
    /// Scrolls through 10 000 lines of history: 99.8 % of the frames within 4 ms and
    /// none over 20 ms (`docs/03` §4).
    Scroll {
        /// Also compare with this git revision (`docs/08` §8: hosted runners), with twice the time
        /// as the limit.
        #[arg(long, value_name = "REV")]
        against: Option<String>,
    },
    /// The time of `cat` of 100 MB beside Alacritty's, built from source (`docs/03` §4);
    /// informational.
    Alacritty,
    /// Build and pack Ferrum for this system into `dist/` (FR-DIST-001); uploads nothing.
    Dist {
        /// The target triple; this computer's without it.
        #[arg(long, value_name = "TRIPLE")]
        target: Option<String>,
        #[command(subcommand)]
        step: Option<DistStep>,
    },
    /// Prepare a release (docs/06 §8).
    Release {
        #[command(subcommand)]
        step: ReleaseStep,
    },
    /// Long-running leak check (`AC-MEM-05`).
    Soak {
        /// Minutes to run (`docs/03` §6: 60).
        #[arg(long, default_value_t = soak::DEFAULT_MINUTES)]
        minutes: u64,
    },
}

#[derive(Subcommand)]
enum DistStep {
    /// Describe the packages in `dist/`: hashes, update manifest, package managers' manifests.
    Manifest {
        /// Accept that packages of other platforms are missing (to try things locally).
        #[arg(long)]
        partial: bool,
    },
    /// Compare the programs' sizes with an earlier revision's (`docs/03` §6).
    Sizes {
        /// The git revision.
        #[arg(long, value_name = "REV")]
        against: String,
        /// Only print them: the pull request has the label `size-ok`.
        #[arg(long)]
        size_ok: bool,
    },
    /// Write the licenses of the crates in the programs to `dist/LICENSES-CRATES.txt`.
    Licenses,
}

#[derive(Subcommand)]
enum ReleaseStep {
    /// Set the version, check, write the changelog and open the pull request.
    Prepare {
        /// The new version, such as 0.5.0.
        version: String,
        /// Show what would change, and change nothing.
        #[arg(long)]
        dry_run: bool,
    },
}

/// Whether a measurement runs the UI too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ui {
    /// `ferrum` and `ferrumd`.
    With,
    /// `ferrumd` alone.
    Without,
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Setup => setup::run(),
        Command::Check { fast } => {
            check::run(if fast { check::Scope::Fast } else { check::Scope::Full })
        }
        Command::CheckDeps => deps::run(),
        Command::ImportAlacrittyRefs { from, to } => import_refs::run(&from, &to),
        Command::Bench { quick, save_baseline, against } => bench::run(
            if quick { bench::Effort::Quick } else { bench::Effort::Full },
            &match (save_baseline, against) {
                (true, _) => bench::Mode::SaveBaseline,
                (false, Some(rev)) => bench::Mode::Against(rev),
                (false, None) => bench::Mode::Compare,
            },
        ),
        Command::Memcheck { quick: true, .. } => memcheck::run(memcheck::Scope::Quick),
        Command::Memcheck { daemon_only, hidpi, idle, release, .. } => {
            memcheck::run(match (daemon_only, hidpi, idle, release) {
                (true, ..) => memcheck::Scope::DaemonOnly,
                (_, true, ..) => memcheck::Scope::Hidpi,
                (_, _, true, _) => memcheck::Scope::Idle,
                (.., true) => memcheck::Scope::Release,
                _ => memcheck::Scope::Full,
            })
        }
        Command::Flood { against } => flood::run(against.as_deref()),
        Command::Latency { against } => latency::run(against.as_deref()),
        Command::Startup { against } => startup::run(against.as_deref()),
        Command::Idle => idle::run(),
        Command::Scroll { against } => scroll::run(against.as_deref()),
        Command::Alacritty => alacritty::run(),
        Command::Dist { step: Some(DistStep::Licenses), .. } => dist::licenses::run(),
        Command::Dist { step: Some(DistStep::Sizes { against, size_ok }), .. } => {
            let growth = if size_ok { dist::Growth::Accepted } else { dist::Growth::Limited };
            dist::sizes(&against, growth)
        }
        Command::Dist { step: Some(DistStep::Manifest { partial }), .. } => {
            dist::manifest::run(if partial {
                dist::manifest::Platforms::Some
            } else {
                dist::manifest::Platforms::All
            })
        }
        Command::Dist { target, step: None } => dist::run(target),
        Command::Release { step: ReleaseStep::Prepare { version, dry_run } } => release::prepare(
            &version,
            if dry_run { release::Mode::DryRun } else { release::Mode::Real },
        ),
        Command::Soak { minutes } => soak::run(minutes),
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            out::error(&format!("xtask: {error:#}"));
            ExitCode::FAILURE
        }
    }
}
