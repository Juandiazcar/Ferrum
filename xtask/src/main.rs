//! `cargo xtask`: repository automation (docs/04 §1, docs/05 §3).
//!
//! `memcheck --daemon-only` measures the daemon (WP-06); `memcheck`, `latency` and `soak` run the
//! release `ferrum` and `ferrumd` together (WP-08).

mod bench;
mod check;
mod deps;
mod flood;
mod import_refs;
mod latency;
mod memcheck;
mod out;
mod setup;
mod soak;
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
        /// Measure the daemon alone against its allowance (`docs/03` §2).
        #[arg(long)]
        daemon_only: bool,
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
    /// Long-running leak check (`AC-MEM-05`).
    Soak {
        /// Minutes to run (`docs/03` §6: 60).
        #[arg(long, default_value_t = soak::DEFAULT_MINUTES)]
        minutes: u64,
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
        Command::Memcheck { daemon_only } => memcheck::run(if daemon_only {
            memcheck::Scope::DaemonOnly
        } else {
            memcheck::Scope::Full
        }),
        Command::Flood { against } => flood::run(against.as_deref()),
        Command::Latency { against } => latency::run(against.as_deref()),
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
