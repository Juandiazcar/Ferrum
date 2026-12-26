//! Reflows, copies and walks as the worker runs them.

use ferrum_proto::SearchOptions;
use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::Terminal;

use super::*;
use crate::search::SearchInput;
use crate::session::sink::Sink;

mod mixed;

/// History lines of which a reflow in slices leaves some for the next slice.
const MANY_LINES: usize = 40_000;
/// One logical line with more matches than an answer holds, each found after a look at the rest of
/// the line.
const LINE_BYTES: usize = 40_000;

/// A terminal with enough history that a reflow passes several chunk boundaries.
fn long_history() -> Box<Term> {
    history_of(5_000)
}

fn history_of(lines: usize) -> Box<Term> {
    let config = ScrollbackConfig::new(50_000, 50_000).unwrap_or_default();
    let mut term = Terminal::new(Size::new(80, 24), Scrollback::new(config), Sink::default());
    for index in 0..lines {
        term.parse(format!("{index:05} {}\r\n", "word ".repeat(12)).as_bytes());
    }
    Box::new(term)
}

fn job(target: ReflowTarget, cancel: bool, budget: Duration) -> ReflowJob {
    let cancel = Arc::new(AtomicBool::new(cancel));
    ReflowJob { session: SessionId(1), term: long_history(), target, cancel, budget }
}

fn outcome(done: Done) -> (Box<Term>, Reflowed) {
    let Done::Returned { term: Some(term), reflowed, .. } = done else {
        unreachable!("a reflow gives the terminal back");
    };
    (term, reflowed)
}

#[test]
fn a_newer_size_stops_a_reflow_and_the_terminal_comes_back() {
    let resize = ReflowTarget::Resize(Size::new(40, 24));
    let (term, reflowed) = outcome(reflow(job(resize, true, Duration::MAX)));
    assert_eq!(reflowed, Reflowed::Interrupted, "the reflow stopped at the first chunk");
    assert_eq!(term.size(), Size::new(40, 24), "the screen has the size asked for");
}

#[test]
fn a_spent_budget_yields_and_resuming_finishes_the_reflow() {
    let resize = ReflowTarget::Resize(Size::new(40, 24));
    let (term, reflowed) = outcome(reflow(job(resize, false, Duration::ZERO)));
    assert_eq!(reflowed, Reflowed::Interrupted, "a spent budget gives the terminal back");
    let cancel = Arc::new(AtomicBool::new(false));
    let target = ReflowTarget::Resume;
    let resumed = ReflowJob { session: SessionId(1), term, target, cancel, budget: Duration::MAX };
    let (_, reflowed) = outcome(reflow(resumed));
    assert_eq!(reflowed, Reflowed::Complete);
}

/// Says that it runs, and goes on until the test lets it.
struct Held(SyncSender<()>, std::sync::Mutex<Receiver<()>>);

impl ClipSweep for Held {
    fn sweep(&self, _: SystemTime) -> Option<SystemTime> {
        self.0.send(()).unwrap();
        self.1.lock().unwrap().recv().unwrap();
        None
    }
}

/// `NFR-PERF-06`: a job that fits in the queue asks for no wake-up when the worker takes it.
#[test]
fn a_job_that_fits_does_not_wait_for_room() {
    let mut worker = Worker::start(Box::new(|| {})).unwrap();
    let (runs, running) = sync_channel(1);
    let (release, held) = sync_channel(1);
    let sweep = Arc::new(Held(runs, std::sync::Mutex::new(held)));
    assert!(worker.try_send(Job::Sweep(sweep, SystemTime::now())).is_ok());
    running.recv_timeout(Duration::from_secs(30)).unwrap();
    assert!(worker.try_send(Job::Settings("none".into())).is_ok());
    assert!(!worker.wants_room.load(Ordering::SeqCst));
    release.send(()).unwrap();
    worker.stop([]);
}

/// A worker that holds a job until the sender it comes with is used, after a result nobody took,
/// which the flag is part of.
fn held_worker() -> (Worker, Arc<AtomicBool>, SyncSender<()>) {
    let worker = Worker::start(Box::new(|| {})).unwrap();
    let (session, source) = (SessionId(1), history_of(1).copy_source());
    let (at, cancel) = (ferrum_vt::Point { line: 0, col: 0 }, Arc::new(AtomicBool::new(true)));
    let walk = WalkJob { client: 1, session, source, at, cancel: Arc::clone(&cancel) };
    assert!(worker.try_send(Job::Walk(Box::new(walk))).is_ok());
    let (runs, running) = sync_channel(1);
    let (release, held) = sync_channel(1);
    let sweep = Arc::new(Held(runs, std::sync::Mutex::new(held)));
    assert!(worker.try_send(Job::Sweep(sweep, SystemTime::now())).is_ok());
    running.recv_timeout(Duration::from_secs(30)).unwrap();
    (worker, cancel, release)
}

/// A full queue behind a job in progress, and more behind it, has more results than fit, and the daemon stops reading
/// them: it still ends, and what it was told to store is stored (`docs/02` §8).
#[test]
fn a_worker_with_a_full_queue_stops_and_stores_what_it_was_told_to() {
    let dir = ferrum_testkit::temp::TempDir::new("full-queue").unwrap();
    let file = dir.join("project.toml");
    let (mut worker, unread, release) = held_worker();
    let small = || Job::Settings("none".into());
    for _ in 0..JOB_QUEUE {
        assert!(worker.try_send(small()).is_ok());
    }
    let mut left: Vec<Job> = (0..RESULT_QUEUE).map(|_| small()).collect();
    left.push(Job::Write(Write { path: file.clone(), text: "stored".into(), arrivals: None }));
    let (stopped, has_stopped) = sync_channel(1);
    std::thread::spawn(move || {
        worker.stop(left);
        stopped.send(()).unwrap();
    });
    let start = Instant::now();
    while Arc::strong_count(&unread) > 1 {
        assert!(start.elapsed() < Duration::from_secs(30), "the results are still kept");
        std::thread::yield_now();
    }
    release.send(()).unwrap();
    assert!(has_stopped.recv_timeout(Duration::from_secs(30)).is_ok(), "it never stopped");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "stored");
}

/// Work whose asker is gone stops at the next row (`docs/05` §5).
#[test]
fn a_copy_and_a_walk_stop_once_their_asker_is_gone() {
    let term = long_history();
    let whole = ferrum_vt::Selection::between(
        ferrum_vt::SelectionKind::Simple,
        ferrum_vt::Point { line: 0, col: 0 },
        ferrum_vt::Point { line: term.screen_line(23), col: 79 },
    );
    let copy_job = |cancel: &CancelOnDrop| CopyJob {
        client: 1,
        request: 2,
        source: term.copy_source(),
        selection: whole,
        cancel: cancel.flag(),
    };
    let asker = CancelOnDrop::default();
    let done = copy(copy_job(&asker));
    assert!(matches!(done, Done::Copied { copied: Some(_), .. }));
    let job = copy_job(&asker);
    let at = ferrum_vt::Point { line: 0, col: 0 };
    let (session, source, cancel) = (SessionId(1), term.copy_source(), asker.flag());
    let line = WalkJob { client: 1, session, source, at, cancel };
    drop(asker);
    assert!(matches!(copy(job), Done::Copied { client: 1, request: 2, copied: None }));
    assert!(matches!(walk(line), Done::Walked { line: None, .. }));
}

/// Runs a long search while `sessions` are resized without a pause, each as soon as its last
/// reflow is back; returns how long every reflow of each took to come back.
fn search_among_reflows(sessions: std::ops::Range<usize>) -> Vec<Vec<Duration>> {
    /// Most real time the search may take between the reflows.
    const DEADLINE: Duration = Duration::from_secs(60);
    let mut term = Terminal::new(
        Size::new(200, 5),
        Scrollback::new(ScrollbackConfig::default()),
        Sink::default(),
    );
    term.parse("a".repeat(LINE_BYTES).as_bytes());
    let options = SearchOptions { is_regex: true, ..SearchOptions::default() };
    let query = Query { text: ".*z|a".into(), options, request: Some(1) };
    let (stamp, asker) = (Stamp { numbering: 0, top: 0 }, CancelOnDrop::default());
    let (session, input, cancel) = (SessionId(100), SearchInput::of(&term), asker.flag());
    let search = SearchJob { session, stamp, client: 1, input, query, cancel };
    let mut worker = Worker::start(Box::new(|| {})).unwrap();
    let send = |job| assert!(worker.try_send(job).is_ok());
    let resize = |session: usize, term, round: usize| {
        let target = ReflowTarget::Resize(Size::new(40 + u16::try_from(round % 2).unwrap(), 24));
        let (session, cancel) = (SessionId(u64::try_from(session).unwrap()), Arc::default());
        let job = ReflowJob { session, term, target, cancel, budget: REFLOW_BUDGET };
        send(Job::Reflow(Box::new(job)));
        Instant::now()
    };
    send(Job::Search(Box::new(search)));
    std::thread::sleep(Duration::from_millis(20)); // it runs
    let begun = Instant::now();
    let mut lent: Vec<_> = sessions.map(|id| resize(id, history_of(MANY_LINES), 0)).collect();
    let mut waits = vec![Vec::new(); lent.len()];
    let found = loop {
        assert!(begun.elapsed() < DEADLINE, "the search starves");
        match worker.done.recv_timeout(DEADLINE).unwrap() {
            Done::Returned { session: SessionId(id), term, .. } => {
                let id = usize::try_from(id).unwrap();
                waits[id].push(lent[id].elapsed());
                lent[id] = resize(id, term.unwrap(), waits[id].len());
            }
            Done::Searched { found, .. } => break found,
            _ => {}
        }
    };
    let found = found.unwrap_or_default();
    assert!(found.is_truncated && found.matches.len() == ferrum_proto::MAX_LIST_ITEMS);
    worker.stop([]);
    waits
}

/// The longest of `waits` but for one in a hundred: a shared machine stalls now and then (once
/// 553 ms on a CI runner, where 1 450 waits have a p99 of 45 ms), while a search that holds
/// reflows up does so to all of them.
pub(crate) fn all_but_one_in_a_hundred(waits: &[Duration]) -> Duration {
    let mut sorted = waits.to_vec();
    sorted.sort();
    sorted.get(sorted.len() * 99 / 100).copied().unwrap_or_default()
}

/// A session's output is not read while its reflow waits (B2): a search gives way to it, and still
/// ends with every match however many reflows come. Two sessions keep a job in the queue all the
/// time.
#[test]
fn reflows_do_not_wait_for_a_search_which_still_ends() {
    /// Far below the time the search takes; the release times are in `PROGRESS.md`.
    const WAITS: Duration = Duration::from_millis(500);
    for sessions in [0..1, 0..2] {
        for waits in search_among_reflows(sessions) {
            let usual = all_but_one_in_a_hundred(&waits);
            assert!(usual < WAITS && waits.len() > 1, "{} reflows, {usual:?}", waits.len());
        }
    }
}
