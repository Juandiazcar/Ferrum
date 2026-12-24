//! `cargo xtask release prepare VERSION` (`docs/06` §8): sets the version, runs the full checks,
//! writes `CHANGELOG.md` with `git-cliff` and opens the pull request. It makes no tag and no
//! release: the maintainer tags what was merged. `--dry-run` only shows what
//! would change.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use cargo_metadata::semver::Version;

use crate::dist::must;
use crate::{check, dist, out, tools};

const MANIFEST: &str = "Cargo.toml";

/// Whether anything is changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Real,
    DryRun,
}

pub(crate) fn prepare(version: &str, mode: Mode) -> Result<bool> {
    dist::enter_root()?;
    let new = Version::parse(version).context("the version is not one")?;
    let manifest = std::fs::read_to_string(MANIFEST)?;
    let (bumped, old) = bump(&manifest, &new)?;
    ensure!(new > old, "{new} is not newer than {old}");
    let tag = format!("v{new}");
    if mode == Mode::DryRun {
        out::info(&format!(
            "{old} -> {new}, in {} lines of Cargo.toml",
            changed(&manifest, &bumped)
        ));
        return tools::run(&["git", "cliff", "--unreleased", "--tag", &tag], &[]);
    }
    let status = tools::capture(&["git", "status", "--porcelain"])?;
    ensure!(status.is_empty(), "there are changes that are not committed");
    let branch = format!("chore/release-{tag}");
    must(&["git", "switch", "-c", &branch])?;
    std::fs::write(Path::new(MANIFEST), bumped)?;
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

/// The manifest with the version of the workspace and of its crates set to `new`, and the version
/// it had.
fn bump(manifest: &str, new: &Version) -> Result<(String, Version)> {
    let table: toml::Table = manifest.parse()?;
    let old = table.get("workspace").and_then(|table| table.get("package"));
    let old = old.and_then(|table| table.get("version")).and_then(toml::Value::as_str);
    let old = old.context("the workspace has no version")?;
    let (from, to) = (format!("version = \"{old}\""), format!("version = \"{new}\""));
    let is_ours = |line: &str| line.starts_with(&from) || line.contains("path = \"crates/");
    let lines = manifest.split_inclusive('\n');
    let bumped = lines
        .map(|line| if is_ours(line) { line.replace(&from, &to) } else { line.to_owned() })
        .collect();
    Ok((bumped, Version::parse(old)?))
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
        let manifest = std::fs::read_to_string(root.join(MANIFEST)).unwrap();
        let (bumped, _) = bump(&manifest, &Version::new(9, 9, 9)).unwrap();
        assert_eq!(changed(&manifest, &bumped), 12, "the workspace and its 11 crates");
    }
}
