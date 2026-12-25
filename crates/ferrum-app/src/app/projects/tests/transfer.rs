//! The window's exports and imports (`crate::app::transfer`).

use ferrum_project::transfer::{ImportMode, Preview, TransferJob, TransferOutcome};
use ferrum_ui::edit::TransferRequest;

use super::*;
use crate::pick::{Picked, Task};

/// Exports and imports are helpers too, one at a time; an import is not cancelled, anything else
/// is, and what it left removed.
#[test]
fn a_transfer_is_one_helper_and_only_an_import_cannot_be_cancelled() {
    let mut h = harness(ferrum_proto::TRANSFER_MINOR);
    let path = std::path::PathBuf::from("/x/all.ferrum");
    h.act(Action::Transfer(TransferRequest::Export { path: path.clone(), parts: Vec::new() }));
    let export = h.app.transfer_token().unwrap();
    h.act(Action::Transfer(TransferRequest::Cancel));
    let discard = h.app.transfer_token().unwrap();
    assert!(discard > export, "the discard ends the helper of the export");
    h.app.picked(export, Picked::Failed);
    assert_eq!(h.app.transfer_token(), Some(discard), "a stale answer");
    h.app.picked(discard, Picked::Transferred(TransferOutcome::Discarded));
    assert_eq!(h.app.transfer_token(), None);

    h.act(Action::Transfer(TransferRequest::Open { path: path.clone() }));
    let open = h.app.transfer_token().unwrap();
    h.app.picked(open, Picked::Transferred(TransferOutcome::Opened(Preview::default())));
    let import = TransferRequest::Import { mode: ImportMode::Merge, roots: Vec::new() };
    h.act(Action::Transfer(import));
    let token = h.app.transfer_token().unwrap();
    h.act(Action::Transfer(TransferRequest::Cancel));
    h.act(Action::Transfer(TransferRequest::Open { path: path.clone() }));
    assert_eq!(h.app.transfer_token(), Some(token), "the import goes on");
    // The IPC thread writes the frames first and starts the helpers after.
    let begun = Instant::now();
    while h.started.lock().unwrap().is_empty() {
        assert!(begun.elapsed() < DEADLINE, "no helper starts");
        std::thread::yield_now();
    }
    let started = h.started.lock().unwrap();
    let jobs: Vec<&Task> = started.iter().map(|(_, task)| task).collect();
    assert!(
        matches!(jobs[..], [Task::Transfer(TransferJob::Export { .. }), ..]),
        "the fake runs the first and refuses the others: {jobs:?}"
    );
}
