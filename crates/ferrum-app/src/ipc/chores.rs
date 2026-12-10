//! The IPC thread's chores of WP-09 (`docs/05` §5: blocking work stays off the main thread):
//! what dropped, picked or typed paths name and their git branches (`FR-PROJ-004`, read on
//! demand), and the folder-picker helper of ADR 0025 decision 3: `ferrum --pick-folder` opens
//! the native dialog, prints the chosen folders and exits. This thread starts it with its output
//! piped, and its read of the daemon also watches the helper (`ipc::read_or_wake`'s watch: the
//! output pipe on Unix, the process handle on Windows), so the answer is collected at once with
//! no other thread and no timer (`docs/02` §5, `NFR-PERF-06`).

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use ferrum_platform::ipc::Watch;
use ferrum_ui::edit::DirInfo;

use crate::pick::{Picked, decode};

/// The option that makes `ferrum` the folder-picker helper.
pub(crate) const PICK_FOLDER_OPTION: &str = "--pick-folder";

/// Starts the folder-picker helper and collects its answer.
pub(crate) trait Picker: Send {
    /// Starts a helper for `token`; `Some` when it cannot start (one runs already, or the spawn
    /// failed), with the answer to report at once.
    fn start(&mut self, token: u64) -> Option<(u64, Picked)>;
    /// What the read watches while a helper runs.
    fn watch(&self) -> Option<Watch<'_>>;
    /// The helper's answer once it is done (blocking until it exits after its output ended);
    /// `None` when none runs.
    fn finish(&mut self) -> Option<(u64, Picked)>;
    /// The answer of a helper that exited, without blocking (between connections, when nothing
    /// watches it).
    fn poll(&mut self) -> Option<(u64, Picked)>;
    /// Ends a running helper (the daemon connection ended); its answer is `Failed`.
    fn abort(&mut self) -> Option<(u64, Picked)>;
}

/// The real helper: this executable with [`PICK_FOLDER_OPTION`], one at a time
/// ([`MAX_PICKERS`]).
#[derive(Debug)]
pub(crate) struct HelperPicker {
    /// This executable.
    pub(crate) exe: PathBuf,
    /// The helper running, with its token.
    pub(crate) running: Option<(u64, Child)>,
}

/// Folder pickers that run at once. Reason: one native dialog at a time per window, as the
/// dialog that asks waits for one answer; a second request is answered `Failed` at once.
pub(crate) const MAX_PICKERS: usize = 1;

impl Picker for HelperPicker {
    fn start(&mut self, token: u64) -> Option<(u64, Picked)> {
        if usize::from(self.running.is_some()) >= MAX_PICKERS {
            return Some((token, Picked::Failed));
        }
        let spawned = Command::new(&self.exe)
            .arg(PICK_FOLDER_OPTION)
            .arg(token.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Ok(child) => {
                self.running = Some((token, child));
                None
            }
            Err(error) => {
                // The dialog's path field is the fallback (`docs/14` Q-06).
                tracing::warn!(kind = ?error.kind(), "the folder picker could not start");
                Some((token, Picked::Failed))
            }
        }
    }

    #[cfg(unix)]
    fn watch(&self) -> Option<Watch<'_>> {
        use std::os::fd::AsFd;
        self.running.as_ref()?.1.stdout.as_ref().map(AsFd::as_fd)
    }

    #[cfg(windows)]
    fn watch(&self) -> Option<Watch<'_>> {
        use std::os::windows::io::AsHandle as _;
        self.running.as_ref().map(|(_, child)| child.as_handle())
    }

    fn finish(&mut self) -> Option<(u64, Picked)> {
        let (token, mut child) = self.running.take()?;
        let mut output = Vec::new();
        let read = child.stdout.take().map(|mut out| out.read_to_end(&mut output));
        let exited = child.wait();
        let picked = match (read, exited) {
            (Some(Ok(_)), Ok(status)) if status.success() => Picked::Folders(decode(&output)),
            _ => Picked::Failed,
        };
        Some((token, picked))
    }

    fn poll(&mut self) -> Option<(u64, Picked)> {
        let (_, child) = self.running.as_mut()?;
        match child.try_wait() {
            Ok(None) => None,
            _ => self.finish(),
        }
    }

    fn abort(&mut self) -> Option<(u64, Picked)> {
        let (token, mut child) = self.running.take()?;
        // Killing an exited child fails harmlessly; the wait reaps it either way.
        let _killed = child.kill();
        let _reaped = child.wait();
        Some((token, Picked::Failed))
    }
}

/// What each path names: a directory (with its branch) only when it is an absolute path to one;
/// a path the protocol cannot carry (not UTF-8) is not usable.
pub(crate) fn inspect(paths: &[PathBuf]) -> Vec<(PathBuf, DirInfo)> {
    paths
        .iter()
        .map(|path| {
            let info = if path.to_str().is_none() {
                DirInfo::NotUsable
            } else if path.is_absolute() && path.is_dir() {
                DirInfo::Directory(super::worker::branch_of(path))
            } else {
                DirInfo::NotADirectory
            };
            (path.clone(), info)
        })
        .collect()
}

/// The branch of each directory of `dirs` (`FR-PROJ-004`).
pub(crate) fn branches(dirs: &[PathBuf]) -> Vec<(PathBuf, Option<String>)> {
    dirs.iter().map(|dir| (dir.clone(), super::worker::branch_of(Path::new(dir)))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrum_testkit::temp::TempDir;

    #[test]
    fn only_usable_absolute_directories_are_directories() {
        let dir = TempDir::new("inspect").unwrap();
        let file = dir.join("file.txt");
        std::fs::write(&file, b"x").unwrap();
        let repo = dir.join("repo");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join(".git").join("HEAD"), b"ref: refs/heads/main\n").unwrap();
        let paths = [repo, file, PathBuf::from("relative"), dir.join("missing")];
        let infos: Vec<DirInfo> = inspect(&paths).into_iter().map(|(_, info)| info).collect();
        assert_eq!(infos[0], DirInfo::Directory(Some("main".into())));
        assert!(infos[1..].iter().all(|info| *info == DirInfo::NotADirectory));
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_is_not_utf8_is_not_usable() {
        use std::os::unix::ffi::OsStrExt as _;
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(b"/tmp/\xff"));
        assert_eq!(inspect(&[path])[0].1, DirInfo::NotUsable);
    }

    /// A helper that exits without an answer fails; one that prints nothing and succeeds is a
    /// cancelled dialog; a second start while one runs is refused.
    #[cfg(unix)]
    #[test]
    fn helpers_that_end_without_an_answer_are_reported() {
        let mut failing = HelperPicker { exe: PathBuf::from("/usr/bin/false"), running: None };
        assert_eq!(failing.start(1), None);
        assert_eq!(failing.start(2), Some((2, Picked::Failed)), "one picker at a time");
        assert_eq!(failing.finish(), Some((1, Picked::Failed)));
        let mut cancelled = HelperPicker { exe: PathBuf::from("/usr/bin/true"), running: None };
        assert_eq!(cancelled.start(3), None);
        assert!(cancelled.watch().is_some());
        assert_eq!(cancelled.finish(), Some((3, Picked::Folders(Vec::new()))));
        let mut aborted = HelperPicker { exe: PathBuf::from("/bin/cat"), running: None };
        assert_eq!(aborted.start(4), None);
        assert_eq!(aborted.abort(), Some((4, Picked::Failed)));
        assert_eq!(aborted.poll(), None, "nothing runs");
    }
}
