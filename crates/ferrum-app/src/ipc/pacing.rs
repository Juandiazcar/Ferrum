//! The IPC thread's pacing: the memory meter's sampling and the backoff between connection
//! attempts.

use std::time::{Duration, Instant};

use super::Visibility;

/// The status bar refreshes Ferrum's memory at most this often (`docs/09` §1: 2 s).
pub(super) const METER_PERIOD: Duration = Duration::from_secs(2);
/// First wait between connection attempts; doubled up to [`RETRY_MAX`] (`docs/02` §10). 10 ms is
/// about the daemon's own start time.
pub(super) const RETRY_FIRST: Duration = Duration::from_millis(10);
/// Longest wait between connection attempts.
pub(super) const RETRY_MAX: Duration = Duration::from_secs(2);

/// The memory meter's pacing: a sample at most every [`METER_PERIOD`], taken only when the
/// thread is awake for another reason and the window is visible.
#[derive(Debug, Default)]
pub(super) struct Meter {
    last: Option<Instant>,
}

impl Meter {
    /// Whether to sample at `now`; records the sample.
    pub(super) fn due(&mut self, now: Instant, visibility: Visibility) -> bool {
        let due = visibility == Visibility::Visible
            && self.last.is_none_or(|last| now.saturating_duration_since(last) >= METER_PERIOD);
        if due {
            self.last = Some(now);
        }
        due
    }
}

/// The waits between connection attempts.
#[derive(Debug)]
pub(super) struct Backoff {
    next: Duration,
}

impl Backoff {
    pub(super) fn new() -> Self {
        Self { next: RETRY_FIRST }
    }

    /// The wait before the next attempt; the one after it is twice as long, up to [`RETRY_MAX`].
    pub(super) fn step(&mut self) -> Duration {
        let wait = self.next;
        self.next = (wait * 2).min(RETRY_MAX);
        wait
    }

    pub(super) fn reset(&mut self) {
        self.next = RETRY_FIRST;
    }
}
