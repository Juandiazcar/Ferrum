//! Reflows, copies and walks as the worker runs them.

use ferrum_scrollback::{Scrollback, ScrollbackConfig};
use ferrum_vt::Terminal;

use super::*;
use crate::session::sink::Sink;

/// A terminal with enough history that a reflow passes several chunk boundaries.
fn long_history() -> Box<Term> {
    let config = ScrollbackConfig::new(10_000, 50_000).unwrap_or_default();
    let mut term = Terminal::new(Size::new(80, 24), Scrollback::new(config), Sink::default());
    for index in 0..5_000 {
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
