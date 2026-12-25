//! A frame the presenter could not paint yet ([`Presented::Busy`]: the compositor still reads
//! every buffer it may paint) is asked again one display interval later, through the event
//! loop's own deadline (`ControlFlow::WaitUntil`): no thread, no timer of its own, and no
//! deadline at all unless a frame waits (`AC-PERF-06`).
//!
//! A frame that brings no rows (a title, the pointer, a blink) waits for its turn the same way:
//! the window paints once per display interval (`docs/02` §4), and beside output the daemon's next
//! frame shows it. One more frame between two of a flood took the buffer the next one needed.
//!
//! A spare buffer the compositor still read after a frame is not yet discardable: it is asked
//! about again the same way ([`ReleaseCheck`]), a short tail after the frame, never at rest.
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

/// What the last frame shown brought.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Brought {
    /// Rows of the daemon: more may follow one interval later.
    Rows,
    /// Something else.
    Other,
}

/// The deadline of a waiting frame.
#[derive(Debug, Default)]
pub(crate) struct FrameRetry {
    /// When the last frame was shown.
    shown: Option<(Instant, Brought)>,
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

    /// A frame was shown at `now`: none waits any more.
    pub(crate) fn shown(&mut self, now: Instant) {
        self.clear();
        self.shown = Some((now, Brought::Other));
    }

    /// The frame just shown brought rows of the daemon.
    pub(crate) fn brought_rows(&mut self) {
        if let Some((_, brought)) = &mut self.shown {
            *brought = Brought::Rows;
        }
    }

    /// The window shows nothing yet, or its size changed: the next frame does not wait.
    pub(crate) fn forget_shown(&mut self) {
        self.shown = None;
    }

    /// Whether a frame without rows may be painted at `now`. Else it is painted with the one that
    /// waits for a buffer, or one display `interval` after the last one; after rows half an
    /// interval more, so that those of the next interval come first and show it.
    pub(crate) fn has_turn(&mut self, now: Instant, interval: Option<Duration>) -> bool {
        if self.retries > 0 && self.deadline.is_some() {
            return false;
        }
        let interval = interval.unwrap_or(FALLBACK_INTERVAL);
        let turn = self.shown.and_then(|(at, brought)| match brought {
            Brought::Rows => at.checked_add(interval + interval / 2),
            Brought::Other => at.checked_add(interval),
        });
        let Some(turn) = turn.filter(|turn| *turn > now) else { return true };
        self.deadline = Some(self.deadline.map_or(turn, |at| at.min(turn)));
        false
    }

    /// A frame that is in no hurry: any frame before `at` takes its place.
    pub(crate) fn later(&mut self, at: Instant) {
        self.deadline.get_or_insert(at);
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

/// The deadline of the check for a spare buffer the compositor still read after a frame.
#[derive(Debug, Default)]
pub(crate) struct ReleaseCheck {
    deadline: Option<Instant>,
    checks: u32,
}

impl ReleaseCheck {
    /// A buffer was checked at `now`: one still `kept` (read) is checked again one `interval`
    /// later, at most [`MAX_RETRIES`] times after a frame; then the next frame checks it.
    pub(crate) fn checked(&mut self, kept: bool, now: Instant, interval: Option<Duration>) {
        if !kept || self.checks >= MAX_RETRIES {
            self.deadline = None;
            return;
        }
        self.checks = self.checks.saturating_add(1);
        self.deadline = now.checked_add(interval.unwrap_or(FALLBACK_INTERVAL));
    }

    /// A new frame (its own check follows) or a hidden window: no deadline, the count anew.
    pub(crate) fn clear(&mut self) {
        (self.deadline, self.checks) = (None, 0);
    }

    /// When the check is due; `None` when no buffer is kept.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    /// Whether the check is due at `now`; its deadline is then spent.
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
    fn any_frame_takes_the_place_of_one_in_no_hurry() {
        let (mut retry, now) = (FrameRetry::default(), Instant::now());
        retry.later(now + INTERVAL);
        retry.later(now + INTERVAL * 2);
        assert_eq!(retry.deadline(), Some(now + INTERVAL), "news does not put it off");
        retry.clear();
        assert_eq!(retry.deadline(), None, "another frame was painted");
    }

    #[test]
    fn a_frame_without_rows_waits_for_its_turn() {
        let (mut retry, start) = (FrameRetry::default(), Instant::now());
        let at = |parts: u32| start + INTERVAL * parts / 4;
        assert!(retry.has_turn(start, Some(INTERVAL)), "the first one");
        retry.shown(start);
        retry.later(at(40));
        assert!(!retry.has_turn(at(1), Some(INTERVAL)), "a second one in the interval");
        assert_eq!(retry.deadline(), Some(at(4)), "before one that is in no hurry");
        assert!(retry.has_turn(at(4), Some(INTERVAL)));
        retry.shown(at(4));
        retry.brought_rows();
        assert!(!retry.has_turn(at(8), Some(INTERVAL)), "the next rows come now");
        assert_eq!(retry.deadline(), Some(at(10)), "or it is painted without them");
        retry.shown(at(8));
        assert_eq!(retry.deadline(), None, "they came, and showed it");
        retry.busy(at(9), Some(INTERVAL));
        assert!(!retry.has_turn(at(12), Some(INTERVAL)), "with the one that waits for a buffer");
        assert_eq!(retry.deadline(), Some(at(13)), "which is not put off");
        retry.shown(at(13));
        retry.forget_shown();
        assert!(retry.has_turn(at(13), Some(INTERVAL)), "a new size is painted at once");
    }

    #[test]
    fn the_release_check_stops_once_the_buffer_is_free() {
        let mut check = ReleaseCheck::default();
        let mut now = Instant::now(); // a fake clock
        check.checked(true, now, Some(INTERVAL)); // after the frame: still read
        for _ in 0..2 {
            let deadline = check.deadline().unwrap();
            assert_eq!(deadline, now + INTERVAL, "one display interval later");
            assert!(!check.due(now));
            now = deadline;
            assert!(check.due(now));
            check.checked(true, now, Some(INTERVAL)); // still read: again
        }
        now = check.deadline().unwrap();
        assert!(check.due(now));
        check.checked(false, now, Some(INTERVAL)); // let go: released
        assert_eq!(check.deadline(), None, "nothing armed once free");
        assert!(!check.due(now + INTERVAL * 1_000), "nothing due after");
    }

    #[test]
    fn the_release_check_is_bounded_per_frame() {
        let mut check = ReleaseCheck::default();
        let mut now = Instant::now();
        let mut checks = 0;
        check.checked(true, now, None);
        while let Some(deadline) = check.deadline() {
            now = deadline;
            assert!(check.due(now));
            checks += 1;
            check.checked(true, now, None); // never let go
        }
        assert_eq!(checks, MAX_RETRIES, "then it waits for the next frame");
        check.checked(true, now, None);
        assert_eq!(check.deadline(), None, "no more after the cap until a frame clears it");
        check.clear();
        check.checked(true, now, None);
        assert_eq!(check.deadline(), Some(now + FALLBACK_INTERVAL), "a frame starts it anew");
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
