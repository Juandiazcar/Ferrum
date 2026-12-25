//! The plan of a swap: its entries, and what each new file looked like before it was put in
//! place, so that an undo can tell a file the user changed since.

use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::is_below;

/// Starts the line of a file; an entry has none in it.
const FILE_MARK: char = '\t';

/// The recorded plan; empty when no move was made.
#[derive(Debug, Default)]
pub(super) struct Plan {
    pub(super) entries: Vec<String>,
    files: HashSet<String>,
}

impl Plan {
    /// The text of the plan of `entries`, whose new versions are below `new_dir`.
    pub(super) fn text(entries: &[String], new_dir: &Path) -> io::Result<String> {
        let mut lines = entries.to_vec();
        for entry in entries {
            lines.extend(files(new_dir, entry)?);
        }
        Ok(lines.join("\n"))
    }

    /// The plan in `path`; an empty one when there is none.
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let (files, entries): (Vec<&str>, Vec<&str>) =
            text.lines().partition(|line| line.starts_with(FILE_MARK));
        if !entries.iter().all(|entry| is_below(entry)) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let owned = |lines: Vec<&str>| lines.into_iter().map(str::to_owned).collect::<Vec<_>>();
        Ok(Self { entries: owned(entries), files: owned(files).into_iter().collect() })
    }

    /// Whether `new_dir` holds under `entry` a file that is not as it was put in place.
    pub(super) fn is_changed(&self, new_dir: &Path, entry: &str) -> io::Result<bool> {
        Ok(files(new_dir, entry)?.iter().any(|file| !self.files.contains(file)))
    }
}

/// A line for each file of `entry` below `dir`; none when it is not there.
fn files(dir: &Path, entry: &str) -> io::Result<Vec<String>> {
    let mut lines = Vec::new();
    let mut left = vec![dir.join(entry)];
    while let Some(path) = left.pop() {
        let meta = match fs::symlink_metadata(&path) {
            Ok(meta) => meta,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if meta.is_dir() {
            for child in fs::read_dir(&path)? {
                left.push(child?.path());
            }
            continue;
        }
        let name = path.strip_prefix(dir).unwrap_or(&path);
        // Escaped, it fits a line whatever is in it.
        let name = name.as_os_str().as_encoded_bytes().escape_ascii();
        lines.push(format!("{FILE_MARK}{} {name}", version(&meta)));
    }
    Ok(lines)
}

/// What another version of a file does not share: a rename keeps all of it, an editor that writes
/// the file again or replaces it does not.
fn version(meta: &Metadata) -> String {
    #[cfg(unix)]
    let number = std::os::unix::fs::MetadataExt::ino(meta);
    #[cfg(not(unix))]
    let number = 0;
    let modified = meta.modified().ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok());
    format!("{} {} {number}", meta.len(), modified.unwrap_or_default().as_nanos())
}
