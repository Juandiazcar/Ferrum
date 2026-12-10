//! The IPC thread's chores of WP-09 (`docs/05` §5: blocking work stays off the main thread):
//! what dropped, picked or typed paths name and their git branches (`FR-PROJ-004`, read on
//! demand), and the folder-picker helper of ADR 0025 decision 3: `ferrum --pick-folder` opens
//! the native dialog, prints the chosen folders and exits. This thread starts it with its output
//! piped, and its read of the daemon also watches the helper (`ipc::read_or_wake`'s watch: the
//! output pipe on Unix, the process handle on Windows), so the answer is collected at once with
//! no other thread and no timer (`docs/02` §5, `NFR-PERF-06`).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use ferrum_platform::child_output::{ChildOutput, Drained};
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
    /// What the read watches while a helper runs: its output (`ferrum_platform::child_output`).
    fn watch(&self) -> Option<Watch<'_>>;
    /// The watch was ready: what the helper wrote so far is read, without blocking; once its
    /// output ended the helper is reaped and its answer returned.
    fn collect(&mut self) -> Option<(u64, Picked)>;
    /// Ends a running helper and reaps it (the daemon connection ended); its answer is `Failed`.
    fn abort(&mut self) -> Option<(u64, Picked)>;
}

/// A helper running: its token, process, output and what it wrote so far.
#[derive(Debug)]
struct Running {
    token: u64,
    child: Child,
    output: ChildOutput,
    read: Vec<u8>,
}

/// The real helper: this executable with [`PICK_FOLDER_OPTION`], one at a time
/// ([`MAX_PICKERS`]).
#[derive(Debug)]
pub(crate) struct HelperPicker {
    /// This executable.
    pub(crate) exe: PathBuf,
    /// The helper running.
    running: Option<Running>,
}

/// Folder pickers that run at once. Reason: one native dialog at a time per window, as the
/// dialog that asks waits for one answer; a second request is answered `Failed` at once.
pub(crate) const MAX_PICKERS: usize = 1;

impl HelperPicker {
    /// The helper is `exe`.
    pub(crate) fn new(exe: PathBuf) -> Self {
        Self { exe, running: None }
    }
}

impl Picker for HelperPicker {
    fn start(&mut self, token: u64) -> Option<(u64, Picked)> {
        if usize::from(self.running.is_some()) >= MAX_PICKERS {
            return Some((token, Picked::Failed));
        }
        let mut command = Command::new(&self.exe);
        command.arg(PICK_FOLDER_OPTION).arg(token.to_string());
        command.stdin(Stdio::null()).stderr(Stdio::null());
        match ChildOutput::spawn(command) {
            Ok((child, output)) => {
                self.running = Some(Running { token, child, output, read: Vec::new() });
                None
            }
            Err(error) => {
                // The dialog's path field is the fallback (`docs/14` Q-06).
                tracing::warn!(kind = ?error.kind(), "the folder picker could not start");
                Some((token, Picked::Failed))
            }
        }
    }

    fn watch(&self) -> Option<Watch<'_>> {
        self.running.as_ref().map(|running| running.output.watch())
    }

    fn collect(&mut self) -> Option<(u64, Picked)> {
        let running = self.running.as_mut()?;
        let drained = running.output.drain(&mut running.read);
        if matches!(drained, Ok(Drained::More)) {
            return None;
        }
        let Running { token, mut child, read, .. } = self.running.take()?;
        // The output ended: the helper exits (or a read failed: it is ended); either way it is
        // reaped here.
        if drained.is_err() {
            let _killed = child.kill();
        }
        let picked = match (drained, child.wait()) {
            (Ok(Drained::Ended), Ok(status)) if status.success() => Picked::Folders(decode(&read)),
            _ => Picked::Failed,
        };
        Some((token, picked))
    }

    fn abort(&mut self) -> Option<(u64, Picked)> {
        let Running { token, mut child, .. } = self.running.take()?;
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

    /// The helper's answer, waiting on its watch as the IPC thread's read does.
    fn answer(picker: &mut HelperPicker) -> (u64, Picked) {
        loop {
            if let Some(answer) = picker.collect() {
                return answer;
            }
            ferrum_platform::child_output::wait(picker.watch().unwrap()).unwrap();
        }
    }

    /// Paths of the large answer, and their length: 50 folders of 200 characters print far
    /// more than a pipe buffer (4 KiB on Windows).
    const PATHS: usize = 50;
    const NAME: usize = 200;

    /// A fake helper in `dir` that prints [`PATHS`] long paths as the real one does.
    #[cfg(unix)]
    fn large_helper(dir: &TempDir) -> PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        let script = dir.join("helper.sh");
        let body = format!(
            "#!/bin/sh\ni=0\nwhile [ $i -lt {PATHS} ]; do printf '/w/%0{NAME}d\\000' $i; i=$((i+1)); done\n"
        );
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    /// A fake helper in `dir` that prints [`PATHS`] long paths as the real one does (UTF-16).
    #[cfg(windows)]
    fn large_helper(dir: &TempDir) -> PathBuf {
        let script = dir.join("helper.cmd");
        let body = format!(
            "@powershell -NoProfile -NonInteractive -Command \"$o=[Console]::OpenStandardOutput(); \
             foreach($i in 1..{PATHS}){{ $b=[Text.Encoding]::Unicode.GetBytes('C:\\w\\' + ('x'*{NAME}) + [char]0); \
             $o.Write($b,0,$b.Length) }}; $o.Flush()\"\r\n"
        );
        std::fs::write(&script, body).unwrap();
        script
    }

    #[test]
    fn a_large_answer_is_read_while_the_helper_runs() {
        let dir = TempDir::new("helper").unwrap();
        let mut picker = HelperPicker::new(large_helper(&dir));
        assert_eq!(picker.start(9), None);
        let (token, answered) = answer(&mut picker);
        let Picked::Folders(paths) = answered else { panic!("no answer: {answered:?}") };
        assert_eq!((token, paths.len()), (9, PATHS), "every folder, the helper not blocked");
        assert!(paths.iter().all(|path| path.as_os_str().len() > NAME));
    }

    /// A helper that exits without an answer fails; one that prints nothing and succeeds is a
    /// cancelled dialog; a second start while one runs is refused; an aborted one is reaped.
    #[cfg(unix)]
    #[test]
    fn helpers_that_end_without_an_answer_are_reported() {
        let mut failing = HelperPicker::new(PathBuf::from("/usr/bin/false"));
        assert_eq!(failing.start(1), None);
        assert_eq!(failing.start(2), Some((2, Picked::Failed)), "one picker at a time");
        assert_eq!(answer(&mut failing), (1, Picked::Failed));
        let mut cancelled = HelperPicker::new(PathBuf::from("/usr/bin/true"));
        assert_eq!(cancelled.start(3), None);
        assert_eq!(answer(&mut cancelled), (3, Picked::Folders(Vec::new())));
        let mut aborted = HelperPicker::new(PathBuf::from("/bin/cat"));
        assert_eq!(aborted.start(4), None);
        assert_eq!(aborted.abort(), Some((4, Picked::Failed)));
        assert!(aborted.watch().is_none(), "nothing runs");
    }
}
