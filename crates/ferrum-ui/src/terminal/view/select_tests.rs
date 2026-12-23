//! The selection the daemon sends, painted on the rows in view (`FR-TERM-014`).

use ferrum_proto::{Point as Cell, SelectionShape, SelectionSpan};
use ferrum_render::SelectionKind as PaintedKind;

use ferrum_proto::{SelectAction, StablePoint};

use super::tests::{TOP, view};
use super::*;
use crate::input::Modifiers;

fn selection(view: &mut TerminalView, start: (i32, u16), end: (i32, u16), shape: SelectionShape) {
    let span = SelectionSpan {
        start: Cell { line: start.0, col: start.1 },
        end: Cell { line: end.0, col: end.1 },
        shape,
    };
    let message =
        DaemonMessage::Selection { session_id: view.session().unwrap(), span: Some(span) };
    assert_eq!(view.apply(&message).unwrap(), Update::Redraw);
}

#[test]
fn the_selection_is_painted_where_its_lines_are_in_view() {
    let (mut view, _) = view(ferrum_proto::Modes::default());
    let rows = view.grid_size().unwrap().rows;
    let last_col = view.grid_size().unwrap().cols - 1;
    selection(&mut view, (1, 3), (2, 5), SelectionShape::Linear);
    let painted = view.painted_selection().unwrap();
    assert_eq!((painted.start, painted.end, painted.kind), ((3, 1), (5, 2), PaintedKind::Linear));
    // Scrolled back two lines: the same lines are two rows lower.
    let mut out = Vec::new();
    view.wheel(2, Point::new(100, 100), Modifiers::NONE, &mut out);
    let painted = view.painted_selection().unwrap();
    assert_eq!((painted.start, painted.end), ((3, 3), (5, 4)));
    // Starting above the view and ending below it: clipped to whole rows.
    selection(&mut view, (-40, 7), (i32::from(rows) + 9, 1), SelectionShape::Linear);
    let painted = view.painted_selection().unwrap();
    assert_eq!((painted.start, painted.end), ((0, 0), (last_col, rows - 1)));
    // Wholly in the history above the view: nothing painted.
    selection(&mut view, (-40, 0), (-30, 2), SelectionShape::Linear);
    assert_eq!(view.painted_selection(), None);
    // A rectangle keeps its columns when clipped.
    selection(&mut view, (-40, 4), (0, 9), SelectionShape::Block);
    let painted = view.painted_selection().unwrap();
    assert_eq!((painted.start, painted.end, painted.kind), ((4, 0), (9, 2), PaintedKind::Block));
}

fn stable(line: i64, col: u16) -> StablePoint {
    StablePoint { numbering: 0, line: TOP.saturating_add_signed(line), col }
}

fn selects(out: &[Action]) -> Vec<SelectAction> {
    out.iter()
        .filter_map(|action| match action {
            Action::Select { action, .. } => Some(*action),
            _ => None,
        })
        .collect()
}

/// `FR-TERM-014`: one, two, three quick clicks on a cell; a drag past the bottom edge
/// auto-scrolls toward the live screen; a click that does not move clears.
#[test]
fn clicks_drags_and_auto_scroll_send_the_selection_changes() {
    use std::time::{Duration, Instant};

    use ferrum_proto::SelectionKind;
    let (mut view, _) = view(ferrum_proto::Modes::default());
    let cursor = view.ime_area().unwrap(); // column 2 of row 0
    let at = |col: u32, row: u32| {
        let x = cursor.x - 2 * cursor.width + col * cursor.width + 1;
        Point::new(x, cursor.y + row * cursor.height + 1)
    };
    let (now, quick) = (Instant::now(), Duration::from_millis(400));
    let mut out = Vec::new();
    for (count, kind) in
        [SelectionKind::Simple, SelectionKind::Word, SelectionKind::Line].iter().enumerate()
    {
        let when = now + Duration::from_millis(10 * u64::try_from(count).unwrap());
        view.select_press((at(4, 1), when), Modifiers::NONE, quick, &mut out);
        assert!(view.select_release(&mut out) || count == 0);
        assert_eq!(selects(&out)[0], SelectAction::Start { point: stable(1, 4), kind: *kind });
        out.clear();
    }
    let later = now + Duration::from_secs(9);
    view.select_press((at(4, 1), later), Modifiers::ALT, quick, &mut out);
    let point = stable(1, 4);
    assert_eq!(selects(&out), [SelectAction::Start { point, kind: SelectionKind::Block }]);
    out.clear();
    assert!(!view.select_release(&mut out), "a click that does not move");
    assert_eq!(selects(&out), [SelectAction::Clear]);
    out.clear();
    // A drag past the bottom: back from two lines up toward the live screen.
    view.wheel(2, at(1, 1), Modifiers::NONE, &mut out);
    view.select_press((at(4, 1), later + quick * 2), Modifiers::NONE, quick, &mut out);
    let rows = view.grid_size().unwrap().rows;
    let below = Point::new(at(3, 0).x, at(0, u32::from(rows)).y + 40);
    out.clear();
    assert_eq!(view.select_drag(below, &mut out), Some(Edge::Bottom));
    assert_eq!(selects(&out), [SelectAction::Extend(stable(i64::from(rows) - 3, 3))]);
    out.clear();
    assert_eq!(view.auto_scroll(&mut out), Some(Edge::Bottom));
    assert!(out.contains(&Action::Scroll { session: view.session().unwrap(), offset: 1 }));
    assert_eq!(selects(&out), [SelectAction::Extend(stable(i64::from(rows) - 2, 3))]);
    assert!(view.select_release(&mut out));
    out.clear();
    assert_eq!(view.auto_scroll(&mut out), None, "no step once the drag ended");
    assert_eq!(out, []);
}

/// Under fast output a click means the text under the pointer: the number of the top row changes
/// with the frame that is shown, not before, and nothing is sent until it is known.
#[test]
fn a_click_names_the_lines_of_the_frame_shown() {
    use std::time::{Duration, Instant};

    let (mut view, _) = view(ferrum_proto::Modes::default());
    let session_id = view.session().unwrap();
    let cursor = view.ime_area().unwrap();
    let pressed = |view: &mut TerminalView| {
        let mut out = Vec::new();
        let press = (Point::new(cursor.x + 1, cursor.y + 1), Instant::now());
        view.select_press(press, Modifiers::NONE, Duration::ZERO, &mut out);
        selects(&out).first().copied()
    };
    let start = |numbering, line| {
        let point = StablePoint { numbering, line, col: 2 };
        Some(SelectAction::Start { point, kind: ferrum_proto::SelectionKind::Simple })
    };
    let top = DaemonMessage::ScreenTop { session_id, numbering: 1, line: 130 };
    assert_eq!(view.apply(&top).unwrap(), Update::None);
    assert_eq!(pressed(&mut view), start(0, TOP), "its frame is not here yet");
    let damage = DaemonMessage::Damage(ferrum_proto::Damage {
        session_id,
        rows: ferrum_proto::RowBlock::new(),
        cursor: ferrum_proto::Cursor {
            col: 2,
            row: 0,
            shape: ferrum_proto::CursorShape::Bar,
            is_blinking: false,
            is_visible: true,
        },
        scroll_delta: 0,
        modes: None,
        has_more: false,
    });
    view.apply(&damage).unwrap();
    assert_eq!(pressed(&mut view), start(1, 130));
    // Another session's number is not this one's.
    let other = DaemonMessage::ScreenTop { session_id: SessionId(99), numbering: 5, line: 7 };
    view.apply(&other).unwrap();
    view.apply(&damage).unwrap();
    assert_eq!(pressed(&mut view), start(1, 130));
    view.select = select::Selecting::default(); // a daemon before 1.4 tells no number
    assert_eq!(pressed(&mut view), None);
    let mut out = Vec::new();
    view.select_release(&mut out);
    assert_eq!(selects(&out), [], "it would close the connection on any selection message");
}
