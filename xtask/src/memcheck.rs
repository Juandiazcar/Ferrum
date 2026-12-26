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
//!   On a Mac the scenario's window has 1440×900 real pixels on any display ([`at_scale_one`]).
//! - `--quick`: the scenario alone, before a push (`docs/06` §4).
//! - `--hidpi`: the scenario alone at the display's own scale, 1.5 or more, against the gate
//!   without the window surface (`AC-MEM-04`).
//! - `--idle`: both processes with one empty session (`AC-MEM-02`), and `--release`: what comes
//!   back when nine of ten loaded sessions close (`AC-MEM-03`), with the window of the first mode.
//!
//! The tests hold the gates and print the `MEMCHECK` and `UI-BASE` lines with the numbers.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use cargo_metadata::MetadataCommand;

use crate::out;

/// The daemon-only scenario test.
const DAEMON_TEST: &str = "memcheck";
const DAEMON_CASES: &[&str] = &["daemon_memory_in_the_reference_scenario"];
/// The scenario with the UI.
const UI_TEST: &str = "memcheck_ui";
const UI_CASES: &[&str] = &["ui_and_daemon_memory_in_the_reference_scenario"];
const IDLE_CASES: &[&str] = &["idle_memory_with_one_empty_session"];
const RELEASE_CASES: &[&str] = &["memory_returns_after_closing_nine_of_ten_sessions"];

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
    /// `--quick`.
    Quick,
    /// `--daemon-only`.
    DaemonOnly,
    /// `--hidpi`.
    Hidpi,
    /// `--idle`.
    Idle,
    /// `--release`.
    Release,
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
    anyhow::ensure!(crate::tools::build_release(&build)?, "the release binaries did not build");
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

/// The `Info.plist` of an app that takes no part in Retina resolution: macOS gives its windows a
/// scale factor of 1.0, so a 1440×900 window has 1440×900 pixels and a surface of 5.2 MB.
const SCALE_ONE_PLIST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>ferrum</string>
<key>CFBundleIdentifier</key><string>dev.ferrum.memcheck</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><false/>
</dict></plist>
"#;

/// The binaries for the reference window of `docs/03` §1, 1440×900 at 1x. A Mac's display has a
/// scale of 2, so there the same `ferrum` runs from an app bundle that asks for 1x; the other
/// systems' runs have the display they are given (Linux CI: Xvfb at 1.0).
pub(crate) fn at_scale_one(binaries: &Binaries) -> Result<Binaries> {
    let (daemon, ui) = (binaries.daemon.clone(), binaries.ui.clone());
    let Some(ui) = ui.filter(|_| cfg!(target_os = "macos")) else {
        return Ok(Binaries { daemon, ui: binaries.ui.clone() });
    };
    let release = Path::new(&ui).parent().context("the UI has no directory")?;
    let contents = release.join("memcheck-1x.app/Contents");
    let exe = contents.join("MacOS/ferrum");
    std::fs::create_dir_all(contents.join("MacOS")).context("the 1x bundle was not created")?;
    std::fs::write(contents.join("Info.plist"), SCALE_ONE_PLIST)?;
    std::fs::copy(&ui, &exe).context("the UI was not copied into the 1x bundle")?;
    let exe = exe.to_str().context("the target directory is not valid UTF-8")?.to_owned();
    Ok(Binaries { daemon, ui: Some(exe) })
}

/// Runs the scenario; `Ok(true)` when every gate holds.
pub(crate) fn run(scope: Scope) -> Result<bool> {
    let (label, ui, test, cases) = match scope {
        Scope::Full => ("memcheck", crate::Ui::With, UI_TEST, UI_CASES),
        Scope::Quick => ("memcheck --quick", crate::Ui::With, UI_TEST, UI_CASES),
        Scope::Hidpi => ("memcheck --hidpi", crate::Ui::With, UI_TEST, UI_CASES),
        Scope::Idle => ("memcheck --idle", crate::Ui::With, UI_TEST, IDLE_CASES),
        Scope::Release => ("memcheck --release", crate::Ui::With, UI_TEST, RELEASE_CASES),
        Scope::DaemonOnly => {
            ("memcheck --daemon-only", crate::Ui::Without, DAEMON_TEST, DAEMON_CASES)
        }
    };
    let binaries = build(ui)?;
    out::info(&format!("xtask {label}: {}", binaries.ui.as_deref().unwrap_or(&binaries.daemon)));
    let mut passed = match scope {
        Scope::Full | Scope::Quick | Scope::Idle | Scope::Release => {
            run_cases(test, cases, &at_scale_one(&binaries)?, &[])?
        }
        Scope::Hidpi => run_cases(test, cases, &binaries, &[("FERRUM_TEST_HIDPI", "1")])?,
        Scope::DaemonOnly => run_cases(test, cases, &binaries, &[])?,
    };
    if scope == Scope::Full {
        passed &= run_cases(WINDOWS_TEST, WINDOWS_CASES, &binaries, &[])?;
        passed &= run_cases(KILLS_TEST, KILLS_CASES, &binaries, &[])?;
    }
    if !passed {
        out::error(&format!("xtask {label}: FAILED (see the output above)"));
    }
    Ok(passed)
}
