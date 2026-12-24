//! The IPC thread's chores of WP-09 (`docs/05` §5: blocking work stays off the main thread):
//! what dropped, picked or typed paths name and their git branches (`FR-PROJ-004`, read on
//! demand), and the helper process: `ferrum --pick-folder` (ADR 0025 decision 3) opens the
//! native dialog, prints the chosen folders and exits; `--pick-archive` and `--transfer`
//! (WP-14) choose an archive and export or import; `--pick-theme` and `--pick-shortcuts` (WP-13)
//! choose the file the settings import, and `--list-installed` finds the fonts and shells they
//! offer. Beside it `ferrum-update --check` looks for an update (WP-18, ADR 0030). This thread
//! starts it with its output piped, and its read of the daemon also watches the helper
//! (`ipc::read_or_wake`'s watch: the output pipe on Unix, the process handle on Windows), so the
//! answer is collected at once with no other thread and no timer (`docs/02` §5, `NFR-PERF-06`).

use std::collections::VecDeque;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use ferrum_app::update::{CHECK_OPTION, channel_word};
use ferrum_platform::child_output::{ChildOutput, Drained};
use ferrum_platform::ipc::Watch;
use ferrum_ui::edit::DirInfo;

use crate::pick::{Check, Picked, Task, decode};
use crate::transfer::{decode_outcome, encode_job};
use ferrum_project::transfer::{TransferFailure, TransferJob, TransferOutcome};

/// The option that makes `ferrum` the folder-picker helper.
pub(crate) const PICK_FOLDER_OPTION: &str = "--pick-folder";
/// The option that makes `ferrum` the archive-picker helper.
pub(crate) const PICK_ARCHIVE_OPTION: &str = "--pick-archive";
/// The option that makes `ferrum` the picker of theme files.
pub(crate) const PICK_THEME_OPTION: &str = "--pick-theme";
/// The option that makes `ferrum` the picker of files of shortcuts.
pub(crate) const PICK_KEYS_OPTION: &str = "--pick-shortcuts";
/// The option that makes `ferrum` the transfer helper.
pub(crate) const TRANSFER_OPTION: &str = "--transfer";
/// The option that makes `ferrum` list the fonts and shells.
pub(crate) const INSTALLED_OPTION: &str = "--list-installed";

/// Starts the helper process and collects its answer.
pub(crate) trait Picker: Send {
    /// Starts a helper doing `task` for `token`; the answers to report at once: its own when it
    /// cannot start (one runs already, or the spawn failed). A `Discard` ends the one running
    /// first if it is of the same window, whose dialog was cancelled, and that one's answer is
    /// returned too: it may be a native picker, which the next one waits for. It is never
    /// refused: it waits its turn.
    fn start(&mut self, token: u64, task: &Task) -> Vec<(u64, Picked)>;
    /// What the read watches while helpers run: their outputs (`ferrum_platform::child_output`),
    /// the updater's last.
    fn watches(&self) -> [Option<Watch<'_>>; 2];
    /// The watch was ready: what the helper wrote so far is read, without blocking; once its
    /// output ended the helper is reaped and its answer returned.
    fn collect(&mut self) -> Option<(u64, Picked)>;
    /// Whether the helper running goes on without the daemon's connection: an import, which ends
    /// what it began, finished or undone, while the user may be editing the same files; or a
    /// `Discard`, which needs no daemon.
    fn outlives_connection(&self) -> bool;
    /// Ends a running helper and reaps it (the daemon connection ended); its answer is `Failed`.
    /// A `Discard` is left to end by itself.
    fn abort(&mut self) -> Option<(u64, Picked)>;
    /// The UI exits: a running helper is ended, and the next start ends an import. Every `Discard`
    /// that waits starts, and goes on after the UI. So does a check for updates: a download would
    /// never end for who opens Ferrum for a minute.
    fn leave(&mut self);
}

/// A helper running: its token, process, output and what it wrote so far.
#[derive(Debug)]
struct Running {
    token: u64,
    kind: Kind,
    /// The transfer that an import finishes.
    import: Option<u64>,
    is_discard: bool,
    child: Child,
    output: ChildOutput,
    read: Vec<u8>,
}

/// How a helper's output reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Paths,
    Outcome,
    Installed,
    Update,
}

impl Kind {
    fn read(self, bytes: &[u8]) -> Picked {
        match self {
            Self::Paths => Picked::Paths(decode(bytes)),
            Self::Outcome => str::from_utf8(bytes)
                .ok()
                .and_then(|text| decode_outcome(text).ok())
                .map_or(Picked::Failed, Picked::Transferred),
            Self::Installed => str::from_utf8(bytes)
                .ok()
                .and_then(|text| crate::installed::decode(text).ok())
                .map_or(Picked::Failed, Picked::Installed),
            Self::Update => str::from_utf8(bytes)
                .ok()
                .and_then(|text| text.parse().ok())
                .map_or(Picked::Failed, Picked::Update),
        }
    }

    fn of(task: &Task) -> Self {
        match task {
            Task::Transfer(_) | Task::Discard { .. } => Self::Outcome,
            Task::Installed => Self::Installed,
            Task::Update(_) => Self::Update,
            Task::Folders | Task::Archive | Task::Theme | Task::Keys => Self::Paths,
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
    /// The list of what is installed that waits: it gives way to every other task, for which
    /// the user waits.
    waiting: Option<u64>,
    /// The check for updates running, beside any other helper: no one waits for it.
    updating: Option<Running>,
    /// What waits to be removed: at most one for each dialog that was left.
    discards: VecDeque<(u64, Task)>,
}

/// Helpers that run at once. Reason: one native dialog at a time per window, as the dialog that
/// asks waits for one answer, and exports and imports never overlap; a second request is
/// answered at once.
pub(crate) const MAX_PICKERS: usize = 1;

impl HelperPicker {
    /// The helper is `exe`.
    pub(crate) fn new(exe: PathBuf) -> Self {
        Self { exe, running: None, waiting: None, updating: None, discards: VecDeque::new() }
    }

    /// Starts what waited for the helper that ended.
    fn start_waiting(&mut self) {
        while self.running.is_none()
            && let Some((token, task)) = self.discards.pop_front()
        {
            // When it cannot start, the next start of Ferrum removes what it should.
            self.running = run(&self.exe, token, &task);
        }
        if let Some(waiting) = self.waiting.take() {
            // It answers only when it cannot start: the page then lists nothing.
            let _failed = self.start(waiting, &Task::Installed);
        }
    }
}

impl Picker for HelperPicker {
    fn start(&mut self, token: u64, task: &Task) -> Vec<(u64, Picked)> {
        let mut answers = Vec::new();
        if let Task::Update(_) = task {
            return self.start_update(token, task);
        }
        if let Task::Discard { ends, .. } = task
            && self.running.as_ref().is_some_and(|running| ends.contains(&running.token))
        {
            // Whatever waits, the list of another window too, still has its turn.
            answers.extend(self.end_running());
        }
        if *task == Task::Installed && self.running.is_some() {
            self.waiting = Some(token);
            return answers;
        }
        if let Some(Running { token, mut child, .. }) =
            self.running.take_if(|running| running.kind == Kind::Installed)
        {
            end(&mut child);
            self.waiting = Some(token);
        }
        if matches!(task, Task::Discard { .. }) {
            self.discards.push_back((token, task.clone()));
            self.start_waiting();
            return answers;
        }
        if usize::from(self.running.is_some()) >= MAX_PICKERS {
            answers.push((token, refused(task)));
            return answers;
        }
        // The dialog's path field is the fallback of a picker (`docs/14` Q-06).
        match run(&self.exe, token, task) {
            Some(running) => self.running = Some(running),
            None => answers.push((token, Picked::Failed)),
        }
        answers
    }

    fn watches(&self) -> [Option<Watch<'_>>; 2] {
        [&self.running, &self.updating].map(|slot| Some(slot.as_ref()?.output.watch()))
    }

    fn collect(&mut self) -> Option<(u64, Picked)> {
        let Some((token, picked)) = finished(&mut self.running) else {
            return finished(&mut self.updating);
        };
        self.start_waiting();
        Some((token, picked))
    }

    fn outlives_connection(&self) -> bool {
        self.running.as_ref().is_some_and(|running| running.import.is_some() || running.is_discard)
    }

    fn abort(&mut self) -> Option<(u64, Picked)> {
        self.waiting = None;
        let ended = self.end_running()?;
        self.start_waiting();
        Some(ended)
    }

    fn leave(&mut self) {
        let _answer = finished(&mut self.running); // an import that is over leaves nothing to finish
        let import = self.running.as_ref().and_then(|running| running.import);
        let _ended = self.end_running();
        // Each removes a directory of its own: they need not wait for each other.
        for (token, task) in self.discards.drain(..) {
            let is_of_import = matches!(&task,
                Task::Discard { job: TransferJob::Discard { id, .. }, .. } if Some(*id) == import);
            // The next start needs what an import that was cut short unpacked, and removes it.
            if !is_of_import {
                let _goes_on = run(&self.exe, token, &task);
            }
        }
    }
}

impl HelperPicker {
    /// Ends the helper running, but a `Discard`, and reaps it: it failed.
    fn end_running(&mut self) -> Option<(u64, Picked)> {
        let Running { token, mut child, .. } = self.running.take_if(|r| !r.is_discard)?;
        end(&mut child);
        Some((token, Picked::Failed))
    }

    /// Starts a check for updates unless one runs.
    fn start_update(&mut self, token: u64, task: &Task) -> Vec<(u64, Picked)> {
        if self.updating.is_some() {
            return vec![(token, Picked::Failed)];
        }
        let name = format!("ferrum-update{}", std::env::consts::EXE_SUFFIX);
        self.updating = run(&self.exe.with_file_name(name), token, task);
        if self.updating.is_some() { Vec::new() } else { vec![(token, Picked::NoUpdater)] }
    }
}

/// Starts the program `exe` doing `task`; `None` when it does not start.
fn run(exe: &Path, token: u64, task: &Task) -> Option<Running> {
    match spawn(exe, token, task) {
        Ok((child, output)) => {
            let kind = Kind::of(task);
            let import = match task {
                Task::Transfer(TransferJob::Import { id, .. }) => Some(*id),
                _ => None,
            };
            let is_discard = matches!(task, Task::Discard { .. });
            let read = Vec::new();
            Some(Running { token, kind, import, is_discard, child, output, read })
        }
        Err(error) => {
            tracing::warn!(kind = ?error.kind(), "the helper could not start");
            None
        }
    }
}

/// Reads what the helper in `slot` wrote; its answer once its output ended, the slot empty then.
fn finished(slot: &mut Option<Running>) -> Option<(u64, Picked)> {
    let running = slot.as_mut()?;
    let drained = running.output.drain(&mut running.read);
    if matches!(drained, Ok(Drained::More)) {
        return None;
    }
    let Running { token, kind, mut child, read, .. } = slot.take()?;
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

/// Ends `child` and reaps it; killing one that exited fails harmlessly.
fn end(child: &mut Child) {
    let _killed = child.kill();
    let _reaped = child.wait();
}

/// The answer to a task refused because another helper runs.
fn refused(task: &Task) -> Picked {
    match task {
        Task::Transfer(_) => Picked::Transferred(TransferOutcome::Failed(TransferFailure::Busy)),
        _ => Picked::Failed,
    }
}

/// Starts `exe` doing `task`; a transfer's job goes to its standard input.
fn spawn(exe: &Path, token: u64, task: &Task) -> io::Result<(Child, ChildOutput)> {
    let (option, job) = match task {
        Task::Folders => (PICK_FOLDER_OPTION, None),
        Task::Archive => (PICK_ARCHIVE_OPTION, None),
        Task::Theme => (PICK_THEME_OPTION, None),
        Task::Keys => (PICK_KEYS_OPTION, None),
        Task::Installed => (INSTALLED_OPTION, None),
        Task::Update(_) => (CHECK_OPTION, None),
        Task::Transfer(job) | Task::Discard { job, .. } => {
            (TRANSFER_OPTION, Some(encode_job(job).map_err(io::Error::other)?))
        }
    };
    let mut command = Command::new(exe);
    command.arg(option).arg(token.to_string()).stderr(Stdio::null());
    if let Task::Update(Check { channel, state }) = task {
        command.arg(channel_word(*channel)).arg(state);
    }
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
mod tests;
