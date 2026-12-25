//! Project files of earlier builds: they were named `<id>.toml.toml` (the extension was appended
//! twice). At start each is renamed to `<id>.toml` (`FR-DATA-004`: migrations are automatic); a
//! rename within one directory is atomic. When both names exist, the newer valid file wins and
//! the other is deleted; when neither is valid both stay, for the loader to set aside.

use std::io::Read as _;
use std::path::Path;
use std::time::SystemTime;

use ferrum_config::store::{self, MAX_FILE_BYTES};
use ferrum_project::{PROJECT_SCHEMA, Project};

/// The doubled extension of the earlier file names.
const LEGACY_SUFFIX: &str = ".toml.toml";
/// What is left after dropping one extension.
const EXTENSION: &str = ".toml";

/// Migrates every legacy file in `dir` (a missing or unreadable directory holds none).
pub(super) fn migrate(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(LEGACY_SUFFIX)) else {
            continue;
        };
        let target = dir.join(format!("{stem}{EXTENSION}"));
        migrate_one(&entry.path(), &target);
    }
}

/// Moves `legacy` to `target`, or keeps the newer valid of the two.
fn migrate_one(legacy: &Path, target: &Path) {
    let keep_legacy = match (valid_since(legacy), valid_since(target)) {
        (Some(_), None) => true,
        (Some(old), Some(new)) => old > new,
        (None, _) => return, // nothing usable to move: the loader sets it aside
    };
    let result =
        if keep_legacy { std::fs::rename(legacy, target) } else { std::fs::remove_file(legacy) };
    if let Err(error) = result {
        tracing::error!(kind = ?error.kind(), "a project file of an earlier build was not migrated");
    }
}

/// When the file was last written, if it holds a valid project.
fn valid_since(path: &Path) -> Option<SystemTime> {
    let file = std::fs::File::open(path).ok()?;
    let modified = file.metadata().ok()?.modified().ok()?;
    let mut text = String::new();
    let _read = file.take(MAX_FILE_BYTES).read_to_string(&mut text).ok()?;
    store::parse::<Project>(&text, &PROJECT_SCHEMA).ok().map(|_| modified)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use ferrum_project::{PROJECTS_DIR, ProjectId};
    use ferrum_testkit::temp::TempDir;

    /// A project file as the earlier build wrote it (`main`: `<id>.toml.toml`).
    fn write(dir: &Path, project: &Project, name: &str) -> PathBuf {
        let path = dir.join(name);
        store::save(&path, project, &PROJECT_SCHEMA).unwrap();
        path
    }

    fn project(name: &str) -> Project {
        let root = std::env::temp_dir();
        let mut parts = Project::new(ProjectId::new_random(), vec![root]).unwrap().into_parts();
        name.clone_into(&mut parts.name);
        Project::try_from(parts).unwrap()
    }

    #[test]
    fn a_legacy_file_is_renamed() {
        let home = TempDir::new("legacy-rename").unwrap();
        let dir = home.join(PROJECTS_DIR);
        let old = project("old");
        let target = dir.join(old.id().file_name());
        let legacy = write(&dir, &old, &format!("{}.toml", old.id().file_name()));
        migrate(&dir);
        assert!(!legacy.exists() && target.exists());
    }

    #[test]
    fn the_newer_valid_file_wins_and_the_other_goes() {
        let home = TempDir::new("legacy-both").unwrap();
        let dir = home.join(PROJECTS_DIR);
        let stale = project("stale");
        let mut parts = stale.clone().into_parts();
        "fresh".clone_into(&mut parts.name);
        let fresh = Project::try_from(parts).unwrap();
        let target = write(&dir, &stale, &stale.id().file_name());
        let legacy = write(&dir, &fresh, &format!("{}.toml", stale.id().file_name()));
        let older = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1);
        std::fs::File::options().write(true).open(&target).unwrap().set_modified(older).unwrap();
        migrate(&dir);
        assert!(!legacy.exists());
        let text = std::fs::read_to_string(&target).unwrap();
        assert_eq!(store::parse::<Project>(&text, &PROJECT_SCHEMA).unwrap().0.name(), "fresh");
        let invalid = dir.join(format!("{}.toml", target.file_name().unwrap().to_str().unwrap()));
        std::fs::write(&invalid, b"not a project").unwrap();
        migrate(&dir);
        assert!(invalid.exists(), "an invalid legacy file stays for the loader to set aside");
    }
}
