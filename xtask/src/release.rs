//! `cargo xtask release prepare VERSION` (`docs/06` §8): sets the version, runs the full checks,
//! writes `CHANGELOG.md` with `git-cliff` and opens the pull request. It makes no tag and no
//! release: the maintainer tags what was merged. `--dry-run` only shows what
//! would change.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use cargo_metadata::semver::Version;

use crate::dist::must;
use crate::{check, dist, out, tools};

const MANIFEST: &str = "Cargo.toml";
const LOCK: &str = "Cargo.lock";

/// Whether anything is changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Real,
    DryRun,
}

pub(crate) fn prepare(version: &str, mode: Mode) -> Result<bool> {
    dist::enter_root()?;
    let new = Version::parse(version).context("the version is not one")?;
    let (files, old) = bump_all(Path::new(""), &new)?;
    let tag = format!("v{new}");
    if mode == Mode::DryRun {
        for Bumped { path, before, after } in &files {
            let lines = changed(before, after);
            out::info(&format!("{old} -> {new}, in {lines} lines of {}", path.display()));
        }
        return tools::run(&["git", "cliff", "--unreleased", "--tag", &tag], &[]);
    }
    let status = tools::capture(&["git", "status", "--porcelain"])?;
    ensure!(status.is_empty(), "there are changes that are not committed");
    let branch = format!("chore/release-{tag}");
    must(&["git", "switch", "-c", &branch])?;
    for Bumped { path, after, .. } in files {
        std::fs::write(path, after)?;
    }
    must(&["cargo", "update", "--workspace", "--offline"])?;
    must(&["git", "cliff", "--tag", &tag, "-o", "CHANGELOG.md"])?;
    if !check::run(check::Scope::Full)? {
        out::error("the checks failed: nothing is committed");
        return Ok(false);
    }
    let title = format!("chore(release): {tag}");
    must(&["git", "commit", "-s", "-a", "-m", &title])?;
    must(&["git", "push", "-u", "origin", &branch])?;
    must(&["gh", "pr", "create", "--title", &title, "--body-file", "docs/release/checklist.md"])?;
    Ok(true)
}

/// A file and what it becomes.
struct Bumped {
    path: PathBuf,
    before: String,
    after: String,
}

/// The files below `root` that hold the version, with `new` in its place, and the version they
/// had. The lock file of the workspace is not one of them: cargo writes it.
fn bump_all(root: &Path, new: &Version) -> Result<(Vec<Bumped>, Version)> {
    let path = root.join(MANIFEST);
    let before = std::fs::read_to_string(&path)?;
    let (after, old) = bump(&before, new)?;
    ensure!(*new > old, "{new} is not newer than {old}");
    let mut files = vec![Bumped { path, before, after }];
    for entry in std::fs::read_dir(root.join("crates"))? {
        // A workspace of its own, which cargo does not raise with the others.
        let fuzz = entry?.path().join("fuzz");
        if !fuzz.is_dir() {
            continue;
        }
        for (name, set) in [(MANIFEST, set_version as fn(&str, _) -> _), (LOCK, set_locked)] {
            let path = fuzz.join(name);
            let before = std::fs::read_to_string(&path)
                .with_context(|| format!("{} cannot be read", path.display()))?;
            let after = set(&before, (&old, new));
            ensure!(before != after, "{} does not hold {old}", path.display());
            files.push(Bumped { path, before, after });
        }
    }
    Ok((files, old))
}

/// The manifest with the version of the workspace and of its crates set to `new`, and the version
/// it had.
fn bump(manifest: &str, new: &Version) -> Result<(String, Version)> {
    let table: toml::Table = manifest.parse()?;
    let old = table.get("workspace").and_then(|table| table.get("package"));
    let old = old.and_then(|table| table.get("version")).and_then(toml::Value::as_str);
    let old = Version::parse(old.context("the workspace has no version")?)?;
    Ok((set_version(manifest, (&old, new)), old))
}

/// The manifest with `new` where a package or a crate of this repository has the version `old`.
fn set_version(manifest: &str, (old, new): (&Version, &Version)) -> String {
    let (from, to) = (format!("version = \"{old}\""), format!("version = \"{new}\""));
    let is_ours = |line: &str| line.starts_with(&from) || line.contains("path = \"");
    let lines = manifest.split_inclusive('\n');
    lines
        .map(|line| if is_ours(line) { line.replace(&from, &to) } else { line.to_owned() })
        .collect()
}

/// The lock file with `new` where a crate of this repository, which has no source, has the version
/// `old`. As text, so that nothing else in it moves and no crate has to be downloaded.
fn set_locked(lock: &str, (old, new): (&Version, &Version)) -> String {
    let (from, to) = (format!("\nversion = \"{old}\"\n"), format!("\nversion = \"{new}\"\n"));
    let packages = lock.split_inclusive("\n\n");
    let set = |text: &str| {
        if text.contains("\nsource = ") { text.to_owned() } else { text.replace(&from, &to) }
    };
    packages.map(set).collect()
}

fn changed(before: &str, after: &str) -> usize {
    before.lines().zip(after.lines()).filter(|(before, after)| before != after).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_workspace_and_its_crates_get_the_version_and_no_one_else() {
        let manifest = "[workspace.package]\nversion = \"0.1.0\"\n[workspace.dependencies]\n\
                        a = { path = \"crates/a\", version = \"0.1.0\" }\n\
                        other = { version = \"0.1.0\" }\n";
        let (bumped, old) = bump(manifest, &Version::new(0, 2, 0)).unwrap();
        assert_eq!(old, Version::new(0, 1, 0));
        assert_eq!(changed(manifest, &bumped), 2);
        assert!(bumped.contains("other = { version = \"0.1.0\" }"));
    }

    #[test]
    fn this_repository_can_be_bumped() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let (files, _) = bump_all(root, &Version::new(9, 9, 9)).unwrap();
        let lines = |file: &Bumped| changed(&file.before, &file.after);
        assert_eq!(files.first().map(lines), Some(12), "the workspace and its 11 crates");
    }

    /// Cargo refuses a path dependency whose version is another one, and `--locked` a lock file
    /// that has the one of before: the nightly fuzz jobs would fail after a release.
    #[test]
    fn every_fuzz_crate_gets_the_version_too() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let (files, old) = bump_all(root, &Version::new(9, 9, 9)).unwrap();
        for package in ["config", "proto", "scrollback", "vt"] {
            let fuzz = root.join(format!("crates/ferrum-{package}/fuzz"));
            let after = |name| {
                let path = fuzz.join(name);
                files.iter().find(|file| file.path == path).map(|file| file.after.as_str()).unwrap()
            };
            let manifest: toml::Table = after(MANIFEST).parse().unwrap();
            let lock: toml::Table = after(LOCK).parse().unwrap();
            let is_ours = |name: &str| name.starts_with("ferrum-") && !name.ends_with("-fuzz");
            let needed = manifest["dependencies"].as_table().unwrap().iter();
            let needed = needed.filter(|(name, _)| is_ours(name)).map(|(_, needed)| needed);
            let locked = lock["package"].as_array().unwrap().iter();
            let locked = locked.filter(|package| is_ours(package["name"].as_str().unwrap()));
            let versions: Vec<_> = needed.chain(locked).map(|one| &one["version"]).collect();
            assert!(versions.len() >= 2, "{package}");
            assert!(versions.iter().all(|one| one.as_str() == Some("9.9.9")), "{package}, {old}");
        }
    }

    /// Also when a run that stopped half-way has set it already.
    #[test]
    fn a_version_that_is_not_newer_is_told_as_such() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let (_, now) = bump_all(root, &Version::new(9, 9, 9)).unwrap();
        let error = bump_all(root, &now).err().unwrap();
        assert_eq!(error.to_string(), format!("{now} is not newer than {now}"));
    }

    #[test]
    fn a_locked_crate_of_others_keeps_its_version() {
        let ours = "[[package]]\nname = \"a\"\nversion = \"0.1.0\"\n\n";
        let other = "[[package]]\nname = \"b\"\nversion = \"0.1.0\"\nsource = \"registry\"\n";
        let lock =
            set_locked(&format!("{ours}{other}"), (&Version::new(0, 1, 0), &Version::new(0, 2, 0)));
        assert_eq!(lock, format!("{}{other}", ours.replace("0.1.0", "0.2.0")));
    }
}
