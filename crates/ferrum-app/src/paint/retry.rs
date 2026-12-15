//! A frame the presenter could not paint yet ([`Presented::Busy`]: the compositor still reads
//! every buffer it may paint) is asked again one display interval later, through the event
//! loop's own deadline (`ControlFlow::WaitUntil`): no thread, no timer of its own, and no
//! deadline at all unless a frame waits (`AC-PERF-06`).
//!
//! [`Presented::Busy`]: ferrum_platform::present::Presented::Busy

use std::time::{Duration, Instant};

/// The display interval when the platform does not tell it: one frame of a 60 Hz display, the
/// slowest common refresh rate.
pub(crate) const FALLBACK_INTERVAL: Duration = Duration::from_micros(16_667);
/// Most retries of one waiting frame: two seconds at 60 Hz. A compositor that holds every buffer
/// longer is not drawing the window (a window it stopped compositing, without telling the app it
/// is covered); retrying further would wake an idle app for nothing (`AC-PERF-06`). The frame is
/// kept, not dropped (the view is never painted while it waits, so its changes stay), and is
/// painted at the next event: output, input, focus, the window shown again.
pub(crate) const MAX_RETRIES: u32 = 120;

/// The deadline of a waiting frame.
#[derive(Debug, Default)]
pub(crate) struct FrameRetry {
    deadline: Option<Instant>,
    retries: u32,
    /// The retries ran out: the frame waits for the next event.
    waiting_for_event: bool,
}

impl FrameRetry {
    /// The frame could not be painted at `now`: it is asked again one `interval` later, unless
    /// it already waited [`MAX_RETRIES`] times.
    pub(crate) fn busy(&mut self, now: Instant, interval: Option<Duration>) {
        if self.retries >= MAX_RETRIES {
            tracing::debug!(
                "the compositor holds every window buffer; the frame waits for an event"
            );
            (self.deadline, self.retries, self.waiting_for_event) = (None, 0, true);
            return;
        }
        self.retries = self.retries.saturating_add(1);
        self.deadline = now.checked_add(interval.unwrap_or(FALLBACK_INTERVAL));
    }

    /// The frame was painted, there was nothing to paint, or the window is hidden: no deadline.
    pub(crate) fn clear(&mut self) {
        (self.deadline, self.retries, self.waiting_for_event) = (None, 0, false);
    }

    /// An event that may free the buffers (focus, the window shown again): `true` when a frame
    /// whose retries ran out must be painted now.
    pub(crate) fn woken(&mut self) -> bool {
        std::mem::take(&mut self.waiting_for_event)
    }

    /// When the waiting frame is asked again; `None` when no frame waits.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Whether the waiting frame is due at `now`; its deadline is then spent.
    pub(crate) fn due(&mut self, now: Instant) -> bool {
        let due = self.deadline.is_some_and(|deadline| deadline <= now);
        if due {
            self.deadline = None;
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 120 Hz display.
    const INTERVAL: Duration = Duration::from_micros(8_333);

    #[test]
    fn retries_are_spaced_by_the_interval_and_bounded() {
        let mut retry = FrameRetry::default();
        let mut now = Instant::now(); // a fake clock: advanced by hand, never slept on
        let mut retries = 0;
        loop {
            retry.busy(now, Some(INTERVAL));
            let Some(deadline) = retry.deadline() else { break };
            assert_eq!(deadline, now + INTERVAL, "one display interval later");
            assert!(!retry.due(now), "not before the deadline");
            now = deadline;
            assert!(retry.due(now));
            assert_eq!(retry.deadline(), None, "spent once due");
            retries += 1;
        }
        assert_eq!(retries, MAX_RETRIES, "bounded per waiting frame");
        assert!(retry.woken(), "the frame is kept for the next event");
        assert!(!retry.woken(), "once");
    }

    #[test]
    fn a_painted_frame_clears_the_deadline_and_the_count() {
        let mut retry = FrameRetry::default();
        let now = Instant::now();
        retry.busy(now, None);
        assert_eq!(retry.deadline(), Some(now + FALLBACK_INTERVAL), "the fallback interval");
        retry.clear();
        assert_eq!(retry.deadline(), None, "no deadline without a waiting frame");
        assert!(!retry.due(now + FALLBACK_INTERVAL));
        for _ in 0..MAX_RETRIES {
            retry.busy(now, None);
        }
        assert!(retry.deadline().is_some(), "the count started again after the clear");
    }
}
