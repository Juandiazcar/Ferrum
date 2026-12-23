//! Exports and imports asked for by the window's dialogs (`FR-DATA-002`, `FR-DATA-003`): each is
//! one job of the helper process (`crate::transfer`), one at a time. A cancelled one is ended and
//! what it left removed; an import under way is never ended by the dialog.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use ferrum_project::transfer::{TransferFailure, TransferJob, TransferOutcome};
use ferrum_ui::edit::TransferRequest;

use super::App;
use crate::pick::{Picked, Task};

/// The transfer under way or waiting for the user.
#[derive(Debug, Default)]
pub(super) struct Transfer {
    /// Names its staging directory; the time it started, so it is never reused.
    id: u64,
    /// The archive being written.
    target: Option<PathBuf>,
    running: Option<Running>,
}

/// The helper running for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Running {
    token: u64,
    kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// An export or the opening of an archive: it can be stopped.
    Stoppable,
    Import,
    Discard,
}

impl App {
    /// Starts what a dialog asks for.
    pub(super) fn transfer(&mut self, request: TransferRequest) {
        let is_importing = self.transfer.running.is_some_and(|r| r.kind == Kind::Import);
        // One at a time in the process: a job of another window is not ended by this one.
        if self.others.iter().any(|other| other.transfer.running.is_some()) {
            if request != TransferRequest::Cancel {
                self.transfer_done(&TransferOutcome::Failed(TransferFailure::Busy));
            }
            return;
        }
        let (kind, job) = match request {
            TransferRequest::Cancel if is_importing => return,
            TransferRequest::Cancel => {
                let path = self.transfer.target.take();
                (Kind::Discard, TransferJob::Discard { id: self.transfer.id, path })
            }
            _ if is_importing => {
                return self.transfer_done(&TransferOutcome::Failed(TransferFailure::Busy));
            }
            TransferRequest::Export { path, parts } => {
                self.transfer.id = new_id();
                self.transfer.target = Some(path.clone());
                (Kind::Stoppable, TransferJob::Export { id: self.transfer.id, path, parts })
            }
            TransferRequest::Open { path } => {
                self.transfer.id = new_id();
                self.transfer.target = None;
                (Kind::Stoppable, TransferJob::Open { id: self.transfer.id, path })
            }
            TransferRequest::Import { mode, roots } => {
                (Kind::Import, TransferJob::Import { id: self.transfer.id, mode, roots })
            }
        };
        let token = self.next_id();
        self.transfer.running = Some(Running { token, kind });
        self.ipc.start_helper(token, Task::Transfer(job));
    }

    /// The helper of `token` answered; `false` when it is not a transfer's.
    pub(super) fn transfer_answered(&mut self, token: u64, picked: &Picked) -> bool {
        let Some(running) = self.transfer.running.filter(|running| running.token == token) else {
            return false;
        };
        self.transfer.running = None;
        let failure = match (picked, running.kind) {
            (_, Kind::Discard) => return true, // no one waits for it
            (Picked::Transferred(outcome), _) => {
                self.transfer_done(outcome);
                return true;
            }
            // Ended by something else, perhaps between its two halves.
            (_, Kind::Import) => TransferFailure::Interrupted,
            _ if self.link.is_none() => TransferFailure::Stopped,
            _ => TransferFailure::Failed,
        };
        self.transfer_done(&TransferOutcome::Failed(failure));
        true
    }

    fn transfer_done(&mut self, outcome: &TransferOutcome) {
        if matches!(outcome, TransferOutcome::Imported { .. }) {
            self.reload_settings();
        }
        if let Some(window) = &mut self.window {
            window.view.transfer_finished(outcome, &mut self.actions);
            window.window.request_redraw();
        }
    }
}

/// Milliseconds since the Unix epoch.
fn new_id() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(now.as_millis()).unwrap_or_default()
}

#[cfg(test)]
impl App {
    /// The token of the helper running for a transfer.
    pub(super) fn transfer_token(&self) -> Option<u64> {
        self.transfer.running.map(|running| running.token)
    }
}
