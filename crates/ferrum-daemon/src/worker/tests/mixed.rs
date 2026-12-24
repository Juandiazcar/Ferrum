//! Everything the worker does in slices, at once: a search, images, the resizes of two sessions,
//! and a history written for an export and read back as an import does.

use ferrum_testkit::temp::TempDir;
use ferrum_vt::ImageRoom;

use super::*;

/// How often each of them ends before the test does.
const ROUNDS: usize = 2;
/// Real time for that; with nothing starving it takes a few seconds.
const DEADLINE: Duration = Duration::from_secs(120);
/// Far below what the search or an image takes; the measured one is in `PROGRESS.md`.
const WAITS: Duration = Duration::from_millis(500);
/// The room of the image: enough for its data and a few of its pixels.
const ROOM: usize = 256 * 1_024;
/// The session whose history is written and read back.
const MOVED: SessionId = SessionId(9);

fn searched() -> Box<Term> {
    let mut term = history_of(0);
    term.parse("a".repeat(LINE_BYTES).as_bytes());
    term
}

fn search(term: &Term, cancel: &CancelOnDrop) -> Job {
    let options = SearchOptions { is_regex: true, ..SearchOptions::default() };
    let query = Query { text: ".*z|a".into(), options, request: Some(1) };
    let (stamp, input) = (Stamp { numbering: 0, top: 0 }, SearchInput::of(term));
    let (session, cancel) = (SessionId(100), cancel.flag());
    Job::Search(Box::new(SearchJob { session, stamp, client: 1, input, query, cancel }))
}

/// A sixel image of 12 million pixels, scaled down to a few: many slices of work.
fn image() -> Job {
    let mut term = history_of(0);
    term.set_image_room(&ImageRoom::new(ROOM));
    term.set_cell_size((10, 20));
    term.parse_step(format!("\x1bPq!4000~{}\x1b\\", "-!4000~".repeat(500)).as_bytes());
    let image = term.take_image_job().unwrap();
    Job::Decode(Box::new(DecodeJob { session: SessionId(8), image, cancel: Arc::default() }))
}

fn resize(session: SessionId, term: Box<Term>, round: usize) -> Job {
    let target = ReflowTarget::Resize(Size::new(40 + u16::try_from(round % 2).unwrap(), 24));
    let (cancel, budget) = (Arc::default(), REFLOW_BUDGET);
    Job::Reflow(Box::new(ReflowJob { session, term, target, cancel, budget }))
}

/// None of them keeps another from going on, however long all of them go on.
#[test]
fn searches_images_resizes_and_transfers_all_go_on() {
    let dir = TempDir::new("mixed").unwrap();
    let path = dir.join("history.vt");
    let (text, moved, asker) = (searched(), history_of(MANY_LINES), CancelOnDrop::default());
    let mut worker = Worker::start(Box::new(|| {})).unwrap();
    let send = |job| assert!(worker.try_send(job).is_ok());
    let dump = || Job::Dump(Box::new(Dump::of(&moved, path.clone())));
    let begun = Instant::now();
    let (mut lent, mut waits) = ([begun; 2], [Vec::new(), Vec::new()]);
    let (mut searches, mut images, mut transfers) = (0, 0, 0);
    [search(&text, &asker), image(), dump()].into_iter().for_each(send);
    for id in 0..2 {
        send(resize(SessionId(id), history_of(MANY_LINES), 0));
    }
    while searches.min(images).min(transfers) < ROUNDS {
        let seen = (searches, images, transfers);
        assert!(begun.elapsed() < DEADLINE, "one of them starves: {seen:?}");
        match worker.done.recv_timeout(DEADLINE).unwrap() {
            Done::Searched { found, .. } => {
                assert!(found.unwrap_or_default().is_truncated);
                searches += 1;
                send(search(&text, &asker));
            }
            Done::Decoded { result, .. } => {
                assert_eq!(result.unwrap().original, (4_000, 3_006));
                images += 1;
                send(image());
            }
            Done::Dumped(more) => send(match more.unwrap() {
                Some(rest) => Job::Dump(rest),
                None => Job::Replay(Box::new(Replay::new(MOVED, history_of(0), path.clone()))),
            }),
            Done::Replaying(rest) => send(Job::Replay(rest)),
            Done::Returned { session: MOVED, term, .. } => {
                assert!(term.unwrap().scrollback().len() >= MANY_LINES);
                transfers += 1;
                std::fs::create_dir_all(dir.path()).unwrap(); // went with its last file
                send(dump());
            }
            Done::Returned { session, term, .. } => {
                let id = usize::try_from(session.0).unwrap();
                waits[id].push(lent[id].elapsed());
                lent[id] = Instant::now();
                send(resize(session, term.unwrap(), waits[id].len()));
            }
            _ => {}
        }
    }
    assert!(waits.iter().all(|waits| waits.len() > ROUNDS), "{waits:?}");
    let usual = all_but_one_in_a_hundred(&waits.concat());
    assert!(usual < WAITS, "the reflows waited {usual:?}");
    worker.stop();
}

/// A job that takes the whole turn of the queue.
struct WholeTurn;

impl ClipSweep for WholeTurn {
    fn sweep(&self, _: SystemTime) -> Option<SystemTime> {
        std::thread::sleep(REFLOW_BUDGET);
        None
    }
}

/// A job never waits for a slice of an image and one of a search in a row: the one that had no
/// turn before the image has it after, not after the next slice of the search.
#[test]
fn jobs_have_a_turn_between_an_image_and_a_search() {
    let (send, inbox) = sync_channel(3);
    let (outbox, done) = sync_channel(3);
    let whole_turn = || Job::Sweep(Arc::new(WholeTurn), SystemTime::UNIX_EPOCH);
    for job in [image(), whole_turn(), whole_turn()] {
        send.send(job).unwrap();
    }
    let mut desk = Desk {
        inbox: &inbox,
        wants_room: &AtomicBool::new(false),
        outbox: &outbox,
        wake: &|| {},
        sealer: ChunkSealer::new(),
        waiting: searching::Waiting::default(),
        images: decoding::Images::default(),
        is_closed: false,
    };
    desk.give_way();
    assert_eq!(done.try_iter().filter(|done| matches!(done, Done::Swept(_))).count(), 2);
}
