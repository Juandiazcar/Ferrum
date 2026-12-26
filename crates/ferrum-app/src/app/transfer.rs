//! Exports and imports asked for by the window's dialogs (`FR-DATA-002`, `FR-DATA-003`): each is
//! one job of the helper process (`crate::transfer`), one at a time. A cancelled one is ended and
//! what it left removed, also when its window closes: an archive that was opened is unpacked on
//! the disk, and it can hold terminal history (`docs/10` §4). An import under way is never ended
//! by the dialog.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use ferrum_project::transfer::{TransferFailure, TransferJob, TransferOutcome};
use ferrum_ui::edit::TransferRequest;

use super::App;
use crate::pick::{Picked, Task};

/// The transfer under way or waiting for the user.
#[derive(Debug, Default)]
pub(super) struct Transfer {
    /// Names its staging directory; the time it started, so it is never reused. 0: there is
    /// nothing of a transfer to remove.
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

impl Transfer {
    fn is(&self, kind: Kind) -> bool {
        self.running.is_some_and(|running| running.kind == kind)
    }

    /// An export, an opening or an import runs.
    fn is_busy(&self) -> bool {
        self.running.is_some_and(|running| running.kind != Kind::Discard)
    }
}

impl App {
    /// Starts what a dialog asks for.
    pub(super) fn transfer(&mut self, request: TransferRequest) {
        let is_importing = self.transfer.is(Kind::Import);
        let (kind, job) = match request {
            TransferRequest::Cancel if is_importing => return,
            TransferRequest::Cancel => return self.discard(),
            // One at a time in the process.
            _ if is_importing || self.others.iter().any(|other| other.transfer.is_busy()) => {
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

    /// Ends the window's helper, a native picker over its dialog included, and removes what its
    /// transfer left; the helpers of other windows go on.
    fn discard(&mut self) {
        let transfer = &mut self.transfer;
        let (id, path) = (std::mem::take(&mut transfer.id), transfer.target.take());
        let running = transfer.running.filter(|running| running.kind != Kind::Discard);
        let ends: Vec<u64> = (running.map(|running| running.token).into_iter())
            .chain(self.pending.pick.map(|(token, _)| token))
            .collect();
        if id == 0 && ends.is_empty() {
            return;
        }
        let token = self.next_id();
        self.transfer.running = Some(Running { token, kind: Kind::Discard });
        self.ipc
            .start_helper(token, Task::Discard { job: TransferJob::Discard { id, path }, ends });
    }

    /// The window in hand closes: nobody will cancel its dialog. An import goes on while the app
    /// does, and what it may leave is removed after it.
    pub(super) fn leave_transfer(&mut self) {
        if self.transfer.is(Kind::Import) {
            self.transfer.running = None;
        }
        self.discard();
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
