//! Running external tools and the list of tools `setup`/`check` require.

use std::collections::BTreeSet;
use std::process::{Command, Stdio};

use anyhow::{Context, Result};
use cargo_metadata::MetadataCommand;

/// A cargo subcommand or binary that `cargo xtask check` needs, with how to install it.
pub(crate) struct Tool {
    pub(crate) name: &'static str,
    /// Argv used to probe that the tool works.
    pub(crate) probe: &'static [&'static str],
    /// Pinned install command, versions from docs/07 §4.
    pub(crate) install: &'static str,
}

pub(crate) const TOOLS: &[Tool] = &[
    Tool {
        name: "cargo-nextest",
        probe: &["cargo", "nextest", "--version"],
        install: "cargo install --locked cargo-nextest@0.9.152",
    },
    Tool {
        name: "cargo-deny",
        probe: &["cargo", "deny", "--version"],
        install: "cargo install --locked cargo-deny@0.22.0",
    },
    Tool {
        name: "typos-cli",
        probe: &["typos", "--version"],
        install: "cargo install --locked typos-cli@1.52.2",
    },
    Tool {
        name: "cargo-machete",
        probe: &["cargo-machete", "--version"],
        install: "cargo install --locked cargo-machete@0.10.1",
    },
    Tool {
        name: "cargo-hack",
        probe: &["cargo", "hack", "--version"],
        install: "cargo install --locked cargo-hack@0.6.46",
    },
];

/// Whether the tool can be run at all.
pub(crate) fn is_installed(tool: &Tool) -> bool {
    let Some((program, args)) = tool.probe.split_first() else {
        return false;
    };
    Command::new(program)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Runs `argv` with inherited output; `Ok(true)` when it exited with status 0.
pub(crate) fn run(argv: &[&str], envs: &[(&str, &str)]) -> Result<bool> {
    let (command, rest) = argv.split_first().context("empty command")?;
    let status = Command::new(command)
        .args(rest)
        .envs(envs.iter().copied())
        .status()
        .with_context(|| format!("failed to start `{command}`"))?;
    Ok(status.success())
}

/// The oldest macOS (`docs/11` §3), also in `Info.plist`.
pub(crate) const MIN_MACOS: &str = "12.0";

/// The C runtime of the programs. Its part of the compiler is inside them: a new Windows has no
/// `vcruntime140.dll`. The rest, the Universal CRT, is a part of Windows 10 and later, so it is
/// taken from there instead of being in each program (`NFR-SIZE-01`).
const WINDOWS_RUNTIME: &[&str] = &[
    "-Ctarget-feature=+crt-static",
    "-Clink-arg=/NODEFAULTLIB:libucrt.lib",
    "-Clink-arg=/DEFAULTLIB:ucrt.lib",
];

/// One copy of the functions that are the same, as the linker of Windows does for every release
/// (`NFR-SIZE-01`). For the linker that `rustc` brings for this system; the one used on Linux arm64
/// has no such flag.
const LINUX_FOLDING: &[&str] = &["-Clink-arg=-Wl,--icf=all"];

/// As [`run`] for a release build, the same for the packages and for what is measured: with the
/// flags of `RUSTFLAGS` and those of a release. The programs hold the paths of the crates' source
/// files: here without the folder they are in on this computer, which is of no use elsewhere and
/// makes them larger (`NFR-SIZE-01`).
pub(crate) fn build_release(argv: &[&str]) -> Result<bool> {
    let metadata = MetadataCommand::new()
        .other_options(["--locked".to_owned()])
        .exec()
        .context("cargo metadata failed")?;
    let downloaded = metadata.packages.iter().filter(|package| package.source.is_some());
    let folders: BTreeSet<&str> = downloaded
        .filter_map(|package| Some(package.manifest_path.parent()?.parent()?.as_str()))
        .collect();
    let flags = if cfg!(windows) {
        WINDOWS_RUNTIME
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        LINUX_FOLDING
    } else {
        &[]
    };
    let flags = release_flags(&std::env::var("RUSTFLAGS").unwrap_or_default(), flags, &folders);
    let envs = [("CARGO_ENCODED_RUSTFLAGS", &*flags), ("MACOSX_DEPLOYMENT_TARGET", MIN_MACOS)];
    run(argv, &envs)
}

/// The value of `CARGO_ENCODED_RUSTFLAGS`, whose separator lets a folder have a space.
fn release_flags(environment: &str, flags: &[&str], folders: &BTreeSet<&str>) -> String {
    let remaps = folders.iter().map(|folder| format!("--remap-path-prefix={folder}="));
    let given = environment.split_whitespace().chain(flags.iter().copied()).map(str::to_owned);
    given.chain(remaps).collect::<Vec<_>>().join("\x1f")
}

/// Runs `argv` and returns its stdout; an error when it cannot start or exits non-zero.
pub(crate) fn capture(argv: &[&str]) -> Result<String> {
    let (command, rest) = argv.split_first().context("empty command")?;
    let output = Command::new(command)
        .args(rest)
        .output()
        .with_context(|| format!("failed to start `{command}`"))?;
    anyhow::ensure!(output.status.success(), "`{}` failed", argv.join(" "));
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_build_keeps_the_flags_it_was_given_and_names_no_folder() {
        let folders = BTreeSet::from(["/home/a b/src/index"]);
        assert_eq!(
            release_flags("-D warnings", &["-Cx"], &folders),
            "-D\x1fwarnings\x1f-Cx\x1f--remap-path-prefix=/home/a b/src/index="
        );
        assert_eq!(release_flags("", &[], &BTreeSet::new()), "");
    }
}
