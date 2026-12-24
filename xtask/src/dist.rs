//! `cargo xtask dist`: builds the release programs and packs them for the system it runs on
//! (`FR-DIST-001`, ADR 0030), into `dist/`:
//!
//! - Linux: `.tar.gz`, `.deb`, `.rpm`, `.AppImage`;
//! - macOS: `.dmg`;
//! - Windows: `.msi`, `.zip`;
//! - what the updater downloads, always a `.tar.gz` with one folder.
//!
//! `cargo xtask dist manifest` then describes all of them (`dist/manifest.rs`). Nothing is
//! uploaded: that is `.github/workflows/release.yml`.

mod archive;
mod icon;
pub(crate) mod licenses;
mod linux;
mod macos;
pub(crate) mod manifest;
mod windows;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};

use crate::{out, tools};

/// Where the packages go, and what they are made of (removed at the next run).
const DIST: &str = "dist";
const WORK: &str = "dist/work";
/// The file that tells the updater how Ferrum was installed (`ferrum_app::update`).
const MARKER: &str = "ferrum-package";
/// The programs of every package.
const PROGRAMS: [&str; 3] = ["ferrum", "ferrumd", "ferrum-update"];
/// The most bytes of the programs that have a limit (`NFR-SIZE-01`).
const MAX_BYTES: [(&str, u64); 2] = [("ferrum", 6_000_000), ("ferrumd", 3_000_000)];
/// The legal texts of every package.
const LEGAL: [&str; 4] =
    ["LICENSE-APACHE", "LICENSE-MIT", "THIRD_PARTY.md", "assets/fonts/OFL.txt"];
/// The licenses of the crates in the programs (`dist/licenses.rs`).
const CRATE_LICENSES: &str = "LICENSES-CRATES.txt";

/// What is packed.
struct Build {
    version: String,
    /// The target triple.
    target: String,
    /// `linux`, `macos` or `windows`.
    os: &'static str,
    /// `x86_64` or `aarch64`.
    arch: &'static str,
    /// Where cargo left the programs.
    programs: PathBuf,
}

impl Build {
    /// `ferrum-1.2.3-macos-aarch64`: how the packages are called, without the extension.
    fn name(&self) -> String {
        format!("ferrum-{}-{}-{}", self.version, self.os, self.arch)
    }

    /// The path of the package with `extension`.
    fn package(&self, extension: &str) -> PathBuf {
        Path::new(DIST).join(format!("{}.{extension}", self.name()))
    }

    /// Copies the programs into `dir`.
    fn put_programs(&self, dir: &Path) -> Result<()> {
        for program in PROGRAMS {
            let file = self.file_of(program);
            copy(&self.programs.join(&file), &dir.join(&file))?;
        }
        Ok(())
    }

    fn file_of(&self, program: &str) -> String {
        if self.os == "windows" { format!("{program}.exe") } else { program.to_owned() }
    }
}

/// Builds and packs for `target`, or for this computer.
pub(crate) fn run(target: Option<String>) -> Result<bool> {
    enter_root()?;
    let target = match target {
        Some(target) => target,
        None => host()?,
    };
    let (os, arch) = platform(&target)?;
    ensure!(os == std::env::consts::OS, "{target} is packed on its own system");
    let (version, directory) = workspace()?;
    let programs = directory.join(&target).join("release");
    let build = Build { version, target, os, arch, programs };
    if !tools::build_release(&build_command(&build))? {
        return Ok(false);
    }
    check_sizes(&build)?;
    let work = Path::new(WORK);
    if work.exists() {
        std::fs::remove_dir_all(work).context("dist/work could not be emptied")?;
    }
    match os {
        "linux" => linux::pack(&build)?,
        "macos" => macos::pack(&build)?,
        _ => windows::pack(&build)?,
    }
    report()
}

/// Checks `NFR-SIZE-01` on the programs that go into the packages. The one place for it: `ci.yml`
/// and `release.yml` build every package of every system and architecture with [`run`].
fn check_sizes(build: &Build) -> Result<()> {
    let mut is_over = false;
    for (program, most) in MAX_BYTES {
        let bytes = build.programs.join(build.file_of(program)).metadata()?.len();
        out::info(&format!("{program}: {bytes} bytes, at most {most} (NFR-SIZE-01)"));
        is_over |= bytes > most;
    }
    ensure!(!is_over, "a program is over its limit (NFR-SIZE-01)");
    Ok(())
}

/// The repository's root, where all the paths here start.
pub(crate) fn enter_root() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().context("no repository root")?;
    std::env::set_current_dir(root).context("the repository root could not be entered")
}

fn build_command(build: &Build) -> Vec<&str> {
    vec![
        "cargo",
        "build",
        "--release",
        "--locked",
        "--target",
        &build.target,
        "-p",
        "ferrum-app",
        "-p",
        "ferrum-daemon",
    ]
}

/// The triple of this computer.
fn host() -> Result<String> {
    let text = tools::capture(&["rustc", "-vV"])?;
    let line = text.lines().find_map(|line| line.strip_prefix("host: "));
    line.map(str::to_owned).context("rustc does not name its host")
}

/// The system and architecture of `target`.
fn platform(target: &str) -> Result<(&'static str, &'static str)> {
    Ok(match target {
        "x86_64-unknown-linux-gnu" => ("linux", "x86_64"),
        "aarch64-unknown-linux-gnu" => ("linux", "aarch64"),
        "x86_64-apple-darwin" => ("macos", "x86_64"),
        "aarch64-apple-darwin" => ("macos", "aarch64"),
        "x86_64-pc-windows-msvc" => ("windows", "x86_64"),
        "aarch64-pc-windows-msvc" => ("windows", "aarch64"),
        _ => bail!("{target} has no packages"),
    })
}

/// The version of the workspace and its target directory.
fn workspace() -> Result<(String, PathBuf)> {
    let metadata = cargo_metadata::MetadataCommand::new().no_deps().exec()?;
    let app = metadata.packages.iter().find(|package| package.name.as_str() == "ferrum-app");
    let version = app.context("no ferrum-app")?.version.to_string();
    Ok((version, metadata.target_directory.into_std_path_buf()))
}

/// Copies a file, making the folder it goes into.
fn copy(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to).with_context(|| format!("{} could not be copied", from.display()))?;
    Ok(())
}

fn put_legal(build: &Build, dir: &Path) -> Result<()> {
    for file in LEGAL.map(Path::new) {
        copy(file, &dir.join(file.file_name().context("no name")?))?;
    }
    write(&dir.join(CRATE_LICENSES), &licenses::collect(&build.target)?)
}

/// Writes `text` to `path`, making its folder.
fn write(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text).with_context(|| format!("{} could not be written", path.display()))
}

/// Runs a tool that must succeed.
pub(crate) fn must(argv: &[&str]) -> Result<()> {
    ensure!(tools::run(argv, &[])?, "`{}` failed", argv.join(" "));
    Ok(())
}

/// `path` as an argument.
fn arg(path: &Path) -> Result<&str> {
    path.to_str().context("a path that is not text")
}

/// The files in `dist/`, sorted.
fn packages() -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(DIST).context("there is no dist/")? {
        let path = entry?.path();
        if path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn report() -> Result<bool> {
    for path in packages()? {
        out::info(&format!("{:>12} {}", path.metadata()?.len(), path.display()));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `bash -e` goes on after a failure on the left of `&&`.
    #[test]
    fn every_test_of_a_workflow_can_fail() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        for name in ["ci.yml", "release.yml"] {
            let text = std::fs::read_to_string(root.join(".github/workflows").join(name)).unwrap();
            let tests = text.lines().map(str::trim).filter(|line| line.starts_with("test "));
            let hidden: Vec<&str> = tests.filter(|line| line.contains("&&")).collect();
            assert_eq!(hidden, [""; 0], "{name}");
        }
    }

    #[test]
    fn every_target_of_a_release_has_a_platform() {
        assert_eq!(platform("aarch64-apple-darwin").unwrap(), ("macos", "aarch64"));
        assert_eq!(platform("x86_64-pc-windows-msvc").unwrap(), ("windows", "x86_64"));
        assert!(platform("wasm32-unknown-unknown").is_err());
    }

    #[test]
    fn a_program_over_its_limit_is_not_packed() {
        let programs = std::env::temp_dir().join(format!("ferrum-sizes-{}", std::process::id()));
        std::fs::create_dir_all(&programs).unwrap();
        let build = Build {
            version: "1.2.3".into(),
            target: String::new(),
            os: "linux",
            arch: "x86_64",
            programs: programs.clone(),
        };
        let size = |program: &str, bytes| {
            let file = std::fs::File::create(programs.join(program)).unwrap();
            file.set_len(bytes).unwrap();
        };
        size("ferrum", 6_000_000);
        size("ferrumd", 3_000_000);
        check_sizes(&build).unwrap();
        size("ferrumd", 3_000_001);
        assert!(check_sizes(&build).is_err());
        std::fs::remove_dir_all(&programs).unwrap();
        assert!(check_sizes(&build).is_err(), "nothing was built");
    }

    /// A change of any of these is a change of the programs.
    #[test]
    fn what_the_programs_are_made_of_starts_the_slow_jobs() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let text = std::fs::read_to_string(root.join(".github/workflows/ci.yml")).unwrap();
        for output in ["code=", "packages="] {
            let line =
                text.lines().find(|line| line.contains(&format!("echo \"{output}"))).unwrap();
            for part in [
                r"\.cargo/",
                r"Cargo\.",
                "crates/",
                "assets/",
                "packaging/",
                r"rust-toolchain\.toml",
            ] {
                assert!(line.contains(part), "{output} leaves out {part}");
            }
        }
    }
}
