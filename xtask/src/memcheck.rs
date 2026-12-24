//! `cargo xtask memcheck` (ADR 0022, `docs/03` §1, §6): the reference scenario's memory.
//!
//! - `--daemon-only` (WP-06): a release `ferrumd` runs the scenario test
//!   `ferrum-daemon/tests/memcheck.rs` against the daemon allowance of `docs/03` §2.
//! - Without it (WP-08): release `ferrum` and `ferrumd` run `ferrum-daemon/tests/memcheck_ui.rs`:
//!   the full scenario with the UI showing a session against the 50 MB gate (`AC-MEM-01`), on
//!   each OS with its own metric (`docs/03` §6; Linux CI under Xvfb), and the UI's process base
//!   with the accounting of `docs/03` §2 (the `UI-BASE` line).
//!   The same binaries and display then run `ferrum-daemon/tests/ui_windows.rs` (`FR-UI-018`):
//!   several windows, and the `WINDOWS` line with what a second one adds; and
//!   `ferrum-daemon/tests/ui_kills.rs` (`NFR-REL-02`): the daemon and the window killed.
//!
//! The tests hold the gates and print the `MEMCHECK` and `UI-BASE` lines with the numbers.

use std::path::PathBuf;

use anyhow::{Context, Result};
use cargo_metadata::MetadataCommand;

use crate::out;

/// The daemon-only scenario test.
const DAEMON_TEST: &str = "memcheck";
const DAEMON_CASES: &[&str] = &["daemon_memory_in_the_reference_scenario"];
/// The scenario with the UI.
const UI_TEST: &str = "memcheck_ui";
const UI_CASES: &[&str] = &["ui_and_daemon_memory_in_the_reference_scenario"];

/// Several windows.
const WINDOWS_TEST: &str = "ui_windows";
const WINDOWS_CASES: &[&str] = &[
    "two_windows_show_two_projects",
    "a_project_opens_in_a_new_window_and_moves_between_them",
    "the_memory_a_second_window_adds",
];

/// The window and the daemon killed.
const KILLS_TEST: &str = "ui_kills";
const KILLS_CASES: &[&str] =
    &["a_window_recovers_from_a_killed_daemon_and_the_next_from_a_killed_window"];

/// What `memcheck` measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Both processes.
    Full,
    /// `--daemon-only`.
    DaemonOnly,
}

/// Release binaries of the workspace.
pub(crate) struct Binaries {
    pub(crate) daemon: String,
    pub(crate) ui: Option<String>,
}

/// Builds release `ferrumd` (and `ferrum` with [`Ui::With`](crate::Ui::With)) and returns their
/// paths.
pub(crate) fn build(ui: crate::Ui) -> Result<Binaries> {
    let metadata = MetadataCommand::new().no_deps().exec().context("cargo metadata failed")?;
    let release = PathBuf::from(metadata.target_directory.as_std_path()).join("release");
    let mut build =
        vec!["cargo", "build", "--release", "--locked", "-p", "ferrum-daemon", "--bin", "ferrumd"];
    if ui == crate::Ui::With {
        build.extend(["-p", "ferrum-app", "--bin", "ferrum"]);
    }
    anyhow::ensure!(crate::tools::run(&build, &[])?, "the release binaries did not build");
    let path = |name: &str| -> Result<String> {
        let exe = release.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        Ok(exe.to_str().context("the target directory is not valid UTF-8")?.to_owned())
    };
    let ui = if ui == crate::Ui::With { Some(path("ferrum")?) } else { None };
    Ok(Binaries { daemon: path("ferrumd")?, ui })
}

/// Runs the cases of the ignored test binary `test` of `ferrum-daemon` against `binaries`, one
/// at a time with their output shown; `Ok(true)` when all pass.
pub(crate) fn run_cases(
    test: &str,
    cases: &[&str],
    binaries: &Binaries,
    extra: &[(&str, &str)],
) -> Result<bool> {
    let mut envs: Vec<(&str, &str)> = vec![("FERRUM_TEST_FERRUMD", binaries.daemon.as_str())];
    if let Some(ui) = &binaries.ui {
        envs.push(("FERRUM_TEST_FERRUM", ui.as_str()));
    }
    envs.extend_from_slice(extra);
    let mut passed = true;
    for case in cases {
        let argv = [
            "cargo",
            "test",
            "--locked",
            "-p",
            "ferrum-daemon",
            "--test",
            test,
            "--",
            "--ignored",
            "--exact",
            case,
            "--nocapture",
            "--test-threads",
            "1",
        ];
        passed &= crate::tools::run(&argv, &envs)?;
    }
    Ok(passed)
}

/// Runs the scenario; `Ok(true)` when every gate holds.
pub(crate) fn run(scope: Scope) -> Result<bool> {
    let (label, ui, test, cases) = match scope {
        Scope::Full => ("memcheck", crate::Ui::With, UI_TEST, UI_CASES),
        Scope::DaemonOnly => {
            ("memcheck --daemon-only", crate::Ui::Without, DAEMON_TEST, DAEMON_CASES)
        }
    };
    let binaries = build(ui)?;
    out::info(&format!("xtask {label}: {}", binaries.ui.as_deref().unwrap_or(&binaries.daemon)));
    let mut passed = run_cases(test, cases, &binaries, &[])?;
    if scope == Scope::Full {
        passed &= run_cases(WINDOWS_TEST, WINDOWS_CASES, &binaries, &[])?;
        passed &= run_cases(KILLS_TEST, KILLS_CASES, &binaries, &[])?;
    }
    if !passed {
        out::error(&format!("xtask {label}: FAILED (see the output above)"));
    }
    Ok(passed)
}
