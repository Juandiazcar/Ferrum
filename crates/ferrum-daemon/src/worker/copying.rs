//! Reading text for a selection: a copy, and the logical line of a triple-click. Both read a copy
//! source taken off the terminal, so that the session runs on.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use ferrum_proto::SessionId;

use super::Done;

/// A copy for the worker: the text of `selection`, read from `source`, for the client's
/// `CopySelection` number `request`.
pub(crate) struct CopyJob {
    pub(crate) client: u64,
    pub(crate) request: u64,
    pub(crate) source: ferrum_vt::CopySource,
    pub(crate) selection: ferrum_vt::Selection,
    pub(crate) cancel: Arc<AtomicBool>,
}

/// A walk for the worker: the whole logical line under `at`, for the selection of `client` in
/// `session`.
pub(crate) struct WalkJob {
    pub(crate) client: u64,
    pub(crate) session: SessionId,
    pub(crate) source: ferrum_vt::CopySource,
    pub(crate) at: ferrum_vt::Point,
    pub(crate) cancel: Arc<AtomicBool>,
}

pub(super) fn copy(job: CopyJob) -> Done {
    let CopyJob { client, request, source, selection, cancel } = job;
    let _span = tracing::debug_span!("copy").entered();
    let copied = catch_unwind(AssertUnwindSafe(|| {
        source.text_within(&selection, ferrum_proto::MAX_SELECTION_TEXT_BYTES, &cancel)
    }));
    if copied.is_err() {
        tracing::error!("a copy panicked");
    }
    Done::Copied { client, request, copied: copied.ok().flatten() }
}

pub(super) fn walk(job: WalkJob) -> Done {
    let WalkJob { client, session, source, at, cancel } = job;
    let _span = tracing::debug_span!("select_line", session = session.0).entered();
    let line = catch_unwind(AssertUnwindSafe(|| source.select_logical_line(at, &cancel)));
    if line.is_err() {
        tracing::error!(session = session.0, "a selection panicked");
    }
    Done::Walked { client, session, line: line.ok().flatten(), cancel }
}
