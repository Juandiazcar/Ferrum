//! When the pasted images are swept (`docs/09` §5: removed after 24 h; the exit sweep is in
//! `main`). The daemon alone does it, for every UI. The UIs save the clips, so the daemon does not
//! know of one until it looks:
//! - at its start and when a client connects, which may save clips in the directory of the
//!   settings it has just read (`ClipSweep` learns that directory);
//! - when the oldest clip left is due, which each sweep says;
//! - while a client is connected, a day after the last sweep at the latest: anything saved since
//!   is not due before.
//!
//! The due time is wall-clock time, compared in every turn that happens anyway. For a loop that
//! sleeps, a [`WakeTimer`](ferrum_platform::wake_timer::WakeTimer) ends the wait at that time even
//! when the computer slept meanwhile; the poll's timeout, on the monotonic clock, ends it too if
//! the clock was set back after the timer was set. Both are the same one wake-up, at most one per
//! clip and one a day under a client, and none in a daemon without clips or clients.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ferrum_platform::clips::CLIP_MAX_AGE;

use super::Daemon;
use crate::os_source;
use crate::worker::Job;

impl Daemon {
    /// A client was accepted: look for clips in this turn.
    pub(super) fn sweep_for_client(&mut self) {
        self.clips_due = Some(self.ports.clock.wall());
    }

    /// Starts the sweep when it is due (on the worker: it reads a directory), and sets the next
    /// one while a client is connected.
    pub(super) fn sweep_clips(&mut self) {
        let now = self.ports.clock.wall();
        if self.clips_due.take_if(|due| is_due(*due, now)).is_some() {
            self.submit(Job::Sweep(Arc::clone(&self.ports.clips), now));
        }
        if self.clips_due.is_none() && !self.clients.is_empty() {
            self.clips_due = now.checked_add(CLIP_MAX_AGE);
        }
        self.set_clip_timer();
    }

    /// A sweep ran: the next one is at `next`, or sooner if already set.
    pub(super) fn swept(&mut self, next: Option<SystemTime>) {
        self.clips_due = self.clips_due.into_iter().chain(next).min();
    }

    /// How long the poll may wait for the next sweep.
    pub(super) fn clips_wait(&self) -> Option<Duration> {
        let now = self.ports.clock.wall();
        self.clips_due.map(|due| due.duration_since(now).unwrap_or_default())
    }

    /// Sets the timer to the next sweep, if it is not set to it. One set to a sweep that is no
    /// longer wanted fires once for nothing.
    fn set_clip_timer(&mut self) {
        let Some(due) = self.clips_due.filter(|_| self.clip_timer_at != self.clips_due) else {
            return;
        };
        let set = os_source::set_timer(&mut *self.ports.timer, &mut *self.ports.exits, due);
        self.clip_timer_at = Some(due); // after a panic it is tried again
        if let Err(error) = set {
            // The poll's timeout is still there: late only by the time the computer sleeps.
            tracing::warn!(kind = ?error.kind(), "the timer of old clips could not be set");
        }
    }
}

/// Whether the sweep at `due` is to run at `now`. One more than a day ahead was set before the
/// clock was set back.
fn is_due(due: SystemTime, now: SystemTime) -> bool {
    due.duration_since(now).map_or(true, |left| left.is_zero() || left > CLIP_MAX_AGE)
}
