//! The hovered link and the selection while the rows under them change.

use ferrum_proto::{
    CellRef, CellWidth, Cursor as ProtoCursor, CursorShape, Damage, Modes, Point as Cell, RowBlock,
    SelectionShape, SelectionSpan, Snapshot, Style, TerminalModes, Text,
};

use super::tests::view;
use super::*;
use crate::terminal::Link;

const CURSOR: ProtoCursor =
    ProtoCursor { col: 2, row: 0, shape: CursorShape::Bar, is_blinking: false, is_visible: true };

/// Output that writes `text` on row `y`; more parts of its frame follow when `has_more`.
fn output(view: &TerminalView, y: u16, text: &str, has_more: bool) -> DaemonMessage {
    let mut rows = RowBlock::new();
    rows.push_row(y, view.grid_size().unwrap().cols, cells(text, None)).unwrap();
    damage(view, rows, has_more)
}

/// Output that writes `text` from row `y` on, soft-wrapped, every cell with the hyperlink `link`.
fn wrapped(view: &TerminalView, y: u16, (text, link): (&str, Option<&str>)) -> DaemonMessage {
    let cols = view.grid_size().unwrap().cols;
    let mut rows = RowBlock::new();
    let (mut y, mut rest) = (y, text);
    while let Some((row, below)) = rest.split_at_checked(usize::from(cols)) {
        rows.push_wrapped_row(y, cols, cells(row, link)).unwrap();
        (y, rest) = (y + 1, below);
    }
    rows.push_row(y, cols, cells(rest, link)).unwrap();
    damage(view, rows, false)
}

fn cells<'a>(text: &'a str, link: Option<&'a str>) -> impl Iterator<Item = CellRef<'a>> {
    text.char_indices().map(move |(at, ch)| CellRef {
        text: &text[at..at + ch.len_utf8()],
        width: CellWidth::Single,
        style: Style { link, ..Style::default() },
    })
}

fn damage(view: &TerminalView, rows: RowBlock, has_more: bool) -> DaemonMessage {
    DaemonMessage::Damage(Damage {
        session_id: view.session().unwrap(),
        rows,
        cursor: CURSOR,
        scroll_delta: 0,
        modes: None,
        has_more,
    })
}

/// A view with a URL on row 2 and the pointer on it.
fn hovering() -> TerminalView {
    let (mut view, _) = view(Modes::default());
    let link = output(&view, 2, "https://x.test/a", false);
    view.apply(&link).unwrap();
    let cursor = view.ime_area().unwrap();
    assert!(view.hover(Point::new(cursor.x + 1, cursor.y + 2 * cursor.height + 1)));
    assert_eq!(view.hovered_target(), Some("https://x.test/a"));
    view
}

/// Finding 21: a frame in parts is painted once whole, even when its first part changes the
/// hovered link.
#[test]
fn a_partial_frame_is_not_painted_when_the_hovered_link_changes() {
    let mut view = hovering();
    let first = output(&view, 2, "https://x.test/b", true);
    assert_eq!(view.apply(&first).unwrap(), Update::None);
    let last = output(&view, 3, "end", false);
    assert_eq!(view.apply(&last).unwrap(), Update::Redraw);
    assert_eq!(view.hovered_target(), Some("https://x.test/b"));
}

/// Finding 8 (`FR-TERM-016`): a link the program wrote over soft-wrapped rows, in the text or with
/// OSC 8, is one link: whole from every row, underlined on all of them, and picked once. It moves
/// with its rows.
#[test]
fn a_link_over_wrapped_rows_is_one_link() {
    let (mut view, _) = view(Modes::default());
    let cols = view.grid_size().unwrap().cols;
    let url = format!("https://x.test/{}", "a".repeat(usize::from(cols)));
    let end = u16::try_from(url.len()).unwrap() - cols - 1;
    let cursor = view.ime_area().unwrap();
    for (text, link) in [(url.as_str(), None), ("b".repeat(url.len()).as_str(), Some(url.as_str()))]
    {
        let written = wrapped(&view, 1, (text, link));
        view.apply(&written).unwrap();
        view.set_link_modifier(LinkModifier::Held);
        for y in [1, 2] {
            view.unhover();
            assert!(view.hover(Point::new(cursor.x + 1, cursor.y + y * cursor.height + 1)));
            assert_eq!(view.hovered_target(), Some(url.as_str()));
            assert_eq!(view.underlined(), Some(((1, 0), (2, end))));
            assert!(!view.look_again(), "still the same link");
        }
        view.set_link_modifier(LinkModifier::Up);
        assert!(view.pick_link());
        assert_eq!(view.underlined(), Some(((1, 0), (2, end))));
        assert!(view.pick_link(), "the only link again");
        assert_eq!(view.end_pick(), Some(Link::Url(url.clone())));
        view.scroll_history(1, &mut Vec::new());
        assert!(view.pick_link());
        assert_eq!(view.underlined(), Some(((2, 0), (3, end))), "decoded again from its rows");
        view.scroll_history(-1, &mut Vec::new());
        view.end_pick();
    }
    let above = output(&view, 1, &"c".repeat(usize::from(cols)), false);
    view.apply(&above).unwrap();
    assert!(view.pick_link());
    assert_eq!(view.underlined(), Some(((2, 0), (2, end))), "no longer joined");
}

/// Finding 15: a local scroll moves other text under a still pointer.
#[test]
fn a_scroll_looks_for_the_link_again() {
    let mut view = hovering();
    let mut out = Vec::new();
    view.scroll_history(1, &mut out);
    assert_eq!(view.hovered_target(), None, "row 1 is under the pointer now");
    view.scroll_history(-1, &mut out);
    assert_eq!(view.hovered_target(), Some("https://x.test/a"));
    view.scroll_history(1, &mut out);
    view.back_to_live(&mut out);
    assert_eq!(view.hovered_target(), Some("https://x.test/a"));
}

/// Finding 22: a snapshot of the same session (attached again) starts with no selection, as the
/// daemon's new view does.
#[test]
fn a_new_snapshot_ends_the_highlight() {
    let mut view = hovering();
    let session_id = view.session().unwrap();
    let (start, end) = (Cell { line: 0, col: 0 }, Cell { line: 1, col: 1 });
    let span = Some(SelectionSpan { start, end, shape: SelectionShape::Linear });
    view.apply(&DaemonMessage::Selection { session_id, span }).unwrap();
    assert!(view.has_selection());
    let snapshot = Snapshot {
        session_id,
        viewport: view.grid_size().unwrap(),
        cursor: CURSOR,
        modes: TerminalModes::default(),
        title: Text::new(""),
        rows: RowBlock::new(),
        has_more: false,
        history_rows: 0,
    };
    view.apply(&DaemonMessage::Snapshot(snapshot)).unwrap();
    assert!(!view.has_selection());
}
