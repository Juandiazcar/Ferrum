//! Removing pasted images as the daemon sees it (`docs/09` §5, `docs/10` §4), a port so the
//! daemon's timer is testable and the directory is named only in `ferrumd`'s `main`.

use std::time::SystemTime;

/// Removes the clips that are a day old.
pub trait ClipSweep: Send + Sync {
    /// Removes those of them that are a day old at `now`; when to look again, `None` when none is
    /// left.
    fn sweep(&self, now: SystemTime) -> Option<SystemTime>;
}
