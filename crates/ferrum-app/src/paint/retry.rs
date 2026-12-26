//! A frame the presenter could not paint yet ([`Presented::Busy`]: the compositor still reads
//! every buffer it may paint) is asked again one display interval later, through the event
//! loop's own deadline (`ControlFlow::WaitUntil`): no thread, no timer of its own, and no
//! deadline at all unless a frame waits (`AC-PERF-06`).
//!
//! A window that has much to show paints no more frames than its display shows, one per display
//! interval (`docs/02` §6): the frame that comes too soon waits for its turn the same way, and what
//! comes until then goes with it. One more frame between two of a flood took the buffer the next
//! one needed. What the user waits for comes first ([`Brings`]): text typed or composed never waits
//! here, and rows of the focused pane come one frame early if they have to, so an echo is not held
//! up by the output of another pane (`NFR-PERF-04`). The others then give up a turn for it.
//!
//! A spare buffer the compositor still read after a frame is not yet discardable: it is asked
//! about again the same way ([`ReleaseCheck`]), a short tail after the frame, never at rest.
//!
//! [`Presented::Busy`]: ferrum_platform::present::Presented::Busy

use std::time::{Duration, Instant};

/// Most retries of one waiting frame: two seconds at 60 Hz. A compositor that holds every buffer
/// longer is not drawing the window (a window it stopped compositing, without telling the app it
/// is covered); retrying further would wake an idle app for nothing (`AC-PERF-06`). The frame is
/// kept, not dropped (the view is never painted while it waits, so its changes stay), and is
/// painted at the next event: output, input, focus, the window shown again.
pub(crate) const MAX_RETRIES: u32 = 120;

/// What a frame brings, that in the most hurry first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Brings {
    /// Text the user types or composes in the window itself (a search, a dialog, an IME).
    Typed,
    /// Rows of the focused pane.
    Rows,
    /// Rows of another pane.
    OtherRows,
    /// Something else: a title, the pointer, a blink.
    Other,
}

/// The deadline of a waiting frame.
#[derive(Debug, Default)]
pub(crate) struct FrameRetry {
    /// The frames shown have the display until then, one interval each.
    taken_until: Option<Instant>,
    /// When the last frame with rows of the focused pane was shown, and that with other rows.
    rows_at: [Option<Instant>; 2],
    /// The rows the last frame brought, when they follow each other: the next ones are near.
    stream: Option<Brings>,
    /// What the frame not painted yet brings.
    brings: Option<Brings>,
    deadline: Option<Instant>,
    retries: u32,
    /// The retries ran out: the frame waits for the next event.
    waiting_for_event: bool,
}

impl FrameRetry {
    /// The frame could not be painted at `now`: it is asked again one `interval` later, unless
    /// it already waited [`MAX_RETRIES`] times.
    pub(crate) fn busy(&mut self, now: Instant, interval: Duration) {
        if self.retries >= MAX_RETRIES {
            tracing::debug!(
                "the compositor holds every window buffer; the frame waits for an event"
            );
            (self.deadline, self.retries, self.waiting_for_event) = (None, 0, true);
            return;
        }
        self.retries = self.retries.saturating_add(1);
        self.deadline = now.checked_add(interval);
    }

    /// The next frame brings `what`, also when it has to wait.
    pub(crate) fn brings(&mut self, what: Brings) {
        self.brings = Some(self.brings.map_or(what, |other| other.min(what)));
    }

    /// The frame begun at `now` was shown: none waits any more.
    pub(crate) fn shown(&mut self, now: Instant, interval: Duration) {
        let brought = self.brings;
        self.clear();
        // From when its turn came, not from when the app woke for it: the delays would add up. One
        // much later, after a pause, starts anew. Typed text may come before its turn again and
        // again: what it takes is bounded.
        let turn = self.taken_until.filter(|taken| now < *taken + interval / 2);
        let from = turn.map_or(now, |taken| taken.min(now + interval * 2));
        self.taken_until = from.checked_add(interval);
        let rows_at = match brought {
            Some(Brings::Rows) => self.rows_at.first_mut(),
            Some(Brings::OtherRows) => self.rows_at.last_mut(),
            _ => None,
        };
        let before = rows_at.and_then(|at| at.replace(now));
        let is_stream = before.is_some_and(|at| now < at + interval + interval / 2);
        self.stream = brought.filter(|_| is_stream);
    }

    /// The window shows nothing yet, or its size changed: the next frame does not wait.
    pub(crate) fn forget_shown(&mut self) {
        (self.taken_until, self.stream) = (None, None);
    }

    /// Whether the frame may be painted at `now`; else its deadline is set. One in no hurry goes
    /// with the one that waits for a buffer, and after rows that follow each other it waits half
    /// an `interval` more, so that the next ones come first and show it.
    pub(crate) fn has_turn(&mut self, now: Instant, interval: Duration) -> bool {
        let brings = self.brings.unwrap_or(Brings::Other);
        if brings == Brings::Typed {
            return true;
        }
        if brings > Brings::Rows && self.retries > 0 && self.deadline.is_some() {
            return false;
        }
        let turn = self.taken_until.and_then(|taken| match brings {
            Brings::Rows => taken.checked_sub(interval),
            _ if self.stream.is_some_and(|rows| rows < brings) => taken.checked_add(interval / 2),
            _ => Some(taken),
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
        self.brings = None;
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
    pub(crate) fn checked(&mut self, kept: bool, now: Instant, interval: Duration) {
        if !kept || self.checks >= MAX_RETRIES {
            self.deadline = None;
            return;
        }
        self.checks = self.checks.saturating_add(1);
        self.deadline = now.checked_add(interval);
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
            retry.busy(now, INTERVAL);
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

    /// Shows a frame of `what` at each of the times `at` it may be, in quarters of an interval from
    /// `start`, or at the deadline it is given; when they were.
    fn play(retry: &mut FrameRetry, start: Instant, asked: &[(u32, Brings)]) -> Vec<u32> {
        let quarter = INTERVAL / 4;
        let end = asked.iter().map(|(at, _)| *at).max().unwrap() + 8;
        let mut shown = Vec::new();
        for at in 0..=end {
            let now = start + quarter * at;
            let mut may = retry.due(now);
            for (_, what) in asked.iter().filter(|(asked, _)| *asked == at) {
                retry.brings(*what);
                may |= retry.has_turn(now, quarter * 4);
            }
            if may {
                retry.shown(now, quarter * 4);
                shown.push(at);
            }
        }
        shown
    }

    #[test]
    fn a_frame_too_soon_waits_for_its_turn() {
        use Brings::{Other, Rows};
        let start = Instant::now();
        let play = |asked: &[_]| play(&mut FrameRetry::default(), start, asked);
        assert_eq!(play(&[(0, Other), (1, Other), (2, Other)]), [0, 4], "one for both");
        assert_eq!(play(&[(0, Other), (1, Rows)]), [0, 1], "an echo does not wait for a blink");
        assert_eq!(play(&[(0, Rows), (1, Other), (4, Rows), (8, Rows)]), [0, 4, 8]);
        assert_eq!(play(&[(0, Rows), (4, Rows), (5, Other)]), [0, 4, 10], "no rows showed it");
        assert_eq!(play(&[(0, Rows), (4, Rows), (5, Other), (9, Rows)]), [0, 4, 9]);
        assert_eq!(play(&[(0, Other), (20, Rows), (21, Rows)]), [0, 20, 21], "one early");
    }

    /// `docs/02` §6: two panes with output, or one with more than the display shows, do not make
    /// the window paint more frames than the display shows.
    #[test]
    fn output_is_painted_once_per_interval() {
        use Brings::{OtherRows, Rows};
        let start = Instant::now();
        let every = |step: u32, from: u32, what| (0..40).map(move |n| (from + n * step, what));
        for (second, phase) in
            [(Rows, 2), (Rows, 3), (OtherRows, 1), (OtherRows, 2), (OtherRows, 3)]
        {
            let asked: Vec<_> = every(4, 0, OtherRows).chain(every(4, phase, second)).collect();
            let shown = play(&mut FrameRetry::default(), start, &asked);
            assert!(shown.len() <= 43, "{second:?} {phase}: {} of 40 intervals", shown.len());
            assert!(shown.len() >= 39, "{second:?} {phase}: none is lost");
        }
        let fast: Vec<_> = every(2, 0, Rows).collect();
        assert!(play(&mut FrameRetry::default(), start, &fast).len() <= 23, "20 intervals");
    }

    /// When the frames of `rows`, one every 16.666 ms as the daemon sends them, are shown, with
    /// `extra` ones between them and every wake-up up to 1 ms late. The display takes a little
    /// longer for each, so that the rows wait for their turns. In microseconds.
    fn flood(rows: Brings, extra: &[(u64, Brings)]) -> Vec<u64> {
        let (start, interval) = (Instant::now(), Duration::from_micros(16_667));
        let mut asked: Vec<_> = (1..=1_800).map(|n| (n * 16_666, rows)).collect();
        asked.extend_from_slice(extra);
        asked.sort_unstable();
        let (mut retry, mut shown) = (FrameRetry::default(), Vec::new());
        let mut asked = asked.into_iter().peekable();
        while let Some(&(next, what)) = asked.peek() {
            let late = shown.len() as u64 * 7_919 % 1_000;
            let wake =
                retry.deadline().map(|at| u64::try_from((at - start).as_micros()).unwrap() + late);
            let at = wake.map_or(next, |wake| wake.min(next));
            let now = start + Duration::from_micros(at);
            let is_shown = if at == next {
                asked.next();
                retry.brings(what);
                retry.has_turn(now, interval)
            } else {
                retry.due(now)
            };
            if is_shown {
                retry.shown(now, interval);
                shown.push(at);
            }
        }
        shown
    }

    /// `NFR-PERF-04`: a pane is shown at 60 frames a second also without the focus: a wake-up that
    /// comes late, or an echo in the focused pane, does not put off every frame after it.
    #[test]
    fn late_wake_ups_do_not_add_up() {
        use Brings::{OtherRows, Rows};
        let echo = (5_000_000 + 7_000, Rows); // in the middle of an interval
        for (rows, extra) in [(OtherRows, &[][..]), (OtherRows, &[echo]), (Rows, &[])] {
            let shown = flood(rows, extra);
            assert!(shown.len() >= 1_799, "{rows:?} {extra:?}: {} of 1 800", shown.len());
            let is_apart =
                |pair: &[u64]| pair[1] - pair[0] >= 12_000 || extra.contains(&(pair[1], Rows));
            assert!(shown.windows(2).all(is_apart), "{rows:?} {extra:?}: two in one interval");
        }
    }

    /// The turns that passed in a pause are over: the output after it does not catch up with them.
    #[test]
    fn a_pause_is_not_followed_by_a_burst() {
        use Brings::OtherRows;
        let asked: Vec<_> = [0].into_iter().chain(400..440).map(|at| (at, OtherRows)).collect();
        let shown = play(&mut FrameRetry::default(), Instant::now(), &asked);
        assert!(shown.len() <= 12, "{} frames in 11 intervals", shown.len());
    }

    /// Typed text takes turns of the output, but no more than two: many keys at once do not stop it.
    #[test]
    fn what_typed_text_takes_is_bounded() {
        let (mut retry, now) = (FrameRetry::default(), Instant::now());
        for _ in 0..50 {
            retry.brings(Brings::Typed);
            retry.shown(now, INTERVAL);
        }
        retry.brings(Brings::OtherRows);
        assert!(!retry.has_turn(now, INTERVAL));
        assert!(retry.deadline().unwrap() <= now + INTERVAL * 3);
    }

    /// `NFR-PERF-04`: an echo does not wait for the output of another pane, which gives up a turn.
    #[test]
    fn an_echo_comes_between_the_frames_of_another_pane() {
        use Brings::{OtherRows, Rows};
        let start = Instant::now();
        let output = (0..40).map(|n| (n * 4, OtherRows));
        let echoes = (1..15).map(|n| (n * 10 + 1, Rows)); // 24 keys a second at 60 Hz
        let asked: Vec<_> = output.chain(echoes.clone()).collect();
        let shown = play(&mut FrameRetry::default(), start, &asked);
        assert!(echoes.clone().all(|(at, _)| shown.contains(&at)), "{shown:?}");
        assert!((39..=43).contains(&shown.len()), "{} frames in 40 intervals", shown.len());
    }

    #[test]
    fn typed_text_does_not_wait_and_the_output_gives_up_a_turn() {
        use Brings::{Rows, Typed};
        let start = Instant::now();
        let output = (0..40).map(|n| (n * 4, Rows));
        let typed = (1..12).map(|n| (n * 13, Typed));
        let asked: Vec<_> = output.chain(typed.clone()).collect();
        let shown = play(&mut FrameRetry::default(), start, &asked);
        assert!(typed.clone().all(|(at, _)| shown.contains(&at)), "{shown:?}");
        assert!((39..=43).contains(&shown.len()), "{} frames in 40 intervals", shown.len());
    }

    /// The compositor held every buffer when the rows came: painted late they still are rows, so
    /// a title waits for those after them.
    #[test]
    fn rows_that_waited_for_a_buffer_are_rows() {
        let (mut retry, start) = (FrameRetry::default(), Instant::now());
        let at = |quarters: u32| start + INTERVAL * quarters / 4;
        retry.brings(Brings::Rows);
        retry.shown(at(0), INTERVAL);
        retry.brings(Brings::Rows);
        assert!(retry.has_turn(at(3), INTERVAL));
        retry.busy(at(3), INTERVAL);
        retry.brings(Brings::Other);
        assert!(retry.has_turn(at(3), INTERVAL), "with the rows");
        retry.busy(at(1), INTERVAL);
        assert!(retry.due(at(5)));
        retry.shown(at(5), INTERVAL);
        retry.brings(Brings::Other);
        assert!(!retry.has_turn(at(9), INTERVAL));
        assert_eq!(retry.deadline(), Some(at(10)), "half an interval after its turn");
    }

    #[test]
    fn a_frame_in_no_hurry_goes_with_the_one_that_waits_for_a_buffer() {
        let (mut retry, now) = (FrameRetry::default(), Instant::now());
        retry.busy(now, INTERVAL);
        assert!(!retry.has_turn(now + INTERVAL * 3, INTERVAL));
        assert_eq!(retry.deadline(), Some(now + INTERVAL), "which is not put off");
        retry.shown(now + INTERVAL, INTERVAL);
        assert!(!retry.has_turn(now + INTERVAL, INTERVAL));
        retry.forget_shown();
        assert!(retry.has_turn(now + INTERVAL, INTERVAL), "a new size is painted at once");
    }

    #[test]
    fn the_release_check_stops_once_the_buffer_is_free() {
        let mut check = ReleaseCheck::default();
        let mut now = Instant::now(); // a fake clock
        check.checked(true, now, INTERVAL); // after the frame: still read
        for _ in 0..2 {
            let deadline = check.deadline().unwrap();
            assert_eq!(deadline, now + INTERVAL, "one display interval later");
            assert!(!check.due(now));
            now = deadline;
            assert!(check.due(now));
            check.checked(true, now, INTERVAL); // still read: again
        }
        now = check.deadline().unwrap();
        assert!(check.due(now));
        check.checked(false, now, INTERVAL); // let go: released
        assert_eq!(check.deadline(), None, "nothing armed once free");
        assert!(!check.due(now + INTERVAL * 1_000), "nothing due after");
    }

    #[test]
    fn the_release_check_is_bounded_per_frame() {
        let mut check = ReleaseCheck::default();
        let mut now = Instant::now();
        let mut checks = 0;
        check.checked(true, now, INTERVAL);
        while let Some(deadline) = check.deadline() {
            now = deadline;
            assert!(check.due(now));
            checks += 1;
            check.checked(true, now, INTERVAL); // never let go
        }
        assert_eq!(checks, MAX_RETRIES, "then it waits for the next frame");
        check.checked(true, now, INTERVAL);
        assert_eq!(check.deadline(), None, "no more after the cap until a frame clears it");
        check.clear();
        check.checked(true, now, INTERVAL);
        assert_eq!(check.deadline(), Some(now + INTERVAL), "a frame starts it anew");
    }

    #[test]
    fn a_painted_frame_clears_the_deadline_and_the_count() {
        let mut retry = FrameRetry::default();
        let now = Instant::now();
        retry.busy(now, INTERVAL);
        assert_eq!(retry.deadline(), Some(now + INTERVAL));
        retry.clear();
        assert_eq!(retry.deadline(), None, "no deadline without a waiting frame");
        assert!(!retry.due(now + INTERVAL));
        for _ in 0..MAX_RETRIES {
            retry.busy(now, INTERVAL);
        }
        assert!(retry.deadline().is_some(), "the count started again after the clear");
    }
}
