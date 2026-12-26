use ferrum_proto::{
    Attrs, CellRef, CellWidth as ProtoWidth, Color, CursorShape, Modes, Style, Text,
};

use super::*;
use crate::Theme;
use crate::terminal::colors::BoldIsBright;
use ferrum_render::{CellText, CellWidth};

fn resolver() -> Resolver {
    Resolver::new(Theme::ferrum_dark().unwrap().terminal, BoldIsBright::Off)
}

fn cursor(col: u16, row: u16) -> Cursor {
    Cursor { col, row, shape: CursorShape::Block, is_blinking: false, is_visible: true }
}

fn plain(text: &str) -> CellRef<'_> {
    CellRef { text, width: ProtoWidth::Single, style: Style::default() }
}

fn block(rows: &[(u16, &[CellRef<'_>])], cols: u16) -> RowBlock {
    let mut block = RowBlock::new();
    for (y, cells) in rows {
        block.push_row(*y, cols, cells.iter().copied()).unwrap();
    }
    block
}

fn snapshot(rows: RowBlock) -> Snapshot {
    Snapshot {
        session_id: SessionId(7),
        viewport: Viewport { cols: 4, rows: 3 },
        cursor: cursor(1, 0),
        modes: TerminalModes::default(),
        title: Text::new("t"),
        rows,
        has_more: false,
        history_rows: 0,
    }
}

fn damage(rows: RowBlock, scroll_delta: i32, has_more: bool) -> Damage {
    Damage {
        session_id: SessionId(7),
        rows,
        cursor: cursor(0, 2),
        scroll_delta,
        modes: None,
        has_more,
    }
}

fn window(start: u32, total: u32) -> WindowHeader {
    WindowHeader { start, total, has_more: false }
}

fn text(cache: &ViewportCache, y: u16) -> String {
    let row = cache.row(y).unwrap();
    row.cells
        .iter()
        .map(|cell| match cell.text {
            CellText::Empty if cell.has_image => 'I',
            CellText::Empty => '.',
            CellText::Char(ch) => ch,
            CellText::Cluster { .. } => '*',
        })
        .collect()
}

#[test]
fn a_snapshot_fills_the_grid() {
    let mut r = resolver();
    let rows = block(&[(0, &[plain("a"), plain("b")]), (2, &[plain("x")])], 4);
    let cache = ViewportCache::from_snapshot(&snapshot(rows), &mut r).unwrap();
    assert_eq!(cache.session(), SessionId(7));
    assert_eq!(
        (text(&cache, 0), text(&cache, 1), text(&cache, 2)),
        ("ab..".into(), "....".into(), "x...".into())
    );
    assert_eq!(cache.cursor().unwrap().col, 1);
    assert!(cache.row(3).is_none());
}

#[test]
fn damage_scrolls_then_replaces_rows() {
    let mut r = resolver();
    let rows = block(&[(0, &[plain("0")]), (1, &[plain("1")]), (2, &[plain("2")])], 4);
    let mut cache = ViewportCache::from_snapshot(&snapshot(rows), &mut r).unwrap();
    let state =
        cache.apply_damage(&damage(block(&[(2, &[plain("3")])], 4), 1, true), &mut r).unwrap();
    assert_eq!(state, FrameState::Partial);
    assert_eq!(
        (text(&cache, 0), text(&cache, 1), text(&cache, 2)),
        ("1...".into(), "2...".into(), "3...".into())
    );
    let state = cache.apply_damage(&damage(RowBlock::new(), -1, false), &mut r).unwrap();
    assert_eq!(state, FrameState::Complete);
    assert_eq!((text(&cache, 0), text(&cache, 1)), ("....".into(), "1...".into()));
    cache.apply_damage(&damage(RowBlock::new(), i32::MAX, false), &mut r).unwrap();
    assert_eq!(text(&cache, 2), "....");
}

#[test]
fn wide_cells_and_clusters() {
    let mut r = resolver();
    let wide = CellRef { text: "日", width: ProtoWidth::Double, style: Style::default() };
    let rows = block(&[(0, &[wide, plain("e\u{301}")])], 4);
    let cache = ViewportCache::from_snapshot(&snapshot(rows), &mut r).unwrap();
    let row = cache.row(0).unwrap();
    assert_eq!(row.cells[0].width, CellWidth::Wide);
    assert_eq!(row.cells[1].width, CellWidth::Spacer);
    let CellText::Cluster { start, len } = row.cells[2].text else { panic!("a cluster") };
    assert_eq!(&row.clusters[start as usize..(start + len) as usize], "e\u{301}");
}

#[test]
fn styles_are_resolved_and_reverse_video_asks_for_a_snapshot() {
    let mut r = resolver();
    let red = Style { attrs: Attrs::BOLD, fg: Color::indexed(196), ..Style::default() };
    let rows = block(&[(0, &[CellRef { text: "r", width: ProtoWidth::Single, style: red }])], 4);
    let mut cache = ViewportCache::from_snapshot(&snapshot(rows), &mut r).unwrap();
    assert_eq!(cache.row(0).unwrap().cells[0].fg, ferrum_render::Rgb::new(255, 0, 0));
    let mut reverse = damage(RowBlock::new(), 0, false);
    reverse.modes = Some(TerminalModes { modes: Modes::REVERSE_VIDEO, kitty_keyboard: 0 });
    assert_eq!(cache.apply_damage(&reverse, &mut r).unwrap(), FrameState::Stale);
    assert_eq!(cache.modes().modes, Modes::REVERSE_VIDEO);
    let mut fresh = snapshot(RowBlock::new());
    fresh.modes = reverse.modes.unwrap();
    assert_eq!(cache.apply_snapshot(&fresh, &mut r).unwrap(), FrameState::Complete);
    assert_eq!(cache.row(1).unwrap().cells[0].bg, r.colors().foreground);
}

#[test]
fn rows_outside_the_grid_are_ignored() {
    let mut r = resolver();
    let rows = block(&[(9, &[plain("z")])], 4);
    let cache = ViewportCache::from_snapshot(&snapshot(rows), &mut r).unwrap();
    assert_eq!(text(&cache, 2), "....");
}

#[test]
fn scrolling_back_shows_history_rows_and_stops_at_its_end() {
    let mut r = resolver();
    let rows = block(&[(0, &[plain("s")])], 4);
    let mut cache = ViewportCache::from_snapshot(&snapshot(rows), &mut r).unwrap();
    assert_eq!(cache.scroll_by(2, &r).unwrap(), 2);
    assert_eq!(cache.cursor().unwrap().row, 2, "the cursor moves down with the screen");
    // The window of offset 2 on a 3-row screen starts at history row 0.
    let history = block(&[(0, &[plain("h")]), (1, &[plain("g")])], 4);
    cache.apply_window(window(0, 5), &history, &r).unwrap();
    assert_eq!(
        (text(&cache, 0), text(&cache, 1), text(&cache, 2)),
        ("g...".into(), "h...".into(), "s...".into())
    );
    assert_eq!(cache.scroll_by(5, &r).unwrap(), 5, "the history has 5 rows");
    let top = block(&[(0, &[plain("o")]), (1, &[plain("p")])], 4);
    cache.apply_window(window(3, 5), &top, &r).unwrap();
    assert_eq!(text(&cache, 0), "p...");
    assert_eq!(cache.scroll_by(-100, &r).unwrap(), 0);
    assert!(cache.cursor().is_some());
}

#[test]
fn an_empty_window_still_ends_the_history() {
    let mut r = resolver();
    let mut cache = ViewportCache::from_snapshot(&snapshot(RowBlock::new()), &mut r).unwrap();
    assert_eq!(cache.scroll_by(3, &r).unwrap(), 3);
    // No history at all: the daemon answers with an empty window of total 0.
    cache.apply_window(window(0, 0), &RowBlock::new(), &r).unwrap();
    assert_eq!(cache.offset(), 0, "back to the live screen");
    assert_eq!(cache.scroll_by(3, &r).unwrap(), 0, "nothing to scroll into");
}

#[test]
fn a_split_window_does_not_end_the_history() {
    let mut r = resolver();
    let mut cache = ViewportCache::from_snapshot(&snapshot(RowBlock::new()), &mut r).unwrap();
    cache.scroll_by(3, &r).unwrap();
    let first = block(&[(0, &[plain("a")])], 4);
    cache.apply_window(window(0, 100), &first, &r).unwrap();
    assert_eq!(cache.offset(), 3, "one part of a reply is not the end");
    assert_eq!(cache.scroll_by(50, &r).unwrap(), 53);
}

#[test]
fn history_past_line_65_535_is_reachable() {
    let mut r = resolver();
    let mut cache = ViewportCache::from_snapshot(&snapshot(RowBlock::new()), &mut r).unwrap();
    let total = 1_000_000;
    cache.apply_window(window(0, total), &RowBlock::new(), &r).unwrap();
    assert_eq!(cache.scroll_by(70_003, &r).unwrap(), 70_003);
    let rows = block(&[(0, &[plain("x")]), (2, &[plain("z")])], 4);
    cache.apply_window(window(70_000, total), &rows, &r).unwrap();
    assert_eq!((text(&cache, 0), text(&cache, 2)), ("z...".into(), "x...".into()));
}

/// A block of `rows` full rows of `cols` letters from row `first`.
fn full_rows(first: u16, rows: u16, cols: u16) -> RowBlock {
    const LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";
    let mut block = RowBlock::new();
    for y in first..first + rows {
        let cells = (0..usize::from(cols)).map(|col| {
            let at = (col + usize::from(y)) % LETTERS.len();
            plain(&LETTERS[at..=at])
        });
        block.push_row(y - first, cols, cells).unwrap();
    }
    block
}

#[test]
fn four_sessions_scrolled_back_stay_within_the_viewport_allowance() {
    // `docs/03` §2: viewport caches 1.5 MB for 4 visible sessions, at the reference grid.
    const ALLOWANCE: usize = 1_500_000;
    const SESSIONS: usize = 4;
    // The size only matters for the bytes counted; under Miri it takes 20 minutes.
    let (cols, rows) = if cfg!(miri) { (20, 8) } else { (200, 55) };
    let mut r = resolver();
    let mut total = 0;
    for _ in 0..SESSIONS {
        let mut reference = snapshot(full_rows(0, rows, cols));
        reference.viewport = Viewport { cols, rows };
        let mut cache = ViewportCache::from_snapshot(&reference, &mut r).unwrap();
        let live = cache.heap_bytes();
        // Half a screen back (history and screen rows on view), then a whole one.
        for back in [rows / 2 + 1, rows] {
            cache.scroll_by(i64::from(back), &r).unwrap();
            let offset = cache.offset();
            let start = offset.saturating_sub(u32::from(rows));
            let history = full_rows(0, rows, cols);
            cache.apply_window(window(start, 10_000), &history, &r).unwrap();
            assert_eq!(text(&cache, 0).len(), usize::from(cols));
            assert!(!text(&cache, 0).starts_with('.'), "history rows on view");
        }
        let scrolled = cache.heap_bytes();
        assert!(scrolled <= ALLOWANCE / SESSIONS, "{scrolled} bytes scrolled back at 200x55");
        cache.scroll_by(-1_000, &r).unwrap();
        assert_eq!(cache.heap_bytes(), live, "nothing more held on the live screen");
        total += scrolled;
    }
    assert!(total <= ALLOWANCE, "{total} bytes for {SESSIONS} sessions");
}

#[test]
fn screen_rows_come_back_when_scrolling_toward_the_live_screen() {
    let mut r = resolver();
    let rows = block(&[(0, &[plain("0")]), (1, &[plain("1")]), (2, &[plain("2")])], 4);
    let mut cache = ViewportCache::from_snapshot(&snapshot(rows), &mut r).unwrap();
    cache.scroll_by(3, &r).unwrap();
    assert_eq!(text(&cache, 0), "....", "history rows wait for the reply");
    cache.scroll_by(-2, &r).unwrap();
    assert_eq!((text(&cache, 1), text(&cache, 2)), ("0...".into(), "1...".into()));
    // New output on a hidden screen row shows when it comes into view.
    cache.apply_damage(&damage(block(&[(2, &[plain("z")])], 4), 0, false), &mut r).unwrap();
    cache.scroll_by(-1, &r).unwrap();
    assert_eq!(text(&cache, 2), "z...");
}

#[test]
fn two_scrolls_in_flight_past_the_end_leave_no_blank_rows() {
    // An 80-line history, 55 rows, PageUp twice before the first reply: offsets 55 and 110.
    let (cols, rows) = (4, 55);
    let mut r = resolver();
    let mut reference = snapshot(RowBlock::new());
    reference.viewport = Viewport { cols, rows };
    let mut cache = ViewportCache::from_snapshot(&reference, &mut r).unwrap();
    assert_eq!(cache.scroll_by(55, &r).unwrap(), 55);
    assert_eq!(cache.scroll_by(55, &r).unwrap(), 110);
    // The reply to offset 55 (history rows 0..55), then the one to 110 (55..80 of 80).
    let first = cache.apply_window(window(0, 80), &full_rows(0, 55, cols), &r).unwrap();
    assert_eq!(first, FrameState::Refetch, "the view moved back to the end");
    assert_eq!(cache.offset(), 80);
    let blank = (0..rows).filter(|y| text(&cache, *y) == "....").count();
    assert!(blank > 0, "rows the replies scrolled out");
    let second = cache.apply_window(window(55, 80), &full_rows(55, 25, cols), &r).unwrap();
    assert_eq!(second, FrameState::Complete);
    // The refetch of offset 80: history rows 25..80.
    cache.apply_window(window(25, 80), &full_rows(25, 55, cols), &r).unwrap();
    assert!((0..rows).all(|y| text(&cache, y) != "...."), "no blank rows after the replies");
}

#[test]
fn a_split_reply_past_the_end_refetches_once_complete() {
    let mut r = resolver();
    let mut cache = ViewportCache::from_snapshot(&snapshot(RowBlock::new()), &mut r).unwrap();
    cache.scroll_by(9, &r).unwrap();
    let part = WindowHeader { start: 0, total: 5, has_more: true };
    assert_eq!(cache.apply_window(part, &RowBlock::new(), &r).unwrap(), FrameState::Partial);
    assert_eq!(cache.offset(), 5);
    let last = cache.apply_window(window(0, 5), &RowBlock::new(), &r).unwrap();
    assert_eq!(last, FrameState::Refetch);
    let again = cache.apply_window(window(2, 5), &RowBlock::new(), &r).unwrap();
    assert_eq!(again, FrameState::Complete, "one refetch, not a loop");
}

#[test]
fn a_split_snapshot_completes_with_its_last_row() {
    let mut r = resolver();
    let mut first = snapshot(block(&[(0, &[plain("a")])], 4));
    first.has_more = true;
    let mut cache = ViewportCache::from_snapshot(&first, &mut r).unwrap();
    assert!(cache.is_partial());
    let middle = block(&[(1, &[plain("b")])], 4);
    assert_eq!(cache.apply_rows(RowRegion::Screen, &middle, &r).unwrap(), FrameState::Partial);
    let last = block(&[(2, &[plain("c")])], 4);
    assert_eq!(cache.apply_rows(RowRegion::Screen, &last, &r).unwrap(), FrameState::Complete);
}

#[test]
fn new_output_keeps_a_scrolled_view_anchored() {
    let mut r = resolver();
    let mut cache = ViewportCache::from_snapshot(&snapshot(RowBlock::new()), &mut r).unwrap();
    cache.scroll_by(1, &r).unwrap();
    let state = cache.apply_damage(&damage(RowBlock::new(), 2, false), &mut r).unwrap();
    assert_eq!(state, FrameState::Refetch);
    assert_eq!(cache.offset(), 3);
    assert!(cache.cursor().is_none(), "the cursor scrolled out of view");
}

#[test]
fn the_alternate_screen_does_not_scroll_back() {
    let mut r = resolver();
    let mut alt = snapshot(RowBlock::new());
    alt.modes = TerminalModes { modes: Modes::ALT_SCREEN, kitty_keyboard: 0 };
    let mut cache = ViewportCache::from_snapshot(&alt, &mut r).unwrap();
    assert_eq!(cache.scroll_by(3, &r).unwrap(), 0);
}
