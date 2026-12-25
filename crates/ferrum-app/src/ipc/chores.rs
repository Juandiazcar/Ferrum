//! The IPC thread's chores of WP-09 (`docs/05` §5: blocking work stays off the main thread):
//! what dropped, picked or typed paths name and their git branches (`FR-PROJ-004`, read on
//! demand), and the helper process: `ferrum --pick-folder` (ADR 0025 decision 3) opens the
//! native dialog, prints the chosen folders and exits; `--pick-archive` and `--transfer`
//! (WP-14) choose an archive and export or import. This thread starts it with its output
//! piped, and its read of the daemon also watches the helper (`ipc::read_or_wake`'s watch: the
//! output pipe on Unix, the process handle on Windows), so the answer is collected at once with
//! no other thread and no timer (`docs/02` §5, `NFR-PERF-06`).

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use ferrum_platform::child_output::{ChildOutput, Drained};
use ferrum_platform::ipc::Watch;
use ferrum_ui::edit::DirInfo;

use crate::pick::{Picked, Task, decode};
use crate::transfer::{decode_outcome, encode_job};
use ferrum_project::transfer::{TransferFailure, TransferJob, TransferOutcome};

/// The option that makes `ferrum` the folder-picker helper.
pub(crate) const PICK_FOLDER_OPTION: &str = "--pick-folder";
/// The option that makes `ferrum` the archive-picker helper.
pub(crate) const PICK_ARCHIVE_OPTION: &str = "--pick-archive";
/// The option that makes `ferrum` the transfer helper.
pub(crate) const TRANSFER_OPTION: &str = "--transfer";

/// Starts the helper process and collects its answer.
pub(crate) trait Picker: Send {
    /// Starts a helper doing `task` for `token`; the answers to report at once: its own when it
    /// cannot start (one runs already, or the spawn failed). A `Discard` ends the one running
    /// first, as the user cancelled its dialog, and that one's answer is returned too: it may be
    /// a native picker, which the next one waits for.
    fn start(&mut self, token: u64, task: &Task) -> Vec<(u64, Picked)>;
    /// What the read watches while a helper runs: its output (`ferrum_platform::child_output`).
    fn watch(&self) -> Option<Watch<'_>>;
    /// The watch was ready: what the helper wrote so far is read, without blocking; once its
    /// output ended the helper is reaped and its answer returned.
    fn collect(&mut self) -> Option<(u64, Picked)>;
    /// Whether the helper running does an import. It outlives the daemon's connection: it ends
    /// what it began, finished or undone, while the user may be editing the same files.
    fn is_importing(&self) -> bool;
    /// Ends a running helper and reaps it (the daemon connection ended, or the UI exits: the next
    /// start ends an import then); its answer is `Failed`.
    fn abort(&mut self) -> Option<(u64, Picked)>;
}

/// A helper running: its token, process, output and what it wrote so far.
#[derive(Debug)]
struct Running {
    token: u64,
    kind: Kind,
    is_import: bool,
    child: Child,
    output: ChildOutput,
    read: Vec<u8>,
}

/// How a helper's output reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Paths,
    Outcome,
}

impl Kind {
    fn read(self, bytes: &[u8]) -> Picked {
        match self {
            Self::Paths => Picked::Paths(decode(bytes)),
            Self::Outcome => str::from_utf8(bytes)
                .ok()
                .and_then(|text| decode_outcome(text).ok())
                .map_or(Picked::Failed, Picked::Transferred),
        }
    }
}

/// The real helper: this executable with the task's option, one at a time ([`MAX_PICKERS`]).
#[derive(Debug)]
pub(crate) struct HelperPicker {
    /// This executable.
    pub(crate) exe: PathBuf,
    /// The helper running.
    running: Option<Running>,
}

/// Helpers that run at once. Reason: one native dialog at a time per window, as the dialog that
/// asks waits for one answer, and exports and imports never overlap; a second request is
/// answered at once.
pub(crate) const MAX_PICKERS: usize = 1;

impl HelperPicker {
    /// The helper is `exe`.
    pub(crate) fn new(exe: PathBuf) -> Self {
        Self { exe, running: None }
    }
}

impl Picker for HelperPicker {
    fn start(&mut self, token: u64, task: &Task) -> Vec<(u64, Picked)> {
        let mut answers = Vec::new();
        if matches!(task, Task::Transfer(TransferJob::Discard { .. })) {
            answers.extend(self.abort());
        }
        if usize::from(self.running.is_some()) >= MAX_PICKERS {
            answers.push((token, refused(task)));
            return answers;
        }
        match spawn(&self.exe, token, task) {
            Ok((child, output)) => {
                let kind =
                    if matches!(task, Task::Transfer(_)) { Kind::Outcome } else { Kind::Paths };
                let is_import = matches!(task, Task::Transfer(TransferJob::Import { .. }));
                let read = Vec::new();
                self.running = Some(Running { token, kind, is_import, child, output, read });
            }
            Err(error) => {
                // The dialog's path field is the fallback of a picker (`docs/14` Q-06).
                tracing::warn!(kind = ?error.kind(), "the helper could not start");
                answers.push((token, Picked::Failed));
            }
        }
        answers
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
        let Running { token, kind, mut child, read, .. } = self.running.take()?;
        // The output ended: the helper exits (or a read failed: it is ended); either way it is
        // reaped here.
        if drained.is_err() {
            let _killed = child.kill();
        }
        let picked = match (drained, child.wait()) {
            (Ok(Drained::Ended), Ok(status)) if status.success() => kind.read(&read),
            _ => Picked::Failed,
        };
        Some((token, picked))
    }

    fn is_importing(&self) -> bool {
        self.running.as_ref().is_some_and(|running| running.is_import)
    }

    fn abort(&mut self) -> Option<(u64, Picked)> {
        let Running { token, mut child, .. } = self.running.take()?;
        // Killing an exited child fails harmlessly; the wait reaps it either way.
        let _killed = child.kill();
        let _reaped = child.wait();
        Some((token, Picked::Failed))
    }
}

/// The answer to a task refused because another helper runs.
fn refused(task: &Task) -> Picked {
    match task {
        Task::Transfer(_) => Picked::Transferred(TransferOutcome::Failed(TransferFailure::Busy)),
        Task::Folders | Task::Archive => Picked::Failed,
    }
}

/// Starts `exe` doing `task`; a transfer's job goes to its standard input.
fn spawn(exe: &Path, token: u64, task: &Task) -> io::Result<(Child, ChildOutput)> {
    let (option, job) = match task {
        Task::Folders => (PICK_FOLDER_OPTION, None),
        Task::Archive => (PICK_ARCHIVE_OPTION, None),
        Task::Transfer(job) => (TRANSFER_OPTION, Some(encode_job(job).map_err(io::Error::other)?)),
    };
    let mut command = Command::new(exe);
    command.arg(option).arg(token.to_string()).stderr(Stdio::null());
    command.stdin(if job.is_some() { Stdio::piped() } else { Stdio::null() });
    let (mut child, output) = ChildOutput::spawn(command)?;
    // The helper reads its whole job before anything else, and the pipe closes with this scope.
    if let Some((mut input, job)) = child.stdin.take().zip(job)
        && let Err(error) = input.write_all(job.as_bytes())
    {
        let _killed = child.kill();
        let _reaped = child.wait();
        return Err(error);
    }
    Ok((child, output))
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
        assert_eq!(picker.start(9, &Task::Folders), []);
        let (token, answered) = answer(&mut picker);
        let Picked::Paths(paths) = answered else { panic!("no answer: {answered:?}") };
        assert_eq!((token, paths.len()), (9, PATHS), "every folder, the helper not blocked");
        assert!(paths.iter().all(|path| path.as_os_str().len() > NAME));
    }

    /// A helper that exits without an answer fails; one that prints nothing and succeeds is a
    /// cancelled dialog; a second start while one runs is refused; an aborted one is reaped.
    #[cfg(unix)]
    #[test]
    fn helpers_that_end_without_an_answer_are_reported() {
        let mut failing = HelperPicker::new(PathBuf::from("/usr/bin/false"));
        assert_eq!(failing.start(1, &Task::Folders), []);
        assert_eq!(failing.start(2, &Task::Folders), [(2, Picked::Failed)], "one picker at a time");
        assert_eq!(answer(&mut failing), (1, Picked::Failed));
        let mut cancelled = HelperPicker::new(PathBuf::from("/usr/bin/true"));
        assert_eq!(cancelled.start(3, &Task::Folders), []);
        assert_eq!(answer(&mut cancelled), (3, Picked::Paths(Vec::new())));
        let mut aborted = HelperPicker::new(PathBuf::from("/bin/cat"));
        assert_eq!(aborted.start(4, &Task::Folders), []);
        assert_eq!(aborted.abort(), Some((4, Picked::Failed)));
        assert!(aborted.watch().is_none(), "nothing runs");
    }
    /// The job reaches the helper's standard input and its outcome comes back; a second one is
    /// refused while it runs, and a `Discard` ends it first.
    #[cfg(unix)]
    #[test]
    fn a_transfer_gets_its_job_and_answers_with_its_outcome() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TempDir::new("transfer").unwrap();
        let script = dir.join("helper.sh");
        let body = "#!/bin/sh\n[ \"$1\" = --transfer ] || exit 1\njob=$(cat)\ncase \"$job\" in\n\
             *Discard*) printf 'schema_version = 1\\nbody = \"Discarded\"\\n';;\n\
             *) exec sleep 600;;\nesac\n";
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut helper = HelperPicker::new(script);
        let open = Task::Transfer(TransferJob::Open { id: 1, path: "/a.ferrum".into() });
        assert_eq!(helper.start(1, &open), []);
        let busy = Picked::Transferred(TransferOutcome::Failed(TransferFailure::Busy));
        assert_eq!(helper.start(2, &open), [(2, busy)]);
        let discard = Task::Transfer(TransferJob::Discard { id: 1, path: None });
        assert_eq!(helper.start(3, &discard), [(1, Picked::Failed)]);
        assert_eq!(answer(&mut helper), (3, Picked::Transferred(TransferOutcome::Discarded)));
    }

    /// A native picker open over a dialog that is cancelled: the window hears that it ended, or
    /// it would refuse every later one.
    #[cfg(unix)]
    #[test]
    fn a_discard_reports_the_picker_it_ends() {
        let mut picker = HelperPicker::new(PathBuf::from("/bin/cat"));
        assert_eq!(picker.start(4, &Task::Folders), []);
        let job = TransferJob::Discard { id: 1, path: None };
        let told = picker.start(5, &Task::Transfer(job));
        assert_eq!(told.first(), Some(&(4, Picked::Failed)));
        let _ended = picker.abort();
    }
}
