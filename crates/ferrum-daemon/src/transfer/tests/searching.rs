//! An import while a search runs: the search does the slices of the import in between
//! (`worker/searching.rs`).

use std::sync::Arc;
use std::time::Instant;

use ferrum_proto::{SearchOptions, SessionId};
use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::{Size, Terminal};

use super::*;
use crate::encode::Term;
use crate::search::SearchInput;
use crate::session::sink::Sink;
use crate::worker::tests::all_but_one_in_a_hundred;
use crate::worker::{CancelOnDrop, Done, Job, Query, ReflowJob, ReflowTarget};
use crate::worker::{SearchJob, Stamp, Worker};

/// One logical line whose search takes about a second for itself.
const LINE_BYTES: usize = 90_000;
/// Projects here, and staged by the import that is cancelled over and over. Each of them is read,
/// written or moved, which takes more than the slice after which it is cancelled, also on a disk
/// in memory.
const PROJECTS: u64 = 200;

fn term(text: &str) -> Box<Term> {
    let mut term = Terminal::new(
        Size::new(200, 5),
        Scrollback::new(ScrollbackConfig::default()),
        Sink::default(),
    );
    term.parse(text.as_bytes());
    Box::new(term)
}

fn search(cancel: &CancelOnDrop) -> Job {
    let options = SearchOptions { is_regex: true, ..SearchOptions::default() };
    let query = Query { text: ".*z|a".into(), options, request: Some(1) };
    let input = SearchInput::of(&term(&"a".repeat(LINE_BYTES)));
    let stamp = Stamp { numbering: 0, top: 0 };
    let cancel = cancel.flag();
    Job::Search(Box::new(SearchJob {
        session: SessionId(1),
        stamp,
        client: 1,
        input,
        query,
        cancel,
    }))
}

fn reflow(term: Box<Term>, cols: u16) -> Job {
    let target = ReflowTarget::Resize(Size::new(cols, 24));
    let (cancel, budget) = (Arc::default(), Duration::from_millis(16));
    Job::Reflow(Box::new(ReflowJob { session: SessionId(2), term, target, cancel, budget }))
}

/// While a long search runs an import ends, others are cancelled and undone one after the other,
/// the reflows among their slices are not held up, and the search still ends.
#[test]
fn an_import_a_reflow_and_a_long_search_all_go_on() {
    /// Far below the seconds the search takes here; the release times are in `PROGRESS.md`.
    const WAITS: Duration = Duration::from_millis(500);
    const DEADLINE: Duration = Duration::from_secs(120);
    let staged = |label, here: u64, count: u64| {
        let stage = Stage::new(label);
        (0..here).for_each(|n| stage.have(&project("here", &[n], |_| {})));
        (0..count).for_each(|n| stage.add(&project(&format!("p{n}"), &[n], |_| {})));
        stage
    };
    let (whole, undone) =
        (staged("import-search", 1, 20), staged("import-stopped", PROJECTS, PROJECTS));
    let mut worker = Worker::start(Box::new(|| {})).unwrap();
    let send = |job| assert!(worker.try_send(job).is_ok());
    let asker = CancelOnDrop::default();
    send(search(&asker));
    send(Job::Import(Box::new(Import::new(whole.job(ImportMode::Merge)))));
    send(reflow(term(&"word \r\n".repeat(5_000)), 80));
    let (mut imported, mut cancelled) = (0, 0);
    let here = vec!["here"; usize::try_from(PROJECTS).unwrap()];
    let (mut waits, mut lent_at, begun) = (Vec::new(), Instant::now(), Instant::now());
    let found = loop {
        assert!(begun.elapsed() < DEADLINE, "the search starves");
        match worker.done.recv_timeout(DEADLINE).unwrap() {
            Done::Importing(mut import) => {
                if imported > 0 {
                    import.cancel();
                }
                send(Job::Import(import));
            }
            Done::Imported(ended) => {
                match ended {
                    Ok(_) => imported += 1,
                    Err(ImportError::Cancelled) => cancelled += 1,
                    Err(other) => panic!("{other}"),
                }
                assert_eq!(undone.names(), here);
                send(Job::Import(Box::new(Import::new(undone.job(ImportMode::Replace)))));
            }
            Done::Returned { term, .. } => {
                waits.push(lent_at.elapsed());
                lent_at = Instant::now();
                send(reflow(term.unwrap(), if waits.len() % 2 == 0 { 40 } else { 41 }));
            }
            Done::Searched { found, .. } => break found.unwrap_or_default(),
            _ => {}
        }
    };
    let usual = all_but_one_in_a_hundred(&waits);
    assert!(found.is_truncated, "every line was searched");
    assert_eq!(imported, 1, "it ended before the search did");
    assert!(cancelled > 1 && waits.len() > 1, "{cancelled} cancelled, {} reflows", waits.len());
    assert!(usual < WAITS, "the reflows waited {usual:?}");
    assert_eq!(whole.names().len(), 21);
    worker.stop([]);
}
