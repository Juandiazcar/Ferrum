//! `cargo xtask alacritty` (`docs/03` §4): the wall time of `cat` of a 100 MB file in release
//! `ferrum` as a ratio to Alacritty's, built from source on this machine. Informational: the ratio
//! is printed, and only a run that could not measure fails (`ferrum-daemon/tests/cat.rs`).
//!
//! Alacritty is no dependency of the workspace: `cargo install` builds the pinned release in a
//! folder of its own in the system's temporary one, where the next run finds it.

use std::process::Command;

use anyhow::{Context, Result, ensure};

use crate::memcheck::{build, run_cases};
use crate::out;

/// The latest stable release on 2026-12-24.
const VERSION: &str = "0.17.0";

/// Builds both, measures and prints; `Ok(true)` when it measured.
pub(crate) fn run() -> Result<bool> {
    ensure!(cfg!(unix), "it needs `cat`: run it on Linux or macOS");
    let folder = std::env::temp_dir().join(format!("ferrum-alacritty-{VERSION}"));
    let program = folder.join("bin/alacritty");
    if !program.exists() {
        std::fs::create_dir_all(&folder)?;
        out::info(&format!("building alacritty {VERSION} in {}", folder.display()));
        let status = Command::new("cargo")
            .args(["install", "alacritty", "--locked", "--version", VERSION, "--root"])
            .arg(&folder)
            .env("CARGO_TARGET_DIR", folder.join("target"))
            // Not the flags and the toolchain file of this repository.
            .current_dir(&folder)
            .status()?;
        ensure!(status.success(), "alacritty did not build");
    }
    let program = program.to_str().context("the temporary folder is not valid UTF-8")?;
    let extra = [("FERRUM_TEST_ALACRITTY", program)];
    run_cases("cat", &["cat_of_100_mb_beside_alacritty"], &build(crate::Ui::With)?, &extra)
}
