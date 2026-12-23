//! When the pasted images are swept (`docs/09` §5).

use super::*;

const HOUR: Duration = Duration::from_hours(1);
const DAY: Duration = Duration::from_hours(24);

impl Rig {
    fn wall(&self) -> SystemTime {
        self.clock.0.lock().unwrap().1
    }

    /// Only the wall clock moves: the computer slept, or the user set the clock.
    fn set_wall(&self, to: SystemTime) {
        self.clock.0.lock().unwrap().1 = to;
    }

    fn runs(&self) -> usize {
        self.sweep.runs.load(Ordering::Relaxed)
    }

    /// Runs turns until sweep number `count` ran and its result was taken. Without a client the next
    /// time is unset from the start of a sweep to its result.
    fn swept(&mut self, count: usize) {
        self.until("a sweep", |rig| rig.runs() == count);
        let left = *self.sweep.next.lock().unwrap();
        if left.is_some() {
            self.until("its result", |rig| rig.daemon.clips_due.is_some());
        }
    }

    /// The next sweep finds a clip due in `left`.
    fn next(&self, left: Option<Duration>) {
        *self.sweep.next.lock().unwrap() = left;
    }
}

#[test]
fn a_clip_is_swept_when_it_is_due_and_no_timer_runs_without_one() {
    let mut rig = Rig::new();
    rig.next(Some(5 * HOUR));
    rig.swept(1);
    let due = rig.daemon.clips_due.unwrap();
    assert_eq!(due, rig.sweep.at.lock().unwrap().unwrap() + 5 * HOUR);
    rig.pass(4 * HOUR);
    rig.turn();
    assert_eq!(rig.runs(), 1, "not before");
    rig.next(None);
    rig.pass(HOUR);
    rig.until("the second sweep", |rig| rig.runs() == 2);
    for _ in 0..20 {
        rig.turn();
    }
    assert_eq!(rig.daemon.clips_due, None, "nothing left and nobody to save one");
    assert_eq!(rig.daemon.clips_wait(), None);
    assert_eq!(*rig.timer_sets.lock().unwrap(), [due], "one wake-up for one clip");
}

/// The daemon is not told when a UI saves a clip, nor where: it looks when the UI connects, which
/// has just read its settings, and a day after.
#[test]
fn a_clip_saved_by_a_connected_client_is_found_within_its_day() {
    let mut rig = Rig::new();
    rig.swept(1);
    let _client = rig.connect(PROTOCOL_VERSION);
    rig.until("the sweep for the client", |rig| rig.runs() == 2);
    let looked = rig.sweep.at.lock().unwrap().unwrap();
    assert_eq!(rig.daemon.clips_due, Some(looked + DAY), "a client may save clips");
    rig.pass(DAY);
    rig.next(Some(HOUR));
    rig.until("the third sweep", |rig| rig.runs() == 3);
    rig.until("its result", |rig| rig.daemon.clips_wait().is_some_and(|left| left <= HOUR));
}

/// The monotonic clock stands still while the computer sleeps; a clip's day does not.
#[test]
fn a_clip_is_swept_after_a_sleep_past_its_day() {
    let mut rig = Rig::new();
    rig.next(Some(5 * HOUR));
    rig.swept(1);
    rig.turn();
    let due = rig.daemon.clips_due.unwrap();
    assert_eq!(rig.timer_sets.lock().unwrap().last(), Some(&due), "the wait ends then");
    rig.set_wall(rig.wall() + 5 * HOUR);
    assert_eq!(rig.daemon.clips_wait(), Some(Duration::ZERO));
    rig.turn();
    rig.until("the second sweep", |rig| rig.runs() == 2);
}

/// Set back by years, the clock would keep the clips for as long.
#[test]
fn a_clock_set_back_does_not_put_the_sweep_off() {
    let mut rig = Rig::new();
    rig.next(Some(5 * HOUR));
    rig.swept(1);
    rig.set_wall(rig.wall() - 1_000 * DAY);
    rig.next(Some(DAY));
    rig.turn();
    rig.until("the second sweep", |rig| rig.runs() == 2);
    rig.until("its result", |rig| rig.daemon.clips_due.is_some());
    assert!(rig.daemon.clips_wait().unwrap() <= DAY);
}

/// The timer alone ends a wait without a timeout, more than once.
#[test]
fn the_timer_ends_the_wait_of_the_loop() {
    let mut rig = Rig::new();
    rig.swept(1);
    let mut events = Events::with_capacity(8);
    for _ in 0..2 {
        rig.set_wall(SystemTime::now());
        rig.daemon.clips_due = Some(SystemTime::now() + Duration::from_millis(50));
        rig.daemon.sweep_clips();
        let is_timer =
            |event: &mio::event::Event| event.token() == if cfg!(windows) { WAKER } else { TIMER };
        let start = Instant::now();
        while !events.iter().any(is_timer) {
            assert!(start.elapsed() < DEADLINE);
            rig.daemon.poll.poll(&mut events, Some(DEADLINE)).unwrap();
        }
        assert!(start.elapsed() < DEADLINE, "the timer, not the timeout");
        events.iter().for_each(|event| rig.daemon.on_event(event));
        events.clear();
        rig.daemon.clips_due = None;
    }
}

/// `docs/03` §3 rule 7: a clip's day ahead is not work pending, so freed memory still goes back.
#[test]
fn waiting_for_a_clip_does_not_keep_the_memory() {
    let mut rig = Rig::new();
    let _client = rig.connect(PROTOCOL_VERSION);
    rig.until("an idle daemon", |rig| rig.daemon.deadline().is_none());
    assert!(rig.daemon.clips_due.is_some());
}
