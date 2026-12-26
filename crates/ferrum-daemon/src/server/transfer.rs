//! The daemon's part of an export or import (protocol 1.5, `FR-DATA-002`, `FR-DATA-003`), one at
//! a time. The files are the worker's job (`crate::transfer`, `crate::history`); here is the
//! order of things:
//!
//! - **Export**: the projects as they are now, then, when asked, one session's history after the
//!   other, each once its terminal is here. It stops when its client is gone.
//! - **Import**: while the worker replaces the files, clients change no project but by closing
//!   sessions (`waiting.rs`), and the project writes and announcements that come up wait; it stops
//!   between two slices when its client is gone. Once the files are in place the settings are read
//!   again, for the imported sessions may name imported profiles; the old projects (when
//!   replacing) end with their sessions, the new ones are announced, and their sessions start one
//!   per turn, so starting many shells never holds up the others' frames.
//! - **History**: the terminal of an imported session is lent to the worker, which reads its
//!   history back before any output of the new shell.

use std::collections::{HashSet, VecDeque};
use std::io;
use std::path::Path;
use std::sync::Arc;

use ferrum_project::transfer::{HISTORY_DIR, history_file, staging_dir};
use ferrum_proto::{
    ClientMessage, DaemonMessage, ImportMode, ProjectEvent, ProjectId, SessionId, StageScope,
    TRANSFER_MINOR, TransferResult,
};

use super::Daemon;
use super::backlog::Backlog;
use super::lifecycle::Start;
use super::state::project_info;
use crate::history::{Dump, Replay};
use crate::session::guarded;
use crate::transfer::{Import, ImportError, ImportJob, Imported, history_path, waiting_histories};
use crate::worker::Job;

/// What a session failed while its screen was copied for an export reports.
const FAILED_IN_EXPORT: &str = "internal error while exporting the history";

/// Who asked, and for which transfer.
#[derive(Debug, Clone, Copy)]
pub(super) struct Asker {
    client: u64,
    request: u64,
    transfer: u64,
}

/// What is under way.
pub(super) enum Stage {
    Export {
        asker: Asker,
        /// The sessions whose history is still to be written.
        histories: VecDeque<SessionId>,
        /// The worker has a job of it.
        is_waiting: bool,
    },
    Import {
        asker: Asker,
        mode: ImportMode,
        /// Writes and announcements that wait for the import. Clients only close sessions
        /// meanwhile: at most a write per project, and what tells of each session that ended.
        held: Backlog,
    },
}

/// Whether imported sessions start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Starts {
    /// One a turn.
    Go,
    /// *End sessions* came after the import (`ending.rs`): they stay listed, as those of a daemon
    /// that is not running, until a client comes that may show them.
    Held,
    /// One came, but *End sessions* is not done yet.
    Wanted,
}

/// The export or import under way, and what imports left to do.
pub(super) struct Transfers {
    pub(super) stage: Option<Stage>,
    /// Imported sessions that have not started.
    starting: VecDeque<Start>,
    starts: Starts,
    /// Sessions whose imported history was not read back yet.
    histories: HashSet<u64>,
    /// Terminals lent to read a history.
    replaying: HashSet<SessionId>,
}

impl Transfers {
    pub(super) fn new(data_dir: &Path) -> Self {
        Self {
            stage: None,
            starting: VecDeque::new(),
            starts: Starts::Go,
            histories: waiting_histories(data_dir),
            replaying: HashSet::new(),
        }
    }

    /// Whether the files of the projects are being replaced.
    pub(super) fn is_importing(&self) -> bool {
        matches!(self.stage, Some(Stage::Import { .. }))
    }

    /// How many jobs wait for the import.
    pub(super) fn held(&self) -> usize {
        match &self.stage {
            Some(Stage::Import { held, .. }) => held.len(),
            _ => 0,
        }
    }

    /// The terminal of `session` is back from the worker.
    pub(super) fn replayed(&mut self, session: SessionId) {
        self.replaying.remove(&session);
    }

    pub(super) fn has_sessions_to_start(&self) -> bool {
        self.starts == Starts::Go && !self.starting.is_empty()
    }

    /// Starts none of the sessions that an import brought or will bring.
    pub(super) fn hold_starts(&mut self) {
        if self.is_importing() || !self.starting.is_empty() {
            self.starts = Starts::Held;
        }
    }

    pub(super) fn want_starts(&mut self) {
        if self.starts == Starts::Held {
            self.starts = Starts::Wanted;
        }
    }

    /// *End sessions* is done.
    pub(super) fn settle_starts(&mut self) {
        if self.starts == Starts::Wanted {
            self.starts = Starts::Go;
        }
    }

    fn is_busy(&self) -> bool {
        self.stage.is_some() || !self.starting.is_empty() || !self.replaying.is_empty()
    }
}

impl Daemon {
    /// Starts an export or import, or answers why not.
    pub(super) fn handle_transfer(&mut self, client: u64, message: &ClientMessage) {
        if !self.clients.get(&client).is_some_and(|c| c.speaks(TRANSFER_MINOR)) {
            return;
        }
        let (ClientMessage::StageProjects { request, transfer, .. }
        | ClientMessage::ImportProjects { request, transfer, .. }) = *message
        else {
            return;
        };
        self.wants_sessions(client); // until they started the daemon is busy
        let asker = Asker { client, request, transfer };
        let now = self.ports.clock.now();
        let is_allowed = self.waiting.allow(client, now);
        if !is_allowed || self.is_backlog_full() || self.transfer.is_busy() {
            // Nothing was done that the answer has to follow, so it takes no job.
            let result = TransferResult::Busy;
            return self.replies.push((client, DaemonMessage::Transferred { request, result }));
        }
        match *message {
            ClientMessage::StageProjects { scope, .. } => self.start_export(asker, scope),
            ClientMessage::ImportProjects { mode, .. } => self.start_import(asker, mode),
            _ => {}
        }
    }

    /// Answers `asker` once what its request announced went out.
    fn transferred(&mut self, asker: Asker, result: TransferResult) {
        let message = DaemonMessage::Transferred { request: asker.request, result };
        self.submit(Job::Reply { client: asker.client, message: Box::new(message) });
    }

    fn start_export(&mut self, asker: Asker, scope: StageScope) {
        let dir = staging_dir(&self.config.data_dir, asker.transfer).join("data");
        let histories = match scope {
            StageScope::ProjectsAndHistory => self.sessions.keys().copied().collect(),
            _ => VecDeque::new(),
        };
        self.transfer.stage = Some(Stage::Export { asker, histories, is_waiting: true });
        self.submit(Job::Stage { files: self.projects.files(), dir });
    }

    pub(super) fn staged(&mut self, staged: io::Result<()>) {
        self.export_step(staged.map(|()| None));
    }

    pub(super) fn dumped(&mut self, dumped: io::Result<Option<Box<Dump>>>) {
        self.export_step(dumped);
    }

    /// The worker did a job of the export: `Ok(Some)` goes on, unless its client is gone.
    fn export_step(&mut self, done: io::Result<Option<Box<Dump>>>) {
        let Some(Stage::Export { asker, histories, is_waiting }) = &mut self.transfer.stage else {
            return;
        };
        let asker = *asker;
        match done {
            Err(error) => {
                tracing::error!(kind = ?error.kind(), "an export could not be written");
                self.transfer.stage = None;
                self.transferred(asker, TransferResult::Failed);
            }
            Ok(_) if !self.clients.contains_key(&asker.client) => self.transfer.stage = None,
            Ok(Some(dump)) => self.submit(Job::Dump(dump)),
            Ok(None) => {
                *is_waiting = false;
                if histories.is_empty() {
                    self.transfer.stage = None;
                    self.transferred(asker, TransferResult::Done);
                }
            }
        }
    }

    /// Starts the next piece of a transfer that waits for this thread: a history whose terminal
    /// is here, or an imported session.
    pub(super) fn advance_transfer(&mut self) {
        if self.transfer.has_sessions_to_start()
            && let Some(start) = self.transfer.starting.pop_front()
        {
            let listed = self.projects.owner_of(start.id.0).is_some(); // or removed meanwhile
            if listed {
                self.launch(&start, None);
            }
            if !self.transfer.has_sessions_to_start() {
                self.drop_histories();
            }
        }
        self.next_history();
    }

    /// Has the worker write the next history. Sessions closed meanwhile are passed over here:
    /// nothing would wake this thread for the one after them.
    fn next_history(&mut self) {
        while self.dump_next() {}
    }

    /// Whether there may be a next one to look at now.
    fn dump_next(&mut self) -> bool {
        let Some(Stage::Export { asker, histories, is_waiting: false }) = &mut self.transfer.stage
        else {
            return false;
        };
        let transfer = asker.transfer;
        let Some(&id) = histories.front() else { return false };
        let session = self.sessions.get(&id);
        if session.is_some_and(|session| session.term.is_none()) {
            return false; // lent to a reflow: it comes back to a later turn
        }
        histories.pop_front();
        let dir = staging_dir(&self.config.data_dir, transfer).join(HISTORY_DIR);
        let path = dir.join(history_file(id.0));
        let term = session.and_then(|session| session.term.as_deref());
        let dump = term.and_then(|term| guarded(|| Dump::of(term, path)));
        let has_failed = term.is_some() && dump.is_none();
        if let Some(Stage::Export { is_waiting, .. }) = &mut self.transfer.stage {
            *is_waiting = true;
        }
        match dump {
            Some(dump) => self.submit(Job::Dump(Box::new(dump))),
            None => self.export_step(Ok(None)), // the session was closed meanwhile
        }
        if has_failed {
            self.fail_session(id, FAILED_IN_EXPORT);
        }
        true
    }

    fn start_import(&mut self, asker: Asker, mode: ImportMode) {
        let job = ImportJob {
            data_dir: self.config.data_dir.clone(),
            settings_file: self.config.settings_file.clone(),
            settings: self.config.settings.clone(),
            transfer: asker.transfer,
            mode,
            order: self.projects.order().to_vec(),
            has_scratch: self.projects.scratch().is_some(),
            next_session: self.next_session,
        };
        self.submit(Job::Import(Box::new(Import::new(job))));
        self.transfer.stage = Some(Stage::Import { asker, mode, held: Backlog::default() });
    }

    /// A slice of the import is done: the next one, which undoes it when its client is gone.
    pub(super) fn importing(&mut self, mut import: Box<Import>) {
        let is_wanted = matches!(&self.transfer.stage, Some(Stage::Import { asker, .. })
            if self.clients.contains_key(&asker.client));
        if !is_wanted {
            import.cancel();
        }
        self.submit(Job::Import(import));
    }

    /// Keeps the project writes and what follows them while an import replaces the files: a
    /// write of an old project must not land among the new ones. `None`: kept.
    pub(super) fn hold_for_import(&mut self, job: Job) -> Option<Job> {
        let Some(Stage::Import { held, .. }) = &mut self.transfer.stage else { return Some(job) };
        match job {
            Job::Write(_) | Job::Store(_) | Job::Remove(_) | Job::Announce(_) => {
                held.push(job);
                None
            }
            other => Some(other),
        }
    }

    pub(super) fn imported(&mut self, imported: Result<Imported, ImportError>) {
        let Some(Stage::Import { asker, mode, mut held }) = self.transfer.stage.take() else {
            return;
        };
        let is_replaced = imported.is_ok() && mode == ImportMode::Replace;
        while let Some(job) = held.pop() {
            // The files of the replaced projects are in the backup, as they were.
            if !(is_replaced && matches!(job, Job::Write(_) | Job::Store(_) | Job::Remove(_))) {
                self.submit(job);
            }
        }
        match imported {
            Ok(imported) => {
                if is_replaced {
                    self.end_projects();
                }
                self.adopt(imported);
                if is_replaced {
                    self.forget_replaced();
                }
                self.transferred(asker, TransferResult::Done);
            }
            Err(error) => {
                tracing::error!(%error, "an import did not happen");
                self.transferred(asker, error.result());
            }
        }
    }

    /// Forgets every project, whose files an import replaced, and closes its sessions.
    fn end_projects(&mut self) {
        let old: Vec<ProjectId> = self.projects.order().iter().map(|id| ProjectId(id.0)).collect();
        self.projects.clear(); // first: closing its sessions writes no file then
        self.moving = None;
        let sessions: Vec<SessionId> = self.sessions.keys().copied().collect();
        for session in sessions {
            self.close_session(session);
        }
        for project_id in old {
            self.announce(DaemonMessage::ProjectEvent(ProjectEvent::Removed { project_id }));
        }
    }

    /// Takes the imported projects in and queues the start of their sessions.
    fn adopt(&mut self, imported: Imported) {
        self.adopt_settings(imported.settings);
        self.transfer.histories = imported.histories;
        for project in imported.projects {
            let info = project_info(&project);
            for start in Start::listed(&project) {
                self.next_session = self.next_session.max(start.id.0.saturating_add(1));
                self.transfer.starting.push_back(start);
            }
            self.projects.adopt(project);
            self.announce(DaemonMessage::ProjectEvent(ProjectEvent::Created(info)));
        }
    }

    /// Lends the terminal of a session that has just started to read its imported history.
    pub(super) fn replay_history(&mut self, id: SessionId) {
        if !self.transfer.histories.remove(&id.0) {
            return;
        }
        let Some(session) = self.sessions.get_mut(&id) else { return };
        let Some(term) = session.term.take() else { return };
        self.transfer.replaying.insert(id);
        let path = history_path(&self.config.data_dir, id.0);
        let replay = Replay::new(id, term, path);
        session.reflow_cancel = Arc::clone(&replay.loan);
        self.submit(Job::Replay(Box::new(replay)));
    }

    /// A slice of a history was read: the next one, unless the session was closed or failed.
    pub(super) fn replaying(&mut self, replay: Box<Replay>) {
        if self.is_on_loan(replay.session, &replay.loan) {
            self.submit(Job::Replay(replay));
        } else {
            self.transfer.replaying.remove(&replay.session);
            self.submit(Job::Remove(replay.path.clone()));
        }
    }

    /// Deletes the histories no session took: session numbers are used again.
    pub(super) fn drop_histories(&mut self) {
        for id in std::mem::take(&mut self.transfer.histories) {
            self.submit(Job::Remove(history_path(&self.config.data_dir, id)));
        }
    }
}
