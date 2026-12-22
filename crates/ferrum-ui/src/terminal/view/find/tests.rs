//! The matches in the view: which one is current, scrolling to it, and their highlights.

use ferrum_proto::{DaemonMessage, FindOutcome, Modes, StableMatch};

use super::super::tests::{TOP, view};
use super::*;

fn found(line: u64, col: u16) -> StableMatch {
    StableMatch { line, col, end_line: line, end_col: col + 3 }
}

fn show(view: &mut TerminalView, matches: &[StableMatch], reveal: Reveal) -> Vec<Action> {
    let mut out = Vec::new();
    let answer = Answer { numbering: 0, outcome: FindOutcome::Complete, matches };
    view.show_matches(&answer, reveal, &mut out);
    out
}

fn current(view: &TerminalView) -> Option<u64> {
    view.find.current.and_then(|at| view.find.matches.get(at)).map(|found| found.line)
}

fn offset(view: &TerminalView) -> u64 {
    TOP - view.view_start().unwrap().1
}

#[test]
fn the_newest_match_is_current_and_the_steps_wrap() {
    let (mut view, _) = view(Modes::default());
    view.start_find();
    let half = u64::from(view.grid_size().unwrap().rows / 2);
    let out = show(&mut view, &[found(10, 0), found(60, 2), found(TOP, 0)], Reveal::Scroll);
    assert!(out.is_empty(), "the newest match is on the live screen: {out:?}");
    assert_eq!(view.find_summary(), Summary::Matches { current: 1, total: 3, has_more: false });

    let mut out = Vec::new();
    view.step_find(Toward::Older, &mut out);
    assert_eq!((current(&view), offset(&view)), (Some(60), TOP + half - 60), "in the middle");
    assert!(matches!(out[..], [Action::Scroll { .. }]), "{out:?}");
    view.step_find(Toward::Older, &mut out);
    assert_eq!(current(&view), Some(10));
    view.step_find(Toward::Older, &mut out);
    assert_eq!((current(&view), offset(&view)), (Some(TOP), half), "around to the newest");
    view.step_find(Toward::Newer, &mut out);
    assert_eq!(current(&view), Some(10), "around to the oldest");
}

/// A match under the search bar counts as not on view.
#[test]
fn a_match_under_the_bar_is_moved_into_view() {
    let (mut view, _) = view(Modes::default());
    view.start_find();
    let grid = view.grid().unwrap();
    view.cover(Rect::new(0, 0, 100, grid.y + grid.metrics.height + 1));
    assert_eq!(view.covered_rows, 2);
    let out = show(&mut view, &[found(TOP + 1, 0)], Reveal::Scroll);
    assert_eq!(out.len(), 1, "scrolled");
    assert!(offset(&view) > 0);
}

/// New output refreshes the list without moving the view; an evicted current match gives way to
/// its nearest neighbour.
#[test]
fn a_refresh_keeps_the_place_and_survives_an_evicted_match() {
    let (mut view, _) = view(Modes::default());
    view.start_find();
    let _scrolled = show(&mut view, &[found(10, 0), found(20, 0), found(90, 0)], Reveal::Scroll);
    let mut out = Vec::new();
    view.step_find(Toward::Older, &mut out);
    view.step_find(Toward::Older, &mut out);
    assert_eq!(current(&view), Some(10));
    let before = offset(&view);
    let out = show(&mut view, &[found(20, 0), found(90, 0), found(130, 0)], Reveal::Stay);
    assert_eq!(out.len(), 0);
    assert_eq!((current(&view), offset(&view)), (Some(20), before));
    assert_eq!(view.find_summary(), Summary::Matches { current: 3, total: 3, has_more: false });
    let _none = show(&mut view, &[], Reveal::Stay);
    assert_eq!(view.find_summary(), Summary::NoMatch);
    view.step_find(Toward::Older, &mut Vec::new()); // nothing to step to
}

#[test]
fn highlights_follow_their_lines_and_the_current_one_stands_out() {
    let (mut view, _) = view(Modes::default());
    view.start_find();
    let wrapped = StableMatch { line: TOP + 3, col: 70, end_line: TOP + 4, end_col: 5 };
    let _shown = show(&mut view, &[found(TOP + 2, 4), wrapped], Reveal::Stay);
    let looks = match_looks(&view.resolver, 35);
    let rows = |view: &TerminalView, y: u16| {
        let cache = view.cache.as_ref().unwrap();
        let marks = view.find.marks(view.select.top, cache.offset(), looks);
        let mut out = Vec::new();
        MatchRows { inner: cache, marks }.highlights(y, &mut out);
        out.iter().map(|h| (h.from, h.to, h.bg)).collect::<Vec<_>>()
    };
    assert_ne!(looks.0.bg, looks.1.bg);
    assert_eq!(rows(&view, 2), [(4, 7, looks.1.bg)]);
    assert_eq!(rows(&view, 3), [(70, u16::MAX, looks.0.bg)], "the current one, to the row's end");
    assert_eq!(rows(&view, 4), [(0, 5, looks.0.bg)]);
    assert_eq!(rows(&view, 5).len(), 0);

    // Renumbered lines (a resize): the old matches are not shown.
    let top =
        DaemonMessage::ScreenTop { session_id: view.session().unwrap(), numbering: 1, line: TOP };
    view.number_lines(&top);
    view.select.top = Some((1, TOP));
    assert_eq!(rows(&view, 2).len(), 0);
    view.end_find();
    assert_eq!(view.find_summary(), Summary::Waiting);
}

#[test]
fn an_invalid_expression_is_told_apart_from_no_match() {
    let (mut view, _) = view(Modes::default());
    view.start_find();
    let answer = Answer { numbering: 0, outcome: FindOutcome::InvalidPattern, matches: &[] };
    view.show_matches(&answer, Reveal::Scroll, &mut Vec::new());
    assert_eq!(view.find_summary(), Summary::Invalid);
    view.clear_matches();
    assert_eq!(view.find_summary(), Summary::Waiting);
}
